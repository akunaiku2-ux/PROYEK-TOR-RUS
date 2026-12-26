//! Proxy probe (BAB 12.1).
//!
//! Opens a tunnel through a SOCKS5 or HTTP CONNECT proxy to a target and reports the round-trip
//! time, or a classified error. The proxy's credentials are used for the handshake only. They
//! never appear in a report or an error. SOCKS5 always sends the target as a name, so the proxy
//! resolves it (`socks5h`, remote DNS).

use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use torrent_http::Proxy;
use torrent_http::transport::{Auth, Net, proxy_authorization};

/// Largest HTTP response head the probe reads from a proxy.
const MAX_HTTP_HEAD: usize = 8 * 1024;
const SOCKS_VERSION: u8 = 5;

/// Why a probe failed. The names are stable for logs and the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeError {
    /// The proxy rejected the credentials, or it needs them and none were given.
    AuthFailed,
    /// No complete answer within the time limit.
    Timeout,
    /// The proxy could not reach the target, usually because it could not resolve the name.
    DnsFailed,
    /// The proxy could not be reached, or it refused the tunnel.
    Refused,
    /// The proxy answered with something that is not the expected protocol.
    Protocol,
    /// The target name does not fit the SOCKS5 request (longer than 255 bytes).
    InvalidTarget,
}

impl ProbeError {
    /// Stable name, for logs and the UI.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AuthFailed => "auth_failed",
            Self::Timeout => "timeout",
            Self::DnsFailed => "dns_failed",
            Self::Refused => "refused",
            Self::Protocol => "protocol",
            Self::InvalidTarget => "invalid_target",
        }
    }
}

/// A successful probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeReport {
    /// Time from the first byte sent to the tunnel being open, in milliseconds.
    pub rtt_ms: u64,
}

/// Maps a SOCKS5 `REP` code (RFC 1928 section 6) to an error. `0x00` means success.
pub fn socks5_reply_error(rep: u8) -> Option<ProbeError> {
    match rep {
        0x00 => None,
        // Host unreachable: in practice a name the proxy could not resolve.
        0x04 => Some(ProbeError::DnsFailed),
        0x06 => Some(ProbeError::Timeout),
        0x01 | 0x02 | 0x03 | 0x05 | 0x07 | 0x08 => Some(ProbeError::Refused),
        _ => Some(ProbeError::Protocol),
    }
}

/// Opens a tunnel to `target_host:target_port` through `proxy` and reports the round trip.
/// `limit` covers the whole handshake.
pub async fn probe(
    proxy: &Proxy,
    target_host: &str,
    target_port: u16,
    limit: Duration,
) -> Result<ProbeReport, ProbeError> {
    let started = Instant::now();
    let handshake = async {
        match proxy {
            Proxy::Socks5 { host, port, auth } => {
                socks5(host, *port, auth.as_ref(), target_host, target_port).await
            }
            Proxy::Http { host, port, .. } => {
                http_connect(host, *port, proxy, target_host, target_port).await
            }
        }
    };
    match tokio::time::timeout(limit, handshake).await {
        Err(_) => Err(ProbeError::Timeout),
        Ok(result) => {
            result?;
            let rtt_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            Ok(ProbeReport { rtt_ms })
        }
    }
}

async fn dial(host: &str, port: u16) -> Result<TcpStream, ProbeError> {
    TcpStream::connect((host, port))
        .await
        .map_err(|_| ProbeError::Refused)
}

/// Any read or write failure after the connection is open counts as a protocol failure. A
/// stalled proxy is caught by the overall time limit instead.
fn io_err(_: std::io::Error) -> ProbeError {
    ProbeError::Protocol
}

