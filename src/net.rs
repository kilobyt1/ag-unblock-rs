// SPDX-License-Identifier: GPL-3.0-only

use std::fmt::Write as FmtWrite;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use regex::bytes::RegexBuilder;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use rustls_pki_types::ServerName;
use x509_parser::prelude::parse_x509_certificate;

use crate::i18n::tr;

pub const GATE_HOSTS: &[&str] = &[
    "daily-cloudcode-pa.googleapis.com",
    "cloudcode-pa.googleapis.com",
    "aicode.googleapis.com",
];
pub const AUTH_HOST: &str = "oauth2.googleapis.com";

const MAX_SMALL_RESPONSE: u64 = 64 * 1024;
const MAX_HTML_RESPONSE: u64 = 2 * 1024 * 1024;

pub fn resolve_v4(host: &str) -> Vec<Ipv4Addr> {
    let Ok(addrs) = (host, 443).to_socket_addrs() else {
        return Vec::new();
    };
    let mut ips = Vec::new();
    for a in addrs {
        if let SocketAddr::V4(v4) = a {
            if !ips.contains(v4.ip()) {
                ips.push(*v4.ip());
            }
        }
    }
    ips
}

fn resolve_v6(host: &str) -> Vec<Ipv6Addr> {
    let Ok(addrs) = (host, 443).to_socket_addrs() else {
        return Vec::new();
    };
    let mut ips = Vec::new();
    for a in addrs {
        if let SocketAddr::V6(v6) = a {
            if !ips.contains(v6.ip()) {
                ips.push(*v6.ip());
            }
        }
    }
    ips
}

pub fn is_direct_google_ip(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    matches!(
        (a, b),
        (172, 217)
            | (172, 253)
            | (142, 250)
            | (142, 251)
            | (216, 58)
            | (216, 239)
            | (74, 125)
            | (64, 233)
            | (108, 177)
            | (209, 85)
    )
}

pub fn is_blocked_country(c: &str) -> bool {
    matches!(
        c.trim().to_uppercase().as_str(),
        "RU" | "BY"
            | "CN"
            | "IR"
            | "KP"
            | "SY"
            | "CU"
            | "ZZ"
            | "RUSSIA"
            | "BELARUS"
            | "CHINA"
            | "IRAN"
            | "NORTH KOREA"
            | "SYRIA"
            | "CUBA"
            | "UNKNOWN REGION"
    )
}

fn tls_config() -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    Arc::new(ClientConfig::builder().with_root_certificates(roots).with_no_client_auth())
}

fn connect_tls_ip(
    host: &str,
    ip: IpAddr,
    timeout_secs: u64,
    cfg: Arc<ClientConfig>,
) -> Result<StreamOwned<ClientConnection, TcpStream>, String> {
    let addr = SocketAddr::new(ip, 443);
    let mut tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(timeout_secs))
        .map_err(|e| format!("TCP: {e}"))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
    let sni = ServerName::try_from(host.to_string()).map_err(|e| format!("SNI: {e}"))?;
    let mut conn = ClientConnection::new(cfg, sni).map_err(|e| format!("TLS init: {e}"))?;
    while conn.is_handshaking() {
        conn.complete_io(&mut tcp).map_err(|e| format!("TLS handshake: {e}"))?;
    }
    Ok(StreamOwned::new(conn, tcp))
}

fn connect_tls(
    host: &str,
    ip: Ipv4Addr,
    cfg: Arc<ClientConfig>,
) -> Result<StreamOwned<ClientConnection, TcpStream>, String> {
    connect_tls_ip(host, IpAddr::V4(ip), 8, cfg)
}

fn read_limited<R: Read>(reader: &mut R, limit: u64) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut limited = reader.take(limit);
    if let Err(e) = limited.read_to_end(&mut buf) {
        if buf.is_empty() {
            return Err(format!("read: {e}"));
        }
    }
    Ok(buf)
}

fn https_get(
    host: &str,
    ip: IpAddr,
    path: &str,
    extra_headers: &str,
    max_bytes: u64,
    cfg: Arc<ClientConfig>,
) -> Result<String, String> {
    let mut stream = connect_tls_ip(host, ip, 5, cfg)?;
    let req = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host}\r\n\
         User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/130.0.0.0 Safari/537.36\r\n\
         Accept-Language: en-US,en;q=0.9\r\n\
         Accept-Encoding: identity\r\n\
         {extra_headers}\
         Connection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).map_err(|e| format!("write: {e}"))?;
    stream.flush().map_err(|e| format!("flush: {e}"))?;
    let buf = read_limited(&mut stream, max_bytes)?;
    let raw = String::from_utf8_lossy(&buf);
    Ok(raw.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_else(|| raw.into_owned()))
}

