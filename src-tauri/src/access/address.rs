//! Picks the LAN address that the device code advertises.

#[cfg(any(target_os = "windows", target_os = "macos"))]
use crate::process::background_command;
use crate::validation::is_private_ipv4;
use if_addrs::{get_if_addrs, IfAddr};
use std::net::Ipv4Addr;
#[cfg(target_os = "windows")]
use std::process::Stdio;

pub fn default_address() -> Option<Ipv4Addr> {
    let interfaces = get_if_addrs().ok()?;
    let mut addresses: Vec<_> = interfaces
        .into_iter()
        .filter_map(|interface| match interface.addr {
            IfAddr::V4(address)
                if !interface.is_loopback()
                    && is_private_ipv4(address.ip)
                    && !address.ip.is_link_local() =>
            {
                Some((interface.name, address.ip))
            }
            _ => None,
        })
        .collect();
    if addresses.is_empty() {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        let script = "$r=Get-NetRoute -AddressFamily IPv4 -DestinationPrefix '0.0.0.0/0' | ForEach-Object { $i=Get-NetIPInterface -AddressFamily IPv4 -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue; $a=Get-NetAdapter -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue; if($i -and $i.ConnectionState -eq 'Connected' -and $a){[pscustomobject]@{Name=$a.Name;Metric=[int]$_.RouteMetric+[int]$i.InterfaceMetric}} }; $r|Sort-Object Metric|Select-Object -ExpandProperty Name -Unique|ConvertTo-Json -Compress";
        if let Ok(output) = background_command("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
        {
            if output.status.success() {
                if let Ok(text) = String::from_utf8(output.stdout) {
                    let names: Vec<String> = serde_json::from_str::<Vec<String>>(&text)
                        .or_else(|_| serde_json::from_str::<String>(&text).map(|value| vec![value]))
                        .unwrap_or_default();
                    if let Some(ip) = names.iter().find_map(|name| {
                        addresses
                            .iter()
                            .find(|(interface, _)| interface.eq_ignore_ascii_case(name))
                            .map(|(_, ip)| *ip)
                    }) {
                        return Some(ip);
                    }
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = background_command("route")
            .args(["-n", "get", "default"])
            .output()
        {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                if let Some(interface) = text
                    .lines()
                    .find_map(|line| line.trim().strip_prefix("interface: "))
                {
                    if let Some((_, address)) = addresses.iter().find(|(name, _)| name == interface)
                    {
                        return Some(*address);
                    }
                }
            }
        }
    }
    addresses.sort_by_key(|(name, _)| name.clone());
    addresses.first().map(|(_, address)| *address)
}
