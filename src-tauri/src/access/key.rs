//! Derives and serializes the pre-shared key behind an access password.

use super::code::validate_code;
use scrypt::{scrypt, Params};

pub(super) fn decode_key(value: &str) -> Result<Vec<u8>, String> {
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("本机访问配置密钥格式无效；原文件已保留。".into());
    }
    (0..32)
        .map(|index| {
            u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)
                .map_err(|_| "本机访问配置密钥格式无效；原文件已保留。".to_string())
        })
        .collect()
}

pub(super) fn encode_key(value: &[u8]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn password_key(password: &str, code: &str) -> Result<Vec<u8>, String> {
    validate_code(code)?;
    if password.is_empty() || password.chars().count() > 128 {
        return Err("设备码需为 9 位数字，访问密码需为 1–128 个字符。".into());
    }
    let params = Params::new(15, 8, 1, 32).map_err(|error| format!("密码派生参数无效：{error}"))?;
    let salt = format!("SolunaRemote-access-v1:{code}");
    let mut key = vec![0_u8; 32];
    scrypt(password.as_bytes(), salt.as_bytes(), &params, &mut key)
        .map_err(|error| format!("无法派生访问密码密钥：{error}"))?;
    Ok(key)
}
