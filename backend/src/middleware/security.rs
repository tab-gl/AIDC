//! Security headers, client-IP resolution and request logging helpers.

use std::net::{IpAddr, SocketAddr};

use axum::extract::ConnectInfo;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;

/// Resolve the client IP for rate limiting and audit metadata.
///
/// `X-Forwarded-For` is honored only behind a trusted proxy (`AIDC_TRUST_PROXY`),
/// so a direct client cannot spoof its way into a fresh rate-limit budget.
pub fn client_ip(
    headers: &HeaderMap,
    connect_info: Option<SocketAddr>,
    trust_proxy: bool,
) -> String {
    if trust_proxy {
        if let Some(forwarded) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(first) = forwarded.split(',').next() {
                let candidate = first.trim();
                if !candidate.is_empty() && candidate.len() <= 64 {
                    return candidate.to_string();
                }
            }
        }
    }
    match connect_info {
        Some(addr) => addr.ip().to_string(),
        None => "unknown".to_string(),
    }
}

/// Conservative response hardening for an API that only ever serves JSON and
/// browser redirects. Static assets and the SPA shell are served by the frontend
/// host, which owns its own document CSP.
pub async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert("cache-control", HeaderValue::from_static("no-store"));
    response
}

/// True when a string is a syntactically valid IP literal (used for probe targets).
pub fn parse_ip(value: &str) -> Option<IpAddr> {
    value.trim().parse().ok()
}

pub fn connect_info(request: &Request) -> Option<SocketAddr> {
    request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| *addr)
}
