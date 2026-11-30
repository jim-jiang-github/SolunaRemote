//! Verifies and stages the bundled macOS Sunshine host.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

pub fn prepare_macos_sunshine(
    resources: &Path,
    user_data: &Path,
) -> Result<Option<PathBuf>, String> {
    let host_resources = resources.join("host");
    let archive = host_resources.join("soluna-host.zip");
    if !archive.is_file() {
        return Ok(None);
    }
    let release_path = host_resources.join("release.json");
    let release: Value = serde_json::from_slice(
        &std::fs::read(&release_path)
            .map_err(|error| format!("无法读取 Sunshine 发行信息：{error}"))?,
    )
    .map_err(|error| format!("Sunshine 发行信息无效：{error}"))?;
    let archive_manifest: Value = serde_json::from_slice(
        &std::fs::read(host_resources.join("soluna-host.zip.json"))
            .map_err(|error| format!("无法读取 Sunshine 资源校验信息：{error}"))?,
    )
    .map_err(|error| format!("Sunshine 资源校验信息无效：{error}"))?;
    let version = release["version"]
        .as_str()
        .filter(|value| {
            value.starts_with('v')
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        })
        .ok_or_else(|| "Sunshine 发行版本格式无效。".to_string())?;
    let architecture = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => return Err("此 Mac 的处理器架构不受 Sunshine 支持。".into()),
    };
    if release["architecture"].as_str() != Some(architecture) {
        return Err("内置 Sunshine 与此 Mac 的处理器架构不匹配。".into());
    }
    let archive_sha256 = sha256_file(&archive)?;
    let expected_archive_sha256 = option_env!("SOLUNA_MAC_HOST_ARCHIVE_SHA256")
        .ok_or_else(|| "程序缺少本地 Sunshine 的完整性校验信息。".to_string())?;
    if archive_manifest["version"] != version
        || archive_manifest["architecture"].as_str() != Some(architecture)
        || archive_sha256 != expected_archive_sha256
        || archive_manifest["sha256"].as_str() != Some(archive_sha256.as_str())
        || archive_manifest["cdhash"].as_str() != option_env!("SOLUNA_MAC_HOST_CDHASH")
    {
        return Err("内置共享引擎资源校验失败。".into());
    }
    let app = std::env::current_exe()
        .map_err(|error| format!("无法定位应用程序：{error}"))?
        .ancestors()
        .find(|path| path.extension().and_then(|extension| extension.to_str()) == Some("app"))
        .map(Path::to_path_buf);
    let (executable, assets) = if let Some(app) = app {
        let contents = app.join("Contents");
        (
            contents.join("MacOS").join("soluna-host"),
            contents.join("Resources").join("assets"),
        )
    } else {
        let executable = prepare_macos_development_host(&archive, user_data, version)?;
        let contents = executable
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| "开发版共享引擎目录无效。".to_string())?
            .to_path_buf();
        (executable, contents.join("Resources").join("assets"))
    };
    if !assets.join("desktop.png").is_file() || !assets.join("box.png").is_file() {
        return Err("SolunaRemote 应用包缺少共享引擎资源。".into());
    }
    verify_macos_sunshine(&executable)?;
    Ok(Some(executable))
}

