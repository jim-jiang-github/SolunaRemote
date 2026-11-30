//! TLS-PSK access server that authenticates peers and relays pairing requests.

use super::{
    code::validate_code,
    display::local_display_count,
    request::{read_request, response, PairRequest, Request},
    ACCESS_PORT, CONNECTION_TIMEOUT, MAX_CONNECTIONS, MAX_CONNECTIONS_PER_WINDOW, RATE_WINDOW,
};
use crate::validation::is_private_ipv4;
use openssl::ssl::{SslAcceptor, SslMethod, SslVersion};
use std::{
    collections::HashMap,
    io::Write,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub fn psk_acceptor(code: &str, key: &[u8]) -> Result<SslAcceptor, String> {
    validate_code(code)?;
    if key.len() != 32 {
        return Err("访问密钥长度无效。".into());
    }

    let mut acceptor = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls_server())
        .map_err(|error| format!("无法创建访问 TLS 服务：{error}"))?;
    acceptor
        .set_min_proto_version(Some(SslVersion::TLS1_2))
        .and_then(|_| acceptor.set_max_proto_version(Some(SslVersion::TLS1_2)))
        .and_then(|_| acceptor.set_cipher_list("ECDHE-PSK-CHACHA20-POLY1305"))
        .map_err(|error| format!("无法配置访问 TLS 服务：{error}"))?;

    let expected_code = code.as_bytes().to_vec();
    let psk = key.to_vec();
    acceptor.set_psk_server_callback(move |_ssl, identity, output| {
        if identity != Some(expected_code.as_slice()) || output.len() < psk.len() {
            return Ok(0);
        }
        output[..psk.len()].copy_from_slice(&psk);
        Ok(psk.len())
    });

    Ok(acceptor.build())
}

pub struct AccessServer {
    address: SocketAddr,
    shutdown: Arc<AtomicBool>,
    listening: Arc<AtomicBool>,
    rejected_auth: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

pub(crate) type PairHandler =
    Arc<dyn Fn(&PairRequest, Ipv4Addr) -> Result<(), String> + Send + Sync>;

impl AccessServer {
    pub(crate) fn start(code: &str, key: &[u8], pair_handler: PairHandler) -> Result<Self, String> {
        Self::start_on(("0.0.0.0", ACCESS_PORT), code, key, Some(pair_handler))
    }

