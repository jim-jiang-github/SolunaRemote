//! Helpers for running the system Windows PowerShell with inline scripts.

use std::path::{Path, PathBuf};

pub fn quote(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "''")
}

pub fn system_powershell() -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    }
    let mut buffer = vec![0u16; 32768];
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(format!(
            "无法定位 Windows 系统目录：{}",
            std::io::Error::last_os_error()
        ));
    }
    buffer.truncate(length);
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer))
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe"))
}

pub fn base64_utf16(value: &str) -> String {
    let bytes: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
