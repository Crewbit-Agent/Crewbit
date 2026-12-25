//! Minimal bounded outbound HTTP/1.1 client for owner-initiated integration checks (no new dependency).
//!
//! Safety rules (SSRF): only `http://` is spoken here (TLS needs a separate dependency CR, so `https://`
//! returns `TLS_UNAVAILABLE` instead of pretending); credentials never cross a public network in clear text,
//! so plain HTTP is allowed only to loopback/private addresses and only when the owner marked the endpoint
//! `allow_local`; link-local (cloud metadata), unspecified, multicast and broadcast addresses are always blocked;
//! the connection goes to the vetted resolved IP (no re-resolution), redirects are never followed, and
//! connect time, total time and response size are bounded.
use std::fmt::Write as _;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub const MAX_RESPONSE: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutError {
    InvalidUrl,
    TlsUnavailable,
    Blocked,
    LocalNotAllowed,
    CleartextPublic,
    Unreachable,
    Timeout,
    TooLarge,
    BadResponse,
    Redirect,
}
impl OutError {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidUrl => "INVALID_URL",
            Self::TlsUnavailable => "TLS_UNAVAILABLE",
            Self::Blocked => "ENDPOINT_BLOCKED",
            Self::LocalNotAllowed => "LOCAL_ENDPOINT_NOT_ALLOWED",
            Self::CleartextPublic => "CLEARTEXT_PUBLIC_ENDPOINT",
            Self::Unreachable => "ENDPOINT_UNREACHABLE",
            Self::Timeout => "ENDPOINT_TIMEOUT",
            Self::TooLarge => "RESPONSE_TOO_LARGE",
            Self::BadResponse => "BAD_RESPONSE",
            Self::Redirect => "REDIRECT_NOT_FOLLOWED",
        }
    }
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    pub session_id: Option<String>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    /// Path plus query, always starting with `/`.
    pub path: String,
}

/// # Errors
/// Returns the matching [`OutError`] for non-`http://` or malformed URLs.
pub fn parse_url(raw: &str) -> Result<Url, OutError> {
    if raw.len() > 512 || raw.chars().any(|c| c.is_control() || c == ' ') {
        return Err(OutError::InvalidUrl);
    }
    let Some(rest) = raw.strip_prefix("http://") else {
        return Err(if raw.starts_with("https://") {
            OutError::TlsUnavailable
        } else {
            OutError::InvalidUrl
        });
    };
    let cut = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..cut];
    let tail = &rest[cut..];
    let path = if tail.is_empty() {
        "/".to_owned()
    } else if tail.starts_with('?') {
        format!("/{tail}")
    } else {
        tail.to_owned()
    };
    if authority.contains('@') || authority.is_empty() {
        return Err(OutError::InvalidUrl);
    }
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (h, tail) = v6.split_once(']').ok_or(OutError::InvalidUrl)?;
        (h, tail.strip_prefix(':').map(str::to_owned))
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h, Some(p.to_owned())),
            None => (authority, None),
        }
    };
    let port = match port {
        Some(p) => p.parse::<u16>().map_err(|_| OutError::InvalidUrl)?,
        None => 80,
    };
    if host.is_empty() || port == 0 || path.contains('#') {
        return Err(OutError::InvalidUrl);
    }
    Ok(Url {
        host: host.to_owned(),
        port,
        path,
    })
}

fn always_blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            v.is_unspecified() || v.is_multicast() || v.is_broadcast() || v.is_link_local()
        }
        IpAddr::V6(v) => {
            v.is_unspecified()
                || v.is_multicast()
                || (v.segments()[0] & 0xffc0) == 0xfe80
                || v.to_ipv4_mapped()
                    .is_some_and(|m| always_blocked(IpAddr::V4(m)))
        }
    }
}
fn local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            v.is_loopback()
                || v.is_private()
                || (v.octets()[0] == 100 && (v.octets()[1] & 0xc0) == 64)
        }
        IpAddr::V6(v) => {
            v.is_loopback()
                || (v.segments()[0] & 0xfe00) == 0xfc00
                || v.to_ipv4_mapped().is_some_and(|m| local(IpAddr::V4(m)))
        }
    }
}
/// Vet every resolved address; returns the one to connect to.
/// # Errors
/// Returns an [`OutError`] when any address is blocked or a local address is not allowed.
pub fn vet(addrs: &[IpAddr], allow_local: bool) -> Result<IpAddr, OutError> {
    let first = *addrs.first().ok_or(OutError::Unreachable)?;
    if addrs.iter().any(|a| always_blocked(*a)) {
        return Err(OutError::Blocked);
    }
    if addrs.iter().any(|a| !local(*a)) {
        return Err(OutError::CleartextPublic);
    }
    if !allow_local {
        return Err(OutError::LocalNotAllowed);
    }
    Ok(first)
}

