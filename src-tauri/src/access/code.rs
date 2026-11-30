//! Nine-digit device codes: a checksummed encoding of a private IPv4 address.

use crate::validation::is_private_ipv4;
use ring::rand::{SecureRandom, SystemRandom};
use std::net::Ipv4Addr;

const RANGES: &[(u32, u32)] = &[
    (0x0a00_0000, 0x0100_0000),
    (0x7f00_0000, 0x0100_0000),
    (0xa9fe_0000, 0x0001_0000),
    (0xac10_0000, 0x0010_0000),
    (0xc0a8_0000, 0x0001_0000),
];

pub fn checksum(payload: &str) -> char {
    let sum: u32 = payload
        .bytes()
        .rev()
        .enumerate()
        .map(|(position, byte)| {
            let mut digit = u32::from(byte - b'0');
            if position % 2 == 0 {
                digit *= 2;
                if digit > 9 {
                    digit -= 9;
                }
            }
            digit
        })
        .sum();
    char::from(b'0' + ((10 - sum % 10) % 10) as u8)
}

pub fn validate_code(code: &str) -> Result<String, String> {
    if code.len() != 9 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("请输入 9 位数字设备码。".into());
    }
    if checksum(&code[..8]) != code.as_bytes()[8] as char {
        return Err("设备码校验失败，请检查输入。".into());
    }
    Ok(code.to_owned())
}

pub fn make_code() -> Result<String, String> {
    let mut random = [0_u8; 8];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| "无法生成安全随机设备码。".to_string())?;
    let number = u64::from_be_bytes(random) % 100_000_000;
    let payload = format!("{number:08}");
    Ok(format!("{payload}{}", checksum(&payload)))
}

pub fn encode_address(address: Ipv4Addr) -> Result<String, String> {
    if !is_private_ipv4(address) {
        return Err("设备码仅支持内网 IPv4。".into());
    }
    let value = u32::from(address);
    let mut offset = 0_u32;
    for (start, size) in RANGES {
        if value >= *start && value < start + size {
            let payload = format!("{:08}", offset + value - start);
            return Ok(format!("{payload}{}", checksum(&payload)));
        }
        offset += size;
    }
    Err("设备码仅支持内网 IPv4。".into())
}

pub fn decode_address(code: &str) -> Option<Ipv4Addr> {
    let code = validate_code(code).ok()?;
    let mut offset = code[..8].parse::<u32>().ok()?;
    for (start, size) in RANGES {
        if offset < *size {
            return Some(Ipv4Addr::from(start + offset));
        }
        offset -= size;
    }
    None
}

pub(super) fn decode_legacy_address(code: &str) -> Option<Ipv4Addr> {
    if code.len() != 12 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = code[..10].parse::<u64>().ok()?;
    let checksum = code[10..].parse::<u32>().ok()?;
    if value > u32::MAX as u64 || value % 97 != u64::from(checksum) {
        return None;
    }
    let address = Ipv4Addr::from(value as u32);
    is_private_ipv4(address).then_some(address)
}
