//! Bounded outbound HTTP(S)/1.1 client for owner-initiated integration checks.
//!
//! One small client (no second HTTP stack): TLS is `tokio-rustls` with the Mozilla root set plus optional
//! owner-approved extra CAs (`CREWBIT_EXTRA_CA_FILE`); certificate and hostname verification are always on and
//! there is no way to turn them off. SSRF rules: every resolved address is vetted and the connection goes to the
//! vetted IP (no re-resolution, SNI/verification still use the hostname); link-local (cloud metadata),
//! unspecified, multicast and broadcast addresses are always blocked; loopback/private/CGNAT addresses need the
//! owner's explicit `allow_local`; credentials never cross a public network in clear text; an unauthenticated
//! endpoint must be private; redirects are never followed (so credentials are never forwarded); connect time,
//! total time and response size are bounded.
use std::fmt::Write as _;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::rustls::{self, ClientConfig, RootCertStore};

pub const MAX_RESPONSE: usize = 256 * 1024;
pub const DISCOVERY_MAX_BODY: usize = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

/// Per-request bounds.
///
/// DNS, TCP connect and the TLS handshake are each bounded by a fixed 5 s and report their own
/// error; `timeout` is the budget for the *response* (request sent until the reply is complete), so a healthy but
/// slow upstream is not confused with an unreachable one. Probes use [`Limits::PROBE`]; model discovery uses
/// [`Limits::DISCOVERY`]; owner-confirmed inference needs longer replies.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub timeout: Duration,
    pub max_body: usize,
}
impl Limits {
    pub const PROBE: Self = Self {
        timeout: TIMEOUT,
        max_body: MAX_RESPONSE,
    };
    /// Model discovery: gateways and routers aggregate several upstream catalogues and may need many seconds
    /// before the first byte (measured 4.3 s for an authenticated `/models`). Still a read-only GET.
    ///
    /// A router that aggregates many upstream providers (aliases, combos) returns a large catalogue; 256 KiB was
    /// too small for such a legitimate answer (`RESPONSE_TOO_LARGE`). The bound is 8 MiB, read incrementally (the
    /// buffer grows with the bytes received; nothing is reserved up front) and never exceeded.
    pub const DISCOVERY: Self = Self {
        timeout: Duration::from_secs(30),
        max_body: DISCOVERY_MAX_BODY,
    };
    /// Model inference: up to 90 s and 4 MiB of response (streams are buffered within this bound).
    pub const INFERENCE: Self = Self {
        timeout: Duration::from_secs(90),
        max_body: 4 * 1024 * 1024,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutError {
    InvalidUrl,
    TlsCertificate,
    TlsHandshake,
    TlsCa,
    UnauthenticatedPublic,
    Blocked,
    LocalNotAllowed,
    CleartextPublic,
    Unreachable,
    /// DNS lookup or TCP connect exceeded its bound.
    Timeout,
    /// The TLS handshake exceeded its bound.
    TlsTimeout,
    /// Connected, but no complete response head arrived within the response budget.
    HeaderTimeout,
    /// The response head arrived, but the body did not complete within the response budget.
    BodyTimeout,
    TooLarge,
    BadResponse,
    Redirect,
}
impl OutError {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidUrl => "INVALID_URL",
            Self::TlsCertificate => "TLS_CERTIFICATE_INVALID",
            Self::TlsHandshake => "TLS_HANDSHAKE_FAILED",
            Self::TlsCa => "TLS_CA_INVALID",
            Self::UnauthenticatedPublic => "UNAUTHENTICATED_PUBLIC_ENDPOINT",
            Self::Blocked => "ENDPOINT_BLOCKED",
            Self::LocalNotAllowed => "LOCAL_ENDPOINT_NOT_ALLOWED",
            Self::CleartextPublic => "CLEARTEXT_PUBLIC_ENDPOINT",
            Self::Unreachable => "ENDPOINT_UNREACHABLE",
            Self::Timeout => "ENDPOINT_CONNECT_TIMEOUT",
            Self::TlsTimeout => "ENDPOINT_TLS_TIMEOUT",
            Self::HeaderTimeout => "ENDPOINT_RESPONSE_TIMEOUT",
            Self::BodyTimeout => "ENDPOINT_BODY_TIMEOUT",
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
    /// `Retry-After` in seconds when the service sent one (rate limits).
    pub retry_after: Option<u64>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Url {
    pub https: bool,
    pub host: String,
    pub port: u16,
    /// Path plus query, always starting with `/`.
    pub path: String,
}

/// # Errors
/// Returns the matching [`OutError`] for non-http(s) or malformed URLs.
pub fn parse_url(raw: &str) -> Result<Url, OutError> {
    if raw.len() > 512 || raw.chars().any(|c| c.is_control() || c == ' ') {
        return Err(OutError::InvalidUrl);
    }
    let (https, rest) = if let Some(r) = raw.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = raw.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(OutError::InvalidUrl);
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
        None if https => 443,
        None => 80,
    };
    if host.is_empty() || port == 0 || path.contains('#') {
        return Err(OutError::InvalidUrl);
    }
    Ok(Url {
        https,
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
/// Per-request network policy chosen by the owner's configuration.
#[derive(Clone, Copy, Debug, Default)]
pub struct Policy {
    /// The owner explicitly allowed loopback/private-network addresses.
    pub allow_local: bool,
    /// No credential is sent (owner-approved unauthenticated mode): only private addresses are acceptable.
    pub private_only: bool,
}
/// Vet every resolved address; returns the one to connect to.
/// # Errors
/// Returns an [`OutError`] when any address is blocked, a local address is not allowed, a public address would
/// be reached in clear text, or an unauthenticated endpoint is not private.
pub fn vet(addrs: &[IpAddr], https: bool, policy: Policy) -> Result<IpAddr, OutError> {
    let first = *addrs.first().ok_or(OutError::Unreachable)?;
    if addrs.iter().any(|a| always_blocked(*a)) {
        return Err(OutError::Blocked);
    }
    if policy.private_only && addrs.iter().any(|a| !local(*a)) {
        return Err(OutError::UnauthenticatedPublic);
    }
    if !https && addrs.iter().any(|a| !local(*a)) {
        return Err(OutError::CleartextPublic);
    }
    if addrs.iter().any(|a| local(*a)) && !policy.allow_local {
        return Err(OutError::LocalNotAllowed);
    }
    Ok(first)
}

/// Shared outbound client: one TLS configuration, no pool and no background tasks (every check is a short-lived
/// connection that is closed when it ends).
pub struct Client {
    tls: Result<Arc<ClientConfig>, OutError>,
}
impl Client {
    /// `extra_ca` is an owner-approved PEM bundle for a private certificate authority.
    #[must_use]
    pub fn new(extra_ca: Option<&std::path::Path>) -> Self {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = extra_ca.map_or(Ok(()), |path| {
            CertificateDer::pem_file_iter(path)
                .map_err(|_| OutError::TlsCa)
                .and_then(|certs| {
                    let mut count = 0;
                    for cert in certs {
                        roots
                            .add(cert.map_err(|_| OutError::TlsCa)?)
                            .map_err(|_| OutError::TlsCa)?;
                        count += 1;
                    }
                    if count == 0 {
                        Err(OutError::TlsCa)
                    } else {
                        Ok(())
                    }
                })
        });
        // The ring provider is deprecated only because it lacks post-quantum key exchange; classical TLS 1.2/1.3
        // with certificate and hostname verification is what the supported endpoints need. Revisit with aws-lc-rs.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = tls.and_then(|()| {
            ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|_| OutError::TlsHandshake)
                .map(|b| Arc::new(b.with_root_certificates(roots).with_no_client_auth()))
        });
        Self { tls: config }
    }
    fn connector(&self) -> Result<TlsConnector, OutError> {
        self.tls.clone().map(TlsConnector::from)
    }

    /// Resolve, vet and connect (TCP only) to a host:port.
    /// # Errors
    /// Returns an [`OutError`] for blocked, unreachable or slow targets.
    pub async fn connect(
        &self,
        host: &str,
        port: u16,
        https: bool,
        policy: Policy,
    ) -> Result<TcpStream, OutError> {
        let resolved: Vec<IpAddr> = match host.parse::<IpAddr>() {
            Ok(ip) => vec![ip],
            Err(_) => tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host, port)))
                .await
                .map_err(|_| OutError::Timeout)?
                .map_err(|_| OutError::Unreachable)?
                .map(|s| s.ip())
                .collect(),
        };
        let ip = vet(&resolved, https, policy)?;
        tokio::time::timeout(TIMEOUT, TcpStream::connect(SocketAddr::new(ip, port)))
            .await
            .map_err(|_| OutError::Timeout)?
            .map_err(|_| OutError::Unreachable)
    }
    /// Upgrade a connected stream to TLS, verifying the certificate chain and the host name.
    /// # Errors
    /// Returns [`OutError::TlsCertificate`] for an untrusted, expired or mismatching certificate.
    pub async fn upgrade(
        &self,
        host: &str,
        stream: TcpStream,
    ) -> Result<tokio_rustls::client::TlsStream<TcpStream>, OutError> {
        let name = ServerName::try_from(host.to_owned()).map_err(|_| OutError::InvalidUrl)?;
        let handshake = self.connector()?.connect(name, stream);
        tokio::time::timeout(TIMEOUT, handshake)
            .await
            .map_err(|_| OutError::TlsTimeout)?
            .map_err(|e| {
                let cert = e
                    .get_ref()
                    .and_then(|i| i.downcast_ref::<rustls::Error>())
                    .is_some_and(|r| matches!(r, rustls::Error::InvalidCertificate(_)));
                if cert {
                    OutError::TlsCertificate
                } else {
                    OutError::TlsHandshake
                }
            })
    }

    /// One bounded request.
    /// # Errors
    /// Returns an [`OutError`] for blocked, unreachable, slow, oversized or malformed exchanges.
    pub async fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        policy: Policy,
    ) -> Result<Response, OutError> {
        self.request_limited(method, url, headers, body, policy, Limits::PROBE)
            .await
    }

    /// Like [`Client::request`] with explicit bounds.
    /// # Errors
    /// Returns an [`OutError`] for blocked, unreachable, slow, oversized or malformed exchanges.
    pub async fn request_limited(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        policy: Policy,
        limits: Limits,
    ) -> Result<Response, OutError> {
        let url = parse_url(url)?;
        if url.https {
            self.connector()?; // an unusable CA bundle fails closed before anything is sent
        }
        let tcp = self.connect(&url.host, url.port, url.https, policy).await?;
        if url.https {
            let mut tls = self.upgrade(&url.host, tcp).await?;
            talk(&mut tls, &url, method, headers, body, limits).await
        } else {
            let mut tcp = tcp;
            talk(&mut tcp, &url, method, headers, body, limits).await
        }
    }
}

