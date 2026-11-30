//! Minimal HTTP/1.1 request parsing and responses for the access server.

use super::{CONNECTION_TIMEOUT, MAX_REQUEST_BODY, MAX_REQUEST_HEADERS};
use openssl::ssl::SslStream;
use serde::Deserialize;
use std::{io::Read, net::TcpStream, time::Instant};

#[derive(Deserialize)]
pub(crate) struct PairRequest {
    pub(crate) pin: String,
    pub(crate) nonce: String,
}

pub(super) enum Request {
    Authenticate,
    Pair(PairRequest),
    NotFound,
}

pub(super) fn read_request(stream: &mut SslStream<TcpStream>) -> Result<Request, ()> {
    let deadline = Instant::now() + CONNECTION_TIMEOUT;
    let mut headers = Vec::with_capacity(512);
    let mut byte = [0_u8; 1];
    while headers.len() < MAX_REQUEST_HEADERS {
        set_remaining_timeout(stream.get_ref(), deadline)?;
        stream.read_exact(&mut byte).map_err(|_| ())?;
        headers.push(byte[0]);
        if headers.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    if !headers.ends_with(b"\r\n\r\n") {
        return Err(());
    }
    let (request, content_length) = parse_request_head(&headers)?;
    let mut body = vec![0_u8; content_length];
    set_remaining_timeout(stream.get_ref(), deadline)?;
    stream.read_exact(&mut body).map_err(|_| ())?;
    match request {
        Request::Pair(_) => {
            let request: PairRequest = serde_json::from_slice(&body).map_err(|_| ())?;
            if request.pin.len() != 4
                || !request.pin.bytes().all(|byte| byte.is_ascii_digit())
                || request.nonce.len() != 32
                || !request.nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(());
            }
            Ok(Request::Pair(request))
        }
        request => Ok(request),
    }
}

pub(super) fn parse_request_head(headers: &[u8]) -> Result<(Request, usize), ()> {
    let text = std::str::from_utf8(&headers).map_err(|_| ())?;
    let mut lines = text.split("\r\n");
    let request_line = lines.next().ok_or(())?;
    let mut parts = request_line.split_ascii_whitespace();
    if parts.next() != Some("POST") {
        return Err(());
    }
    let path = parts.next().ok_or(())?;
    if parts.next() != Some("HTTP/1.1") || parts.next().is_some() || !path.starts_with('/') {
        return Err(());
    }
    let mut content_length = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').ok_or(())?;
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(());
        }
        if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err(());
            }
            content_length = Some(value.trim().parse::<usize>().map_err(|_| ())?);
        }
    }
    let content_length = content_length.unwrap_or(0);
    if content_length > MAX_REQUEST_BODY {
        return Err(());
    }
    let request = match path {
        "/authenticate" => Request::Authenticate,
        "/pair" => Request::Pair(PairRequest {
            pin: String::new(),
            nonce: String::new(),
        }),
        _ => Request::NotFound,
    };
    Ok((request, content_length))
}

fn set_remaining_timeout(stream: &TcpStream, deadline: Instant) -> Result<(), ()> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(());
    }
    stream.set_read_timeout(Some(remaining)).map_err(|_| ())
}

pub(super) fn response(status: u16, reason: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}
