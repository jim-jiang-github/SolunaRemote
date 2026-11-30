//! Sharing this device: one entry point that coordinates the Sunshine host,
//! the access service, and LAN discovery so they start and stop together.

use crate::{
    access::{AccessServer, PairHandler},
    backend::{lock_host, Backend},
    host_runtime::HostRuntime,
    network, platform,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

pub fn set_password(backend: &Backend, password: &str) -> Result<(), String> {
    let _operation = backend.begin_host_operation()?;
    {
        let host = backend.host()?;
        if host.phase() != "stopped" && host.phase() != "error" {
            return Err("请先停止本机共享，再更改访问密码。".into());
        }
    }
    backend.access()?.set_password(password)
}

/// Starts sharing; `progress` receives the name of each startup stage.
pub fn start(backend: &Backend, progress: &impl Fn(&str)) -> Result<(), String> {
    let _operation = backend.begin_host_operation()?;
    {
        let host = backend.host()?;
        if !host.available() {
            return Err("发行包缺少内置 Sunshine。".into());
        }
        if !matches!(host.phase(), "stopped" | "error") {
            return Err("本机共享已启动或正在处理，请勿重复启动。".into());
        }
    }
    let (code, key) = {
        let access = backend.access()?;
        let key = access
            .key
            .clone()
            .ok_or_else(|| "请先设置本机访问密码。".to_string())?;
        (access.code.clone(), key)
    };
    platform::firewall::ensure_ready(&backend.resources)?;
    #[cfg(target_os = "macos")]
    platform::permissions::ensure_macos_screen_capture_access()?;
    {
        let mut host = backend.host()?;
        host.start_with_progress(progress)?;
        progress("正在清理旧连接授权");
        if let Err(error) = host.unpair_all() {
            let _ = host.stop();
            return Err(error);
        }
        progress("正在开启局域网访问服务");
    }
    let server = match AccessServer::start(&code, &key, pair_handler(&backend.host)) {
        Ok(server) => server,
        Err(error) => {
            stop_host_after_failure(backend);
            return Err(error);
        }
    };
    let discovery = match network::publish_access(&code, server.address().port()) {
        Ok(discovery) => discovery,
        Err(error) => {
            let mut server = server;
            let _ = server.stop();
            stop_host_after_failure(backend);
            return Err(error);
        }
    };
    *backend.access_server()? = Some(server);
    *backend.discovery()? = Some(discovery);
    Ok(())
}

/// Stops everything `start` brought up and reports the first failure.
pub fn stop(backend: &Backend) -> Result<(), String> {
    let _operation = backend.begin_host_operation()?;
    let mut stop_error = None;
    let mut server = backend.access_server()?.take();
    if let Some(server) = &server {
        server.request_stop();
    }
    if let Err(error) = backend.host()?.stop() {
        stop_error = Some(error);
    }
    if let Some(discovery) = backend.discovery()?.take() {
        if let Err(error) = discovery.shutdown() {
            stop_error.get_or_insert_with(|| format!("无法停止设备发现：{error}"));
        }
    }
    if let Some(server) = &mut server {
        if let Err(error) = server.stop() {
            stop_error.get_or_insert(error);
        }
    }
    stop_error.map_or(Ok(()), Err)
}

fn stop_host_after_failure(backend: &Backend) {
    if let Ok(mut host) = backend.host.lock() {
        let _ = host.stop();
    }
}

/// Approves pairing requests from authenticated peers, one at a time.
fn pair_handler(host: &Arc<Mutex<HostRuntime>>) -> PairHandler {
    struct PairGuard(Arc<AtomicBool>);
    impl Drop for PairGuard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }

    let pair_active = Arc::new(AtomicBool::new(false));
    let host = Arc::clone(host);
    Arc::new(move |request, address| {
        if pair_active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("已有连接正在验证，请稍后重试。".into());
        }
        let _guard = PairGuard(Arc::clone(&pair_active));
        lock_host(&host)?.approve_access_pair(&request.nonce, &request.pin, address)
    })
}
