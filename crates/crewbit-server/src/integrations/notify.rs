//! Notification channels (T20): Telegram, Discord webhook and SMTP e-mail.
//!
//! Probes only authenticate and check reachability; they never send a message. Delivery happens solely through
//! `deliver`, which the owner triggers explicitly with a fixed, non-user-controlled text. Credentials are only
//! used in outbound requests/SMTP AUTH and never appear in results, details or errors.
use super::probe::{Input, Outcome, failed, out_err, refs, tiers};
use crate::outbound::OutError;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

const TEST_TEXT: &str = "Crewbit test notification requested by the workspace owner.";
const SMTP_TIMEOUT: Duration = Duration::from_secs(15);

fn base(i: &Input) -> String {
    i.config["api_base"]
        .as_str()
        .unwrap_or("https://api.telegram.org")
        .trim_end_matches('/')
        .to_owned()
}

pub async fn telegram(i: &Input) -> Outcome {
    let Some(token) = i.secret.as_deref() else {
        return failed(
            "CREDENTIAL_REQUIRED",
            tiers(json!(true), "none", "unknown", "unverified"),
        );
    };
    let b = base(i);
    let mut d = tiers(json!(true), "unverified", "unknown", "unverified");
    let me = match i
        .net
        .request(
            "GET",
            &format!("{b}/bot{token}/getMe"),
            &[],
            None,
            i.policy(),
        )
        .await
    {
        Ok(r) => r,
        Err(e) => return out_err(e, "unverified"),
    };
    d["connectivity"] = json!("verified");
    if matches!(me.status, 401 | 403 | 404) {
        d["authentication"] = json!("rejected");
        return failed("AUTH_FAILED", d);
    }
    let Some(username) = serde_json::from_slice::<Value>(&me.body)
        .ok()
        .filter(|v| me.status == 200 && v["ok"] == true)
        .and_then(|v| {
            v["result"]["username"]
                .as_str()
                .map(|s| s.chars().take(64).collect::<String>())
        })
    else {
        return failed("BAD_RESPONSE", d);
    };
    d["authentication"] = json!("verified");
    d["bot"] = json!({"username": username});
    let chat = i.config["chat_id"].as_str().unwrap_or("");
    let url = format!("{b}/bot{token}/getChat?chat_id={}", enc(chat));
    match i.net.request("GET", &url, &[], None, i.policy()).await {
        Ok(r) if r.status == 200 => {
            d["capability"] = json!("verified");
            d["chat_reachable"] = json!(true);
            Outcome {
                status: "connected",
                version: Some(username),
                error: None,
                caps: vec!["bot_verified", "chat_reachable"],
                details: d,
            }
        }
        Ok(_) => failed("CHAT_UNREACHABLE", d),
        Err(e) => out_err(e, "verified"),
    }
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

pub async fn discord(i: &Input) -> Outcome {
    let Some(url) = i.secret.as_deref() else {
        return failed(
            "CREDENTIAL_REQUIRED",
            tiers(json!(true), "none", "unknown", "unverified"),
        );
    };
    let mut d = tiers(json!(true), "unverified", "unknown", "unverified");
    match i.net.request("GET", url, &[], None, i.policy()).await {
        Ok(r) if r.status == 200 => {
            d["connectivity"] = json!("verified");
            d["authentication"] = json!("verified");
            d["capability"] = json!("verified");
            Outcome {
                status: "connected",
                version: None,
                error: None,
                caps: vec!["webhook_verified"],
                details: d,
            }
        }
        Ok(r) if matches!(r.status, 401 | 403) => failed("AUTH_FAILED", d),
        Ok(r) if r.status == 404 => failed("WEBHOOK_NOT_FOUND", d),
        Ok(_) => failed("HTTP_ERROR", d),
        Err(e) => out_err(e, "unverified"),
    }
}

/// Sends the fixed test notification for Telegram / Discord / e-mail. Returns an error code on failure.
pub async fn deliver(i: &Input) -> Result<(), &'static str> {
    match i.kind.as_str() {
        "telegram" => {
            let token = i.secret.as_deref().ok_or("CREDENTIAL_REQUIRED")?;
            let body = json!({"chat_id": i.config["chat_id"], "text": TEST_TEXT}).to_string();
            let h = [("Content-Type", "application/json".to_owned())];
            post_ok(i, &format!("{}/bot{token}/sendMessage", base(i)), &h, &body).await
        }
        "discord" => {
            let url = i.secret.as_deref().ok_or("CREDENTIAL_REQUIRED")?;
            let body = json!({"content": TEST_TEXT, "allowed_mentions": {"parse": []}}).to_string();
            let h = [("Content-Type", "application/json".to_owned())];
            post_ok(i, url, &h, &body).await
        }
        "email" => smtp(i, true).await,
        _ => Err("UNSUPPORTED"),
    }
}

