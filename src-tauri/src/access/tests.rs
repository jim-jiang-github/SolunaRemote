use super::{
    client::{authorize_on, read_access_response, reported_display_count},
    code::encode_address,
    key::{encode_key, password_key},
    request::{parse_request_head, read_request, response, Request},
    server::psk_acceptor,
    *,
};
use openssl::ssl::SslVersion;
use openssl::ssl::{SslConnector, SslMethod};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Instant,
};
use std::{
    io,
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

fn psk_client(code: &str, key: &[u8]) -> Result<SslConnector, String> {
    let mut connector = SslConnector::builder(SslMethod::tls_client())
        .map_err(|error| format!("无法创建访问 TLS 客户端：{error}"))?;
    connector
        .set_min_proto_version(Some(SslVersion::TLS1_2))
        .and_then(|_| connector.set_max_proto_version(Some(SslVersion::TLS1_2)))
        .and_then(|_| connector.set_cipher_list("ECDHE-PSK-CHACHA20-POLY1305"))
        .map_err(|error| format!("无法配置访问 TLS 客户端：{error}"))?;

    let identity = code.as_bytes().to_vec();
    let psk = key.to_vec();
    connector.set_psk_client_callback(move |_ssl, _hint, identity_output, key_output| {
        if identity_output.len() <= identity.len() || key_output.len() < psk.len() {
            return Err(openssl::error::ErrorStack::get());
        }
        identity_output[..identity.len()].copy_from_slice(&identity);
        identity_output[identity.len()] = 0;
        key_output[..psk.len()].copy_from_slice(&psk);
        Ok(psk.len())
    });

    Ok(connector.build())
}

fn local_tls_handshake(
    client_code: &str,
    client_key: &[u8],
    server_code: &str,
    server_key: &[u8],
) -> Result<String, String> {
    let acceptor = psk_acceptor(server_code, server_key)?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|error| format!("无法启动本地 TLS 测试：{error}"))?;
    let address = listener
        .local_addr()
        .map_err(|error| format!("无法读取本地 TLS 测试地址：{error}"))?;
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept()?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        acceptor
            .accept(stream)
            .map(|stream| stream.ssl().current_cipher().unwrap().name().to_owned())
            .map_err(|error| io::Error::other(format!("访问 TLS 握手失败：{error}")))
    });

    let stream = TcpStream::connect_timeout(&address, Duration::from_secs(3))
        .map_err(|error| format!("无法连接本地 TLS 测试：{error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .and_then(|_| stream.set_write_timeout(Some(Duration::from_secs(3))))
        .map_err(|error| format!("无法设置本地 TLS 测试超时：{error}"))?;
    let connector = psk_client(client_code, client_key)?;
    let client_result = connector
        .connect("localhost", stream)
        .map(|stream| stream.ssl().current_cipher().unwrap().name().to_owned())
        .map_err(|error| format!("访问 TLS 客户端握手失败：{error}"));
    let server_result = server
        .join()
        .map_err(|_| "访问 TLS 测试服务线程异常退出。".to_string())?
        .map_err(|error| format!("访问 TLS 服务端握手失败：{error}"));
    let client_cipher = client_result?;
    let server_cipher = server_result?;
    if client_cipher != server_cipher {
        return Err("访问 TLS 两端协商的密码套件不一致。".into());
    }
    Ok(client_cipher)
}

fn tls_request(
    address: SocketAddr,
    code: &str,
    key: &[u8],
    path: &str,
    body: Option<&str>,
) -> Result<String, String> {
    let connector = psk_client(code, key).unwrap();
    let stream = TcpStream::connect_timeout(&address, Duration::from_secs(3))
        .map_err(|error| error.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|error| error.to_string())?;
    let mut stream = connector
        .connect("localhost", stream)
        .map_err(|error| error.to_string())?;
    let body = body.unwrap_or_default();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .map_err(|error| error.to_string())?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| error.to_string())?;
    Ok(response)
}

#[test]
fn device_codes_round_trip_private_ipv4() {
    for address in [
        "10.0.0.0",
        "10.255.255.255",
        "127.0.0.1",
        "169.254.0.1",
        "172.22.98.13",
        "172.31.255.254",
        "192.168.1.20",
        "192.168.255.255",
    ] {
        let address = address.parse().unwrap();
        let code = encode_address(address).unwrap();
        assert_eq!(code.len(), 9);
        assert_eq!(decode_address(&code), Some(address));
        let corrupted = format!("{}{}", &code[..8], (code.as_bytes()[8] - b'0' + 1) % 10);
        assert_eq!(decode_address(&corrupted), None);
    }
    assert!(encode_address("8.8.8.8".parse().unwrap()).is_err());
}

