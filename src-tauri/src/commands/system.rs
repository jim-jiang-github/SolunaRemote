//! System settings and permissions that sharing depends on.

use super::Context;
use crate::platform::{firewall, permissions};
use serde_json::{json, Value};

pub fn open_host_settings(_context: &Context) -> Result<Value, String> {
    permissions::open_host_settings()?;
    Ok(Value::Null)
}

pub fn open_host_accessibility_settings(context: &Context) -> Result<Value, String> {
    #[cfg(target_os = "macos")]
    let needs_access = !permissions::host_accessibility_status();
    permissions::open_host_accessibility_settings()?;
    #[cfg(target_os = "macos")]
    if needs_access {
        accessibility::watch_grant(&context.app, &context.backend)?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = context;
    Ok(Value::Null)
}

pub fn open_local_network_settings(_context: &Context) -> Result<Value, String> {
    permissions::open_local_network_settings()?;
    Ok(Value::Null)
}

pub fn host_accessibility_status(_context: &Context) -> Result<Value, String> {
    Ok(json!(permissions::host_accessibility_status()))
}

pub fn open_firewall_settings(_context: &Context) -> Result<Value, String> {
    firewall::open_firewall_settings()?;
    Ok(Value::Null)
}

pub fn reveal_soluna_app(_context: &Context) -> Result<Value, String> {
    permissions::reveal_soluna_app()?;
    Ok(Value::Null)
}

#[cfg(target_os = "macos")]
mod accessibility {
    use crate::{backend::Backend, platform::permissions::host_accessibility_status};
    use std::{
        sync::{atomic::Ordering, Arc},
        time::Duration,
    };

    /// Restarts the application once accessibility access is granted and
    /// nothing is being shared or streamed, so the grant takes effect.
    pub fn watch_grant(app: &tauri::AppHandle, backend: &Arc<Backend>) -> Result<(), String> {
        if backend.watching_accessibility.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let app = app.clone();
        let state = Arc::clone(backend);
        std::thread::Builder::new()
            .name("soluna-accessibility-grant".into())
            .spawn(move || {
                let deadline = std::time::Instant::now() + Duration::from_secs(300);
                while std::time::Instant::now() < deadline {
                    std::thread::sleep(Duration::from_secs(1));
                    if !host_accessibility_status() {
                        continue;
                    }
                    let Some(_operation) = state.try_begin_host_operation() else {
                        continue;
                    };
                    let Ok(host) = state.host.try_lock() else {
                        continue;
                    };
                    let Ok(client) = state.client.try_lock() else {
                        continue;
                    };
                    if !matches!(host.phase(), "starting" | "running" | "stopping")
                        && !client.is_active()
                    {
                        app.request_restart();
                        return;
                    }
                }
                state.watching_accessibility.store(false, Ordering::Release);
            })
            .map(|_| ())
            .map_err(|error| {
                backend
                    .watching_accessibility
                    .store(false, Ordering::Release);
                format!("无法监测辅助功能授权；授权后请手动退出并重新打开 SolunaRemote：{error}")
            })
    }
}
