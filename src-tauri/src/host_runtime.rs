use crate::{network::read_framed_response, process::background_command};
use openssl::{
    ssl::{SslConnector, SslMethod, SslVerifyMode},
    x509::X509,
};
use ring::rand::SecureRandom;
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    thread,
    time::{Duration, Instant},
};

const MANAGEMENT_PORT: u16 = 47990;
const RESERVED_PORTS: [u16; 4] = [47984, 47989, 47990, 48010];
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

pub struct HostRuntime {
    directory: PathBuf,
    executable: PathBuf,
    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    embedded_assets_dir: Option<PathBuf>,
    child: Option<Child>,
    phase: String,
    error: Option<String>,
    certificate: Option<X509>,
    authorization: Option<String>,
}

impl HostRuntime {
    pub fn new(directory: PathBuf, executable: PathBuf) -> Self {
        Self {
            directory,
            executable,
            #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
            embedded_assets_dir: None,
            child: None,
            phase: "stopped".into(),
            error: None,
            certificate: None,
            authorization: None,
        }
    }

    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    pub fn new_embedded(directory: PathBuf, executable: PathBuf, assets_dir: PathBuf) -> Self {
        let mut host = Self::new(directory, executable);
        host.embedded_assets_dir = Some(assets_dir);
        host
    }

    pub fn phase(&self) -> &str {
        &self.phase
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn available(&self) -> bool {
        if !self.executable.is_file() {
            return false;
        }
        #[cfg(target_os = "macos")]
        {
            let Some(contents) = self.executable.parent().and_then(Path::parent) else {
                return false;
            };
            let assets = contents.join("Resources").join("assets");
            if !assets.join("desktop.png").is_file() || !assets.join("box.png").is_file() {
                return false;
            }
        }
        #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
        if let Some(directory) = &self.embedded_assets_dir {
            let assets = directory.join("assets");
            return crate::embedded::component_exists(&self.executable, crate::embedded::HOST_DLL)
                && assets.join("shaders").join("directx").is_dir()
                && assets.join("desktop.png").is_file()
                && assets.join("box.png").is_file();
        }
        true
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.start_with_progress(&|_| {})
    }

    pub fn start_with_progress(&mut self, progress: &impl Fn(&str)) -> Result<(), String> {
        if !matches!(self.phase.as_str(), "stopped" | "error") {
            return Err("本机共享已启动或正在处理，请勿重复启动。".into());
        }
        if self.child.is_some() {
            return Err("上一个共享进程尚未退出。".into());
        }
        if !self.available() {
            return Err("发行包缺少内置 Sunshine。".into());
        }

        self.phase = "starting".into();
        self.error = None;
        self.certificate = None;
        self.authorization = None;
        let result = self.start_inner(progress);
        if let Err(error) = &result {
            self.error = Some(error.clone());
            self.phase = "error".into();
            let _ = self.stop_child();
        }
        result
    }

    fn host_command(&self) -> std::process::Command {
        let mut command = background_command(&self.executable);
        #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
        if self.embedded_assets_dir.is_some() {
            command.arg("--sunshine-host");
            command.env("SOLUNA_HOST_DATA_DIR", &self.directory);
        }
        command
    }

    fn start_inner(&mut self, progress: &impl Fn(&str)) -> Result<(), String> {
        progress("正在准备共享配置");
        ensure_ports_free()?;
        fs::create_dir_all(self.directory.join("credentials"))
            .map_err(|error| format!("无法创建 Sunshine 配置目录：{error}"))?;

        let config_path = self.directory.join("sunshine.conf");
        let config = format!(
            "sunshine_name = SolunaRemote\n\
             upnp = disabled\n\
             system_tray = disabled\n\
             origin_web_ui_allowed = pc\n\
             address_family = ipv4\n\
             min_log_level = 2\n\
             file_apps = {}\n\
             file_state = {}\n\
             credentials_file = {}\n\
             log_path = {}\n\
             pkey = {}\n\
             cert = {}\n",
            self.directory.join("apps.json").display(),
            self.directory.join("state.json").display(),
            self.directory.join("web.json").display(),
            self.directory.join("sunshine.log").display(),
            self.directory
                .join("credentials")
                .join("cakey.pem")
                .display(),
            self.directory
                .join("credentials")
                .join("cacert.pem")
                .display(),
        );
        write_private(&config_path, config.as_bytes())?;
        let apps_path = self.directory.join("apps.json");
        if !apps_path.exists() {
            write_private(
                &apps_path,
                br#"{"env":{},"apps":[{"name":"Desktop","image-path":"desktop.png"}]}"#,
            )?;
        }

        let log_path = self.directory.join("sunshine-process.log");
        let stdout = open_append(&log_path)?;
        let stderr = stdout
            .try_clone()
            .map_err(|error| format!("无法准备 Sunshine 日志：{error}"))?;
        let mut command = self.host_command();
        let working_directory = self
            .executable
            .parent()
            .ok_or_else(|| "Sunshine 程序路径无效。".to_string())?;
        #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
        let working_directory = self
            .embedded_assets_dir
            .as_deref()
            .unwrap_or(working_directory);
        command
            .arg(&config_path)
            .current_dir(working_directory)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        self.child = Some(
            command
                .spawn()
                .map_err(|error| format!("无法启动内置 Sunshine：{error}"))?,
        );

        progress("正在等待共享引擎就绪");
        let certificate_path = self.directory.join("credentials").join("cacert.pem");
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        let mut last_error = "管理端口尚未就绪。".to_string();
        loop {
            if self.child.as_mut().is_none_or(|child| {
                child
                    .try_wait()
                    .map(|status| status.is_some())
                    .unwrap_or(true)
            }) {
                return Err(format!(
                    "内置 Sunshine 在初始化完成前意外退出；日志位置：{}",
                    log_path.display()
                ));
            }

            if certificate_path.is_file() {
                match fs::read(&certificate_path)
                    .map_err(|error| format!("无法读取 Sunshine 管理证书：{error}"))
                    .and_then(|bytes| X509::from_pem(&bytes).map_err(|error| error.to_string()))
                    .and_then(|certificate| {
                        self.certificate = Some(certificate);
                        self.request(MANAGEMENT_PORT, "GET", "/welcome", None, false)
                            .map(|_| ())
                    }) {
                    Ok(()) => break,
                    Err(error) => last_error = error,
                }
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "内置 Sunshine 启动超时：{last_error}；日志位置：{}",
                    log_path.display()
                ));
            }
            thread::sleep(Duration::from_millis(300));
        }

