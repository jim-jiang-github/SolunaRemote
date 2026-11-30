//! macOS application firewall checks through `socketfilterfw`.

use super::socketfilter::{macos_firewall_allows_app, macos_firewall_enabled};
use crate::platform::paths::macos_application_bundle_path;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub fn check_host_firewall(_resources: &Path) -> Result<bool, String> {
    let firewall = "/usr/libexec/ApplicationFirewall/socketfilterfw";
    let state = Command::new(firewall)
        .arg("--getglobalstate")
        .output()
        .map_err(|error| format!("无法检查 macOS 防火墙状态：{error}"))?;
    if !state.status.success() {
        return Err(format!(
            "无法检查 macOS 防火墙状态：{}",
            String::from_utf8_lossy(&state.stderr).trim()
        ));
    }
    if !macos_firewall_enabled(&String::from_utf8_lossy(&state.stdout))? {
        return Ok(true);
    }
    let apps = Command::new(firewall)
        .arg("--listapps")
        .output()
        .map_err(|error| format!("无法检查 SolunaRemote 防火墙授权：{error}"))?;
    if !apps.status.success() {
        return Err(format!(
            "无法检查 SolunaRemote 防火墙授权：{}",
            String::from_utf8_lossy(&apps.stderr).trim()
        ));
    }
    let listing = String::from_utf8_lossy(&apps.stdout);
    let app = macos_application_bundle_path()?;
    let app_executable = macos_application_firewall_path()?;
    let host_executable = app.join("Contents").join("MacOS").join("soluna-host");
    Ok(macos_firewall_allows_app(&listing, &app_executable)
        && macos_firewall_allows_app(&listing, &host_executable))
}

fn macos_application_firewall_path() -> Result<PathBuf, String> {
    let executable =
        std::env::current_exe().map_err(|error| format!("无法定位应用程序：{error}"))?;
    Ok(executable)
}

pub fn authorize_host_firewall(_resources: &Path) -> Result<(), String> {
    Err(
        "防火墙检查未通过。请在已开启的防火墙中允许 SolunaRemote.app 接受传入连接，再重新检查。"
            .into(),
    )
}

pub fn open_firewall_settings() -> Result<(), String> {
    let status = Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.Network-Settings.extension?Firewall")
        .status()
        .map_err(|error| format!("无法打开防火墙设置：{error}"))?;
    if !status.success() {
        return Err("无法打开防火墙设置，请手动前往“系统设置 > 网络 > 防火墙”。".into());
    }
    Ok(())
}
