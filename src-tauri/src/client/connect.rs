//! Connects to a sharing device with its device code and password, then starts
//! the native stream. Each step of the pipeline is a separate function.

use super::{engine, monitor::StreamMonitor, session::stream_session};
use crate::{
    access,
    backend::Backend,
    network::{self, Target},
    process,
    validation::{self, Device, DeviceInput},
};
use ring::rand::SecureRandom;
use serde_json::{json, Value};
use std::{
    io::Write,
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

const INVALID_PASSWORD: &str = "请输入对方设置的访问密码（最多 128 个字符）。";
const FOREIGN_SHORTCUT: &str = "此快捷启动不属于目标设备。";
const CANCELLED: &str = "连接已取消。";

struct ConnectRequest {
    code: String,
    password: String,
    device_id: Option<String>,
    shortcut_id: Option<String>,
}

impl ConnectRequest {
    fn parse(input: &Value) -> Result<Self, String> {
        let code = input["code"]
            .as_str()
            .ok_or_else(|| "设备码格式无效。".to_string())?;
        let code = access::validate_code(code)?;
        let password = input["password"]
            .as_str()
            .ok_or_else(|| INVALID_PASSWORD.to_string())?
            .to_owned();
        if password.is_empty() || password.chars().count() > 128 {
            return Err(INVALID_PASSWORD.into());
        }
        Ok(Self {
            code,
            password,
            device_id: input["deviceId"].as_str().map(str::to_owned),
            shortcut_id: input["shortcutId"].as_str().map(str::to_owned),
        })
    }
}

/// One connection attempt, identified by its id and cancellable at any step.
struct Operation {
    id: String,
    cancelled: Arc<AtomicBool>,
}

impl Operation {
    fn ensure_active(&self) -> Result<(), String> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        Ok(())
    }
}

pub fn connect_password(
    backend: &Backend,
    input: &Value,
    display: Result<(u32, u32), String>,
) -> Result<Value, String> {
    let request = ConnectRequest::parse(input)?;
    let operation = Operation {
        id: uuid::Uuid::new_v4().to_string(),
        cancelled: Arc::new(AtomicBool::new(false)),
    };
    backend.client()?.begin(
        &operation.id,
        Arc::clone(&operation.cancelled),
        stream_session(
            &operation.id,
            request.device_id.as_deref().unwrap_or_default(),
            "Desktop",
            "preparing",
        ),
    )?;

    let result = run(backend, &request, &operation, display);
    if result.is_err() {
        if let Ok(mut client) = backend.client.lock() {
            client.clear(&operation.id);
        }
        let _ = backend.publish_state();
    }
    result
}

fn run(
    backend: &Backend,
    request: &ConnectRequest,
    operation: &Operation,
    display: Result<(u32, u32), String>,
) -> Result<Value, String> {
    let target = resolve_target(&request.code)?;
    operation.ensure_active()?;
    let device = resolve_device(backend, request, operation, &target)?;
    let app_name = resolve_app_name(request, &device)?;
    if let Ok(mut client) = backend.client.lock() {
        client.update_session(&operation.id, |session| session["app"] = json!(app_name));
    }
    let settings = backend
        .store()?
        .snapshot()?
        .settings
        .validate()?
        .for_display(display)?;
    let executable = engine::native_executable(&backend.resources)?;
    engine::validate_native_path(&executable.to_string_lossy())?;
    let launch_params = engine::launch_params(&executable)?;
    operation.ensure_active()?;

    let remote_display_count =
        access::authorize(target.ip, &request.code, &request.password, None)?
            .ok_or_else(|| "对方未返回显示器数量。".to_string())?;
    operation.ensure_active()?;
    backend
        .store()?
        .remember_password(&device.id, &request.code, &request.password)?;
    pair(backend, request, &target, &executable)?;
    operation.ensure_active()?;

    let mut config =
        backend
            .control()?
            .launch(&target, &executable, &app_name, &settings, &launch_params)?;
    config["deviceName"] = json!(device.name);
    config["displayCount"] = json!(remote_display_count);
    start_stream(backend, operation, &device, &app_name, &executable, &config)
}

/// Finds the sharing device on the LAN.
fn resolve_target(code: &str) -> Result<Target, String> {
    #[cfg(target_os = "macos")]
    let encoded_ip = access::decode_address(code);
    #[cfg(target_os = "macos")]
    if let Some(ip) = encoded_ip {
        crate::platform::permissions::check_local_network_permission(ip)?;
    }
    let target = network::discover_code(code, Duration::from_secs(8))?;
    #[cfg(target_os = "macos")]
    if encoded_ip.is_none() {
        crate::platform::permissions::check_local_network_permission(target.ip)?;
    }
    Ok(target)
}