#[test]
fn password_key_is_derived_and_never_accepts_empty_password() {
    let code = encode_address("10.0.0.1".parse().unwrap()).unwrap();
    let one = password_key("x", &code).unwrap();
    assert_eq!(one.len(), 32);
    assert_eq!(one, password_key("x", &code).unwrap());
    assert!(password_key("", &code).is_err());
}

#[test]
fn password_key_matches_the_node_scrypt_parameters() {
    let key = password_key("long-test-password", "340382852").unwrap();
    assert_eq!(
        key,
        [
            0xce, 0x44, 0xb2, 0xd6, 0xf9, 0x8a, 0x2b, 0x04, 0x2e, 0xa7, 0x4b, 0x4e, 0x22, 0x8f,
            0x2d, 0xbf, 0x89, 0xc0, 0xa2, 0x23, 0x69, 0xfd, 0x9d, 0x6d, 0x1c, 0xf0, 0x1e, 0xff,
            0x3c, 0x26, 0x14, 0x89,
        ]
    );
}

#[test]
fn tls_psk_accepts_matching_device_identity_and_key() {
    let code = "340382852";
    let key = password_key("test-password", code).unwrap();
    assert_eq!(
        local_tls_handshake(code, &key, code, &key).unwrap(),
        "ECDHE-PSK-CHACHA20-POLY1305"
    );
}

#[test]
fn tls_psk_rejects_wrong_key_or_device_identity() {
    let code = "340382852";
    let key = password_key("test-password", code).unwrap();
    let wrong_key = password_key("wrong-password", code).unwrap();
    let wrong_code = encode_address("192.168.1.1".parse().unwrap()).unwrap();
    assert!(local_tls_handshake(code, &wrong_key, code, &key).is_err());
    assert!(local_tls_handshake(&wrong_code, &key, code, &key).is_err());
}