        progress("正在初始化本机管理凭据");
        self.initialize_management_credentials()?;
        self.phase = "running".into();
        Ok(())
    }

    fn initialize_management_credentials(&mut self) -> Result<(), String> {
        let path = self.directory.join("manager.json");
        let credentials: Value = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| format!("Sunshine 管理凭据文件无效：{error}"))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut random = [0_u8; 32];
                ring::rand::SystemRandom::new()
                    .fill(&mut random)
                    .map_err(|_| "无法生成 Sunshine 管理凭据。".to_string())?;
                let credentials = json!({
                    "username": "solunaremote",
                    "password": random.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
                });
                write_private(
                    &path,
                    &serde_json::to_vec(&credentials)
                        .map_err(|error| format!("无法保存 Sunshine 管理凭据：{error}"))?,
                )?;
                credentials
            }
            Err(error) => return Err(format!("无法读取 Sunshine 管理凭据：{error}")),
        };
        let username = credentials["username"]
            .as_str()
            .ok_or_else(|| "Sunshine 管理用户名无效。".to_string())?;
        let password = credentials["password"]
            .as_str()
            .ok_or_else(|| "Sunshine 管理密码无效。".to_string())?;
        if username.is_empty()
            || password.is_empty()
            || username.contains(['\r', '\n', ':'])
            || password.contains(['\r', '\n'])
        {
            return Err("Sunshine 管理凭据格式无效。".into());
        }
        use base64::Engine;
        self.authorization = Some(format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"))
        ));
        match self.api("/api/pin", None) {
            Ok(_) => Ok(()),
            Err(error) if error.contains("HTTP 30") || error.contains("HTTP 401") => {
                let setup = json!({
                    "currentUsername": username,
                    "currentPassword": password,
                    "newUsername": username,
                    "newPassword": password,
                    "confirmNewPassword": password,
                });
                let response = self.api("/api/password", Some(&setup))?;
                if response["status"] == true {
                    Ok(())
                } else {
                    Err("Sunshine 管理身份初始化失败。".into())
                }
            }
            Err(error) => Err(error),
        }
    }

    pub fn pending(&mut self) -> Result<Vec<Value>, String> {
        if self.phase != "running" {
            return Err("请先开启本机共享。".into());
        }
        let response = self.api("/api/pin", None)?;
        let pairings = response["pairings"]
            .as_array()
            .ok_or_else(|| "Sunshine 返回无效配对列表。".to_string())?;
        pairings
            .iter()
            .map(|item| {
                let id = item["id"]
                    .as_str()
                    .filter(|value| {
                        value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
                    })
                    .ok_or_else(|| "Sunshine 返回无效配对标识。".to_string())?;
                let name = item["name"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(128)
                    .collect::<String>();
                let address = item["address"]
                    .as_str()
                    .unwrap_or_default()
                    .trim_start_matches("::ffff:")
                    .parse::<Ipv4Addr>()
                    .map_err(|_| "Sunshine 返回非内网配对请求。".to_string())?;
                if !crate::validation::is_private_ipv4(address) {
                    return Err("Sunshine 返回非内网配对请求。".into());
                }
                Ok(json!({"id": id, "name": name, "address": address.to_string()}))
            })
            .collect()
    }

    pub fn approve(&mut self, pairing_id: &str, pin: &str) -> Result<(), String> {
        if self.phase != "running" {
            return Err("请先开启本机共享。".into());
        }
        if pin.len() != 4 || !pin.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("PIN 必须是四位数字。".into());
        }
        let pending = self.pending()?;
        if !pending.iter().any(|entry| entry["id"] == pairing_id) {
            return Err("请选择仍在等待的配对请求。".into());
        }
        self.api(
            "/api/pin",
            Some(&json!({"pairing_id": pairing_id, "pin": pin, "name": "SolunaRemote"})),
        )?;
        Ok(())
    }

    pub fn approve_access_pair(
        &mut self,
        nonce: &str,
        pin: &str,
        address: Ipv4Addr,
    ) -> Result<(), String> {
        if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("内部连接标识无效。".into());
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if self.phase != "running" {
                return Err("本机共享已停止。".into());
            }
            let matches: Vec<String> = self
                .pending()?
                .into_iter()
                .filter(|item| {
                    item["name"] == format!("SolunaRemote-{nonce}")
                        && item["address"] == address.to_string()
                })
                .filter_map(|item| item["id"].as_str().map(str::to_owned))
                .collect();
            if matches.len() == 1 {
                return self.approve(&matches[0], pin);
            }
            if matches.len() > 1 {
                return Err("发现多个匹配的内部配对请求。".into());
            }
            thread::sleep(Duration::from_millis(200));
        }
        Err("内部连接授权超时。".into())
    }

    pub fn unpair_all(&self) -> Result<(), String> {
        if self.phase != "running" {
            return Err("请先开启本机共享。".into());
        }
        self.api("/api/clients/unpair-all", Some(&json!({})))?;
        Ok(())
    }

    pub fn remote_active(&self) -> Result<bool, String> {
        if self.phase != "running" {
            return Ok(false);
        }
        #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
        if self.embedded_assets_dir.is_some() {
            let response = self.api("/api/soluna/sessions", None)?;
            return embedded_session_active(&response);
        }
        let (status, response) = self.request(MANAGEMENT_PORT, "GET", "/serverinfo", None, true)?;
        if status != 200 {
            return Err(format!("无法读取 Sunshine 远程连接状态：HTTP {status}"));
        }
        serverinfo_has_active_session(&response)
    }

    pub fn stop(&mut self) -> Result<(), String> {
        #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
        let notify = self.phase == "running" && self.embedded_assets_dir.is_some();
        self.phase = "stopping".into();
        #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
        let graceful = if notify {
            self.stop_gracefully()
        } else {
            Ok(())
        };
        let result = self.stop_child();
        #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
        let result = result.and(graceful);
        self.authorization = None;
        self.certificate = None;
        self.phase = if result.is_ok() {
            "stopped".into()
        } else {
            "error".into()
        };
        if let Err(error) = &result {
            self.error = Some(error.clone());
        } else {
            self.error = None;
        }
        result
    }

    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    fn stop_gracefully(&mut self) -> Result<(), String> {
        let Some(child) = self.child.as_mut() else {
            return Ok(());
        };
        if child
            .try_wait()
            .map_err(|error| format!("无法检查内置主机状态：{error}"))?
            .is_some()
        {
            return Ok(());
        }
        let result = (|| {
            self.api_with_timeout(
                "/api/soluna/shutdown",
                Some(&json!({})),
                Duration::from_secs(1),
            )?;
            let deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < deadline {
                if self
                    .child
                    .as_mut()
                    .expect("shutdown retains the child until it is reaped")
                    .try_wait()
                    .map_err(|error| format!("无法检查内置主机退出状态：{error}"))?
                    .is_some()
                {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err("内置主机未在限定时间内退出。".to_string())
        })();
        result.map_err(|error| {
            let error = format!("正在强制停止共享，控制端可能需要等待超时：{error}");
            eprintln!("{error}");
            match open_append(&self.directory.join("sunshine-process.log")) {
                Ok(mut log) => {
                    if let Err(write_error) = writeln!(log, "{error}") {
                        eprintln!("无法记录共享停止错误：{write_error}");
                    }
                }
                Err(log_error) => eprintln!("{log_error}"),
            }
            error
        })
    }

    fn stop_child(&mut self) -> Result<(), String> {
        let Some(child) = self.child.as_mut() else {
            return Ok(());
        };
        if child
            .try_wait()
            .map_err(|error| format!("无法检查 Sunshine 进程状态：{error}"))?
            .is_none()
        {
            child
                .kill()
                .map_err(|error| format!("无法停止内置 Sunshine：{error}"))?;
        }
        child
            .wait()
            .map_err(|error| format!("无法等待 Sunshine 退出：{error}"))?;
        self.child = None;
        Ok(())
    }

    fn api(&self, path: &str, body: Option<&Value>) -> Result<Value, String> {
        self.api_with_timeout(path, body, Duration::from_secs(8))
    }

    fn api_with_timeout(
        &self,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, String> {
        if self.authorization.is_none() {
            return Err("Sunshine 管理凭据尚未初始化。".into());
        }
        let method = Self::management_method(body);
        let (status, response) =
            self.request_with_timeout(MANAGEMENT_PORT, method, path, body, true, timeout)?;
        if status != 200 {
            let detail = String::from_utf8_lossy(&response)
                .chars()
                .take(200)
                .collect::<String>();
            return Err(format!(
                "Sunshine 管理请求 {path} 失败：HTTP {status}{}",
                if detail.is_empty() {
                    String::new()
                } else {
                    format!("：{detail}")
                }
            ));
        }
        let response: Value = serde_json::from_slice(&response)
            .map_err(|_| "Sunshine 返回无效管理响应。".to_string())?;
        if response["status"] == false {
            return Err("Sunshine 拒绝管理操作。".into());
        }
        Ok(response)
    }

    fn management_method(body: Option<&Value>) -> &'static str {
        if body.is_some() {
            "POST"
        } else {
            "GET"
        }
    }

    fn request(
        &self,
        port: u16,
        method: &str,
        path: &str,
        body: Option<&Value>,
        authenticated: bool,
    ) -> Result<(u16, Vec<u8>), String> {
        self.request_with_timeout(
            port,
            method,
            path,
            body,
            authenticated,
            Duration::from_secs(8),
        )
    }

    fn request_with_timeout(
        &self,
        port: u16,
        method: &str,
        path: &str,
        body: Option<&Value>,
        authenticated: bool,
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), String> {
        if port != MANAGEMENT_PORT
            || !path.starts_with('/')
            || path.contains(['\r', '\n', '#'])
            || !matches!(method, "GET" | "POST")
        {
            return Err("Sunshine 管理请求格式无效。".into());
        }
        let address = ("127.0.0.1", port)
            .to_socket_addrs()
            .map_err(|error| format!("无法解析 Sunshine 管理地址：{error}"))?
            .next()
            .ok_or_else(|| "Sunshine 管理地址无效。".to_string())?;
        let tcp = TcpStream::connect_timeout(&address, timeout.min(Duration::from_secs(3)))
            .map_err(|error| format!("Sunshine 管理连接失败：{error}"))?;
        tcp.set_read_timeout(Some(timeout))
            .and_then(|_| tcp.set_write_timeout(Some(timeout)))
            .map_err(|error| format!("无法设置 Sunshine 管理超时：{error}"))?;
        let certificate = self
            .certificate
            .as_ref()
            .ok_or_else(|| "Sunshine 管理证书尚未加载。".to_string())?;
        let mut connector = SslConnector::builder(SslMethod::tls_client())
            .map_err(|error| format!("无法创建 Sunshine 管理 TLS：{error}"))?;
        connector.set_verify(SslVerifyMode::NONE);
        let mut stream = connector
            .build()
            .connect("localhost", tcp)
            .map_err(|error| format!("Sunshine 管理 TLS 失败：{error}"))?;
        let peer = stream
            .ssl()
            .peer_certificate()
            .ok_or_else(|| "Sunshine 管理端未提供证书。".to_string())?;
        if peer
            .to_der()
            .map_err(|error| format!("无法读取 Sunshine 管理证书：{error}"))?
            != certificate
                .to_der()
                .map_err(|error| format!("无法读取已固定管理证书：{error}"))?
        {
            return Err("内置主机的管理证书发生变化。".into());
        }
        let data = body
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|error| format!("Sunshine 管理请求无效：{error}"))?
            .unwrap_or_default();
        if data.len() > 1_048_576 {
            return Err("Sunshine 管理请求超过大小限制。".into());
        }
        let authorization = if authenticated {
            format!(
                "Authorization: {}\r\n",
                self.authorization
                    .as_deref()
                    .ok_or_else(|| "Sunshine 管理凭据尚未初始化。".to_string())?
            )
        } else {
            String::new()
        };
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{authorization}Content-Length: {}\r\n{}\r\n",
            data.len(),
            if method == "POST" {
                "Content-Type: application/json\r\n".into()
            } else {
                String::new()
            }
        )
        .and_then(|_| stream.write_all(&data))
        .map_err(|error| format!("发送 Sunshine 管理请求失败：{error}"))?;
        let response = read_framed_response(&mut stream)?;
        let split = response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .ok_or_else(|| "Sunshine 返回无效 HTTP 响应。".to_string())?;
        let headers = std::str::from_utf8(&response[..split])
            .map_err(|_| "Sunshine 返回无效 HTTP 响应头。".to_string())?;
        let status = headers
            .lines()
            .next()
            .and_then(|line| line.split_ascii_whitespace().nth(1))
            .and_then(|value| value.parse::<u16>().ok())
            .ok_or_else(|| "Sunshine 返回无效 HTTP 状态码。".to_string())?;
        let body = &response[split + 4..];
        let body = if headers.lines().any(|line| {
            line.split_once(':').is_some_and(|(name, value)| {
                name.eq_ignore_ascii_case("transfer-encoding")
                    && value.trim().eq_ignore_ascii_case("chunked")
            })
        }) {
            decode_chunked(body)?
        } else {
            body.to_vec()
        };
        Ok((status, body))
    }
}

