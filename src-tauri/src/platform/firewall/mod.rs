//! Host firewall authorization.
//!
//! Each platform supplies `check_host_firewall` and `authorize_host_firewall`;
//! callers only use [`ensure_ready`], [`status`], and [`open_firewall_settings`].

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", test))]
mod socketfilter;
#[cfg(all(target_os = "windows", not(feature = "microsoft-store")))]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::open_firewall_settings;
#[cfg(target_os = "macos")]
use macos::{authorize_host_firewall, check_host_firewall};
#[cfg(all(target_os = "windows", not(feature = "microsoft-store")))]
pub use windows::elevated_firewall;
#[cfg(all(target_os = "windows", not(feature = "microsoft-store")))]
use windows::{authorize_host_firewall, check_host_firewall};

use std::path::Path;

/// Makes sure inbound connections to the host are allowed before sharing starts.
pub fn ensure_ready(resources: &Path) -> Result<(), String> {
    #[cfg(feature = "microsoft-store")]
    let _ = resources;
    #[cfg(all(target_os = "windows", not(feature = "microsoft-store")))]
    if !installer_firewall_ready(resources)? {
        ensure_windows_host_firewall(
            || check_host_firewall(resources),
            || authorize_host_firewall(resources),
        )?;
    }
    #[cfg(all(not(target_os = "windows"), not(feature = "microsoft-store")))]
    ensure_host_firewall(
        || check_host_firewall(resources),
        || authorize_host_firewall(resources),
    )?;
    Ok(())
}

/// Reports whether the firewall already allows the host.
pub fn status(resources: &Path) -> Result<bool, String> {
    #[cfg(feature = "microsoft-store")]
    {
        let _ = resources;
        Err(
            "商店版本的防火墙规则由 MSIX 包管理；仅在专用或域网络中提供共享，不请求管理员授权。"
                .into(),
        )
    }
    #[cfg(not(feature = "microsoft-store"))]
    {
        Ok(installer_firewall_ready(resources)? || check_host_firewall(resources)?)
    }
}

#[cfg(any(
    all(not(target_os = "windows"), not(feature = "microsoft-store")),
    test
))]
fn ensure_host_firewall(
    check: impl Fn() -> Result<bool, String>,
    authorize: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if !check()? {
        authorize()?;
        if !check()? {
            return Err("防火墙规则未生效，未开启远程协助。请检查管理员授权、组织策略或现有阻止规则后重试。".into());
        }
    }
    Ok(())
}

#[cfg(any(all(target_os = "windows", not(feature = "microsoft-store")), test))]
fn ensure_windows_host_firewall(
    check: impl FnOnce() -> Result<bool, String>,
    authorize_and_verify: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if check()? {
        Ok(())
    } else {
        authorize_and_verify()
    }
}

pub fn installer_firewall_ready(resources: &Path) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        let app = std::env::current_exe().map_err(|error| format!("无法定位应用程序：{error}"))?;
        return read_installer_firewall_marker(resources, &app);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = resources;
        Ok(false)
    }
}

#[cfg(any(target_os = "windows", test))]
fn read_installer_firewall_marker(resources: &Path, app: &Path) -> Result<bool, String> {
    let marker = resources.join("host-tools").join("firewall-installed.json");
    let bytes = match std::fs::read(marker) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("无法读取安装授权记录：{error}")),
    };
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("安装授权记录损坏，请重新安装：{error}"))?;
    let installed_app = value["app"].as_str().ok_or("安装授权记录缺少应用路径。")?;
    let installed_host = value["host"].as_str().ok_or("安装授权记录缺少引擎路径。")?;
    let canonical = |path: &Path| {
        path.canonicalize()
            .map_err(|error| format!("安装文件不可用，请重新安装：{error}"))
    };
    Ok(canonical(Path::new(installed_app))? == canonical(app)?
        && canonical(Path::new(installed_host))?
            == canonical(&windows_host_executable(resources, app))?)
}

#[cfg(any(target_os = "windows", test))]
fn windows_host_executable(resources: &Path, app: &Path) -> std::path::PathBuf {
    if cfg!(feature = "embedded-sunshine") {
        app.to_path_buf()
    } else {
        resources.join("host").join("sunshine.exe")
    }
}

