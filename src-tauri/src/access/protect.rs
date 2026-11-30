//! Protects remembered passwords with the current user's OS credentials.

#[cfg(target_os = "windows")]
pub(crate) fn protect_password(password: &str) -> Result<Option<String>, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    Ok(Some(STANDARD.encode(dpapi(password.as_bytes(), true)?)))
}

#[cfg(target_os = "windows")]
pub(crate) fn unprotect_password(value: &str) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let bytes = STANDARD
        .decode(value)
        .map_err(|error| format!("保存的密码格式无效：{error}"))?;
    String::from_utf8(dpapi(&bytes, false)?).map_err(|_| "保存的密码编码无效。".to_string())
}

#[cfg(target_os = "windows")]
fn dpapi(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    use std::{ffi::c_void, ptr};
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            description: *const u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }
    let input = Blob {
        len: u32::try_from(bytes.len()).map_err(|_| "密码数据过长。".to_string())?,
        data: bytes.as_ptr() as *mut u8,
    };
    let mut output = Blob {
        len: 0,
        data: ptr::null_mut(),
    };
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                1,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                1,
                &mut output,
            )
        }
    };
    if ok == 0 {
        return Err(format!(
            "Windows 密码保护失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    if output.data.is_null() {
        return Err("Windows 密码保护返回空数据。".into());
    }
    let result = unsafe { std::slice::from_raw_parts(output.data, output.len as usize).to_vec() };
    unsafe {
        if !encrypt {
            std::ptr::write_bytes(output.data, 0, output.len as usize);
        }
        LocalFree(output.data.cast());
    }
    Ok(result)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn protect_password(_password: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn unprotect_password(_value: &str) -> Result<String, String> {
    Err("此系统无法读取 Windows 保护的密码；原配置已保留。".into())
}