async fn socks5(
    host: &str,
    port: u16,
    auth: Option<&Auth>,
    target_host: &str,
    target_port: u16,
) -> Result<(), ProbeError> {
    let mut stream = dial(host, port).await?;

    // Offer "no authentication", plus "username/password" when credentials were given.
    if auth.is_some() {
        stream
            .write_all(&[SOCKS_VERSION, 2, 0x00, 0x02])
            .await
            .map_err(io_err)?;
    } else {
        stream
            .write_all(&[SOCKS_VERSION, 1, 0x00])
            .await
            .map_err(io_err)?;
    }
    let mut method = [0u8; 2];
    stream.read_exact(&mut method).await.map_err(io_err)?;
    if method[0] != SOCKS_VERSION {
        return Err(ProbeError::Protocol);
    }
    match method[1] {
        0x00 => {}
        0x02 => socks5_login(&mut stream, auth.ok_or(ProbeError::AuthFailed)?).await?,
        0xFF => return Err(ProbeError::AuthFailed),
        _ => return Err(ProbeError::Protocol),
    }

    // CONNECT with the target as a domain name (RFC 1928 ATYP 0x03).
    let name = target_host.as_bytes();
    let name_len = u8::try_from(name.len()).map_err(|_| ProbeError::InvalidTarget)?;
    let mut request = vec![SOCKS_VERSION, 0x01, 0x00, 0x03, name_len];
    request.extend_from_slice(name);
    request.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&request).await.map_err(io_err)?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await.map_err(io_err)?;
    if head[0] != SOCKS_VERSION {
        return Err(ProbeError::Protocol);
    }
    if let Some(error) = socks5_reply_error(head[1]) {
        return Err(error);
    }
    // Drain the bound address and port so the reply is fully consumed.
    let rest = match head[3] {
        0x01 => 4 + 2,
        0x04 => 16 + 2,
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await.map_err(io_err)?;
            usize::from(len[0]) + 2
        }
        _ => return Err(ProbeError::Protocol),
    };
    let mut bound = vec![0u8; rest];
    stream.read_exact(&mut bound).await.map_err(io_err)?;
    Ok(())
}

/// Username and password sub-negotiation (RFC 1929).
async fn socks5_login(stream: &mut TcpStream, auth: &Auth) -> Result<(), ProbeError> {
    let user = auth.username.as_bytes();
    let pass = auth.password.as_bytes();
    let user_len = u8::try_from(user.len()).map_err(|_| ProbeError::AuthFailed)?;
    let pass_len = u8::try_from(pass.len()).map_err(|_| ProbeError::AuthFailed)?;
    let mut msg = vec![0x01, user_len];
    msg.extend_from_slice(user);
    msg.push(pass_len);
    msg.extend_from_slice(pass);
    stream.write_all(&msg).await.map_err(io_err)?;

    let mut reply = [0u8; 2];
    stream.read_exact(&mut reply).await.map_err(io_err)?;
    if reply[1] == 0 {
        Ok(())
    } else {
        Err(ProbeError::AuthFailed)
    }
}

async fn http_connect(
    host: &str,
    port: u16,
    proxy: &Proxy,
    target_host: &str,
    target_port: u16,
) -> Result<(), ProbeError> {
    let mut stream = dial(host, port).await?;
    let authority = format!("{target_host}:{target_port}");
    let net = Net {
        proxy: Some(proxy.clone()),
        ..Net::default()
    };
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some(token) = proxy_authorization(&net) {
        request.push_str(&format!("Proxy-Authorization: {token}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await.map_err(io_err)?;

    // Read the response head one byte at a time, so nothing past it is consumed.
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= MAX_HTTP_HEAD {
            return Err(ProbeError::Protocol);
        }
        if stream.read(&mut byte).await.map_err(io_err)? == 0 {
            return Err(ProbeError::Protocol);
        }
        head.push(byte[0]);
    }
    let status: u16 = std::str::from_utf8(&head)
        .ok()
        .and_then(|text| text.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or(ProbeError::Protocol)?;
    match status {
        200 => Ok(()),
        407 => Err(ProbeError::AuthFailed),
        _ => Err(ProbeError::Refused),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socks5_success_reply_has_no_error() {
        assert_eq!(socks5_reply_error(0x00), None);
    }

    #[test]
    fn socks5_reply_codes_map_to_probe_errors() {
        assert_eq!(socks5_reply_error(0x04), Some(ProbeError::DnsFailed));
        assert_eq!(socks5_reply_error(0x05), Some(ProbeError::Refused));
        assert_eq!(socks5_reply_error(0x06), Some(ProbeError::Timeout));
        assert_eq!(socks5_reply_error(0x7F), Some(ProbeError::Protocol));
    }

    #[test]
    fn error_names_are_stable() {
        assert_eq!(ProbeError::AuthFailed.as_str(), "auth_failed");
        assert_eq!(ProbeError::DnsFailed.as_str(), "dns_failed");
    }
}