struct CfTrace {
    ip: String,
    loc: String,
    colo: String,
}

fn cf_trace(ipv6: bool, cfg: Arc<ClientConfig>) -> Option<CfTrace> {
    let ip: IpAddr = if ipv6 {
        IpAddr::V6(*resolve_v6("www.cloudflare.com").first()?)
    } else {
        IpAddr::V4(*resolve_v4("www.cloudflare.com").first()?)
    };
    let body = https_get("www.cloudflare.com", ip, "/cdn-cgi/trace", "", MAX_SMALL_RESPONSE, cfg).ok()?;
    let (mut out_ip, mut loc, mut colo) = (String::new(), String::new(), String::new());
    for line in body.lines() {
        if let Some(v) = line.strip_prefix("ip=") {
            out_ip = v.trim().into();
        } else if let Some(v) = line.strip_prefix("loc=") {
            loc = v.trim().into();
        } else if let Some(v) = line.strip_prefix("colo=") {
            colo = v.trim().into();
        }
    }
    if out_ip.is_empty() { None } else { Some(CfTrace { ip: out_ip, loc, colo }) }
}

fn google_geo_country(cfg: Arc<ClientConfig>) -> Option<String> {
    if let Some(&ip) = resolve_v4("policies.google.com").first() {
        if let Ok(html) = https_get(
            "policies.google.com",
            IpAddr::V4(ip),
            "/terms?hl=en",
            "",
            MAX_HTML_RESPONSE,
            cfg.clone(),
        ) {
            let re = RegexBuilder::new(r"Country version:</a>\s*([^<\n]+)")
                .unicode(false)
                .build()
                .ok()?;
            if let Some(caps) = re.captures(html.as_bytes()) {
                let s = String::from_utf8_lossy(caps.get(1)?.as_bytes()).trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
    }
    if let Some(&ip) = resolve_v4("www.youtube.com").first() {
        if let Ok(html) = https_get(
            "www.youtube.com",
            IpAddr::V4(ip),
            "/?hl=en",
            "Cookie: SOCS=CAI\r\n",
            MAX_HTML_RESPONSE,
            cfg,
        ) {
            let re = RegexBuilder::new(r#""countryCode":"([A-Z]{2})""#)
                .unicode(false)
                .build()
                .ok()?;
            if let Some(caps) = re.captures(html.as_bytes()) {
                return Some(String::from_utf8_lossy(caps.get(1)?.as_bytes()).into_owned());
            }
        }
    }
    None
}

fn cert_info(host: &str, ip: Ipv4Addr, cfg: Arc<ClientConfig>) -> String {
    match connect_tls(host, ip, cfg) {
        Err(e) => format!("{}: {e}", tr("ошибка TLS", "TLS error")),
        Ok(stream) => {
            let Some(certs) = stream.conn.peer_certificates() else {
                return tr("ошибка TLS: нет сертификата", "TLS error: no certificate").into();
            };
            let Some(leaf) = certs.first() else {
                return tr("ошибка TLS: пустая цепочка", "TLS error: empty chain").into();
            };
            match parse_x509_certificate(leaf.as_ref()) {
                Ok((_, x509)) => format!("{} / {}", x509.issuer(), x509.subject()),
                Err(e) => format!("{}: {e}", tr("ошибка X509", "X509 error")),
            }
        }
    }
}

fn probe_gate(host: &str, ip: Ipv4Addr, cfg: Arc<ClientConfig>) -> Result<String, String> {
    let mut stream = connect_tls(host, ip, cfg)?;
    let body = r#"{"metadata":{"pluginType":"ANTIGRAVITY","ideType":"IDE"}}"#;
    let req = format!(
        "POST /v1internal:loadCodeAssist HTTP/1.1\r\n\
         Host: {host}\r\n\
         Authorization: Bearer probe\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes()).map_err(|e| format!("write: {e}"))?;
    stream.flush().map_err(|e| format!("flush: {e}"))?;
    let buf = read_limited(&mut stream, MAX_SMALL_RESPONSE)?;
    let raw = String::from_utf8_lossy(&buf);
    Ok(raw.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_else(|| raw.into_owned()))
}

fn is_timeout_like(msg: &str) -> bool {
    let lower = msg.to_lowercase();
    lower.contains("10060")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("os error 35")
        || lower.contains("temporarily unavailable")
}

pub fn run_verify_output() -> (bool, String) {
    let mut out = String::new();
    let mut ok = true;
    let mut daily_ip: Option<Ipv4Addr> = None;
    let cfg = tls_config();
    let _ = writeln!(out, "{}", tr("=== DNS-подмена + TLS ===", "=== DNS + TLS ==="));
    for &h in GATE_HOSTS.iter().chain(std::iter::once(&AUTH_HOST)) {
        let ips = resolve_v4(h);
        let Some(&ip) = ips.first() else {
            let _ = writeln!(out, "  {h}: {}", tr("НЕ РАЗРЕШАЕТСЯ", "UNRESOLVED"));
            ok = false;
            continue;
        };
        if h == "daily-cloudcode-pa.googleapis.com" {
            daily_ip = Some(ip);
        }
        if ip.is_loopback() {
            let _ = writeln!(
                out,
                "  {h}\n      {ip}\n      {}",
                tr(
                    "ВНИМАНИЕ: локальный редирект (остатки AG Unlocker / NRPT / hosts)",
                    "WARNING: loopback redirect (leftover proxy / NRPT / hosts entry)"
                )
            );
            ok = false;
            continue;
        }
        let info = cert_info(h, ip, cfg.clone());
        let _ = writeln!(out, "  {h}\n      {ip}\n      {}: {info}", tr("сертификат", "certificate"));
        if !info.contains("Google") {
            let _ = writeln!(out, "      {}", tr("ВНИМАНИЕ: сертификат не Google", "WARNING: non-Google certificate"));
            if is_timeout_like(&info) {
                let _ = writeln!(
                    out,
                    "      {}",
                    tr(
                        "ПОДСКАЗКА: таймаут TLS handshake — проверьте TUN/MTU (в Happ: Sing-box вместо Xray TUN), WARP endpoint (не DME) или DPI/файрвол",
                        "HINT: TLS handshake timed out — check VPN TUN/MTU (in Happ: use Sing-box instead of Xray TUN), WARP endpoint, or DPI/firewall"
                    )
                );
            }
            ok = false;
        }
    }

    let _ = writeln!(
        out,
        "\n{}",
        tr("=== Внешний IP и геолокация Google ===", "=== External IP & Google Geolocation ===")
    );
    let cf4 = cf_trace(false, cfg.clone());
    let cf6 = cf_trace(true, cfg.clone());
    let loc4 = cf4.as_ref().map(|c| c.loc.as_str()).unwrap_or("");
    let loc6 = cf6.as_ref().map(|c| c.loc.as_str()).unwrap_or("");
    let colo4 = cf4.as_ref().map(|c| c.colo.as_str()).unwrap_or("");
    match &cf4 {
        Some(c) => { let _ = writeln!(out, "  IPv4 (Cloudflare): {}  loc={}  colo={}", c.ip, c.loc, c.colo); }
        None => { let _ = writeln!(out, "  IPv4 (Cloudflare): {}", tr("недоступен", "unavailable")); }
    }
    match &cf6 {
        Some(c) => { let _ = writeln!(out, "  IPv6 (Cloudflare): {}  loc={}  colo={}", c.ip, c.loc, c.colo); }
        None => { let _ = writeln!(out, "  IPv6 (Cloudflare): {}", tr("нет / не используется", "none / not used")); }
    }

    let g_country = google_geo_country(cfg.clone());
    match &g_country {
        Some(c) => { let _ = writeln!(out, "  {}: {c}", tr("Геолокация Google", "Google Geolocation")); }
        None => {
            let _ = writeln!(
                out,
                "  {}: {}",
                tr("Геолокация Google", "Google Geolocation"),
                tr("не удалось определить", "failed to detect")
            );
        }
    }

    if colo4.eq_ignore_ascii_case("DME") {
        let _ = writeln!(
            out,
            "  {}",
            tr(
                "ПОДСКАЗКА: Cloudflare WARP подключён к московскому узлу (colo=DME) — там часто режется трафик/прокси, смените Endpoint на зарубежный (AMS/ARN/WAW/FRA)",
                "HINT: Cloudflare WARP is routed via Moscow node (colo=DME) — traffic/proxies are often filtered there, switch Endpoint to a foreign node (AMS/ARN/WAW/FRA)"
            )
        );
    }

    if let Some(ip) = daily_ip {
        if is_direct_google_ip(ip) && is_blocked_country(loc4) {
            let _ = writeln!(
                out,
                "  {} {loc4}",
                tr(
                    "ВНИМАНИЕ: нет ни VPN, ни DNS-подмены — трафик идёт напрямую из",
                    "WARNING: neither VPN nor DNS proxy active — traffic goes directly from"
                )
            );
            ok = false;
        }
    }
    if !loc4.is_empty() && !is_blocked_country(loc4) && is_blocked_country(loc6) {
        let _ = writeln!(
            out,
            "  {} ({loc6})",
            tr("ВНИМАНИЕ: утечка IPv6 мимо VPN", "WARNING: IPv6 leak outside VPN")
        );
        ok = false;
    }
    if let Some(gc) = &g_country {
        if is_blocked_country(gc) && !loc4.is_empty() && !is_blocked_country(loc4) {
            let _ = writeln!(
                out,
                "  {} ({gc}) {}",
                tr(
                    "ВНИМАНИЕ: Google считает ваш VPN-сервер заблокированным регионом",
                    "WARNING: Google classifies your VPN IP as a restricted region"
                ),
                tr(
                    "— смените сервер/локацию или используйте DNS-подмену",
                    "— switch VPN server/location or use DNS proxy"
                )
            );
            ok = false;
        }
    }

    let _ = writeln!(
        out,
        "\n{}",
        tr(
            "=== Ответ сервера (401 = запрос дошёл до Google) ===",
            "=== Server response (401 = request reached Google) ==="
        )
    );
    let h = "daily-cloudcode-pa.googleapis.com";
    if let Some(ip) = daily_ip.filter(|ip| !ip.is_loopback()) {
        match probe_gate(h, ip, cfg) {
            Ok(resp) => {
                let preview: String = resp.chars().take(220).collect();
                let _ = writeln!(out, "  {h}: {preview}");
                if !resp.contains("UNAUTHENTICATED") && !resp.contains("\"code\": 401") {
                    let _ = writeln!(out, "      {}", tr("ВНИМАНИЕ: не 401", "WARNING: expected 401"));
                    ok = false;
                }
            }
            Err(e) => {
                let _ = writeln!(out, "  {h}: {}: {e}", tr("ошибка запроса", "request error"));
                ok = false;
            }
        }
    }
    let _ = writeln!(
        out,
        "\n{}: {}",
        tr("Итог", "Summary"),
        if ok { tr("ОК", "OK") } else { tr("есть проблемы", "issues detected") }
    );
    (ok, out)
}

pub fn cmd_verify() -> ExitCode {
    let (ok, out) = run_verify_output();
    print!("{out}");
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_ip_detection() {
        assert!(is_direct_google_ip(Ipv4Addr::new(172, 217, 119, 4)));
        assert!(is_direct_google_ip(Ipv4Addr::new(142, 251, 127, 95)));
        assert!(is_direct_google_ip(Ipv4Addr::new(64, 233, 165, 95)));
        assert!(is_direct_google_ip(Ipv4Addr::new(74, 125, 131, 95)));
        assert!(!is_direct_google_ip(Ipv4Addr::new(37, 221, 93, 128)));
        assert!(!is_direct_google_ip(Ipv4Addr::new(1, 1, 1, 1)));
    }

    #[test]
    fn blocked_country_detection() {
        assert!(is_blocked_country("RU"));
        assert!(is_blocked_country("Russia"));
        assert!(is_blocked_country("by"));
        assert!(is_blocked_country("CN"));
        assert!(is_blocked_country("Iran"));
        assert!(!is_blocked_country("DE"));
        assert!(!is_blocked_country("United States"));
    }

    #[test]
    fn timeout_detection_includes_macos_eagain() {
        assert!(is_timeout_like("TLS handshake: Resource temporarily unavailable (os error 35)"));
        assert!(is_timeout_like("os error 10060"));
        assert!(is_timeout_like("TCP: connection timed out"));
        assert!(!is_timeout_like("unexpected end of file"));
    }

    #[test]
    fn read_limited_caps_size() {
        let big = vec![b'x'; 200];
        let mut cursor = std::io::Cursor::new(big);
        let got = read_limited(&mut cursor, 64).unwrap();
        assert_eq!(got.len(), 64);
    }
}