/// Returns the saved device for the target, adding it on first connection.
fn resolve_device(
    backend: &Backend,
    request: &ConnectRequest,
    operation: &Operation,
    target: &Target,
) -> Result<Device, String> {
    let mut store = backend.store()?;
    let snapshot = store.snapshot()?;
    let device = if let Some(device) = snapshot
        .devices
        .iter()
        .find(|device| device.address == target.address)
    {
        device.clone()
    } else {
        store.add(DeviceInput {
            name: format!("设备 {}", request.code),
            address: target.address.clone(),
            app: "Desktop".into(),
        })?
    };
    backend.client()?.update_session(&operation.id, |session| {
        session["deviceId"] = json!(device.id);
        session["app"] = json!(device.app);
    });
    Ok(device)
}

/// The application to launch: the requested shortcut, or the device default.
fn resolve_app_name(request: &ConnectRequest, device: &Device) -> Result<String, String> {
    let shortcut = if let Some(shortcut_id) = request.shortcut_id.as_deref() {
        if request.device_id.as_deref() != Some(device.id.as_str()) {
            return Err(FOREIGN_SHORTCUT.into());
        }
        Some(
            device
                .shortcuts
                .iter()
                .find(|entry| entry.id == shortcut_id)
                .ok_or_else(|| FOREIGN_SHORTCUT.to_string())?
                .app
                .clone(),
        )
    } else {
        None
    };
    validation::app_name(shortcut.unwrap_or_else(|| device.app.clone()))
}

/// Pairs this client with the host while the access service approves the PIN.
fn pair(
    backend: &Backend,
    request: &ConnectRequest,
    target: &Target,
    executable: &Path,
) -> Result<(), String> {
    let mut random = [0_u8; 2];
    ring::rand::SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| "无法生成安全随机 PIN。".to_string())?;
    let pin = (1000 + u16::from_be_bytes(random) % 9000).to_string();
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    std::thread::scope(|scope| {
        let pair = scope.spawn(|| {
            backend
                .control()?
                .pair(target, executable, &pin, Some(&nonce))
        });
        let authorize = scope.spawn(|| {
            access::authorize(
                target.ip,
                &request.code,
                &request.password,
                Some((&pin, &nonce)),
            )
            .map(|_| ())
        });
        pair.join()
            .map_err(|_| "客户端 PIN 配对线程异常退出。".to_string())??;
        authorize
            .join()
            .map_err(|_| "设备访问授权线程异常退出。".to_string())??;
        Ok(())
    })
}

/// Launches the native engine with its configuration and starts monitoring it.
fn start_stream(
    backend: &Backend,
    operation: &Operation,
    device: &Device,
    app_name: &str,
    executable: &Path,
    config: &Value,
) -> Result<Value, String> {
    let mut child = process::native_command(executable)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("无法启动 soluna-stream：{error}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "无法连接原生串流输入。".to_string())?;
    let config_line =
        serde_json::to_vec(config).map_err(|error| format!("无法序列化串流配置：{error}"))?;
    stdin
        .write_all(&config_line)
        .and_then(|_| stdin.write_all(b"\n"))
        .and_then(|_| stdin.flush())
        .map_err(|error| format!("无法发送串流配置：{error}"))?;
    let writer = Arc::new(Mutex::new(stdin));
    {
        let mut client = backend.client()?;
        if !client.is_current(&operation.id) || operation.cancelled.load(Ordering::Acquire) {
            let _ = writer.lock().map(|mut input| input.write_all(b"stop\n"));
            return Err(CANCELLED.into());
        }
        client.attach_stream(
            stream_session(&operation.id, &device.id, app_name, "launching"),
            Arc::clone(&writer),
        );
    }
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取原生串流状态。".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "无法读取原生串流错误。".to_string())?;
    let monitor = StreamMonitor {
        events: Arc::clone(&backend.events),
        client: Arc::clone(&backend.client),
        operation_id: operation.id.clone(),
        device_id: device.id.clone(),
        app_name: app_name.to_owned(),
        cancelled: Arc::clone(&operation.cancelled),
    };
    std::thread::Builder::new()
        .name("soluna-stream-monitor".into())
        .spawn(move || monitor.run(child, stdout, stderr))
        .map_err(|error| format!("无法监控原生串流：{error}"))?;
    Ok(json!({
        "id": operation.id,
        "deviceId": device.id,
        "kind": "stream",
        "app": app_name,
        "engine": "native",
    }))
}
