//! Operating-system integration. Platform differences stay behind these
//! modules so the rest of the backend is free of `cfg` branches.

pub mod external;
pub mod firewall;
#[cfg(target_os = "macos")]
pub mod macos_host;
pub mod paths;
pub mod permissions;
#[cfg(all(target_os = "windows", not(feature = "microsoft-store")))]
mod powershell;
