//! Request header validation (Host / Origin / Sec-Fetch-Site) and session authentication
//! for both standalone Web deployments (`--password`) and Tauri loopback gateways (`launch_token`).

use std::net::SocketAddr;
use std::sync::Arc;

use axum::http::header::{AUTHORIZATION, COOKIE, HOST, ORIGIN};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use sha2::{Digest, Sha256};
use url::Url;

use crate::http::error_json_response;

pub const AUTH_COOKIE_NAME: &str = "xtool_session";
pub const LAUNCH_TOKEN_HEADER: &str = "x-xtool-launch-token";

/// Generate `num_bytes` cryptographically secure random bytes encoded as lowercase hex.
pub fn generate_random_hex(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    getrandom::fill(&mut buf).expect("OS randomness unavailable");
    hex::encode(buf)
}

/// Constant-time comparison of two UTF-8 strings (hashed via SHA-256 to normalize length).
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ha = Sha256::digest(a.as_bytes());
    let hb = Sha256::digest(b.as_bytes());
    let mut diff = 0u8;
    for (x, y) in ha.iter().zip(hb.iter()) {
        diff |= x ^ y;
    }
    diff == 0 && a.len() == b.len()
}

/// Server authentication configuration.
#[derive(Clone, Debug)]
pub struct AuthConfig {
    /// Optional password protecting Web mode (required on non-loopback bind).
    pub password: Option<String>,
    /// Per-launch secret token used by Tauri desktop WebView to bootstrap a session.
    pub launch_token: Option<String>,
    /// Server-side session token minted per process for authenticated cookies/Bearer headers.
    pub session_secret: String,
}

impl AuthConfig {
    pub fn new(password: Option<String>, launch_token: Option<String>) -> Self {
        Self {
            password: password.filter(|p| !p.trim().is_empty()),
            launch_token: launch_token.filter(|t| !t.trim().is_empty()),
            session_secret: generate_random_hex(32),
        }
    }

    pub fn requires_auth(&self) -> bool {
        self.password.is_some() || self.launch_token.is_some()
    }

    pub fn verify_password(&self, candidate: &str) -> bool {
        self.password
            .as_deref()
            .is_some_and(|expected| constant_time_eq(expected, candidate))
    }

    pub fn verify_launch_token(&self, candidate: &str) -> bool {
        self.launch_token
            .as_deref()
            .is_some_and(|expected| constant_time_eq(expected, candidate))
    }

    pub fn is_request_authenticated(&self, headers: &HeaderMap, query_token: Option<&str>) -> bool {
        if !self.requires_auth() {
            return true;
        }
        // 1. Desktop launch token header
        if let Some(raw) = headers
            .get(LAUNCH_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
        {
            if self.verify_launch_token(raw.trim()) {
                return true;
            }
        }
        // 2. Authorization: Bearer <token>
        if let Some(auth) = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()) {
            if let Some(token) = auth
                .strip_prefix("Bearer ")
                .or_else(|| auth.strip_prefix("bearer "))
            {
                let t = token.trim();
                if constant_time_eq(&self.session_secret, t) || self.verify_launch_token(t) {
                    return true;
                }
            }
        }
        // 3. HttpOnly session cookie
        if let Some(cookie_val) = extract_cookie(headers, AUTH_COOKIE_NAME) {
            if constant_time_eq(&self.session_secret, cookie_val) {
                return true;
            }
        }
        // 4. Optional query token (for EventSource / media <audio>/<video> tags if cookies disabled)
        if let Some(qt) = query_token {
            let t = qt.trim();
            if constant_time_eq(&self.session_secret, t) || self.verify_launch_token(t) {
                return true;
            }
        }
        false
    }

    pub fn session_cookie_header(&self) -> String {
        format!(
            "{}={}; Path=/; HttpOnly; SameSite=Strict",
            AUTH_COOKIE_NAME, self.session_secret
        )
    }

    pub fn clear_cookie_header() -> String {
        format!(
            "{}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict",
            AUTH_COOKIE_NAME
        )
    }
}

fn extract_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    for value in headers.get_all(COOKIE) {
        let Ok(raw) = value.to_str() else {
            continue;
        };
        for part in raw.split(';') {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == name {
                    return Some(v.trim());
                }
            }
        }
    }
    None
}

/// Validates Host, Origin, and Sec-Fetch-Site headers against loopback CSRF / DNS rebinding.
#[derive(Clone, Debug, Default)]
pub struct RequestSecurityPolicy {
    bind_addr: Option<SocketAddr>,
    cors_allow_origins: Arc<Vec<String>>,
}

impl RequestSecurityPolicy {
    pub fn new(bind_addr: Option<SocketAddr>, cors_allow_origins: &[String]) -> Self {
        let normalized = cors_allow_origins
            .iter()
            .map(|o| o.trim().trim_end_matches('/').to_string())
            .filter(|o| !o.is_empty())
            .collect();
        Self {
            bind_addr,
            cors_allow_origins: Arc::new(normalized),
        }
    }