#[test]
fn access_server_authenticates_and_rejects_unimplemented_pairing() {
    let code = "340382852";
    let key = password_key("test-password", code).unwrap();
    let mut server = AccessServer::start_on("127.0.0.1:0", code, &key, None).unwrap();
    let auth = tls_request(server.address(), code, &key, "/authenticate", None)
        .unwrap_or_else(|error| panic!("{error}; rejected handshakes: {}", server.rejected_auth()));
    assert!(auth.starts_with("HTTP/1.1 200 OK\r\n"));
    let body: serde_json::Value =
        serde_json::from_str(auth.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body["ok"], true);
    let display_count = body["displayCount"].as_u64().unwrap() as u32;
    assert!((1..=MAX_REPORTED_DISPLAYS).contains(&display_count));
    let pair = tls_request(
        server.address(),
        code,
        &key,
        "/pair",
        Some(r#"{"pin":"1234","nonce":"0123456789abcdef0123456789abcdef"}"#),
    )
    .unwrap();
    assert!(pair.starts_with("HTTP/1.1 503 Service Unavailable\r\n"));
    assert!(pair.contains("pairing service is not available"));
    assert!(server.is_listening());
    server.stop().unwrap();
    assert!(!server.is_listening());
}

#[test]
fn reported_display_count_validates_values_and_supports_legacy_hosts() {
    assert_eq!(
        reported_display_count(&serde_json::json!({"ok": true})).unwrap(),
        1
    );
    assert_eq!(
        reported_display_count(&serde_json::json!({"displayCount": 3})).unwrap(),
        3
    );
    assert!(reported_display_count(&serde_json::json!({"displayCount": 0})).is_err());
    assert!(reported_display_count(&serde_json::json!({"displayCount": 33})).is_err());
    assert!(reported_display_count(&serde_json::json!({"displayCount": "3"})).is_err());
}

#[test]
fn psk_client_authorizes_against_a_local_access_server() {
    let code = "340382852";
    let key = password_key("test-password", code).unwrap();
    let mut server = AccessServer::start_on("127.0.0.1:0", code, &key, None).unwrap();
    let port = server.address().port();
    authorize_on(Ipv4Addr::LOCALHOST, port, code, "test-password", None).unwrap();
    assert!(authorize_on(Ipv4Addr::LOCALHOST, port, code, "incorrect-password", None,).is_err());
    server.stop().unwrap();
}

#[test]
fn psk_client_accepts_complete_response_without_tls_close_notify() {
    let code = "340382852";
    let key = password_key("test-password", code).unwrap();
    let acceptor = psk_acceptor(code, &key).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let mut stream = acceptor.accept(socket).unwrap();
        assert!(matches!(
            read_request(&mut stream),
            Ok(Request::Authenticate)
        ));
        stream
            .write_all(&response(200, "OK", br#"{"ok":true,"displayCount":1}"#))
            .unwrap();
        stream.flush().unwrap();
    });
    assert_eq!(
        authorize_on(Ipv4Addr::LOCALHOST, port, code, "test-password", None).unwrap(),
        Some(1)
    );
    server.join().unwrap();
}

#[test]
fn psk_client_authorizes_the_internal_pair_request() {
    let code = "340382852";
    let key = password_key("test-password", code).unwrap();
    let handled = Arc::new(AtomicBool::new(false));
    let handler_state = Arc::clone(&handled);
    let handler: PairHandler = Arc::new(move |request, address| {
        assert_eq!(request.pin, "1234");
        assert_eq!(request.nonce, "0123456789abcdef0123456789abcdef");
        assert_eq!(address, Ipv4Addr::LOCALHOST);
        handler_state.store(true, Ordering::Release);
        Ok(())
    });
    let mut server = AccessServer::start_on("127.0.0.1:0", code, &key, Some(handler)).unwrap();
    authorize_on(
        Ipv4Addr::LOCALHOST,
        server.address().port(),
        code,
        "test-password",
        Some(("1234", "0123456789abcdef0123456789abcdef")),
    )
    .unwrap();
    assert!(handled.load(Ordering::Acquire));
    server.stop().unwrap();
}

#[test]
fn access_server_supports_repeated_connections_and_restarting_on_the_same_port() {
    let code = "340382852";
    let key = password_key("test-password", code).unwrap();
    let requests = Arc::new(AtomicUsize::new(0));
    let pair_requests = Arc::clone(&requests);
    let handler: PairHandler = Arc::new(move |_, _| {
        pair_requests.fetch_add(1, Ordering::Relaxed);
        Ok(())
    });
    let mut server =
        AccessServer::start_on("127.0.0.1:0", code, &key, Some(Arc::clone(&handler))).unwrap();
    let address = server.address();
    for restart in 0..2 {
        for connection in 0..2 {
            authorize_on(
                Ipv4Addr::LOCALHOST,
                address.port(),
                code,
                "test-password",
                None,
            )
            .unwrap();
            let nonce = format!("{restart:016x}{connection:016x}");
            authorize_on(
                Ipv4Addr::LOCALHOST,
                address.port(),
                code,
                "test-password",
                Some(("1234", &nonce)),
            )
            .unwrap();
        }
        server.stop().unwrap();
        assert!(!server.is_listening());
        if restart == 0 {
            server =
                AccessServer::start_on(address, code, &key, Some(Arc::clone(&handler))).unwrap();
        }
    }
    assert_eq!(requests.load(Ordering::Relaxed), 4);
}

#[test]
fn stopping_access_closes_the_listener_before_waiting_for_incomplete_handshakes() {
    let code = "340382852";
    let key = password_key("test-password", code).unwrap();
    let mut server = AccessServer::start_on("127.0.0.1:0", code, &key, None).unwrap();
    let stalled = TcpStream::connect(server.address()).unwrap();
    thread::sleep(Duration::from_millis(100));
    server.request_stop();
    let deadline = Instant::now() + Duration::from_secs(2);
    while server.is_listening() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!server.is_listening());
    assert!(TcpStream::connect_timeout(&server.address(), Duration::from_millis(200)).is_err());
    drop(stalled);
    server.stop().unwrap();
}

