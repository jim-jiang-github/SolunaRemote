//! Parsers for the output of the macOS `socketfilterfw` tool.

use std::path::Path;

pub fn macos_firewall_enabled(output: &str) -> Result<bool, String> {
    if output.contains("(State = 0)") {
        Ok(false)
    } else if output.contains("(State = 1)") {
        Ok(true)
    } else {
        Err("无法识别 macOS 防火墙状态，请检查系统防火墙设置。".into())
    }
}

pub fn macos_firewall_allows_app(listing: &str, app: &Path) -> bool {
    let expected = app.to_string_lossy();
    let lines: Vec<&str> = listing.lines().collect();
    lines.iter().enumerate().any(|(index, line)| {
        line.split_once(':')
            .is_some_and(|(_, path)| path.trim() == expected)
            && lines
                .get(index + 1)
                .is_some_and(|policy| policy.contains("Allow incoming connections"))
    })
}
