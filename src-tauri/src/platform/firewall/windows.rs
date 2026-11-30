//! Windows Defender Firewall rules, managed through elevated PowerShell scripts.

use super::windows_host_executable;
use crate::{
    platform::powershell::{base64_utf16, quote, system_powershell},
    process,
};
use std::path::Path;

const AUTHORIZE_SCRIPT: &str = include_str!("../../../../app/host-firewall.ps1");
const CHECK_SCRIPT: &str = include_str!("../../../../app/host-firewall-check.ps1");

pub fn check_host_firewall(resources: &Path) -> Result<bool, String> {
    let app = std::env::current_exe().map_err(|error| format!("无法定位应用程序：{error}"))?;
    let host = windows_host_executable(resources, &app);
    let command = format!(
        "& {{\n{}\n}} -Executable '{}' -AppExecutable '{}'; exit $LASTEXITCODE",
        CHECK_SCRIPT,
        quote(&host),
        quote(&app),
    );
    let output = process::background_command(system_powershell()?)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-OutputFormat",
            "Text",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &base64_utf16(&command),
        ])
        .output()
        .map_err(|error| format!("无法检查防火墙授权：{error}"))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(3 | 4) => Ok(false),
        _ => Err(format!(
            "无法检查系统防火墙规则：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
    }
}

pub fn authorize_host_firewall(resources: &Path) -> Result<(), String> {
    let app_executable =
        std::env::current_exe().map_err(|error| format!("无法定位应用程序：{error}"))?;
    let executable = windows_host_executable(resources, &app_executable);
    if !executable.is_file() {
        return Err("发行包缺少内置 Sunshine。".into());
    }
    let outer = format!(
        "$ErrorActionPreference='Stop'; try {{ $process=Start-Process -FilePath '{}' -Verb RunAs -Wait -PassThru -ArgumentList @('--authorize-firewall'); exit $process.ExitCode }} catch {{ if ($_.Exception.NativeErrorCode -eq 1223 -or $_.Exception.InnerException.NativeErrorCode -eq 1223) {{ exit 1223 }}; [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}",
        quote(&app_executable),
    );
    let output = process::background_command(system_powershell()?)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-OutputFormat",
            "Text",
            "-Command",
            &outer,
        ])
        .output()
        .map_err(|error| format!("无法启动防火墙授权：{error}"))?;
    if !output.status.success() {
        eprintln!(
            "Firewall authorization failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        return Err(if output.status.code() == Some(1223) {
            "已取消管理员授权，未开启共享。需要共享时，可再次点击“授权并开启共享”。".into()
        } else {
            "管理员授权或防火墙规则验证未完成，未开启共享。请重试；若仍失败，请联系 IT 检查组织策略或规则冲突。".into()
        });
    }
    Ok(())
}

pub fn elevated_firewall(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("防火墙授权参数无效。".into());
    }
    let app = std::env::current_exe().map_err(|error| format!("无法定位应用程序：{error}"))?;
    #[cfg(debug_assertions)]
    let resources = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources");
    #[cfg(not(debug_assertions))]
    let resources = app
        .parent()
        .ok_or_else(|| "无法定位应用目录。".to_string())?
        .join("resources");
    let host = windows_host_executable(&resources, &app);
    let script = AUTHORIZE_SCRIPT;
    let check_script = CHECK_SCRIPT;
    let command = format!(
        "& {{\n{script}\n}} -Executable '{0}' -AppExecutable '{1}'; if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}; & {{\n{check_script}\n}} -Executable '{0}' -AppExecutable '{1}'; exit $LASTEXITCODE",
        quote(&host),
        quote(&app),
    );
    let output = process::background_command(system_powershell()?)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &base64_utf16(&command),
        ])
        .output()
        .map_err(|error| format!("无法运行防火墙授权：{error}"))?;
    if !output.status.success() {
        return Err(format!(
            "防火墙授权失败：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}
