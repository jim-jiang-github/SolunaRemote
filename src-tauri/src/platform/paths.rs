//! Locations of user data, bundled resources, and the application bundle.

use std::path::PathBuf;
#[cfg(not(debug_assertions))]
use tauri::Manager;

pub fn user_data_dir() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        let app_data = std::env::var_os("APPDATA")
            .ok_or_else(|| "无法定位 Windows 应用数据目录。".to_string())?;
        Ok(PathBuf::from(app_data).join("SolunaRemote"))
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").ok_or_else(|| "无法定位用户主目录。".to_string())?;
        Ok(PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("SolunaRemote"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let home = std::env::var_os("HOME").ok_or_else(|| "无法定位用户主目录。".to_string())?;
        Ok(PathBuf::from(home).join(".config").join("SolunaRemote"))
    }
}

pub fn bundled_resources(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    #[cfg(debug_assertions)]
    {
        let _ = app;
        Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources"))
    }
    #[cfg(not(debug_assertions))]
    {
        app.path()
            .resource_dir()
            .map(|path| path.join("resources"))
            .map_err(|error| format!("无法定位应用资源：{error}"))
    }
}

#[cfg(target_os = "macos")]
pub fn macos_application_bundle_path() -> Result<PathBuf, String> {
    let executable =
        std::env::current_exe().map_err(|error| format!("无法定位应用程序：{error}"))?;
    Ok(executable
        .ancestors()
        .find(|path| path.extension().and_then(|extension| extension.to_str()) == Some("app"))
        .unwrap_or(&executable)
        .to_path_buf())
}
