//! CSRF protection for cookie-authenticated mutations.
//!
//! The console uses the double-submit pattern the frontend already implements: a
//! `aidc_csrf` cookie (readable by same-origin JavaScript) must be echoed in the
//! `X-CSRF-Token` header on every state-changing request. For `/api` routes the
//! token is additionally bound to the server-side session record, so a forged
//! cookie alone is never enough.

use axum::http::{HeaderMap, HeaderName, HeaderValue};
use subtle::ConstantTimeEq;

pub const CSRF_HEADER: &str = "x-csrf-token";

/// Extract a cookie value from a `Cookie` header collection.
pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    for value in headers.get_all(axum::http::header::COOKIE) {
        let Ok(raw) = value.to_str() else { continue };
        for pair in raw.split(';') {
            let pair = pair.trim();
            if let Some((key, val)) = pair.split_once('=') {
                if key.trim() == name {
                    return Some(val.trim().to_string());
                }
            }
        }
    }
    None
}

/// Constant-time string comparison that does not leak the match position.
pub fn tokens_equal(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

/// Verify the double-submit pair. `bound_csrf` is the server-side session token
/// when one applies (API routes); pass `None` for endpoints that must work without
/// a live session (logout).
pub fn verify_double_submit(
    headers: &HeaderMap,
    cookie_name: &str,
    bound_csrf: Option<&str>,
) -> bool {
    let Some(cookie) = cookie_value(headers, cookie_name) else {
        return false;
    };
    let Some(header) = headers.get(CSRF_HEADER).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    if !tokens_equal(header, &cookie) {
        return false;
    }
    match bound_csrf {
        Some(bound) => tokens_equal(header, bound),
        None => true,
    }
}

/// The `Origin` header (when a browser sends one) must match an allowed origin.
/// Requests without an `Origin` (same-origin GET navigation, curl, server-to-server)
/// pass this check and rely on the CSRF token instead.
pub fn origin_allowed(headers: &HeaderMap, allowed: &[String]) -> bool {
    let Some(origin) = headers.get(axum::http::header::ORIGIN) else {
        return true;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    allowed.iter().any(|a| a == origin)
}

/// Build a `Set-Cookie` header value.
pub fn cookie_header(
    name: &str,
    value: &str,
    path: &str,
    max_age_secs: Option<i64>,
    http_only: bool,
    secure: bool,
    same_site_lax: bool,
) -> HeaderValue {
    let mut parts = vec![format!("{name}={value}"), format!("Path={path}")];
    if let Some(age) = max_age_secs {
        parts.push(format!("Max-Age={age}"));
    }
    if http_only {
        parts.push("HttpOnly".to_string());
    }
    if secure {
        parts.push("Secure".to_string());
    }
    parts.push(if same_site_lax {
        "SameSite=Lax".to_string()
    } else {
        "SameSite=Strict".to_string()
    });
    HeaderValue::from_str(&parts.join("; ")).expect("cookie header is ASCII")
}

/// Header name used when appending cookies to a response.
pub const SET_COOKIE: HeaderName = HeaderName::from_static("set-cookie");

#[cfg(test)]
mod tests {
    use super::*;

    fn headers_with(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    #[test]
    fn cookie_parsing_handles_multiple_cookies() {
        let h = headers_with(&[("cookie", "a=1; aidc_csrf=tok-1; b=2")]);
        assert_eq!(cookie_value(&h, "aidc_csrf").as_deref(), Some("tok-1"));
        assert_eq!(cookie_value(&h, "missing"), None);
    }

    #[test]
    fn double_submit_requires_header_cookie_and_binding() {
        let ok = headers_with(&[("cookie", "aidc_csrf=abc"), ("x-csrf-token", "abc")]);
        assert!(verify_double_submit(&ok, "aidc_csrf", Some("abc")));
        // Binding mismatch (session says a different token) must fail.
        assert!(!verify_double_submit(&ok, "aidc_csrf", Some("xyz")));
        // Missing header must fail.
        let no_header = headers_with(&[("cookie", "aidc_csrf=abc")]);
        assert!(!verify_double_submit(&no_header, "aidc_csrf", None));
        // Mismatched pair must fail.
        let bad = headers_with(&[("cookie", "aidc_csrf=abc"), ("x-csrf-token", "zzz")]);
        assert!(!verify_double_submit(&bad, "aidc_csrf", None));
    }

    #[test]
    fn origin_checks_are_exact() {
        let allowed = vec!["https://console.ace-base.cc".to_string()];
        let ok = headers_with(&[("origin", "https://console.ace-base.cc")]);
        assert!(origin_allowed(&ok, &allowed));
        let evil = headers_with(&[("origin", "https://evil.example")]);
        assert!(!origin_allowed(&evil, &allowed));
        // No Origin header: allowed (non-browser client), CSRF token still required.
        assert!(origin_allowed(&HeaderMap::new(), &allowed));
    }

    #[test]
    fn tokens_equal_is_exact() {
        assert!(tokens_equal("abc", "abc"));
        assert!(!tokens_equal("abc", "abd"));
        assert!(!tokens_equal("abc", "abcd"));
        assert!(!tokens_equal("", "a"));
    }
}
