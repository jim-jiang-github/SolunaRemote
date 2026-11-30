//! macOS privacy permissions and the system settings panes that grant them.
//! Other platforms need no such permissions and report the actions as unsupported.

#[cfg(target_os = "macos")]
use std::process::Command;

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

#[cfg(target_os = "macos")]
pub fn ensure_macos_screen_capture_access() -> Result<(), String> {
    ensure_screen_capture_access(
        || unsafe { CGPreflightScreenCaptureAccess() },
        || unsafe { CGRequestScreenCaptureAccess() },
    )
}

#[cfg(any(target_os = "macos", test))]
fn ensure_screen_capture_access(
    preflight: impl FnOnce() -> bool,
    request: impl FnOnce() -> bool,
) -> Result<(), String> {
    if preflight() || request() {
        Ok(())
    } else {
        Err("请在系统弹窗中允许 SolunaRemote 录制屏幕；如果没有看到弹窗，请前往“系统设置 > 隐私与安全性 > 屏幕录制”启用 SolunaRemote，然后重新开启共享。".into())
    }
}

#[cfg(target_os = "macos")]
pub fn open_host_settings() -> Result<(), String> {
    let status = Command::new("/usr/bin/open")
        .args(["-a", "System Settings"])
        .status()
        .map_err(|error| format!("无法打开系统设置：{error}"))?;
    if !status.success() {
        return Err("无法打开 macOS 系统设置。".into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn open_host_settings() -> Result<(), String> {
    Err("此操作仅适用于 macOS。".into())
}

#[cfg(target_os = "macos")]
pub fn open_host_accessibility_settings() -> Result<(), String> {
    let status = Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .status()
        .map_err(|error| format!("无法打开键鼠控制权限设置：{error}"))?;
    if !status.success() {
        return Err("无法打开键鼠控制权限设置，请手动前往“系统设置 > 隐私与安全性 > 辅助功能”或“设备控制和数据访问”。".into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn open_host_accessibility_settings() -> Result<(), String> {
    Err("此操作仅适用于 macOS。".into())
}

#[cfg(target_os = "macos")]
pub fn check_local_network_permission(ip: std::net::Ipv4Addr) -> Result<(), String> {
    extern "C" {
        fn soluna_local_network_denied(host: *const std::ffi::c_char) -> bool;
    }
    let host = std::ffi::CString::new(ip.to_string()).expect("IPv4 has no embedded NUL");
    if unsafe { soluna_local_network_denied(host.as_ptr()) } {
        return Err("LOCAL_NETWORK_DENIED".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn open_local_network_settings() -> Result<(), String> {
    let manual = "请手动前往“系统设置 > 隐私与安全性 > 本地网络”。";
    let status = Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork")
        .status()
        .map_err(|error| format!("无法打开本地网络设置：{error}。{manual}"))?;
    if !status.success() {
        return Err(format!("无法打开本地网络设置。{manual}"));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn open_local_network_settings() -> Result<(), String> {
    Err("此操作仅适用于 macOS。".into())
}

#[cfg(target_os = "macos")]
pub fn host_accessibility_status() -> bool {
    unsafe { AXIsProcessTrusted() }
}

#[cfg(not(target_os = "macos"))]
pub fn host_accessibility_status() -> bool {
    true
}

#[cfg(target_os = "macos")]
pub fn reveal_soluna_app() -> Result<(), String> {
    let app = super::paths::macos_application_bundle_path()?;
    let status = Command::new("/usr/bin/open")
        .arg("-R")
        .arg(app)
        .status()
        .map_err(|error| format!("无法在 Finder 中显示 SolunaRemote：{error}"))?;
    if !status.success() {
        return Err("无法在 Finder 中显示 SolunaRemote。".into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn reveal_soluna_app() -> Result<(), String> {
    Err("此操作仅适用于 macOS。".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_capture_permission_is_requested_before_host_startup() {
        use std::cell::Cell;

        let requested = Cell::new(false);
        assert!(ensure_screen_capture_access(
            || false,
            || {
                requested.set(true);
                true
            }
        )
        .is_ok());
        assert!(requested.get());

        assert!(ensure_screen_capture_access(
            || true,
            || { panic!("must not request access when already authorized") }
        )
        .is_ok());

        let error = ensure_screen_capture_access(|| false, || false).unwrap_err();
        assert!(error.contains("屏幕录制"));
        assert!(error.contains("隐私与安全性"));
    }
}