/// # Errors
/// Returns an [`OutError`] for blocked, unreachable, slow, oversized or malformed exchanges.
pub async fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    allow_local: bool,
) -> Result<Response, OutError> {
    let url = parse_url(url)?;
    let resolved: Vec<IpAddr> = match url.host.parse::<IpAddr>() {
        Ok(ip) => vec![ip],
        Err(_) => tokio::time::timeout(
            TIMEOUT,
            tokio::net::lookup_host((url.host.as_str(), url.port)),
        )
        .await
        .map_err(|_| OutError::Timeout)?
        .map_err(|_| OutError::Unreachable)?
        .map(|s| s.ip())
        .collect(),
    };
    let ip = vet(&resolved, allow_local)?;
    tokio::time::timeout(
        TIMEOUT,
        exchange(SocketAddr::new(ip, url.port), &url, method, headers, body),
    )
    .await
    .map_err(|_| OutError::Timeout)?
}

async fn exchange(
    addr: SocketAddr,
    url: &Url,
    method: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<Response, OutError> {
    let mut stream = TcpStream::connect(addr)
        .await
        .map_err(|_| OutError::Unreachable)?;
    let mut head = format!(
        "{method} {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\nUser-Agent: crewbit\r\n",
        url.path, url.host, url.port
    );
    for (k, v) in headers {
        if k.contains(['\r', '\n', ':']) || v.contains(['\r', '\n']) {
            return Err(OutError::InvalidUrl);
        }
        let _ = write!(head, "{k}: {v}\r\n");
    }
    if let Some(b) = body {
        let _ = write!(head, "Content-Length: {}\r\n", b.len());
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .await
        .map_err(|_| OutError::Unreachable)?;
    if let Some(b) = body {
        stream
            .write_all(b)
            .await
            .map_err(|_| OutError::Unreachable)?;
    }
    let mut raw = Vec::new();
    let mut limited = (&mut stream).take(MAX_RESPONSE as u64 + 1);
    limited
        .read_to_end(&mut raw)
        .await
        .map_err(|_| OutError::Unreachable)?;
    if raw.len() > MAX_RESPONSE {
        return Err(OutError::TooLarge);
    }
    parse_response(&raw)
}

fn parse_response(raw: &[u8]) -> Result<Response, OutError> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or(OutError::BadResponse)?;
    let head = std::str::from_utf8(&raw[..split]).map_err(|_| OutError::BadResponse)?;
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or(OutError::BadResponse)?;
    if (300..400).contains(&status) {
        return Err(OutError::Redirect);
    }
    let (mut chunked, mut session_id) = (false, None);
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            if k == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
            if k == "mcp-session-id" && v.len() <= 128 && v.bytes().all(|b| b.is_ascii_graphic()) {
                session_id = Some(v.to_owned());
            }
        }
    }
    let mut body = raw[split + 4..].to_vec();
    if chunked {
        body = dechunk(&body)?;
    }
    Ok(Response {
        status,
        body,
        session_id,
    })
}
fn dechunk(mut data: &[u8]) -> Result<Vec<u8>, OutError> {
    let mut out = Vec::new();
    loop {
        let eol = data
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or(OutError::BadResponse)?;
        let size = usize::from_str_radix(
            std::str::from_utf8(&data[..eol])
                .map_err(|_| OutError::BadResponse)?
                .split(';')
                .next()
                .unwrap_or("")
                .trim(),
            16,
        )
        .map_err(|_| OutError::BadResponse)?;
        data = &data[eol + 2..];
        if size == 0 {
            return Ok(out);
        }
        if data.len() < size + 2 {
            return Err(OutError::BadResponse);
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn urls_and_address_policy() {
        assert_eq!(
            parse_url("http://127.0.0.1:20128/v1").unwrap(),
            Url {
                host: "127.0.0.1".into(),
                port: 20128,
                path: "/v1".into()
            }
        );
        assert_eq!(parse_url("http://localhost").unwrap().path, "/");
        assert_eq!(parse_url("http://[::1]:8/x?a=1").unwrap().host, "::1");
        assert_eq!(
            parse_url("https://api.example.com"),
            Err(OutError::TlsUnavailable)
        );
        for bad in [
            "ftp://x",
            "http://user:pw@host/",
            "http://",
            "http://h:0/",
            "http://h /x",
            "http://h/x#f",
            "gopher://x",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(vet(&[ip("127.0.0.1")], true), Ok(ip("127.0.0.1")));
        assert_eq!(
            vet(&[ip("127.0.0.1")], false),
            Err(OutError::LocalNotAllowed)
        );
        assert_eq!(vet(&[ip("192.168.1.5")], true), Ok(ip("192.168.1.5")));
        assert_eq!(vet(&[ip("169.254.169.254")], true), Err(OutError::Blocked));
        assert_eq!(vet(&[ip("fe80::1")], true), Err(OutError::Blocked));
        assert_eq!(vet(&[ip("0.0.0.0")], true), Err(OutError::Blocked));
        assert_eq!(
            vet(&[ip("::ffff:169.254.169.254")], true),
            Err(OutError::Blocked)
        );
        assert_eq!(vet(&[ip("8.8.8.8")], true), Err(OutError::CleartextPublic));
        // rebinding-style answer mixing a public and a private address is refused
        assert_eq!(
            vet(&[ip("10.0.0.1"), ip("8.8.8.8")], true),
            Err(OutError::CleartextPublic)
        );
    }

    async fn serve(reply: &'static [u8]) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf).await;
            s.write_all(reply).await.unwrap();
        });
        port
    }
    #[tokio::test]
    async fn bounded_requests_parse_length_chunked_redirect_and_oversize() {
        let p =
            serve(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nMcp-Session-Id: abc\r\n\r\nhi").await;
        let r = request(
            "GET",
            &format!("http://127.0.0.1:{p}/x"),
            &[("X-A", "b")],
            None,
            true,
        )
        .await
        .unwrap();
        assert_eq!(
            (r.status, r.body.as_slice(), r.session_id.as_deref()),
            (200, &b"hi"[..], Some("abc"))
        );
        let p = serve(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n").await;
        assert_eq!(
            request("GET", &format!("http://127.0.0.1:{p}/"), &[], None, true)
                .await
                .unwrap()
                .body,
            b"abcde"
        );
        let p = serve(b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/\r\n\r\n").await;
        assert_eq!(
            request("GET", &format!("http://127.0.0.1:{p}/"), &[], None, true)
                .await
                .unwrap_err(),
            OutError::Redirect
        );
        let big: &'static [u8] = Box::leak(
            [
                b"HTTP/1.1 200 OK\r\n\r\n".as_slice(),
                &vec![b'x'; MAX_RESPONSE + 10],
            ]
            .concat()
            .into_boxed_slice(),
        );
        let p = serve(big).await;
        assert_eq!(
            request("GET", &format!("http://127.0.0.1:{p}/"), &[], None, true)
                .await
                .unwrap_err(),
            OutError::TooLarge
        );
        assert_eq!(
            request("GET", "http://127.0.0.1:9/", &[], None, false)
                .await
                .unwrap_err(),
            OutError::LocalNotAllowed
        );
        assert_eq!(
            request("GET", "http://127.0.0.1:1/", &[], None, true)
                .await
                .unwrap_err(),
            OutError::Unreachable
        );
        assert_eq!(
            request("GET", "http://127.0.0.1/\r\nX: y", &[], None, true)
                .await
                .unwrap_err(),
            OutError::InvalidUrl
        );
    }
}
