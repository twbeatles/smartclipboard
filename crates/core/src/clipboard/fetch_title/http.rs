//! HTTP title fetch (Single Responsibility: redirect loop + capped read).
//!
//! The caller is responsible for pre-validating `start_url`; every
//! redirect hop is re-validated, mirroring the Python redirect loop.

use std::io::Read;

use super::constants::{
    CONNECT_TIMEOUT, FETCH_USER_AGENT, READ_TIMEOUT, TITLE_FETCH_MAX_BYTES,
    TITLE_FETCH_MAX_REDIRECTS,
};
use super::html::extract_html_title;
use super::ssrf::{resolve_redirect, validate_title_fetch_url};

#[derive(Debug, Clone)]
pub struct FetchOutcome {
    pub title: Option<String>,
    pub final_url: String,
    pub error: Option<String>,
}

fn outcome_err(_url: &str, final_url: &str, error: String) -> FetchOutcome {
    FetchOutcome {
        title: None,
        final_url: final_url.to_string(),
        error: Some(error),
    }
}

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_body(Some(READ_TIMEOUT))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

fn decode_body(bytes: &[u8], content_type: &str) -> String {
    let charset = content_type
        .split(';')
        .skip(1)
        .find_map(|part| {
            let part = part.trim();
            part.strip_prefix("charset=")
                .or_else(|| part.strip_prefix("Charset="))
                .map(|v| v.trim().trim_matches('"').to_lowercase())
        })
        .unwrap_or_default();
    if charset == "utf-8" || charset == "utf8" || charset == "ascii" || charset == "us-ascii" {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    // No usable charset label: windows-1252 superset mapping (covers the
    // latin-1 fallback `requests` applies to header-less text pages).
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        out.push(match b {
            0x80 => '€',
            0x82 => '‚',
            0x83 => 'ƒ',
            0x84 => '„',
            0x85 => '…',
            0x86 => '†',
            0x87 => '‡',
            0x88 => 'ˆ',
            0x89 => '‰',
            0x8A => 'Š',
            0x8B => '‹',
            0x8C => 'Œ',
            0x8E => 'Ž',
            0x91 => '‘',
            0x92 => '’',
            0x93 => '“',
            0x94 => '”',
            0x95 => '•',
            0x96 => '–',
            0x97 => '—',
            0x98 => '˜',
            0x99 => '™',
            0x9A => 'š',
            0x9B => '›',
            0x9C => 'œ',
            0x9E => 'ž',
            0x9F => 'Ÿ',
            _ => b as char,
        });
    }
    out
}

/// Perform the HTTP fetch. The caller is responsible for pre-validating
/// `start_url`; every redirect hop is re-validated here, mirroring the
/// Python redirect loop.
pub fn fetch_http_title(start_url: &str) -> FetchOutcome {
    fetch_http_title_validated(start_url, validate_title_fetch_url)
}

/// Same as fetch_http_title but with an injectable SSRF validator.
/// Production paths always pass validate_title_fetch_url; the parameter
/// exists so tests can exercise redirect and parsing logic against
/// loopback servers that the real validator (correctly) rejects.
pub fn fetch_http_title_validated(
    start_url: &str,
    validate: fn(&str) -> Result<(), String>,
) -> FetchOutcome {
    let agent = agent();
    let mut current_url = start_url.to_string();
    for _ in 0..=TITLE_FETCH_MAX_REDIRECTS {
        if let Err(reason) = validate(&current_url) {
            tracing::info!("Title fetch blocked for {}: {}", current_url, reason);
            return outcome_err(start_url, &current_url, reason);
        }
        let response = match agent
            .get(&current_url)
            .header("User-Agent", FETCH_USER_AGENT)
            .call()
        {
            Ok(resp) => resp,
            Err(ureq::Error::StatusCode(code)) => {
                return outcome_err(start_url, &current_url, format!("http status {}", code));
            }
            Err(e) => {
                return outcome_err(start_url, &current_url, e.to_string());
            }
        };

        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            match resolve_redirect(&current_url, &location) {
                Ok(next) => {
                    current_url = next;
                    continue;
                }
                Err(reason) => return outcome_err(start_url, &current_url, reason),
            }
        }
        if !(200..300).contains(&status) {
            return outcome_err(start_url, &current_url, format!("http status {}", status));
        }

        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();
        if !content_type.is_empty() && !content_type.contains("html") {
            return outcome_err(
                start_url,
                &current_url,
                format!("unsupported content type: {}", content_type),
            );
        }
        let mut limited = response
            .into_body()
            .into_reader()
            .take(TITLE_FETCH_MAX_BYTES as u64);
        let mut buf = Vec::with_capacity(65536);
        if let Err(e) = limited.read_to_end(&mut buf) {
            return outcome_err(start_url, &current_url, e.to_string());
        }
        let html = decode_body(&buf, &content_type);
        return FetchOutcome {
            title: extract_html_title(&html),
            final_url: current_url,
            error: None,
        };
    }
    outcome_err(start_url, &current_url, "too many redirects".to_string())
}

/// Validate, then fetch. Error strings match the Python contract
/// (`blocked ...` prefix marks policy blocks for UI messaging).
pub fn fetch_title_for_url(url: &str) -> FetchOutcome {
    if let Err(reason) = validate_title_fetch_url(url) {
        return outcome_err(url, url, reason);
    }
    fetch_http_title(url)
}