#[cfg(not(target_os = "macos"))]
pub fn open_firewall_settings() -> Result<(), String> {
    Err("此操作仅适用于 macOS。".into())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn check_host_firewall(_resources: &Path) -> Result<bool, String> {
    Err("当前平台暂不支持本机共享防火墙授权。".into())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn authorize_host_firewall(_resources: &Path) -> Result<(), String> {
    Err("当前平台暂不支持本机共享防火墙授权。".into())
}

#[cfg(test)]
mod tests {
    use super::{socketfilter::*, *};
    use serde_json::json;

    #[test]
    fn firewall_is_rechecked_after_authorization_and_failures_stop_startup() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        assert!(ensure_host_firewall(
            || {
                calls.set(calls.get() + 1);
                Ok(calls.get() > 1)
            },
            || Ok(())
        )
        .is_ok());
        assert_eq!(calls.get(), 2);
        assert!(ensure_host_firewall(|| Ok(false), || Err("cancelled".into())).is_err());
        assert!(ensure_host_firewall(|| Ok(false), || Ok(())).is_err());
        assert!(ensure_host_firewall(
            || Err("check failed".into()),
            || panic!("must not authorize")
        )
        .is_err());
    }

    #[test]
    fn existing_firewall_authorization_does_not_prompt_again() {
        assert!(ensure_host_firewall(
            || Ok(true),
            || panic!("existing firewall authorization must not request elevation")
        )
        .is_ok());
    }

    #[test]
    fn windows_firewall_authorization_verifies_rules_without_a_second_unprivileged_query() {
        assert!(ensure_windows_host_firewall(|| Ok(false), || Ok(())).is_ok());
        assert!(ensure_windows_host_firewall(
            || Ok(true),
            || panic!("existing rules must not prompt")
        )
        .is_ok());
        assert!(ensure_windows_host_firewall(
            || Ok(false),
            || Err("cancelled or verification failed".into())
        )
        .is_err());
        assert!(ensure_windows_host_firewall(
            || Err("system query failed".into()),
            || panic!("unexpected errors must not request elevation")
        )
        .is_err());
    }

    #[test]
    fn installer_firewall_marker_is_bound_to_the_installed_paths() {
        let root =
            std::env::temp_dir().join(format!("soluna-installer-test-{}", uuid::Uuid::new_v4()));
        let resources = root.join("resources");
        let app = root.join("solunaremote.exe");
        let host = windows_host_executable(&resources, &app);
        let tools = resources.join("host-tools");
        std::fs::create_dir_all(host.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::write(&app, b"").unwrap();
        std::fs::write(&host, b"").unwrap();
        assert!(!read_installer_firewall_marker(&resources, &app).unwrap());
        let marker = tools.join("firewall-installed.json");
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend(serde_json::to_vec(&json!({"app": app, "host": host})).unwrap());
        std::fs::write(&marker, &bytes).unwrap();
        assert!(read_installer_firewall_marker(&resources, &app).unwrap());
        let moved = root.join("moved.exe");
        std::fs::write(&moved, b"").unwrap();
        assert!(!read_installer_firewall_marker(&resources, &moved).unwrap());
        if cfg!(feature = "embedded-sunshine") {
            let standalone = resources.join("host").join("sunshine.exe");
            std::fs::create_dir_all(standalone.parent().unwrap()).unwrap();
            std::fs::write(&standalone, b"").unwrap();
            std::fs::write(
                &marker,
                serde_json::to_vec(&json!({"app": app, "host": standalone})).unwrap(),
            )
            .unwrap();
            assert!(!read_installer_firewall_marker(&resources, &app).unwrap());
        }
        std::fs::write(&marker, b"invalid").unwrap();
        assert!(read_installer_firewall_marker(&resources, &app).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn macos_disabled_firewall_does_not_require_authorization() {
        let enabled = macos_firewall_enabled("Firewall is disabled. (State = 0)\n").unwrap();
        assert!(!enabled);
        assert!(ensure_host_firewall(
            || Ok(!enabled),
            || panic!("disabled firewall must not request authorization")
        )
        .is_ok());
        assert!(macos_firewall_enabled("Firewall is enabled. (State = 1)\n").unwrap());
        assert!(macos_firewall_enabled("").is_err());
        assert!(macos_firewall_enabled("unexpected state").is_err());
    }

    #[test]
    fn macos_firewall_requires_an_exact_allowed_app_path() {
        let app = Path::new("/Applications/SolunaRemote.app/Contents/MacOS/soluna-host");
        let allowed = format!(
            "Total number of apps = 1\n1 : {}\n             (Allow incoming connections)\n",
            app.display()
        );
        let blocked = format!(
            "Total number of apps = 1\n1 : {}\n             (Block all incoming connections)\n",
            app.display()
        );
        let wrong_app = "Total number of apps = 1\n1 : /Applications/Other.app\n             (Allow incoming connections)\n";
        assert!(macos_firewall_allows_app(&allowed, app));
        assert!(!macos_firewall_allows_app(&blocked, app));
        assert!(!macos_firewall_allows_app(wrong_app, app));
    }

    #[cfg(all(target_os = "windows", not(feature = "microsoft-store")))]
    #[test]
    fn elevated_firewall_rejects_invalid_arguments_before_running_commands() {
        assert!(elevated_firewall(&["127.0.0.1".into()]).is_err());
        assert!(elevated_firewall(&["8.8.8.8".into()]).is_err());
        assert!(elevated_firewall(&["10.0.0.1".into(), "extra".into()]).is_err());
    }
}
