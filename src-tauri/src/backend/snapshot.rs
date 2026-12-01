//! Builds the state document shown by the user interface.

use super::Backend;
use crate::{client::engine, platform::firewall};
use serde_json::{json, Value};

pub fn snapshot(backend: &Backend) -> Result<Value, String> {
    let data = backend.store()?.snapshot()?;
    let statuses = backend.statuses()?.clone();
    let access = backend.access()?;
    let access_server = backend.access_server()?;
    let host = backend.host()?;
    let (remote_active, remote_status_error) = if host.phase() == "running" {
        match host.remote_active() {
            Ok(active) => (Some(active), None),
            Err(error) => (None, Some(error)),
        }
    } else {
        (Some(false), None)
    };
    let client = backend.client()?;
    let devices: Vec<Value> = data
        .devices
        .iter()
        .map(|device| {
            json!({
                "id": device.id,
                "name": device.name,
                "address": device.address,
                "app": device.app,
                "favorite": device.favorite,
                "lastPairedAt": device.last_paired_at,
                "shortcuts": device.shortcuts,
                "status": statuses.get(&device.id),
            })
        })
        .collect();
    let native_path = engine::native_executable(&backend.resources)?;
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "platform": if cfg!(target_os = "macos") { "macos" } else if cfg!(target_os = "windows") { "windows" } else { "other" },
        "microsoftStoreBuild": cfg!(feature = "microsoft-store"),
        "devices": devices,
        "settings": data.settings,
        "engines": {
            "nativeAvailable": engine::native_available(&native_path),
        },
        "host": {
            "firewallManagedByPackage": cfg!(feature = "microsoft-store"),
            "firewallManagedByInstaller": firewall::installer_firewall_ready(&backend.resources)?,
            "available": host.available(),
            "phase": host.phase(),
            "resumeSharing": data.resume_sharing,
            "error": host.error(),
            "remoteActive": remote_active,
            "remoteStatusError": remote_status_error,
            "pending": [],
            "access": {
                "code": access.code,
                "passwordConfigured": access.key.is_some(),
                "passwordMode": if access.is_temporary() { "temporary" } else { "fixed" },
                "passwordViewable": access.password().is_some(),
                "listening": access_server.as_ref().is_some_and(|server| server.is_listening()),
                "error": access.error,
                "rejectedAuth": access_server.as_ref().map_or(access.rejected_auth, |server| server.rejected_auth()),
            },
        },
        "session": client.session(),
        "local": { "hostname": std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default() },
    }))
}
