//! Counts the displays attached to this device.

#[cfg(any(target_os = "windows", target_os = "macos"))]
use super::MAX_REPORTED_DISPLAYS;

#[cfg(target_os = "windows")]
pub(super) fn local_display_count() -> Result<u32, String> {
    use std::{ffi::c_void, ptr};

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    type MonitorEnumProc =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut Rect, isize) -> i32;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayMonitors(
            dc: *mut c_void,
            clip: *const Rect,
            callback: Option<MonitorEnumProc>,
            data: isize,
        ) -> i32;
    }

    unsafe extern "system" fn count_monitor(
        _monitor: *mut c_void,
        _dc: *mut c_void,
        _rect: *mut Rect,
        data: isize,
    ) -> i32 {
        let count = unsafe { &mut *(data as *mut u32) };
        *count = count.saturating_add(1);
        1
    }

    let mut count = 0;
    if unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(count_monitor),
            &mut count as *mut u32 as isize,
        )
    } == 0
    {
        return Err(format!(
            "无法读取 Windows 显示器列表：{}",
            std::io::Error::last_os_error()
        ));
    }
    if count > MAX_REPORTED_DISPLAYS {
        return Err("对方显示器数量超出支持范围（最多 32 台）。".into());
    }
    Ok(count.max(1))
}

#[cfg(target_os = "macos")]
pub(super) fn local_display_count() -> Result<u32, String> {
    const MAX_DISPLAYS: usize = 32;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetActiveDisplayList(
            max_displays: u32,
            active_displays: *mut u32,
            display_count: *mut u32,
        ) -> i32;
    }

    let mut displays = [0_u32; MAX_DISPLAYS];
    let mut count = 0;
    let status =
        unsafe { CGGetActiveDisplayList(displays.len() as u32, displays.as_mut_ptr(), &mut count) };
    if status != 0 {
        return Err(format!("无法读取 macOS 显示器列表（错误码 {status}）。"));
    }
    if count > MAX_REPORTED_DISPLAYS {
        return Err("对方显示器数量超出支持范围（最多 32 台）。".into());
    }
    Ok(count.max(1))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub(super) fn local_display_count() -> Result<u32, String> {
    Err("当前平台暂不支持读取显示器数量。".into())
}