async fn post_ok(
    i: &Input,
    url: &str,
    h: &[(&'static str, String)],
    body: &str,
) -> Result<(), &'static str> {
    match i
        .net
        .request("POST", url, &refs(h), Some(body.as_bytes()), i.policy())
        .await
    {
        Ok(r) if (200..300).contains(&r.status) => Ok(()),
        Ok(r) if matches!(r.status, 401 | 403) => Err("AUTH_FAILED"),
        Ok(_) => Err("DELIVERY_FAILED"),
        Err(e) => Err(e.code()),
    }
}

pub async fn email(i: &Input) -> Outcome {
    let mut d = tiers(json!(true), "unverified", "unknown", "unverified");
    match smtp(i, false).await {
        Ok(()) => {
            d["connectivity"] = json!("verified");
            d["authentication"] = json!("verified");
            d["capability"] = json!("verified");
            d["security"] = json!(i.config["security"]);
            Outcome {
                status: "connected",
                version: None,
                error: None,
                caps: vec!["smtp_authenticated"],
                details: d,
            }
        }
        Err(code) => {
            if code == "AUTH_FAILED" {
                d["connectivity"] = json!("verified");
                d["authentication"] = json!("rejected");
            }
            failed(code, d)
        }
    }
}

type Sess<S> = BufReader<S>;

async fn line<S: AsyncRead + Unpin>(s: &mut Sess<S>) -> Result<String, &'static str> {
    let mut buf = Vec::new();
    // Bounded read: replies are short; a longer line is a protocol violation.
    let mut limited = tokio::io::AsyncReadExt::take(&mut *s, 513);
    let n = limited
        .read_until(b'\n', &mut buf)
        .await
        .map_err(|_| "SMTP_PROTOCOL_ERROR")?;
    if n == 0 || !buf.ends_with(b"\n") {
        return Err("SMTP_PROTOCOL_ERROR");
    }
    Ok(String::from_utf8_lossy(&buf).trim_end().to_owned())
}
/// Reads one (possibly multi-line) reply: its code and the continuation lines.
async fn reply<S: AsyncRead + Unpin>(s: &mut Sess<S>) -> Result<(u16, Vec<String>), &'static str> {
    let mut lines = Vec::new();
    for _ in 0..50 {
        let l = line(s).await?;
        let code: u16 = l
            .get(..3)
            .and_then(|c| c.parse().ok())
            .ok_or("SMTP_PROTOCOL_ERROR")?;
        let more = l.as_bytes().get(3) == Some(&b'-');
        lines.push(l.get(4..).unwrap_or("").to_owned());
        if !more {
            return Ok((code, lines));
        }
    }
    Err("SMTP_PROTOCOL_ERROR")
}
async fn cmd<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut Sess<S>,
    text: &str,
) -> Result<(u16, Vec<String>), &'static str> {
    let w = s.get_mut();
    w.write_all(text.as_bytes())
        .await
        .map_err(|_| "SMTP_PROTOCOL_ERROR")?;
    w.write_all(b"\r\n")
        .await
        .map_err(|_| "SMTP_PROTOCOL_ERROR")?;
    w.flush().await.map_err(|_| "SMTP_PROTOCOL_ERROR")?;
    reply(s).await
}
const fn expect(code: u16, want: u16, err: &'static str) -> Result<(), &'static str> {
    if code == want { Ok(()) } else { Err(err) }
}

async fn smtp(i: &Input, send: bool) -> Result<(), &'static str> {
    tokio::time::timeout(SMTP_TIMEOUT, smtp_inner(i, send))
        .await
        .map_err(|_| "ENDPOINT_TIMEOUT")?
}