/// Request head shared by the buffered and the streaming client: `Connection: close`, validated header names/values.
fn build_head(
    url: &Url,
    method: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<String, OutError> {
    let host = if url.host.contains(':') {
        format!("[{}]", url.host)
    } else {
        url.host.clone()
    };
    let default_port = if url.https { 443 } else { 80 };
    let authority = if url.port == default_port {
        host
    } else {
        format!("{host}:{}", url.port)
    };
    let mut head = format!(
        "{method} {} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\nUser-Agent: crewbit\r\n",
        url.path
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
    Ok(head)
}

async fn talk<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    url: &Url,
    method: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    limits: Limits,
) -> Result<Response, OutError> {
    let max_body = limits.max_body;
    let head = build_head(url, method, headers, body)?;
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
    // Read until the reply is complete (Content-Length reached or the final chunk seen) instead of waiting for the
    // peer to close: some proxies keep the connection open despite `Connection: close`. The response budget starts
    // once the request is sent; a stall before the head and a stall inside the body are reported separately.
    let deadline = tokio::time::Instant::now() + limits.timeout;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let read = tokio::time::timeout_at(deadline, stream.read(&mut chunk))
            .await
            .map_err(|_| {
                if head_end(&raw).is_some() {
                    OutError::BodyTimeout
                } else {
                    OutError::HeaderTimeout
                }
            })?;
        match read {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            // Many servers close a TLS connection without close_notify; data already received is still a response.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && !raw.is_empty() => break,
            Err(_) => return Err(OutError::Unreachable),
        }
        if raw.len() > max_body + 16 * 1024 {
            return Err(OutError::TooLarge);
        }
        // A declared length over the bound is rejected as soon as the head is in, before reading the body.
        if declared_length(&raw).is_some_and(|n| n > max_body) {
            return Err(OutError::TooLarge);
        }
        if response_complete(&raw) {
            break;
        }
    }
    if raw.len() > max_body + head_end(&raw).map_or(0, |h| h + 4) {
        return Err(OutError::TooLarge);
    }
    parse_response(&raw)
}