#[test]
fn access_server_routes_authenticated_pair_requests_to_host_handler() {
    let code = "340382852";
    let key = password_key("test-password", code).unwrap();
    let handled = Arc::new(AtomicBool::new(false));
    let handler_state = Arc::clone(&handled);
    let handler: PairHandler = Arc::new(move |request, address| {
        assert_eq!(request.pin, "1234");
        assert_eq!(request.nonce, "0123456789abcdef0123456789abcdef");
        assert_eq!(address, Ipv4Addr::LOCALHOST);
        handler_state.store(true, Ordering::Release);
        Ok(())
    });
    let mut server = AccessServer::start_on("127.0.0.1:0", code, &key, Some(handler)).unwrap();
    let response = tls_request(
        server.address(),
        code,
        &key,
        "/pair",
        Some(r#"{"pin":"1234","nonce":"0123456789abcdef0123456789abcdef"}"#),
    )
    .unwrap();
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(handled.load(Ordering::Acquire));
    server.stop().unwrap();
}

#[test]
fn access_request_parser_rejects_ambiguous_or_unbounded_requests() {
    for request in [
        "GET /authenticate HTTP/1.1\r\nHost: localhost\r\n\r\n",
        "POST /authenticate HTTP/1.1\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
        "POST /authenticate HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
        "POST /authenticate HTTP/1.1\r\nContent-Length: 1025\r\n\r\n",
    ] {
        assert!(parse_request_head(request.as_bytes()).is_err());
    }
}

#[test]
fn access_response_requires_a_complete_bounded_body() {
    let valid = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
    assert_eq!(read_access_response(&mut &valid[..]).unwrap(), valid);
    for invalid in [
        &b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n{}"[..],
        &b"HTTP/1.1 200 OK\r\nContent-Length: 5000\r\n\r\n"[..],
        &b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n"[..],
        &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n"[..],
        &b"HTTP/1.1 200 OK\r\n\r\n"[..],
    ] {
        assert!(read_access_response(&mut &invalid[..]).is_err());
    }
}

#[test]
fn access_configuration_persists_only_the_derived_key() {
    let directory =
        std::env::temp_dir().join(format!("solunaremote-access-{}", uuid::Uuid::new_v4()));
    let address = "192.168.1.20".parse().unwrap();
    let mut access = AccessState::open_with_address(&directory, Some(address)).unwrap();
    let code = access.code.clone();
    access.key = Some(password_key("test-password", &code).unwrap());
    access.temporary = false;
    access.save().unwrap();

    let reopened = AccessState::open_with_address(&directory, Some(address)).unwrap();
    assert_eq!(reopened.code, code);
    assert_eq!(reopened.key, access.key);
    let persisted = fs::read_to_string(directory.join("access.json")).unwrap();
    assert!(!persisted.contains("test-password"));
    assert!(persisted.contains(&encode_key(access.key.as_deref().unwrap())));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn changed_default_address_clears_the_saved_password() {
    let directory =
        std::env::temp_dir().join(format!("solunaremote-access-{}", uuid::Uuid::new_v4()));
    let old_address = "192.168.1.20".parse().unwrap();
    let mut access = AccessState::open_with_address(&directory, Some(old_address)).unwrap();
    access.key = Some(password_key("test-password", &access.code).unwrap());
    access.temporary = false;
    access.save().unwrap();

    let changed =
        AccessState::open_with_address(&directory, Some("192.168.1.21".parse().unwrap())).unwrap();
    assert!(changed.is_temporary());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn temporary_password_is_private_and_regenerated_on_restart() {
    let directory =
        std::env::temp_dir().join(format!("solunaremote-access-{}", uuid::Uuid::new_v4()));
    let address = Some("192.168.1.20".parse().unwrap());
    let first = AccessState::open_with_address(&directory, address).unwrap();
    let password = first.password().unwrap().to_owned();
    assert_eq!(password.len(), 8);
    assert!(first.is_temporary());
    assert_eq!(
        first.key.as_ref().unwrap(),
        &password_key(&password, &first.code).unwrap()
    );
    let persisted = fs::read_to_string(directory.join("access.json")).unwrap();
    assert!(!persisted.contains(&password));
    assert!(!persisted.contains(&encode_key(first.key.as_deref().unwrap())));
    let second = AccessState::open_with_address(&directory, address).unwrap();
    assert!(second.is_temporary());
    assert_ne!(second.password(), Some(password.as_str()));
    fs::remove_dir_all(directory).unwrap();
}

#[cfg(target_os = "windows")]
#[test]
fn protected_fixed_password_round_trips_and_rejects_mismatched_key() {
    let directory =
        std::env::temp_dir().join(format!("solunaremote-access-{}", uuid::Uuid::new_v4()));
    let address = Some("192.168.1.20".parse().unwrap());
    let mut state = AccessState::open_with_address(&directory, address).unwrap();
    let password = "fixed password test";
    state.key = Some(password_key(password, &state.code).unwrap());
    state.temporary = false;
    state.protected_password = protect_password(password).unwrap();
    state.save().unwrap();
    let persisted = fs::read_to_string(directory.join("access.json")).unwrap();
    assert!(!persisted.contains(password));
    let reopened = AccessState::open_with_address(&directory, address).unwrap();
    assert_eq!(reopened.password(), Some(password));
    state.key = Some(password_key("different", &state.code).unwrap());
    state.save().unwrap();
    assert!(AccessState::open_with_address(&directory, address).is_err());
    fs::remove_dir_all(directory).unwrap();
}