async fn greet<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut Sess<S>,
    greeting: bool,
) -> Result<Vec<String>, &'static str> {
    if greeting {
        let (code, _) = reply(s).await?;
        expect(code, 220, "SMTP_PROTOCOL_ERROR")?;
    }
    let (code, caps) = cmd(s, "EHLO crewbit.local").await?;
    expect(code, 250, "SMTP_PROTOCOL_ERROR")?;
    Ok(caps)
}

async fn smtp_inner(i: &Input, send: bool) -> Result<(), &'static str> {
    let c = &i.config;
    let host = c["host"].as_str().unwrap_or("");
    let port = c["port"]
        .as_u64()
        .and_then(|p| u16::try_from(p).ok())
        .unwrap_or(587);
    let security = c["security"].as_str().unwrap_or("starttls");
    let tcp = i
        .net
        .connect(host, port, security != "none", i.policy())
        .await
        .map_err(OutError::code)?;
    match security {
        "tls" => {
            let tls = i.net.upgrade(host, tcp).await.map_err(OutError::code)?;
            let mut s = BufReader::new(tls);
            greet(&mut s, true).await?;
            finish(i, &mut s, send).await
        }
        "starttls" => {
            let mut s = BufReader::new(tcp);
            let caps = greet(&mut s, true).await?;
            if !caps.iter().any(|l| l.eq_ignore_ascii_case("STARTTLS")) {
                return Err("STARTTLS_UNSUPPORTED");
            }
            let (code, _) = cmd(&mut s, "STARTTLS").await?;
            expect(code, 220, "STARTTLS_UNSUPPORTED")?;
            // Nothing may follow the 220 before the handshake; leftover bytes would be a command-injection downgrade.
            if !s.buffer().is_empty() {
                return Err("SMTP_PROTOCOL_ERROR");
            }
            let tls = i
                .net
                .upgrade(host, s.into_inner())
                .await
                .map_err(OutError::code)?;
            let mut s = BufReader::new(tls);
            greet(&mut s, false).await?;
            finish(i, &mut s, send).await
        }
        _ => {
            let mut s = BufReader::new(tcp);
            greet(&mut s, true).await?;
            finish(i, &mut s, send).await
        }
    }
}

