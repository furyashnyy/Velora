//! Minimal in-container readiness probe. Never resolves a public hostname.
use super::{App, State, StatusCode};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::{Instant, timeout, timeout_at},
};

const DEFAULT_BIND: &str = "127.0.0.1:8080";
const SQLITE_TIMEOUT: Duration = Duration::from_secs(2);
const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
const STATUS_LIMIT: u64 = 128;

pub(crate) async fn route(State(app): State<App>) -> StatusCode {
    // Read a marker required by the migrated application, not only a SQL
    // expression that could succeed without accessing the application database.
    let ready = timeout(
        SQLITE_TIMEOUT,
        sqlx::query_scalar::<_, i32>("SELECT id FROM writer_gate WHERE id=1").fetch_one(&app.db),
    )
    .await;
    if matches!(ready, Ok(Ok(1))) {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}

fn probe_addresses(bind: &str) -> Vec<SocketAddr> {
    if let Ok(mut addr) = bind.parse::<SocketAddr>() {
        if addr.port() == 0 {
            return Vec::new();
        }
        // An unspecified address is for binding only, not a destination.
        match addr.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => addr.set_ip(Ipv4Addr::LOCALHOST.into()),
            IpAddr::V6(ip) if ip.is_unspecified() => addr.set_ip(Ipv6Addr::LOCALHOST.into()),
            _ => {}
        }
        return vec![addr];
    }
    if let Some((host, port)) = bind.rsplit_once(':') {
        if host.eq_ignore_ascii_case("localhost") {
            if let Ok(port) = port.parse::<u16>() {
                if port != 0 {
                    return vec![
                        SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port),
                        SocketAddr::new(Ipv6Addr::LOCALHOST.into(), port),
                    ];
                }
            }
        }
    }
    Vec::new()
}

fn successful_status(line: &[u8]) -> bool {
    let Some(line) = line.strip_suffix(b"\r\n") else {
        return false;
    };
    let mut parts = line.splitn(3, |b| *b == b' ');
    matches!(parts.next(), Some(b"HTTP/1.1") | Some(b"HTTP/1.0"))
        && parts.next() == Some(b"200")
}

async fn check_socket(addr: SocketAddr) -> bool {
    let Ok(mut socket) = TcpStream::connect(addr).await else {
        return false;
    };
    if socket
        .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .is_err()
    {
        return false;
    }
    // Only the status line matters. Never follow redirects, wait for an EOF,
    // buffer a response body or print any request/response data.
    let mut status = Vec::with_capacity(STATUS_LIMIT as usize);
    let read = BufReader::new(socket)
        .take(STATUS_LIMIT)
        .read_until(b'\n', &mut status)
        .await;
    read.is_ok() && successful_status(&status)
}

async fn check_bind(bind: &str, budget: Duration) -> bool {
    let end = Instant::now() + budget;
    let addrs = probe_addresses(bind);
    // localhost can resolve to either family, so neither attempt can consume
    // the other's whole deadline. The default numeric binds use a single try.
    let attempts = addrs.len();
    for (number, addr) in addrs.into_iter().enumerate() {
        let now = Instant::now();
        if now >= end {
            break;
        }
        let remaining = (attempts - number) as u32;
        let deadline = now + (end - now) / remaining;
        if matches!(timeout_at(deadline, check_socket(addr)).await, Ok(true)) {
            return true;
        }
    }
    false
}

pub(crate) fn listen_address() -> String {
    std::env::var("APP_BIND").unwrap_or_else(|_| DEFAULT_BIND.into())
}

pub(crate) fn command() -> bool {
    // Don't start the normal server runtime, logger, database or workers.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .is_ok_and(|runtime| runtime.block_on(check_bind(&listen_address(), PROBE_TIMEOUT)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::AsyncReadExt, net::TcpListener};

    #[test]
    fn address_follows_internal_bind_without_dns() {
        for (bind, want) in [
            ("0.0.0.0:9091", "127.0.0.1:9091"),
            ("[::]:9092", "[::1]:9092"),
            ("127.0.0.2:9093", "127.0.0.2:9093"),
            ("[::1]:9094", "[::1]:9094"),
            ("localhost:9095", "127.0.0.1:9095"),
        ] {
            assert_eq!(probe_addresses(bind)[0].to_string(), want);
        }
        for invalid in ["domain.test:8080", "127.0.0.1:0", "[::]:65536", ""] {
            assert!(probe_addresses(invalid).is_empty());
        }
    }

    #[tokio::test]
    async fn probe_has_total_budget_and_does_not_wait_for_socket_close() {
        for (line, result) in [
            ("HTTP/1.1 200 OK\r\n", true),
            ("HTTP/1.1 302 Found\r\n", false),
            ("HTTP/1.1 503 Service Unavailable\r\n", false),
            ("HTTP/1.1 2000 Not a status\r\n", false),
            ("HTTP/1.1 200 without newline", false),
        ] {
            let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let bind = format!("0.0.0.0:{}", server.local_addr().unwrap().port());
            let task = tokio::spawn(async move {
                let (mut socket, _) = server.accept().await.unwrap();
                let mut request = vec![0; b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n".len()];
                socket.read_exact(&mut request).await.unwrap();
                assert!(request.starts_with(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\n"));
                socket.write_all(line.as_bytes()).await.unwrap();
                std::future::pending::<()>().await;
            });
            assert_eq!(check_bind(&bind, Duration::from_millis(250)).await, result);
            task.abort();
        }
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap().to_string();
        drop(socket);
        assert!(!check_bind(&addr, Duration::from_millis(250)).await);
    }
}