/// `Content-Length` of a reply whose head is complete.
fn declared_length(raw: &[u8]) -> Option<usize> {
    let split = head_end(raw)?;
    std::str::from_utf8(&raw[..split])
        .ok()?
        .lines()
        .skip(1)
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
}

fn head_end(raw: &[u8]) -> Option<usize> {
    raw.windows(4).position(|w| w == b"\r\n\r\n")
}
/// Is the reply finished without waiting for the connection to close? True for a satisfied `Content-Length`, a
/// terminated chunked body, or a status that has no body.
fn response_complete(raw: &[u8]) -> bool {
    let Some(split) = head_end(raw) else {
        return false;
    };
    let Ok(head) = std::str::from_utf8(&raw[..split]) else {
        return false;
    };
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if status == 204 || status == 304 || (100..200).contains(&status) {
        return true;
    }
    let body = &raw[split + 4..];
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            if k == "content-length" {
                return v.parse::<usize>().is_ok_and(|n| body.len() >= n);
            }
            if k == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked") {
                return body.ends_with(b"0\r\n\r\n");
            }
        }
    }
    false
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
    let (mut chunked, mut session_id, mut retry_after) = (false, None, None);
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            if k == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
            if k == "retry-after" {
                retry_after = v.parse::<u64>().ok().map(|n| n.min(3600));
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
        retry_after,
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

// ---- streaming (Brain Gateway) ------------------------------------------------------------------------------------

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// Response head of a streamed reply.
#[derive(Debug)]
pub struct StreamHead {
    pub status: u16,
    pub retry_after: Option<u64>,
    pub content_type: String,
}

/// Bounds for a streamed reply: head timeout, absolute deadline, idle gap between reads and total body bytes.
#[derive(Clone, Copy, Debug)]
pub struct StreamLimits {
    pub head_timeout: Duration,
    pub deadline: tokio::time::Instant,
    pub idle: Duration,
    pub max_total: usize,
}

enum Framing {
    Length(usize),
    Chunked(Chunk),
    Close,
}
enum Chunk {
    Size,
    Data(usize),
    DataEnd,
    Done,
}

/// Incrementally decoded response body. Never holds more than one 8 KiB read plus a chunk-size line, so a long
/// stream cannot grow memory; the consumer's pace is the backpressure (nothing is read ahead).
pub struct Body {
    io: Box<dyn Io>,
    buf: Vec<u8>,
    framing: Framing,
    total: usize,
    limits: StreamLimits,
}

impl Body {
    async fn fill(&mut self) -> Result<bool, OutError> {
        let mut chunk = [0u8; 8192];
        let wait = self.limits.idle.min(
            self.limits
                .deadline
                .saturating_duration_since(tokio::time::Instant::now()),
        );
        if wait.is_zero() {
            return Err(OutError::BodyTimeout);
        }
        match tokio::time::timeout(wait, self.io.read(&mut chunk)).await {
            Err(_) => Err(OutError::BodyTimeout),
            Ok(Ok(0)) => Ok(false),
            Ok(Ok(n)) => {
                self.buf.extend_from_slice(&chunk[..n]);
                Ok(true)
            }
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
            Ok(Err(_)) => Err(OutError::Unreachable),
        }
    }
    const fn account(&mut self, n: usize) -> Result<(), OutError> {
        self.total += n;
        if self.total > self.limits.max_total {
            Err(OutError::TooLarge)
        } else {
            Ok(())
        }
    }
    /// Next piece of the body, `None` at the end. An early end of a framed body is an error, never a silent truncation.
    ///
    /// # Errors
    /// [`OutError`] for timeouts, oversized or malformed bodies and broken connections.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, OutError> {
        loop {
            match &mut self.framing {
                Framing::Close => {
                    if self.buf.is_empty() && !self.fill().await? {
                        return Ok(None);
                    }
                    let out = std::mem::take(&mut self.buf);
                    self.account(out.len())?;
                    return Ok(Some(out));
                }
                Framing::Length(0) | Framing::Chunked(Chunk::Done) => return Ok(None),
                Framing::Length(_) => {
                    if self.buf.is_empty() && !self.fill().await? {
                        return Err(OutError::BadResponse);
                    }
                    let Framing::Length(rest) = &mut self.framing else {
                        return Ok(None);
                    };
                    let n = (*rest).min(self.buf.len());
                    *rest -= n;
                    let out: Vec<u8> = self.buf.drain(..n).collect();
                    self.account(out.len())?;
                    return Ok(Some(out));
                }
                Framing::Chunked(state) => match state {
                    Chunk::Size => {
                        if let Some(eol) = self.buf.windows(2).position(|w| w == b"\r\n") {
                            let size = usize::from_str_radix(
                                std::str::from_utf8(&self.buf[..eol])
                                    .map_err(|_| OutError::BadResponse)?
                                    .split(';')
                                    .next()
                                    .unwrap_or("")
                                    .trim(),
                                16,
                            )
                            .map_err(|_| OutError::BadResponse)?;
                            self.buf.drain(..eol + 2);
                            self.framing = Framing::Chunked(if size == 0 {
                                Chunk::Done
                            } else {
                                Chunk::Data(size)
                            });
                        } else if self.buf.len() > 128 || !self.fill().await? {
                            return Err(OutError::BadResponse);
                        }
                    }
                    Chunk::Data(_) => {
                        if self.buf.is_empty() && !self.fill().await? {
                            return Err(OutError::BadResponse);
                        }
                        let Framing::Chunked(Chunk::Data(rest)) = &mut self.framing else {
                            return Ok(None);
                        };
                        let n = (*rest).min(self.buf.len());
                        *rest -= n;
                        if *rest == 0 {
                            self.framing = Framing::Chunked(Chunk::DataEnd);
                        }
                        let out: Vec<u8> = self.buf.drain(..n).collect();
                        self.account(out.len())?;
                        return Ok(Some(out));
                    }
                    Chunk::DataEnd => {
                        if self.buf.len() >= 2 {
                            self.buf.drain(..2);
                            self.framing = Framing::Chunked(Chunk::Size);
                        } else if !self.fill().await? {
                            return Err(OutError::BadResponse);
                        }
                    }
                    Chunk::Done => return Ok(None),
                },
            }
        }
    }
}

