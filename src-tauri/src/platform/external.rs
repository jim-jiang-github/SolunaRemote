//! Opens allow-listed links in the system browser.

use std::{net::Ipv4Addr, process::Command};
use url::Url;

pub const SUNSHINE_RELEASES_URL: &str = "https://github.com/SunshineStream/Sunshine/releases";

pub fn open_external_url(url: &str) -> Result<(), String> {
    let parsed = Url::parse(url).map_err(|_| "无效的外部链接。".to_string())?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("仅允许安全的 HTTPS 链接。".to_string());
    }
    let github = parsed.host_str() == Some("github.com")
        && parsed.path() == "/SunshineStream/Sunshine/releases"
        && parsed.query().is_none()
        && parsed.fragment().is_none();
    let local_host = parsed
        .host_str()
        .and_then(|host| host.parse::<Ipv4Addr>().ok())
        .is_some_and(is_allowed_lan_ip)
        && parsed.path() == "/"
        && parsed.query().is_none()
        && parsed.fragment().is_none();
    if !github && !local_host {
        return Err("外部链接不在允许范围内。".to_string());
    }
    #[cfg(target_os = "windows")]
    let result = Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(url).spawn();
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let result = Command::new("xdg-open").arg(url).spawn();
    result
        .map(|_| ())
        .map_err(|error| format!("无法打开外部链接：{error}"))
}

fn is_allowed_lan_ip(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_loopback() || ip.is_link_local()
}