    pub(super) fn start_on<A: std::net::ToSocketAddrs>(
        address: A,
        code: &str,
        key: &[u8],
        pair_handler: Option<PairHandler>,
    ) -> Result<Self, String> {
        let acceptor = Arc::new(psk_acceptor(code, key)?);
        let listener =
            TcpListener::bind(address).map_err(|error| format!("无法监听访问端口：{error}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| format!("无法配置访问服务：{error}"))?;
        let address = listener
            .local_addr()
            .map_err(|error| format!("无法读取访问服务地址：{error}"))?;
        let shutdown = Arc::new(AtomicBool::new(false));
        let listening = Arc::new(AtomicBool::new(true));
        let rejected_auth = Arc::new(AtomicU64::new(0));
        let thread_shutdown = Arc::clone(&shutdown);
        let thread_listening = Arc::clone(&listening);
        let thread_rejected_auth = Arc::clone(&rejected_auth);
        let thread = thread::Builder::new()
            .name("soluna-access".into())
            .spawn(move || {
                accept_connections(
                    listener,
                    acceptor,
                    thread_shutdown,
                    thread_listening,
                    thread_rejected_auth,
                    pair_handler,
                )
            })
            .map_err(|error| format!("无法启动访问服务线程：{error}"))?;
        Ok(Self {
            address,
            shutdown,
            listening,
            rejected_auth,
            thread: Some(thread),
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn rejected_auth(&self) -> u64 {
        self.rejected_auth.load(Ordering::Relaxed)
    }

    pub fn is_listening(&self) -> bool {
        self.listening.load(Ordering::Acquire)
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.request_stop();
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| "访问服务线程异常退出。".to_string())?;
        }
        Ok(())
    }

    pub fn request_stop(&self) {
        self.shutdown.store(true, Ordering::Release);
    }
}

impl Drop for AccessServer {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn accept_connections(
    listener: TcpListener,
    acceptor: Arc<SslAcceptor>,
    shutdown: Arc<AtomicBool>,
    listening: Arc<AtomicBool>,
    rejected_auth: Arc<AtomicU64>,
    pair_handler: Option<PairHandler>,
) {
    let active = Arc::new(AtomicUsize::new(0));
    let attempts = Arc::new(Mutex::new(HashMap::<IpAddr, (Instant, u8)>::new()));
    let mut workers: Vec<JoinHandle<()>> = Vec::new();
    while !shutdown.load(Ordering::Acquire) {
        let mut index = 0;
        while index < workers.len() {
            if workers[index].is_finished() {
                let worker = workers.remove(index);
                let _ = worker.join();
            } else {
                index += 1;
            }
        }
        match listener.accept() {
            Ok((stream, address)) => {
                if !is_private_ipv4(match address.ip() {
                    IpAddr::V4(address) => address,
                    IpAddr::V6(_) => continue,
                }) || !allow_attempt(address.ip(), &attempts)
                {
                    continue;
                }
                if active.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                    active.fetch_sub(1, Ordering::AcqRel);
                    continue;
                }
                let acceptor = Arc::clone(&acceptor);
                let active = Arc::clone(&active);
                let thread_active = Arc::clone(&active);
                let rejected_auth = Arc::clone(&rejected_auth);
                let pair_handler = pair_handler.clone();
                let worker = thread::Builder::new()
                    .name("soluna-access-client".into())
                    .spawn(move || {
                        let _active = ActiveConnection(thread_active);
                        serve_connection(stream, &acceptor, &rejected_auth, pair_handler);
                    });
                if let Ok(worker) = worker {
                    workers.push(worker);
                } else {
                    active.fetch_sub(1, Ordering::AcqRel);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break,
        }
    }
    drop(listener);
    listening.store(false, Ordering::Release);
    for worker in workers {
        let _ = worker.join();
    }
}

struct ActiveConnection(Arc<AtomicUsize>);

impl Drop for ActiveConnection {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn allow_attempt(address: IpAddr, attempts: &Mutex<HashMap<IpAddr, (Instant, u8)>>) -> bool {
    let Ok(mut attempts) = attempts.lock() else {
        return false;
    };
    let now = Instant::now();
    attempts.retain(|_, (since, _)| now.duration_since(*since) < RATE_WINDOW);
    let entry = attempts.entry(address).or_insert((now, 0));
    if now.duration_since(entry.0) >= RATE_WINDOW {
        *entry = (now, 0);
    }
    if entry.1 >= MAX_CONNECTIONS_PER_WINDOW {
        return false;
    }
    entry.1 += 1;
    true
}

fn serve_connection(
    stream: TcpStream,
    acceptor: &SslAcceptor,
    rejected_auth: &AtomicU64,
    pair_handler: Option<PairHandler>,
) {
    if stream
        .set_nonblocking(false)
        .and_then(|_| stream.set_read_timeout(Some(CONNECTION_TIMEOUT)))
        .and_then(|_| stream.set_write_timeout(Some(CONNECTION_TIMEOUT)))
        .is_err()
    {
        return;
    }
    let mut stream = match acceptor.accept(stream) {
        Ok(stream) => stream,
        Err(_) => {
            rejected_auth.fetch_add(1, Ordering::Relaxed);
            return;
        }
    };
    let response = match read_request(&mut stream) {
        Ok(Request::Authenticate) => match local_display_count() {
            Ok(display_count) => response(
                200,
                "OK",
                serde_json::json!({"ok": true, "displayCount": display_count})
                    .to_string()
                    .as_bytes(),
            ),
            Err(_) => response(
                503,
                "Service Unavailable",
                br#"{"error":"display query failed"}"#,
            ),
        },
        Ok(Request::Pair(request)) => match (
            pair_handler,
            stream
                .get_ref()
                .peer_addr()
                .ok()
                .map(|address| address.ip()),
        ) {
            (Some(handler), Some(IpAddr::V4(address))) => match handler(&request, address) {
                Ok(()) => response(200, "OK", br#"{"ok":true}"#),
                Err(_) => response(403, "Forbidden", br#"{"error":"pairing failed"}"#),
            },
            _ => response(
                503,
                "Service Unavailable",
                br#"{"error":"pairing service is not available"}"#,
            ),
        },
        Ok(Request::NotFound) => response(404, "Not Found", br#"{"error":"not found"}"#),
        Err(()) => response(400, "Bad Request", br#"{"error":"invalid request"}"#),
    };
    if let Err(error) = stream.write_all(&response).and_then(|_| stream.flush()) {
        eprintln!("无法发送访问验证响应：{error}");
        return;
    }
    if let Err(error) = stream.shutdown() {
        eprintln!("无法正常关闭访问验证 TLS 连接：{error}");
    }
}