    pub fn is_explicit_cors_origin(&self, raw_origin: &str) -> bool {
        let trimmed = raw_origin.trim().trim_end_matches('/');
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
            return false;
        }
        self.cors_allow_origins
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(trimmed))
    }

    #[allow(clippy::result_large_err)]
    pub fn validate_request_headers(&self, headers: &HeaderMap) -> Result<(), Response> {
        let loopback_mode = self
            .bind_addr
            .map(|addr| addr.ip().is_loopback())
            .unwrap_or(true);

        if loopback_mode {
            if let Some(raw_host) = headers.get(HOST).and_then(|v| v.to_str().ok()) {
                let expected_port = self.bind_addr.map(|a| a.port()).filter(|&p| p != 0);
                if parse_loopback_host_header(raw_host, expected_port).is_none() {
                    return Err(error_json_response(
                        StatusCode::FORBIDDEN,
                        "invalid_host",
                        "Loopback endpoint only accepts matching loopback Host headers",
                    ));
                }
            }
        }

        let raw_origin = headers.get(ORIGIN).and_then(|v| v.to_str().ok());
        let origin_explicitly_allowed =
            raw_origin.is_some_and(|raw| self.is_explicit_cors_origin(raw));

        if !origin_explicitly_allowed {
            if let Some(sec_fetch_site) =
                headers.get("sec-fetch-site").and_then(|v| v.to_str().ok())
            {
                let site = sec_fetch_site.trim().to_ascii_lowercase();
                if site == "cross-site" {
                    return Err(error_json_response(
                        StatusCode::FORBIDDEN,
                        "cross_site_blocked",
                        "Cross-site requests are blocked by security policy",
                    ));
                }
            }
            if let Some(origin) = raw_origin {
                if loopback_mode && !is_loopback_origin(origin) {
                    return Err(error_json_response(
                        StatusCode::FORBIDDEN,
                        "cross_origin_blocked",
                        "Cross-origin request rejected on loopback endpoint",
                    ));
                }
            }
        }

        Ok(())
    }
}

fn parse_loopback_host_header(
    raw_host: &str,
    expected_port: Option<u16>,
) -> Option<(&'static str, u16)> {
    let trimmed = raw_host.trim().to_ascii_lowercase();
    let (host, port) = if let Some(rest) = trimmed.strip_prefix("[::1]") {
        let port = match rest {
            "" => 80,
            s if s.starts_with(':') => s[1..].parse::<u16>().ok()?,
            _ => return None,
        };
        ("[::1]", port)
    } else {
        let (h, p) = match trimmed.split_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().ok()?),
            None => (trimmed.as_str(), 80),
        };
        let canonical = match h {
            "127.0.0.1" => "127.0.0.1",
            "localhost" => "localhost",
            _ => return None,
        };
        (canonical, p)
    };
    if let Some(exp) = expected_port {
        if port != exp {
            return None;
        }
    }
    Some((host, port))
}

fn is_loopback_origin(raw_origin: &str) -> bool {
    let Ok(url) = Url::parse(raw_origin.trim()) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https" | "tauri") {
        return false;
    }
    matches!(
        url.host_str().map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("127.0.0.1" | "localhost" | "[::1]")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn loopback_policy_blocks_dns_rebinding_and_foreign_origin() {
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8092);
        let policy = RequestSecurityPolicy::new(Some(addr), &[]);

        let mut ok_headers = HeaderMap::new();
        ok_headers.insert(HOST, "127.0.0.1:8092".parse().unwrap());
        ok_headers.insert(ORIGIN, "http://127.0.0.1:8092".parse().unwrap());
        assert!(policy.validate_request_headers(&ok_headers).is_ok());

        let mut evil_host = HeaderMap::new();
        evil_host.insert(HOST, "evil.example.com:8092".parse().unwrap());
        assert!(policy.validate_request_headers(&evil_host).is_err());

        let mut evil_origin = HeaderMap::new();
        evil_origin.insert(HOST, "127.0.0.1:8092".parse().unwrap());
        evil_origin.insert(ORIGIN, "https://evil.example.com".parse().unwrap());
        assert!(policy.validate_request_headers(&evil_origin).is_err());
    }

    #[test]
    fn auth_config_checks_launch_token_and_session_cookie() {
        let auth = AuthConfig::new(None, Some("launch-secret".into()));
        let mut headers = HeaderMap::new();
        assert!(!auth.is_request_authenticated(&headers, None));

        headers.insert(LAUNCH_TOKEN_HEADER, "launch-secret".parse().unwrap());
        assert!(auth.is_request_authenticated(&headers, None));

        let mut cookie_headers = HeaderMap::new();
        cookie_headers.insert(
            COOKIE,
            format!("{}={}", AUTH_COOKIE_NAME, auth.session_secret)
                .parse()
                .unwrap(),
        );
        assert!(auth.is_request_authenticated(&cookie_headers, None));
    }
}