#[cfg(any(all(target_os = "windows", feature = "embedded-sunshine"), test))]
fn embedded_session_active(response: &Value) -> Result<bool, String> {
    response["sessions"]
        .as_u64()
        .map(|sessions| sessions > 0)
        .ok_or_else(|| "Sunshine 返回无效远程连接状态。".to_string())
}

fn serverinfo_has_active_session(response: &[u8]) -> Result<bool, String> {
    let xml =
        std::str::from_utf8(response).map_err(|_| "Sunshine 返回无效远程连接状态。".to_string())?;
    let current_game = xml
        .split_once("<currentgame>")
        .and_then(|(_, value)| value.split_once("</currentgame>").map(|(value, _)| value))
        .ok_or_else(|| "Sunshine 返回无效远程连接状态。".to_string())?
        .trim()
        .parse::<u32>()
        .map_err(|_| "Sunshine 返回无效远程连接状态。".to_string())?;
    Ok(current_game > 0)
}

fn decode_chunked(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    let mut cursor = 0;
    loop {
        let line_end = bytes[cursor..]
            .windows(2)
            .position(|window| window == b"\r\n")
            .map(|offset| cursor + offset)
            .ok_or_else(|| "Sunshine 返回无效分块响应。".to_string())?;
        let length = std::str::from_utf8(&bytes[cursor..line_end])
            .ok()
            .and_then(|line| line.split(';').next())
            .and_then(|line| usize::from_str_radix(line.trim(), 16).ok())
            .ok_or_else(|| "Sunshine 返回无效分块长度。".to_string())?;
        cursor = line_end + 2;
        if length == 0 {
            if bytes.get(cursor..cursor + 2) != Some(b"\r\n") {
                return Err("Sunshine 返回无效分块结束标记。".into());
            }
            return Ok(output);
        }
        let end = cursor
            .checked_add(length)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| "Sunshine 分块响应被截断。".to_string())?;
        output.extend_from_slice(&bytes[cursor..end]);
        if output.len() > 1_048_576 || bytes.get(end..end + 2) != Some(b"\r\n") {
            return Err("Sunshine 分块响应无效或超过大小限制。".into());
        }
        cursor = end + 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_requests_use_get_for_reads_and_post_for_mutations() {
        assert_eq!(HostRuntime::management_method(None), "GET");
        assert_eq!(HostRuntime::management_method(Some(&json!({}))), "POST");
    }

    #[test]
    fn embedded_session_status_requires_a_valid_session_count() {
        assert_eq!(embedded_session_active(&json!({"sessions": 0})), Ok(false));
        assert_eq!(embedded_session_active(&json!({"sessions": 2})), Ok(true));
        assert!(embedded_session_active(&json!({})).is_err());
        assert!(embedded_session_active(&json!({"sessions": -1})).is_err());
        assert!(embedded_session_active(&json!({"sessions": "0"})).is_err());
    }

    #[test]
    fn serverinfo_reports_active_remote_desktop_sessions() {
        assert_eq!(
            serverinfo_has_active_session(b"<root><currentgame>1</currentgame></root>"),
            Ok(true)
        );
        assert_eq!(
            serverinfo_has_active_session(b"<root><currentgame>0</currentgame></root>"),
            Ok(false)
        );
        assert!(serverinfo_has_active_session(b"<root></root>").is_err());
    }

    #[test]
    fn chunked_management_responses_are_decoded_with_size_checks() {
        assert_eq!(
            decode_chunked(b"4\r\ntest\r\n5\r\n data\r\n0\r\n\r\n").unwrap(),
            b"test data"
        );
        assert!(decode_chunked(b"z\r\ninvalid\r\n0\r\n\r\n").is_err());
        assert!(decode_chunked(b"5\r\ncut\r\n0\r\n\r\n").is_err());
    }

    #[test]
    fn management_response_requires_complete_unambiguous_framing() {
        for valid in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}"[..],
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n"[..],
        ] {
            assert_eq!(read_framed_response(&mut &valid[..]).unwrap(), valid);
        }
        for invalid in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n{}"[..],
            &b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n"[..],
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{"[..],
            &b"HTTP/1.1 200 OK\r\n\r\n"[..],
        ] {
            assert!(read_framed_response(&mut &invalid[..]).is_err());
        }
    }

    #[test]
    fn host_runtime_reports_missing_executable_without_spawning() {
        let directory = std::env::temp_dir().join(format!(
            "solunaremote-host-runtime-{}",
            uuid::Uuid::new_v4()
        ));
        let mut host = HostRuntime::new(directory, PathBuf::from("missing-sunshine"));
        assert!(!host.available());
        assert!(host.start().is_err());
        assert_eq!(host.phase(), "stopped");
    }

    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    #[test]
    fn embedded_host_uses_writable_user_data_directory() {
        let directory = PathBuf::from(r"C:\Users\example\SolunaRemote\host");
        let host = HostRuntime::new_embedded(
            directory.clone(),
            PathBuf::from(r"C:\Program Files\SolunaRemote\solunaremote.exe"),
            PathBuf::from(r"C:\Program Files\SolunaRemote\resources\host"),
        );
        let command = host.host_command();
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [std::ffi::OsStr::new("--sunshine-host")]
        );
        assert_eq!(
            command
                .get_envs()
                .find(|(key, _)| *key == "SOLUNA_HOST_DATA_DIR")
                .and_then(|(_, value)| value),
            Some(directory.as_os_str())
        );
    }

    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    #[test]
    fn embedded_host_requires_assets() {
        let host = HostRuntime::new_embedded(
            std::env::temp_dir(),
            std::env::current_exe().unwrap(),
            std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()),
        );
        assert!(!host.available());
    }

    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    #[test]
    fn embedded_host_does_not_require_packaged_apps_json() {
        let directory =
            std::env::temp_dir().join(format!("solunaremote-host-assets-{}", uuid::Uuid::new_v4()));
        let assets = directory.join("resources").join("assets");
        fs::create_dir_all(assets.join("shaders").join("directx")).unwrap();
        let executable = directory.join("solunaremote.exe");
        fs::write(&executable, []).unwrap();
        fs::write(directory.join(crate::embedded::HOST_DLL), []).unwrap();
        fs::write(assets.join("desktop.png"), []).unwrap();
        fs::write(assets.join("box.png"), []).unwrap();
        let host = HostRuntime::new_embedded(
            directory.join("data"),
            executable,
            directory.join("resources"),
        );
        assert!(host.available());
        fs::remove_file(assets.join("desktop.png")).unwrap();
        assert!(!host.available());
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    #[test]
    #[ignore = "starts a real Sunshine host and binds network ports"]
    fn embedded_host_starts_and_stops() {
        let executable = PathBuf::from(std::env::var_os("SOLUNA_TEST_EXECUTABLE").unwrap());
        let assets = PathBuf::from(std::env::var_os("SOLUNA_TEST_ASSETS").unwrap());
        let directory = PathBuf::from(std::env::var_os("SOLUNA_TEST_HOST_DIR").unwrap());
        let mut host = HostRuntime::new_embedded(directory, executable, assets);
        host.start().expect("embedded host should start");
        assert_eq!(host.phase(), "running");
        let (status, _) = host
            .request(
                MANAGEMENT_PORT,
                "POST",
                "/api/soluna/shutdown",
                Some(&json!({})),
                false,
            )
            .unwrap();
        assert_eq!(status, 401, "shutdown requires management authentication");
        let remote_active = host.remote_active();
        host.stop().expect("embedded host should stop");
        assert_eq!(remote_active, Ok(false));
        assert_eq!(host.phase(), "stopped");
        host.start().expect("host should restart after shutdown");
        host.authorization = Some("Basic invalid".into());
        assert!(host.stop().unwrap_err().contains("HTTP 401"));
        assert!(
            host.child.is_none(),
            "failed notification must still stop sharing"
        );
        ensure_ports_free().unwrap();
    }

    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    #[test]
    #[ignore = "opens real desktop streams and binds host and access ports"]
    fn embedded_host_reconnects_and_notifies_clients_before_shutdown() {
        use crate::{access, host_control::HostControl, network::Target, validation::Settings};
        use std::{
            io::{BufRead, BufReader},
            sync::{mpsc, Arc, Mutex},
        };

        struct HostGuard(Arc<Mutex<HostRuntime>>);
        impl Drop for HostGuard {
            fn drop(&mut self) {
                let mut host = self.0.lock().unwrap_or_else(|error| error.into_inner());
                if let Err(error) = host.stop() {
                    eprintln!("Integration host cleanup: {error}");
                }
            }
        }
        struct ClientGuard(Child);
        impl Drop for ClientGuard {
            fn drop(&mut self) {
                if self.0.try_wait().ok().flatten().is_none() {
                    let _ = self.0.kill();
                }
                let _ = self.0.wait();
            }
        }
        let executable = PathBuf::from(std::env::var_os("SOLUNA_TEST_EXECUTABLE").unwrap());
        let assets = PathBuf::from(std::env::var_os("SOLUNA_TEST_ASSETS").unwrap());
        let directory = PathBuf::from(std::env::var_os("SOLUNA_TEST_HOST_DIR").unwrap());
        let host = HostGuard(Arc::new(Mutex::new(HostRuntime::new_embedded(
            directory.clone(),
            executable.clone(),
            assets,
        ))));
        let capabilities = crate::process::native_command(&executable)
            .arg("--capabilities")
            .output()
            .unwrap();
        assert!(capabilities.status.success());
        let capabilities: Value = serde_json::from_slice(&capabilities.stdout).unwrap();
        let mut control = HostControl::new(directory.join("test-client"));
        let target = Target {
            ip: Ipv4Addr::LOCALHOST,
            address: Ipv4Addr::LOCALHOST.to_string(),
            port: 47989,
            https_port: None,
        };
        let settings = Settings {
            resolution: "1280x720".into(),
            fps: 30,
            bitrate: 3000,
            display_mode: "windowed".into(),
            codec: "H.264".into(),
            ..Settings::default()
        };
        let code = access::encode_address(Ipv4Addr::LOCALHOST).unwrap();
        let password = "isolated-integration-password";
        let key = access::password_key(password, &code).unwrap();
        for restart in 0..2 {
            host.0.lock().unwrap().start().unwrap();
            host.0.lock().unwrap().unpair_all().unwrap();
            let pair_host = Arc::clone(&host.0);
            let handler: access::PairHandler = Arc::new(move |request, address| {
                pair_host
                    .lock()
                    .unwrap()
                    .approve_access_pair(&request.nonce, &request.pin, address)
            });
            let mut server = access::AccessServer::start(&code, &key, handler).unwrap();
            for connection in 0..2 {
                access::authorize(target.ip, &code, password, None).unwrap();
                let nonce = uuid::Uuid::new_v4().simple().to_string();
                thread::scope(|scope| {
                    let pairing =
                        scope.spawn(|| control.pair(&target, &executable, "1234", Some(&nonce)));
                    access::authorize(target.ip, &code, password, Some(("1234", &nonce))).unwrap();
                    pairing.join().unwrap().unwrap();
                });
                let launched = Instant::now();
                let config = control
                    .launch(
                        &target,
                        &executable,
                        "Desktop",
                        &settings,
                        capabilities["launchParams"].as_str().unwrap(),
                    )
                    .unwrap();
                let mut client = ClientGuard(
                    crate::process::native_command(&executable)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::from(
                            File::create(directory.join("test-client-stderr.log")).unwrap(),
                        ))
                        .spawn()
                        .unwrap(),
                );
                writeln!(client.0.stdin.as_mut().unwrap(), "{config}").unwrap();
                let stdout = client.0.stdout.take().unwrap();
                let (events, received) = mpsc::channel();
                let reader = thread::spawn(move || {
                    for line in BufReader::new(stdout).lines() {
                        let line = line.unwrap();
                        if let Ok(event) = serde_json::from_str::<Value>(&line) {
                            if events.send((Instant::now(), event)).is_err() {
                                break;
                            }
                        }
                    }
                });
                let deadline = Instant::now() + Duration::from_secs(30);
                loop {
                    let (_, event) = received
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .expect("client must render a frame before the deadline");
                    if event["event"] == "stage" {
                        eprintln!(
                            "restart {restart}, connection {connection}: {} at {:?}",
                            event["name"],
                            launched.elapsed()
                        );
                    }
                    assert_ne!(event["event"], "error", "{event}");
                    assert_ne!(event["event"], "terminated", "{event}");
                    if event["event"] == "first-frame" {
                        break;
                    }
                }
                let stopped = Instant::now();
                if connection == 0 {
                    writeln!(client.0.stdin.as_mut().unwrap(), "stop").unwrap();
                } else {
                    server.request_stop();
                    thread::scope(|scope| {
                        let stopping = scope.spawn(|| host.0.lock().unwrap().stop());
                        let deadline = stopped + Duration::from_secs(2);
                        loop {
                            let (notified, event) = received
                                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                                .expect("host shutdown must notify the connected client");
                            if event["event"] == "terminated" {
                                assert_eq!(event["code"], 0, "{event}");
                                assert!(notified.duration_since(stopped) < Duration::from_secs(2));
                                eprintln!(
                                    "Client received graceful termination in {:?}",
                                    notified.duration_since(stopped)
                                );
                                break;
                            }
                        }
                        while client.0.try_wait().unwrap().is_none() {
                            assert!(Instant::now() < deadline, "client did not exit promptly");
                            thread::sleep(Duration::from_millis(20));
                        }
                        eprintln!("Control client exited in {:?}", stopped.elapsed());
                        stopping.join().unwrap().unwrap();
                    });
                }
                let deadline = stopped + Duration::from_secs(5);
                while client.0.try_wait().unwrap().is_none() {
                    assert!(Instant::now() < deadline, "client did not exit promptly");
                    thread::sleep(Duration::from_millis(20));
                }
                reader.join().unwrap();
                eprintln!(
                    "restart {restart}, connection {connection}: first frame received, client stopped in {:?}",
                    stopped.elapsed()
                );
                // Session teardown is asynchronous after the client exits.
                let deadline = Instant::now() + Duration::from_secs(5);
                while host.0.lock().unwrap().remote_active().unwrap() {
                    assert!(
                        Instant::now() < deadline,
                        "host retained a disconnected session"
                    );
                    thread::sleep(Duration::from_millis(50));
                }
            }
            server.stop().unwrap();
        }
    }
}

fn ensure_ports_free() -> Result<(), String> {
    for port in RESERVED_PORTS {
        let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)))
            .map_err(|_| format!("端口 {port} 已被占用，请先关闭其他 Sunshine 或共享实例。"))?;
        drop(listener);
    }
    Ok(())
}

fn open_append(path: &Path) -> Result<File, String> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("无法打开 Sunshine 日志：{error}"))
}

fn write_private(path: &Path, contents: &[u8]) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("无法创建 Sunshine 配置：{error}"))?;
    file.write_all(contents)
        .map_err(|error| format!("无法写入 Sunshine 配置：{error}"))
}