/// AUTH is only reached over TLS, or over plaintext to an owner-approved local server (`security: none`).
async fn finish<S: AsyncRead + AsyncWrite + Unpin>(
    i: &Input,
    s: &mut Sess<S>,
    send: bool,
) -> Result<(), &'static str> {
    let c = &i.config;
    let password = i.secret.as_deref().ok_or("CREDENTIAL_REQUIRED")?;
    let user = c["username"].as_str().unwrap_or("");
    let auth = format!("\0{user}\0{password}");
    let (code, _) = cmd(
        s,
        &format!("AUTH PLAIN {}", super::github::b64(auth.as_bytes(), false)),
    )
    .await?;
    if code != 235 {
        return Err(if matches!(code, 530 | 534 | 535) {
            "AUTH_FAILED"
        } else {
            "SMTP_PROTOCOL_ERROR"
        });
    }
    if send {
        let (from, to) = (
            c["from"].as_str().unwrap_or(""),
            c["to"].as_str().unwrap_or(""),
        );
        let (code, _) = cmd(s, &format!("MAIL FROM:<{from}>")).await?;
        expect(code, 250, "DELIVERY_FAILED")?;
        let (code, _) = cmd(s, &format!("RCPT TO:<{to}>")).await?;
        expect(code, 250, "DELIVERY_FAILED")?;
        let (code, _) = cmd(s, "DATA").await?;
        expect(code, 354, "DELIVERY_FAILED")?;
        let msg = format!(
            "From: <{from}>\r\nTo: <{to}>\r\nSubject: Crewbit test notification\r\n\r\n{TEST_TEXT}\r\n."
        );
        let (code, _) = cmd(s, &msg).await?;
        expect(code, 250, "DELIVERY_FAILED")?;
    }
    let _ = cmd(s, "QUIT").await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::catalog::Class;
    use crate::outbound::Client;
    use crate::outbound::tests::{client_trusting, pki};
    use std::sync::{Arc, Mutex};
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls::ServerConfig;

    type Log = Arc<Mutex<Vec<String>>>;

    /// Scripted SMTP server session; returns true when the client asked for STARTTLS.
    async fn handle<S: AsyncRead + AsyncWrite + Unpin>(
        s: &mut BufReader<S>,
        log: &Log,
        greet: bool,
        offer_tls: bool,
        auth: &str,
    ) -> bool {
        async fn say<S: AsyncRead + AsyncWrite + Unpin>(s: &mut BufReader<S>, t: &str) {
            s.get_mut().write_all(t.as_bytes()).await.unwrap();
            s.get_mut().flush().await.unwrap();
        }
        if greet {
            say(s, "220 mock ready\r\n").await;
        }
        loop {
            let mut l = String::new();
            if s.read_line(&mut l).await.unwrap_or(0) == 0 {
                return false;
            }
            let l = l.trim_end().to_owned();
            log.lock().unwrap().push(l.clone());
            if l.starts_with("EHLO") {
                say(
                    s,
                    if offer_tls {
                        "250-mock\r\n250-STARTTLS\r\n250 AUTH PLAIN\r\n"
                    } else {
                        "250-mock\r\n250 AUTH PLAIN\r\n"
                    },
                )
                .await;
            } else if l == "STARTTLS" {
                say(s, "220 go ahead\r\n").await;
                return true;
            } else if l.starts_with("AUTH PLAIN ") {
                say(
                    s,
                    if l == format!("AUTH PLAIN {auth}") {
                        "235 ok\r\n"
                    } else {
                        "535 bad credentials\r\n"
                    },
                )
                .await;
            } else if l == "DATA" {
                say(s, "354 go\r\n").await;
                loop {
                    let mut d = String::new();
                    s.read_line(&mut d).await.unwrap();
                    log.lock().unwrap().push(d.trim_end().to_owned());
                    if d.trim_end() == "." {
                        break;
                    }
                }
                say(s, "250 queued\r\n").await;
            } else if l == "QUIT" {
                say(s, "221 bye\r\n").await;
                return false;
            } else {
                say(s, "250 ok\r\n").await;
            }
        }
    }
    async fn server(
        mode: &'static str,
        cfg: Option<Arc<ServerConfig>>,
        offer_tls: bool,
    ) -> (u16, Log) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let log: Log = Arc::default();
        let out = log.clone();
        let auth = super::super::github::b64(b"\0mailer\0hunter2", false);
        tokio::spawn(async move {
            let (tcp, _) = l.accept().await.unwrap();
            match mode {
                "tls" => {
                    if let Ok(t) = TlsAcceptor::from(cfg.unwrap()).accept(tcp).await {
                        handle(&mut BufReader::new(t), &log, true, false, &auth).await;
                    }
                }
                "starttls" => {
                    let mut s = BufReader::new(tcp);
                    if handle(&mut s, &log, true, offer_tls, &auth).await
                        && let Ok(t) = TlsAcceptor::from(cfg.unwrap()).accept(s.into_inner()).await
                    {
                        handle(&mut BufReader::new(t), &log, false, false, &auth).await;
                    }
                }
                _ => {
                    handle(&mut BufReader::new(tcp), &log, true, false, &auth).await;
                }
            }
        });
        (port, out)
    }
    fn input(net: Client, port: u16, security: &str, password: &str) -> Input {
        Input {
            net: Arc::new(net),
            kind: "email".into(),
            class: Class::Email,
            config: json!({"host":"127.0.0.1","port":port,"security":security,"username":"mailer","from":"crewbit@example.test","to":"owner@example.test","allow_local":true}),
            secret: Some(password.into()),
            search_path: None,
        }
    }

    #[tokio::test]
    async fn smtp_plain_local_probe_never_sends_mail_and_delivery_sends_one_fixed_message() {
        let (port, log) = server("none", None, false).await;
        let o = email(&input(Client::new(None), port, "none", "hunter2")).await;
        assert_eq!((o.status, o.error), ("connected", None));
        assert!(
            !log.lock()
                .unwrap()
                .iter()
                .any(|l| l.starts_with("MAIL FROM")),
            "probe sends no mail"
        );
        let (port, log) = server("none", None, false).await;
        deliver(&input(Client::new(None), port, "none", "hunter2"))
            .await
            .unwrap();
        let l = log.lock().unwrap().join("\n");
        assert!(
            l.contains("MAIL FROM:<crewbit@example.test>")
                && l.contains("RCPT TO:<owner@example.test>"),
            "{l}"
        );
        assert!(l.contains("Crewbit test notification requested by the workspace owner."));
        let (port, _) = server("none", None, false).await;
        let o = email(&input(Client::new(None), port, "none", "wrong")).await;
        assert_eq!(
            (o.status, o.error, o.details["authentication"].as_str()),
            ("unavailable", Some("AUTH_FAILED"), Some("rejected"))
        );
    }

    #[tokio::test]
    async fn smtp_starttls_and_implicit_tls_verify_certificates_and_never_send_credentials_in_clear()
     {
        let good = pki("127.0.0.1", false);
        let (client, _d) = client_trusting(&good.ca_pem);
        let (port, log) = server("starttls", Some(good.server.clone()), true).await;
        let o = email(&input(client, port, "starttls", "hunter2")).await;
        assert_eq!((o.status, o.error), ("connected", None), "{:?}", o.details);
        let l = log.lock().unwrap().clone();
        let at = |p: &str| l.iter().position(|x| x.starts_with(p)).unwrap();
        assert!(
            at("STARTTLS") < at("AUTH PLAIN"),
            "AUTH only after TLS: {l:?}"
        );
        // server that does not offer STARTTLS: refuse, and the password is never sent
        let (port, log) = server("starttls", Some(good.server.clone()), false).await;
        let o = email(&input(Client::new(None), port, "starttls", "hunter2")).await;
        assert_eq!(o.error, Some("STARTTLS_UNSUPPORTED"));
        assert!(!log.lock().unwrap().iter().any(|x| x.starts_with("AUTH")));
        // implicit TLS with a trusted private CA works; without that CA the certificate is rejected before AUTH
        let (client, _d) = client_trusting(&good.ca_pem);
        let (port, _) = server("tls", Some(good.server.clone()), false).await;
        assert_eq!(
            email(&input(client, port, "tls", "hunter2")).await.error,
            None
        );
        let (port, log) = server("tls", Some(good.server.clone()), false).await;
        let o = email(&input(Client::new(None), port, "tls", "hunter2")).await;
        assert_eq!(o.error, Some("TLS_CERTIFICATE_INVALID"));
        assert!(
            log.lock().unwrap().is_empty(),
            "nothing is sent over an unverified channel"
        );
        let other = pki("mail.other.example", false);
        let (client, _d) = client_trusting(&other.ca_pem);
        let (port, _) = server("tls", Some(other.server.clone()), false).await;
        assert_eq!(
            email(&input(client, port, "tls", "hunter2")).await.error,
            Some("TLS_CERTIFICATE_INVALID"),
            "host name mismatch"
        );
    }
}
