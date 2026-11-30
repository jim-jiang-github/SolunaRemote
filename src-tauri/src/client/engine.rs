//! Locates and validates the bundled `soluna-stream` native engine.

use crate::process;
use serde_json::Value;
use std::path::{Path, PathBuf};

const INCOMPATIBLE: &str = "所选程序不是兼容的 soluna-stream 原生引擎。";

pub fn native_executable(resources: &Path) -> Result<PathBuf, String> {
    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    {
        let _ = resources;
        std::env::current_exe().map_err(|error| format!("无法定位应用程序：{error}"))
    }

    #[cfg(not(all(target_os = "windows", feature = "embedded-sunshine")))]
    {
        let name = if cfg!(target_os = "windows") {
            "soluna-stream.exe"
        } else {
            "soluna-stream"
        };
        Ok(resources.join("native").join(name))
    }
}

pub fn native_available(executable: &Path) -> bool {
    if !executable.is_file() {
        return false;
    }
    #[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
    return crate::embedded::component_exists(executable, crate::embedded::STREAM_DLL);
    #[cfg(not(all(target_os = "windows", feature = "embedded-sunshine")))]
    true
}

pub fn validate_native_path(path: &str) -> Result<String, String> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err("随包 soluna-stream 原生引擎路径无效。".into());
    }
    if cfg!(target_os = "windows") && path.extension().and_then(|ext| ext.to_str()) != Some("exe") {
        return Err("随包 soluna-stream 原生引擎格式无效。".into());
    }
    if !path.is_file() {
        return Err(format!(
            "随包 soluna-stream 引擎不可用：文件不存在（{}）。",
            path.display()
        ));
    }
    Ok(path.to_string_lossy().into_owned())
}

/// Asks the engine for its capabilities and returns its launch parameters.
pub fn launch_params(executable: &Path) -> Result<String, String> {
    let capabilities = process::native_command(executable)
        .arg("--capabilities")
        .output()
        .map_err(|error| format!("无法检查原生引擎：{error}"))?;
    if !capabilities.status.success() || capabilities.stdout.len() > 16_384 {
        return Err(INCOMPATIBLE.into());
    }
    let capabilities: Value =
        serde_json::from_slice(&capabilities.stdout).map_err(|_| INCOMPATIBLE.to_string())?;
    if capabilities["event"] != "capabilities" || capabilities["protocol"] != 1 {
        return Err(INCOMPATIBLE.into());
    }
    capabilities["launchParams"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| INCOMPATIBLE.to_string())
}