fn prepare_macos_development_host(
    archive: &Path,
    user_data: &Path,
    version: &str,
) -> Result<PathBuf, String> {
    let directory = user_data.join("host").join("development").join(version);
    let contents = directory.join("Contents");
    let executable = contents.join("MacOS").join("soluna-host");
    if executable.is_file() {
        return Ok(executable);
    }
    if directory.exists() {
        return Err("已有的开发版共享引擎目录不完整；请先检查该目录。".into());
    }

    let parent = directory
        .parent()
        .ok_or_else(|| "开发版共享引擎目录无效。".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("无法创建开发版共享引擎目录：{error}"))?;
    let temporary = parent.join(format!(".soluna-host-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&temporary)
        .map_err(|error| format!("无法创建临时共享引擎目录：{error}"))?;
    let result = (|| {
        let extracted = temporary.join("extracted");
        let output = Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(archive)
            .arg(&extracted)
            .output()
            .map_err(|error| format!("无法解压开发版共享引擎：{error}"))?;
        if !output.status.success() {
            return Err(format!(
                "无法解压开发版共享引擎：{}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }

        let payload = extracted.join("soluna-host");
        let source_executable = payload.join("soluna-host");
        let source_frameworks = payload.join("Frameworks");
        let source_assets = payload.join("assets");
        if !source_assets.join("desktop.png").is_file() || !source_assets.join("box.png").is_file()
        {
            return Err("开发版共享引擎归档缺少必要资源。".into());
        }
        verify_macos_sunshine(&source_executable)?;

        let package = temporary.join("package");
        let package_contents = package.join("Contents");
        let package_executable = package_contents.join("MacOS").join("soluna-host");
        let package_frameworks = package_contents.join("Frameworks");
        let package_assets = package_contents.join("Resources").join("assets");
        std::fs::create_dir_all(
            package_executable
                .parent()
                .ok_or_else(|| "开发版主机目录无效。".to_string())?,
        )
        .map_err(|error| format!("无法创建开发版主机目录：{error}"))?;
        std::fs::create_dir_all(&package_frameworks)
            .map_err(|error| format!("无法创建开发版依赖目录：{error}"))?;
        std::fs::create_dir_all(&package_assets)
            .map_err(|error| format!("无法创建开发版资源目录：{error}"))?;
        for (source, destination) in [
            (&source_executable, &package_executable),
            (&source_frameworks, &package_frameworks),
            (&source_assets, &package_assets),
        ] {
            let copied = Command::new("/usr/bin/ditto")
                .arg(source)
                .arg(destination)
                .output()
                .map_err(|error| format!("无法复制开发版共享引擎资源：{error}"))?;
            if !copied.status.success() {
                return Err(format!(
                    "无法复制开发版共享引擎资源：{}",
                    String::from_utf8_lossy(&copied.stderr).trim()
                ));
            }
        }
        verify_macos_sunshine(&package_executable)?;
        std::fs::rename(&package, &directory)
            .map_err(|error| format!("无法安装开发版共享引擎：{error}"))?;
        Ok(executable.clone())
    })();
    let cleanup = std::fs::remove_dir_all(&temporary)
        .map_err(|error| format!("无法清理临时共享引擎目录：{error}"));
    let executable = result?;
    cleanup?;
    Ok(executable)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file =
        std::fs::File::open(path).map_err(|error| format!("无法读取 Sunshine 资源：{error}"))?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let length = file
            .read(&mut buffer)
            .map_err(|error| format!("无法读取 Sunshine 资源：{error}"))?;
        if length == 0 {
            break;
        }
        digest.update(&buffer[..length]);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn verify_macos_sunshine(executable: &Path) -> Result<(), String> {
    if !executable.is_file() {
        return Err("SolunaRemote 应用包缺少共享引擎。".into());
    }
    let verification = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(executable)
        .output()
        .map_err(|error| format!("无法验证共享引擎签名：{error}"))?;
    if !verification.status.success() {
        return Err(format!(
            "共享引擎签名无效：{}",
            String::from_utf8_lossy(&verification.stderr).trim()
        ));
    }
    let identity = Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=4"])
        .arg(executable)
        .output()
        .map_err(|error| format!("无法读取共享引擎签名：{error}"))?;
    let details = format!(
        "{}{}",
        String::from_utf8_lossy(&identity.stdout),
        String::from_utf8_lossy(&identity.stderr)
    );
    let expected = option_env!("SOLUNA_MAC_HOST_CDHASH")
        .ok_or_else(|| "程序缺少本地 Sunshine 的签名校验信息。".to_string())?;
    if !identity.status.success()
        || !details
            .lines()
            .any(|line| line == "Identifier=local.solunaremote.desktop")
        || !details
            .lines()
            .any(|line| line.strip_prefix("CDHash=") == Some(expected))
    {
        return Err("SolunaRemote 应用包中的共享引擎与本地构建的签名不匹配。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the prepared local macOS Sunshine resources"]
    fn macos_local_host_stages_one_helper_and_rejects_replaced_archives() {
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        let root = std::env::temp_dir().join(format!("soluna-host-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let helper = prepare_macos_sunshine(&resources, &root).unwrap().unwrap();
        assert!(helper.is_file());
        assert!(!helper
            .ancestors()
            .any(|path| path.extension().and_then(|extension| extension.to_str()) == Some("app")));
        let copy = root.join("resources").join("host");
        std::fs::create_dir_all(&copy).unwrap();
        for name in ["soluna-host.zip", "soluna-host.zip.json", "release.json"] {
            std::fs::copy(resources.join("host").join(name), copy.join(name)).unwrap();
        }
        let archive = copy.join("soluna-host.zip");
        let mut bytes = std::fs::read(&archive).unwrap();
        bytes.push(0);
        std::fs::write(archive, bytes).unwrap();
        assert!(prepare_macos_sunshine(&root.join("resources"), &root).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
