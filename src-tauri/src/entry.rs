//! Alternative roles of the executable: it also runs as the embedded stream
//! engine, the embedded Sunshine host, and the elevated firewall helper.

/// Runs the role selected on the command line and returns its exit code, or
/// `None` when the executable should start the desktop application.
pub fn run_subprocess() -> Option<i32> {
    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    match std::env::args_os().nth(1) {
        Some(role) if role == "--soluna-stream" => return Some(roles::stream()),
        Some(role) if role == "--sunshine-host" => return Some(roles::host()),
        _ => {}
    }
    #[cfg(all(target_os = "windows", not(feature = "microsoft-store")))]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args
            .first()
            .is_some_and(|arg| arg == "--authorize-firewall")
        {
            return Some(
                match crate::platform::firewall::elevated_firewall(&args[1..]) {
                    Ok(()) => 0,
                    Err(error) => {
                        eprintln!("{error}");
                        1
                    }
                },
            );
        }
    }
    None
}

#[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
mod roles {
    use crate::embedded;
    use serde_json::json;

    pub fn stream() -> i32 {
        use std::os::windows::ffi::OsStrExt;
        let mut args = std::env::args_os()
            .enumerate()
            .filter(|(index, _)| *index != 1)
            .map(|(_, arg)| {
                arg.encode_wide()
                    .chain(std::iter::once(0))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let mut pointers = args
            .iter_mut()
            .map(|arg| arg.as_mut_ptr())
            .collect::<Vec<_>>();
        let argc = i32::try_from(pointers.len()).expect("too many stream arguments");
        pointers.push(std::ptr::null_mut());
        embedded::run_stream(argc, pointers.as_mut_ptr()).unwrap_or_else(|error| {
            println!("{}", json!({"event": "error", "message": error}));
            1
        })
    }

    pub fn host() -> i32 {
        let args = std::env::args_os()
            .enumerate()
            .filter(|(index, _)| *index != 1)
            .map(|(_, arg)| {
                std::ffi::CString::new(
                    arg.into_string()
                        .expect("Sunshine arguments must be valid Unicode"),
                )
                .expect("Sunshine arguments must not contain NUL")
            })
            .collect::<Vec<_>>();
        let mut pointers = args
            .iter()
            .map(|arg| arg.as_ptr().cast_mut())
            .collect::<Vec<_>>();
        let argc = i32::try_from(pointers.len()).expect("too many Sunshine arguments");
        pointers.push(std::ptr::null_mut());
        embedded::run_host(argc, pointers.as_mut_ptr()).unwrap_or_else(|error| {
            eprintln!("{error}");
            1
        })
    }
}
