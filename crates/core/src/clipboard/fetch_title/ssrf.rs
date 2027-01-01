//! SSRF preflight (Single Responsibility: scheme/host/DNS scoping).
//!
//! Only http/https, known non-metadata host, and every resolved address
//! must be globally routable. Python documents DNS rebinding between check
//! and use as residual risk; the same caveat applies here.

use std::net::{SocketAddr, ToSocketAddrs};

use super::constants::BLOCKED_TITLE_HOSTS;
use super::extract::normalize_extracted_url;

/// Global-routability check mirroring Python ipaddress.is_global,
/// using only long-stable octets/segments accessors.
fn is_globally_routable(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            if o == [0, 0, 0, 0] {
                return false;
            }
            if o[0] == 127 {
                return false;
            }
            if o[0] == 10 {
                return false;
            }
            if o[0] == 172 && (16..32).contains(&o[1]) {
                return false;
            }
            if o[0] == 192 && o[1] == 168 {
                return false;
            }
            if o[0] == 169 && o[1] == 254 {
                return false;
            }
            if o[0] >= 224 {
                return false;
            }
            if o == [255, 255, 255, 255] {
                return false;
            }
            if o[0] == 192 && o[1] == 0 && o[2] == 2 {
                return false;
            }
            if o[0] == 198 && o[1] == 51 && o[2] == 100 {
                return false;
            }
            if o[0] == 203 && o[1] == 0 && o[2] == 113 {
                return false;
            }
            if o[0] == 192 && o[1] == 0 && o[2] == 0 {
                return false;
            }
            if o[0] == 198 && (18..20).contains(&o[1]) {
                return false;
            }
            if o[0] == 192 && o[1] == 88 && o[2] == 99 {
                return false;
            }
            if o[0] == 100 && (64..128).contains(&o[1]) {
                return false;
            }
            true
        }
        std::net::IpAddr::V6(v6) => {
            let s = v6.segments();
            if s == [0, 0, 0, 0, 0, 0, 0, 0] {
                return false;
            }
            if s == [0, 0, 0, 0, 0, 0, 0, 1] {
                return false;
            }
            if s[0] & 0xffc0 == 0xfe80 {
                return false;
            }
            if s[0] & 0xfe00 == 0xfc00 {
                return false;
            }
            if s[0] & 0xff00 == 0xff00 {
                return false;
            }
            if s[0] == 0x2001 && s[1] == 0x0db8 {
                return false;
            }
            if s[0] == 0x0064 && s[1] == 0xff9b {
                return false;
            }
            true
        }
    }
}

/// SSRF preflight: only http/https, known non-metadata host, and every
/// resolved address must be globally routable. `Ok(())` means safe.
pub fn validate_title_fetch_url(url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url).map_err(|_| "invalid url".to_string())?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err("invalid scheme".to_string());
    }
    let hostname = parsed.host_str().unwrap_or("").trim().to_lowercase();
    if hostname.is_empty() {
        return Err("missing hostname".to_string());
    }
    // `Url` already strips a trailing dot; check both forms for parity.
    let bare = hostname.strip_suffix('.').unwrap_or(&hostname);
    if BLOCKED_TITLE_HOSTS.contains(&bare) || BLOCKED_TITLE_HOSTS.contains(&hostname.as_str()) {
        return Err(format!("blocked metadata hostname: {}", bare));
    }
    let port = parsed
        .port_or_known_default()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    // Literal IPs resolve without DNS; names go through the system resolver.
    // Python documents DNS rebinding between check and use as residual risk;
    // the same caveat applies here.
    let addrs: Vec<SocketAddr> = (bare, port)
        .to_socket_addrs()
        .map_err(|e| format!("dns resolution failed: {}", e))?
        .collect();
    if addrs.is_empty() {
        return Err("dns resolution returned no addresses".to_string());
    }
    for addr in &addrs {
        if !is_globally_routable(addr.ip()) {
            return Err(format!("blocked non-global address: {}", addr.ip()));
        }
    }
    Ok(())
}

pub fn is_blocked_title_fetch_reason(reason: &str) -> bool {
    reason.starts_with("blocked")
}

/// Resolve a `Location` value against the current request URL (RFC 3986 join).
pub fn resolve_redirect(current_url: &str, location: &str) -> Result<String, String> {
    let location = location.trim();
    if location.is_empty() {
        return Err("redirect missing location".to_string());
    }
    let base = url::Url::parse(current_url).map_err(|_| "invalid url".to_string())?;
    let joined = base
        .join(location)
        .map_err(|_| "redirect missing location".to_string())?;
    Ok(normalize_extracted_url(joined.as_str()))
}