impl Client {
    /// Like [`Client::request_limited`] but the reply body is handed over incrementally (see [`Body`]).
    /// # Errors
    /// Returns an [`OutError`] for blocked, unreachable, slow or malformed exchanges.
    pub async fn request_stream(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        policy: Policy,
        limits: StreamLimits,
    ) -> Result<(StreamHead, Body), OutError> {
        let url = parse_url(url)?;
        if url.https {
            self.connector()?;
        }
        let tcp = self.connect(&url.host, url.port, url.https, policy).await?;
        let mut io: Box<dyn Io> = if url.https {
            Box::new(self.upgrade(&url.host, tcp).await?)
        } else {
            Box::new(tcp)
        };
        let head = build_head(&url, method, headers, body)?;
        io.write_all(head.as_bytes())
            .await
            .map_err(|_| OutError::Unreachable)?;
        if let Some(b) = body {
            io.write_all(b).await.map_err(|_| OutError::Unreachable)?;
        }
        let head_deadline = tokio::time::Instant::now() + limits.head_timeout;
        let mut raw = Vec::new();
        let mut chunk = [0u8; 8192];
        let split = loop {
            if let Some(i) = head_end(&raw) {
                break i;
            }
            if raw.len() > 16 * 1024 {
                return Err(OutError::BadResponse);
            }
            let n = tokio::time::timeout_at(head_deadline, io.read(&mut chunk))
                .await
                .map_err(|_| OutError::HeaderTimeout)?
                .map_err(|_| OutError::Unreachable)?;
            if n == 0 {
                return Err(OutError::BadResponse);
            }
            raw.extend_from_slice(&chunk[..n]);
        };
        let head_text = std::str::from_utf8(&raw[..split])
            .map_err(|_| OutError::BadResponse)?
            .to_owned();
        let leftover = raw[split + 4..].to_vec();
        let mut lines = head_text.lines();
        let status: u16 = lines
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .ok_or(OutError::BadResponse)?;
        if (300..400).contains(&status) {
            return Err(OutError::Redirect);
        }
        let (mut chunked, mut length, mut retry_after, mut content_type) =
            (false, None, None, String::new());
        for l in lines {
            if let Some((k, v)) = l.split_once(':') {
                let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
                match k.as_str() {
                    "transfer-encoding" if v.to_ascii_lowercase().contains("chunked") => {
                        chunked = true;
                    }
                    "content-length" => length = v.parse::<usize>().ok(),
                    "retry-after" => retry_after = v.parse::<u64>().ok().map(|n| n.min(3600)),
                    "content-type" => v.clone_into(&mut content_type),
                    _ => {}
                }
            }
        }
        let framing = if chunked {
            Framing::Chunked(Chunk::Size)
        } else if let Some(n) = length {
            Framing::Length(n)
        } else {
            Framing::Close
        };
        if matches!(framing, Framing::Length(n) if n > limits.max_total) {
            return Err(OutError::TooLarge);
        }
        Ok((
            StreamHead {
                status,
                retry_after,
                content_type,
            },
            Body {
                io,
                buf: leftover,
                framing,
                total: 0,
                limits,
            },
        ))
    }
}

