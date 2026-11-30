//! Client side of the access protocol: authenticates against a sharing device.

use super::{code::validate_code, key::password_key, ACCESS_PORT, MAX_REPORTED_DISPLAYS};
use crate::validation::is_private_ipv4;
use openssl::ssl::{SslConnector, SslMethod, SslVersion};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

pub fn authorize(
    address: Ipv4Addr,
    code: &str,
    password: &str,
    pair: Option<(&str, &str)>,
) -> Result<Option<u32>, String> {
    authorize_on(address, ACCESS_PORT, code, password, pair)
}

pub(super) fn authorize_on(
    address: Ipv4Addr,
    port: u16,
    code: &str,
    password: &str,
    pair: Option<(&str, &str)>,
) -> Result<Option<u32>, String> {
    if !is_private_ipv4(address) {
        return Err("仅允许内网设备连接。".into());
    }
    let code = validate_code(code)?;
    let key = password_key(password, &code)?;
    let mut builder = SslConnector::builder(SslMethod::tls_client())
        .map_err(|error| format!("无法创建访问 TLS 客户端：{error}"))?;
    builder
        .set_min_proto_version(Some(SslVersion::TLS1_2))
        .and_then(|_| builder.set_max_proto_version(Some(SslVersion::TLS1_2)))
        .and_then(|_| builder.set_cipher_list("ECDHE-PSK-CHACHA20-POLY1305"))
        .map_err(|error| format!("无法配置访问 TLS 客户端：{error}"))?;
    let identity = code.as_bytes().to_vec();
    builder.set_psk_client_callback(move |_ssl, _hint, identity_output, key_output| {
        if identity_output.len() <= identity.len() || key_output.len() < key.len() {
            return Err(openssl::error::ErrorStack::get());
        }
        identity_output[..identity.len()].copy_from_slice(&identity);
        identity_output[identity.len()] = 0;
        key_output[..key.len()].copy_from_slice(&key);
        Ok(key.len())
    });

    let timeout = Duration::from_secs(35);
    let address = SocketAddr::new(address.into(), port);
    let tcp = TcpStream::connect_timeout(&address, Duration::from_secs(8)).map_err(|error| {
        format!("无法连接对方设备的访问服务（{address}），请确认对方已开启共享、网络可达且防火墙允许入站连接：{error}")
    })?;
    tcp.set_read_timeout(Some(timeout))
        .and_then(|_| tcp.set_write_timeout(Some(timeout)))
        .map_err(|error| format!("无法设置访问连接超时：{error}"))?;
    let connector = builder.build();
    let mut stream = connector
        .connect("solunaremote", tcp)
        .map_err(|error| format!("设备码或密码验证失败：{error}"))?;
    let path = if pair.is_some() {
        "/pair"
    } else {
        "/authenticate"
    };
    let body = pair
        .map(|(pin, nonce)| serde_json::json!({"pin": pin, "nonce": nonce}).to_string())
        .unwrap_or_default();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .map_err(|error| format!("无法发送访问验证请求：{error}"))?;
    let response = read_access_response(&mut stream)?;
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "设备返回了无效的访问验证响应。".to_string())?;
    let headers = std::str::from_utf8(&response[..split])
        .map_err(|_| "设备返回了无效的访问验证状态。".to_string())?;
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .and_then(|status| status.parse::<u16>().ok());
    let body: serde_json::Value = serde_json::from_slice(&response[split + 4..])
        .map_err(|_| "设备返回了无效的访问验证数据。".to_string())?;
    if status != Some(200) || body["ok"] != true {
        return Err("设备拒绝连接，请检查共享状态和 PIN。".into());
    }
    if pair.is_some() {
        return Ok(None);
    }
    let display_count = reported_display_count(&body)?;
    Ok(Some(display_count))
}

pub(super) fn read_access_response(stream: &mut impl Read) -> Result<Vec<u8>, String> {
    const LIMIT: usize = 4096;
    let mut response = Vec::new();
    while !response.ends_with(b"\r\n\r\n") {
        if response.len() >= LIMIT {
            return Err("设备响应过大。".into());
        }
        let mut byte = [0];
        stream
            .read_exact(&mut byte)
            .map_err(|error| format!("无法读取访问验证响应：{error}"))?;
        response.push(byte[0]);
    }
    let headers =
        std::str::from_utf8(&response).map_err(|_| "设备返回了无效的访问验证状态。".to_string())?;
    let mut content_length = None;
    for line in headers.lines().skip(1) {
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("transfer-encoding") {
                return Err("设备返回了不支持的响应编码。".into());
            }
            if name.eq_ignore_ascii_case("content-length") {
                if content_length.is_some() {
                    return Err("设备返回了重复的响应长度。".into());
                }
                content_length = Some(
                    value
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| "设备返回了无效的响应长度。".to_string())?,
                );
            }
        }
    }
    let length = content_length.ok_or_else(|| "设备未返回响应长度。".to_string())?;
    if length > LIMIT - response.len() {
        return Err("设备响应过大。".into());
    }
    let start = response.len();
    response.resize(start + length, 0);
    stream
        .read_exact(&mut response[start..])
        .map_err(|error| format!("无法读取访问验证响应：{error}"))?;
    Ok(response)
}

pub(super) fn reported_display_count(body: &serde_json::Value) -> Result<u32, String> {
    let display_count = if body["displayCount"].is_null() {
        1
    } else {
        body["displayCount"]
            .as_u64()
            .and_then(|count| u32::try_from(count).ok())
            .ok_or_else(|| "设备返回了无效的显示器数量。".to_string())?
    };
    if !(1..=MAX_REPORTED_DISPLAYS).contains(&display_count) {
        return Err("对方显示器数量超出支持范围（1–32）。".into());
    }
    Ok(display_count)
}
