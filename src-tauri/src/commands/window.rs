//! Window controls, external links, and store updates.

use crate::platform::external;
use tauri::Manager;

#[tauri::command]
pub async fn check_store_updates(app: tauri::AppHandle) -> Result<bool, String> {
    #[cfg(feature = "microsoft-store")]
    {
        return crate::store_updates::check_and_request(app).await;
    }
    #[cfg(not(feature = "microsoft-store"))]
    {
        let _ = app;
        Ok(false)
    }
}

#[tauri::command]
pub fn open_link(key: String) -> Result<(), String> {
    if key != "sunshine" {
        return Err("不支持的外部链接。".to_string());
    }
    external::open_external_url(external::SUNSHINE_RELEASES_URL)
}

#[tauri::command]
pub fn open_external(url: String) -> Result<(), String> {
    external::open_external_url(&url)
}

#[tauri::command]
pub fn window_action(app: tauri::AppHandle, action: String) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "应用窗口不可用。".to_string())?;
    match action.as_str() {
        "minimize" => window.minimize(),
        "maximize" => {
            if window
                .is_maximized()
                .map_err(|error| format!("无法读取窗口状态：{error}"))?
            {
                window.unmaximize()
            } else {
                window.maximize()
            }
        }
        "close" => window.destroy(),
        _ => return Err("无效的窗口操作。".to_string()),
    }
    .map_err(|error| format!("窗口操作失败：{error}"))
}