#[cfg(test)]
pub mod tests {
    #![allow(clippy::missing_panics_doc, clippy::must_use_candidate)]
    use super::*;
    use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};

    const LOCAL: Policy = Policy {
        allow_local: true,
        private_only: false,
    };

    #[test]
    fn urls_and_address_policy() {
        assert_eq!(
            parse_url("http://127.0.0.1:20128/v1").unwrap(),
            Url {
                https: false,
                host: "127.0.0.1".into(),
                port: 20128,
                path: "/v1".into()
            }
        );
        assert_eq!(parse_url("http://localhost").unwrap().path, "/");
        assert_eq!(parse_url("http://[::1]:8/x?a=1").unwrap().host, "::1");
        let tls = parse_url("https://api.example.com").unwrap();
        assert_eq!((tls.https, tls.port, tls.path.as_str()), (true, 443, "/"));
        for bad in [
            "ftp://x",
            "http://user:pw@host/",
            "http://",
            "http://h:0/",
            "http://h /x",
            "http://h/x#f",
            "gopher://x",
            "https://user:pw@host/",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let none = Policy::default();
        assert_eq!(vet(&[ip("127.0.0.1")], true, LOCAL), Ok(ip("127.0.0.1")));
        assert_eq!(
            vet(&[ip("127.0.0.1")], true, none),
            Err(OutError::LocalNotAllowed)
        );
        assert_eq!(
            vet(&[ip("192.168.1.5")], true, LOCAL),
            Ok(ip("192.168.1.5"))
        );
        for blocked in [
            "169.254.169.254",
            "fe80::1",
            "0.0.0.0",
            "::ffff:169.254.169.254",
            "224.0.0.1",
        ] {
            assert_eq!(
                vet(&[ip(blocked)], true, LOCAL),
                Err(OutError::Blocked),
                "{blocked}"
            );
        }
        // public over TLS is fine, in clear text it is not
        assert_eq!(vet(&[ip("8.8.8.8")], true, none), Ok(ip("8.8.8.8")));
        assert_eq!(
            vet(&[ip("8.8.8.8")], false, none),
            Err(OutError::CleartextPublic)
        );
        // rebinding-style answer mixing a public and a private address is refused
        assert_eq!(
            vet(&[ip("10.0.0.1"), ip("8.8.8.8")], false, LOCAL),
            Err(OutError::CleartextPublic)
        );
        assert_eq!(
            vet(&[ip("10.0.0.1"), ip("8.8.8.8")], true, none),
            Err(OutError::LocalNotAllowed)
        );
        // an unauthenticated endpoint must be private, whatever the transport
        let unauth = Policy {
            allow_local: true,
            private_only: true,
        };
        assert_eq!(
            vet(&[ip("8.8.8.8")], true, unauth),
            Err(OutError::UnauthenticatedPublic)
        );
        assert_eq!(vet(&[ip("10.0.0.1")], false, unauth), Ok(ip("10.0.0.1")));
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
    fn plain() -> Client {
        Client::new(None)
    }
    #[tokio::test]
    async fn bounded_requests_parse_length_chunked_redirect_and_oversize() {
        let c = plain();
        let p =
            serve(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nMcp-Session-Id: abc\r\n\r\nhi").await;
        let r = c
            .request(
                "GET",
                &format!("http://127.0.0.1:{p}/x"),
                &[("X-A", "b")],
                None,
                LOCAL,
            )
            .await
            .unwrap();
        assert_eq!(
            (r.status, r.body.as_slice(), r.session_id.as_deref()),
            (200, &b"hi"[..], Some("abc"))
        );
        let p = serve(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n").await;
        assert_eq!(
            c.request("GET", &format!("http://127.0.0.1:{p}/"), &[], None, LOCAL)
                .await
                .unwrap()
                .body,
            b"abcde"
        );
        let p = serve(b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/\r\n\r\n").await;
        assert_eq!(
            c.request("GET", &format!("http://127.0.0.1:{p}/"), &[], None, LOCAL)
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
            c.request("GET", &format!("http://127.0.0.1:{p}/"), &[], None, LOCAL)
                .await
                .unwrap_err(),
            OutError::TooLarge
        );
        assert_eq!(
            c.request("GET", "http://127.0.0.1:9/", &[], None, Policy::default())
                .await
                .unwrap_err(),
            OutError::LocalNotAllowed
        );
        assert_eq!(
            c.request("GET", "http://127.0.0.1:1/", &[], None, LOCAL)
                .await
                .unwrap_err(),
            OutError::Unreachable
        );
        assert_eq!(
            c.request("GET", "http://127.0.0.1/\r\nX: y", &[], None, LOCAL)
                .await
                .unwrap_err(),
            OutError::InvalidUrl
        );
    }

    /// Serves `parts` in order: wait `delay`, write the bytes, and keep the socket open `hold` after the last part.
    async fn serve_timed(parts: Vec<(Duration, &'static [u8])>, hold: Duration) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf).await;
            for (delay, bytes) in parts {
                tokio::time::sleep(delay).await;
                let _ = s.write_all(bytes).await;
            }
            tokio::time::sleep(hold).await;
        });
        port
    }
    const SECS: fn(u64) -> Duration = Duration::from_secs;
    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[tokio::test]
    async fn slow_but_healthy_replies_succeed_and_stalls_are_reported_by_phase() {
        let c = plain();
        let get = |p: u16, limits: Limits| {
            let url = format!("http://127.0.0.1:{p}/");
            let c = &c;
            async move {
                c.request_limited("GET", &url, &[], None, LOCAL, limits)
                    .await
            }
        };
        let tight = Limits {
            timeout: SECS(1),
            max_body: MAX_RESPONSE,
        };
        let roomy = Limits {
            timeout: SECS(5),
            max_body: MAX_RESPONSE,
        };
        // 1.5 s before the first byte: a 1 s response budget fails as a *header* timeout, a roomy one succeeds
        let slow: Vec<(Duration, &'static [u8])> =
            vec![(MS(1500), b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")];
        let p = serve_timed(slow.clone(), SECS(0)).await;
        assert_eq!(get(p, tight).await.unwrap_err(), OutError::HeaderTimeout);
        let p = serve_timed(slow, SECS(0)).await;
        assert_eq!(get(p, roomy).await.unwrap().body, b"ok");
        // head received, body stalls: a *body* timeout
        let p = serve_timed(
            vec![(MS(0), b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nab")],
            SECS(3),
        )
        .await;
        assert_eq!(get(p, tight).await.unwrap_err(), OutError::BodyTimeout);
        // complete replies return at once even though the server keeps the connection open
        let started = tokio::time::Instant::now();
        let p = serve_timed(
            vec![(MS(0), b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")],
            SECS(4),
        )
        .await;
        assert_eq!(get(p, roomy).await.unwrap().body, b"ok");
        let p = serve_timed(
            vec![(
                MS(0),
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n",
            )],
            SECS(4),
        )
        .await;
        assert_eq!(get(p, roomy).await.unwrap().body, b"abc");
        assert!(
            started.elapsed() < SECS(2),
            "must not wait for the peer to close"
        );
        // a reply without framing still ends when the peer closes
        let p = serve_timed(vec![(MS(0), b"HTTP/1.1 200 OK\r\n\r\nraw")], SECS(0)).await;
        assert_eq!(get(p, roomy).await.unwrap().body, b"raw");
    }

    #[tokio::test]
    async fn discovery_reads_large_catalogues_but_every_bound_still_holds() {
        const { assert!(DISCOVERY_MAX_BODY >= 8 * 1024 * 1024 && DISCOVERY_MAX_BODY > MAX_RESPONSE) };
        let c = plain();
        let get = |p: u16, limits: Limits| {
            let url = format!("http://127.0.0.1:{p}/");
            let c = &c;
            async move {
                c.request_limited("GET", &url, &[], None, LOCAL, limits)
                    .await
            }
        };
        // a ~1.5 MiB catalogue is far over the old 256 KiB bound and well inside the discovery bound
        let body = vec![b'x'; 1_500_000];
        let framed: &'static [u8] = Box::leak(
            [
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes(),
                &body,
            ]
            .concat()
            .into_boxed_slice(),
        );
        let p = serve(framed).await;
        assert_eq!(
            get(p, Limits::DISCOVERY).await.unwrap().body.len(),
            1_500_000
        );
        let p = serve(framed).await;
        assert_eq!(get(p, Limits::PROBE).await.unwrap_err(), OutError::TooLarge);
        // a declared length over the bound is refused from the head alone, without waiting for the body
        let started = tokio::time::Instant::now();
        let p = serve_timed(
            vec![(
                MS(0),
                b"HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\n\r\n{",
            )],
            SECS(5),
        )
        .await;
        assert_eq!(
            get(p, Limits::DISCOVERY).await.unwrap_err(),
            OutError::TooLarge
        );
        assert!(started.elapsed() < SECS(2));
        // an undeclared body is cut off at the bound as it is read
        let small = Limits {
            timeout: SECS(5),
            max_body: 100_000,
        };
        let p = serve(framed).await;
        assert_eq!(get(p, small).await.unwrap_err(), OutError::TooLarge);
    }

    /// A throw-away private CA plus a server certificate issued by it, for the 127.0.0.1 IP SAN (or `name`).
    pub struct Pki {
        pub ca_pem: String,
        pub server: Arc<ServerConfig>,
    }
    pub fn pki(san: &str, expired: bool) -> Pki {
        let ca_key = KeyPair::generate().unwrap();
        let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca_cert = ca.self_signed(&ca_key).unwrap();
        let issuer = Issuer::new(ca, ca_key);
        let key = KeyPair::generate().unwrap();
        let mut leaf = CertificateParams::new(vec![san.to_owned()]).unwrap();
        if expired {
            leaf.not_before = rcgen::date_time_ymd(2000, 1, 1);
            leaf.not_after = rcgen::date_time_ymd(2001, 1, 1);
        }
        let cert = leaf.signed_by(&key, &issuer).unwrap();
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.der().clone()],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
            )
            .unwrap();
        Pki {
            ca_pem: ca_cert.pem(),
            server: Arc::new(server),
        }
    }
    /// One-shot TLS server answering a fixed reply; returns the port (and whether the handshake completed).
    pub async fn tls_serve(cfg: Arc<ServerConfig>, reply: &'static [u8]) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (tcp, _) = l.accept().await.unwrap();
            if let Ok(mut s) = TlsAcceptor::from(cfg).accept(tcp).await {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf).await;
                let _ = s.write_all(reply).await;
                let _ = s.shutdown().await;
            }
        });
        port
    }
    pub fn client_trusting(ca_pem: &str) -> (Client, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ca.pem");
        std::fs::write(&path, ca_pem).unwrap();
        (Client::new(Some(&path)), dir)
    }
    const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";

    #[tokio::test]
    async fn https_verifies_chain_and_host_name_against_public_and_private_roots() {
        // trusted private CA (owner-approved bundle) + matching IP SAN → success
        let good = pki("127.0.0.1", false);
        let (client, _d) = client_trusting(&good.ca_pem);
        let p = tls_serve(good.server.clone(), OK).await;
        let r = client
            .request("GET", &format!("https://127.0.0.1:{p}/"), &[], None, LOCAL)
            .await
            .unwrap();
        assert_eq!((r.status, r.body.as_slice()), (200, &b"ok"[..]));
        // the same server without the private CA in the trust store is rejected (no verification bypass)
        let p = tls_serve(good.server.clone(), OK).await;
        assert_eq!(
            plain()
                .request("GET", &format!("https://127.0.0.1:{p}/"), &[], None, LOCAL)
                .await
                .unwrap_err(),
            OutError::TlsCertificate
        );
        // trusted CA but the certificate names another host → host-name verification fails
        let wrong = pki("other.example", false);
        let (client, _d) = client_trusting(&wrong.ca_pem);
        let p = tls_serve(wrong.server.clone(), OK).await;
        assert_eq!(
            client
                .request("GET", &format!("https://127.0.0.1:{p}/"), &[], None, LOCAL)
                .await
                .unwrap_err(),
            OutError::TlsCertificate
        );
        // expired certificate from a trusted CA is rejected
        let old = pki("127.0.0.1", true);
        let (client, _d) = client_trusting(&old.ca_pem);
        let p = tls_serve(old.server.clone(), OK).await;
        assert_eq!(
            client
                .request("GET", &format!("https://127.0.0.1:{p}/"), &[], None, LOCAL)
                .await
                .unwrap_err(),
            OutError::TlsCertificate
        );
        // a server that does not speak TLS fails the handshake, not the certificate check
        let p = serve(b"HTTP/1.1 200 OK\r\n\r\n").await;
        assert!(matches!(
            plain()
                .request("GET", &format!("https://127.0.0.1:{p}/"), &[], None, LOCAL)
                .await
                .unwrap_err(),
            OutError::TlsHandshake | OutError::Unreachable | OutError::Timeout
        ));
    }
    #[tokio::test]
    async fn https_redirects_are_not_followed_and_bad_ca_bundles_fail_closed() {
        let good = pki("127.0.0.1", false);
        let (client, _d) = client_trusting(&good.ca_pem);
        let p = tls_serve(
            good.server.clone(),
            b"HTTP/1.1 307 Temporary Redirect\r\nLocation: https://evil.example/\r\n\r\n",
        )
        .await;
        assert_eq!(
            client
                .request(
                    "GET",
                    &format!("https://127.0.0.1:{p}/"),
                    &[("Authorization", "Bearer secret")],
                    None,
                    LOCAL
                )
                .await
                .unwrap_err(),
            OutError::Redirect
        );
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.pem");
        std::fs::write(&bad, "not a certificate").unwrap();
        assert_eq!(
            Client::new(Some(&bad))
                .request("GET", "https://127.0.0.1:9/", &[], None, LOCAL)
                .await
                .unwrap_err(),
            OutError::TlsCa
        );
        assert_eq!(
            Client::new(Some(&dir.path().join("missing.pem")))
                .request("GET", "https://127.0.0.1:9/", &[], None, LOCAL)
                .await
                .unwrap_err(),
            OutError::TlsCa
        );
    }

    async fn raw(reply: Vec<u8>) -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut c, _) = l.accept().await.unwrap();
            let mut b = [0u8; 2048];
            let _ = c.read(&mut b).await;
            let _ = c.write_all(&reply).await;
        });
        port
    }
    async fn read_all(port: u16, max_total: usize) -> Result<Vec<u8>, OutError> {
        let (h, mut b) = Client::new(None)
            .request_stream(
                "GET",
                &format!("http://127.0.0.1:{port}/"),
                &[],
                None,
                LOCAL,
                StreamLimits {
                    head_timeout: Duration::from_secs(5),
                    deadline: tokio::time::Instant::now() + Duration::from_secs(5),
                    idle: Duration::from_secs(5),
                    max_total,
                },
            )
            .await?;
        assert_eq!(h.status, 200);
        let mut all = vec![];
        while let Some(c) = b.next().await? {
            all.extend(c);
        }
        Ok(all)
    }

    #[tokio::test]
    async fn stream_decodes_chunked_length_and_close_framing_within_bounds() {
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n".to_vec();
        assert_eq!(
            read_all(raw(chunked).await, 1024).await.unwrap(),
            b"hello world"
        );
        let len = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabcde".to_vec();
        assert_eq!(read_all(raw(len).await, 1024).await.unwrap(), b"abcde");
        let close = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nuntil-eof".to_vec();
        assert_eq!(
            read_all(raw(close).await, 1024).await.unwrap(),
            b"until-eof"
        );
        let big = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789".to_vec();
        assert_eq!(
            read_all(raw(big).await, 4).await.unwrap_err(),
            OutError::TooLarge
        );
        // a framed body that ends early is an error, never a clean end
        let cut = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel".to_vec();
        assert_eq!(
            read_all(raw(cut).await, 1024).await.unwrap_err(),
            OutError::BadResponse
        );
        let short = b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc".to_vec();
        assert_eq!(
            read_all(raw(short).await, 1024).await.unwrap_err(),
            OutError::BadResponse
        );
        let redirect =
            b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n"
                .to_vec();
        assert!(
            Client::new(None)
                .request_stream(
                    "GET",
                    &format!("http://127.0.0.1:{}/", raw(redirect).await),
                    &[],
                    None,
                    LOCAL,
                    StreamLimits {
                        head_timeout: Duration::from_secs(5),
                        deadline: tokio::time::Instant::now() + Duration::from_secs(5),
                        idle: Duration::from_secs(5),
                        max_total: 10
                    }
                )
                .await
                .is_err_and(|e| e == OutError::BadResponse || e == OutError::Redirect)
        );
    }
}
