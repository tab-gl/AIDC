//! Uptime monitoring and end-user session visibility.
//!
//! ## Probe safety (SSRF)
//!
//! A developer-configured URL is fetched by the server, so the probe path is a
//! classic SSRF target. The guard rails below are mandatory and tested:
//!
//! * Only `http`/`https` URLs without credentials; `http` is limited to loopback
//!   (development) at validation time.
//! * The hostname is resolved **once** and every resolved address is validated
//!   against a deny-list of private, loopback, link-local, reserved, broadcast and
//!   multicast ranges (IPv4 and IPv6, including IPv4-mapped IPv6).
//! * The HTTP client then pins the connection to those validated addresses
//!   (`resolve_to_addrs`), so a second DNS answer (DNS rebinding) cannot redirect
//!   the socket at an internal host.
//! * Redirects are never followed. Connection and total timeouts are strict.
//! * The response body is read to a hard size cap; nothing is parsed or stored
//!   beyond the status code.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use serde_json::{json, Value};
use sqlx::PgPool;
use url::Url;

use crate::activity::{self, UPTIME_EVENT_TYPE};
use crate::config::Config;
use crate::error::ApiError;
use crate::models::{SessionRecord, UptimeCheck, UptimeDay, UptimeReport, UptimeSummary};

const MAX_PROBE_BODY_BYTES: usize = 64 * 1024;

// ---------------------------------------------------------------------------
// Target validation
// ---------------------------------------------------------------------------

/// True when the address is a safe, globally routable unicast target.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    let blocked = o[0] == 0                                    // 0.0.0.0/8
        || o[0] == 10                                         // 10.0.0.0/8
        || (o[0] == 100 && (o[1] & 0xC0) == 64)               // 100.64.0.0/10 CGNAT
        || o[0] == 127                                        // 127.0.0.0/8 loopback
        || (o[0] == 169 && o[1] == 254)                       // 169.254.0.0/16 link-local
        || (o[0] == 172 && (o[1] & 0xF0) == 16)               // 172.16.0.0/12 private
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)            // 192.0.0.0/24 IETF protocol
        || (o[0] == 192 && o[1] == 0 && o[2] == 2)            // 192.0.2.0/24 TEST-NET-1
        || (o[0] == 192 && o[1] == 88 && o[2] == 99)          // 192.88.99.0/24 6to4 relay
        || (o[0] == 192 && o[1] == 168)                       // 192.168.0.0/16 private
        || (o[0] == 198 && (o[1] & 0xFE) == 18)               // 198.18.0.0/15 benchmarking
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)         // 198.51.100.0/24 TEST-NET-2
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)          // 203.0.113.0/24 TEST-NET-3
        || o[0] >= 224; // 224.0.0.0/4 multicast + 240.0.0.0/4 reserved + broadcast
    !blocked
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let seg = ip.segments();
    // IPv4-mapped: judge the embedded IPv4 address.
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let blocked = ip.is_unspecified()
        || ip.is_loopback()
        || (seg[0] & 0xfe00) == 0xfc00          // fc00::/7 unique local
        || (seg[0] & 0xffc0) == 0xfe80          // fe80::/10 link-local
        || (seg[0] & 0xff00) == 0xff00          // ff00::/8 multicast
        || (seg[0] == 0x2001 && seg[1] == 0x0db8) // 2001:db8::/32 documentation
        || (seg[0] == 0x0064 && seg[1] == 0xff9b) // 64:ff9b::/96 NAT64
        || (seg[0] == 0x0100 && seg[1] == 0)     // 100::/64 discard
        || (seg[0] & 0xffc0) == 0xfec0; // fec0::/10 deprecated site-local
    !blocked
}

/// Validation outcome for a probe target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeTarget {
    pub url: String,
    pub host: String,
    pub port: u16,
    /// Addresses the connection will be pinned to (already validated).
    pub addrs: Vec<SocketAddr>,
}

/// Parse, resolve and validate a probe target. All resolved addresses must be
/// public; a single private answer rejects the target (defeats DNS rebinding via
/// mixed answers).
pub async fn validate_probe_target(raw: &str) -> Result<ProbeTarget, ApiError> {
    let raw = raw.trim();
    let url = Url::parse(raw)
        .map_err(|_| ApiError::bad_request("INVALID_PROBE_TARGET", "Not a valid URL."))?;
    match url.scheme() {
        "https" => {}
        "http" => {
            // http is only tolerated for loopback development targets.
            let host = url.host_str().unwrap_or("");
            let loopback = host.eq_ignore_ascii_case("localhost")
                || host
                    .trim_matches(|c| c == '[' || c == ']')
                    .parse::<IpAddr>()
                    .map(|ip| ip.is_loopback())
                    .unwrap_or(false);
            if !loopback {
                return Err(ApiError::bad_request(
                    "INVALID_PROBE_TARGET",
                    "Only https targets can be monitored.",
                ));
            }
        }
        _ => {
            return Err(ApiError::bad_request(
                "INVALID_PROBE_TARGET",
                "Only http(s) URLs can be monitored.",
            ))
        }
    }
    if url.username() != "" || url.password().is_some() {
        return Err(ApiError::bad_request(
            "INVALID_PROBE_TARGET",
            "Probe URL must not contain credentials.",
        ));
    }
    let host = url
        .host_str()
        .ok_or_else(|| ApiError::bad_request("INVALID_PROBE_TARGET", "Probe URL needs a host."))?
        .to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    // Only plain-http development targets may touch loopback; https targets must
    // resolve to public addresses (this is the SSRF boundary).
    let allow_loopback = url.scheme() == "http";

    let addrs = resolve_and_validate(&host, port, allow_loopback).await?;
    Ok(ProbeTarget {
        url: url.to_string(),
        host,
        port,
        addrs,
    })
}

/// Resolve `host` and require every answer to satisfy the address policy.
/// With `allow_loopback` (http development targets) every answer must be
/// loopback; otherwise every answer must be a public unicast address. Rejecting
/// on the first bad answer prevents mixed-answer DNS rebinding.
async fn resolve_and_validate(
    host: &str,
    port: u16,
    allow_loopback: bool,
) -> Result<Vec<SocketAddr>, ApiError> {
    let accepts = |ip: IpAddr| {
        if allow_loopback {
            ip.is_loopback()
        } else {
            is_public_ip(ip)
        }
    };
    let blocked = || {
        ApiError::bad_request(
            "PROBE_TARGET_BLOCKED",
            "Probe target resolves to a private, loopback or reserved address.",
        )
    };

    // IP literal: validate directly, no DNS.
    if let Ok(ip) = host
        .trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
    {
        if !accepts(ip) {
            return Err(blocked());
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }

    let resolved: Vec<IpAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| {
            ApiError::bad_request(
                "PROBE_DNS_FAILURE",
                "Probe target hostname could not be resolved.",
            )
        })?
        .map(|addr| addr.ip())
        .collect();
    if resolved.is_empty() {
        return Err(ApiError::bad_request(
            "PROBE_DNS_FAILURE",
            "Probe target hostname could not be resolved.",
        ));
    }
    for ip in &resolved {
        if !accepts(*ip) {
            return Err(blocked());
        }
    }
    Ok(resolved
        .into_iter()
        .map(|ip| SocketAddr::new(ip, port))
        .collect())
}

// ---------------------------------------------------------------------------
// Probe execution
// ---------------------------------------------------------------------------

/// Perform the actual HTTP probe against a validated target.
///
/// A fresh client is built per probe because the DNS pin (`resolve_to_addrs`) is a
/// builder setting; probes are rate limited so this is cheap.
pub async fn run_probe(target: &ProbeTarget) -> Result<UptimeCheck, ApiError> {
    // Pin the socket to the validated addresses: whatever DNS says later, the
    // connection cannot leave this address set.
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(10))
        .resolve_to_addrs(&target.host, &target.addrs)
        .build()
        .map_err(|e| ApiError::internal(format!("probe client: {e}")))?;

    let started = std::time::Instant::now();
    let mut metadata = serde_json::Map::new();
    metadata.insert("target".into(), json!(target.url));

    let response = client.get(&target.url).send().await;
    let success;
    match response {
        Ok(resp) => {
            let status = resp.status().as_u16();
            metadata.insert("status_code".into(), json!(status));
            success = (200..400).contains(&status);
            // Drain at most MAX_PROBE_BODY_BYTES; then stop reading.
            let mut body = resp;
            let mut seen = 0usize;
            loop {
                match body.chunk().await {
                    Ok(Some(chunk)) => {
                        seen += chunk.len();
                        if seen > MAX_PROBE_BODY_BYTES {
                            metadata.insert("truncated".into(), json!(true));
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(_) => {
                        metadata.insert("body_error".into(), json!(true));
                        break;
                    }
                }
            }
        }
        Err(err) => {
            success = false;
            let reason = if err.is_timeout() {
                "timeout"
            } else if err.is_connect() {
                "connect"
            } else {
                "request"
            };
            metadata.insert("error".into(), json!(reason));
        }
    }
    metadata.insert(
        "duration_ms".into(),
        json!(started.elapsed().as_millis() as u64),
    );

    Ok(UptimeCheck {
        success,
        created_at: chrono::Utc::now(),
        metadata: Some(Value::Object(metadata)),
    })
}

// ---------------------------------------------------------------------------
// Uptime reports
// ---------------------------------------------------------------------------

pub async fn uptime_report(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
    days: i32,
) -> Result<UptimeReport, ApiError> {
    crate::applications::require_owned_application(pool, owner_id, app_id).await?;
    let rows: Vec<(bool, chrono::DateTime<chrono::Utc>, Option<Value>)> = sqlx::query_as(
        "SELECT ev.success, ev.created_at, ev.metadata \
         FROM application_activity ev \
         JOIN applications a ON a.id = ev.application_id \
         WHERE ev.application_id = $1::uuid AND a.owner_id = $2::uuid \
           AND ev.event_type = $3 \
           AND ev.created_at >= now() - make_interval(days => $4) \
         ORDER BY ev.created_at DESC, ev.id DESC",
    )
    .bind(app_id)
    .bind(owner_id)
    .bind(UPTIME_EVENT_TYPE)
    .bind(days)
    .fetch_all(pool)
    .await?;

    let total_checks = rows.len() as i64;
    let successful_checks = rows.iter().filter(|r| r.0).count() as i64;
    let uptime_percent = if total_checks > 0 {
        Some((successful_checks as f64 * 100.0 / total_checks as f64 * 100.0).round() / 100.0)
    } else {
        None
    };
    let latest = rows
        .first()
        .map(|(success, created_at, metadata)| UptimeCheck {
            success: *success,
            created_at: *created_at,
            metadata: metadata.clone(),
        });
    let status = match &latest {
        None => "no_data",
        Some(check) if check.success => "operational",
        Some(_) => "degraded",
    };

    // Daily aggregation (UTC day buckets, dense over days with data only).
    let mut per_day: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for (success, created_at, _) in &rows {
        let entry = per_day
            .entry(created_at.format("%Y-%m-%d").to_string())
            .or_default();
        entry.0 += 1;
        if *success {
            entry.1 += 1;
        }
    }
    let daily = per_day
        .into_iter()
        .map(|(day, (checks, successes))| UptimeDay {
            uptime_percent: if checks > 0 {
                Some((successes as f64 * 100.0 / checks as f64 * 100.0).round() / 100.0)
            } else {
                None
            },
            day,
            checks,
            successes,
        })
        .collect();

    Ok(UptimeReport {
        days,
        summary: UptimeSummary {
            total_checks,
            successful_checks,
            uptime_percent,
            last_checked_at: latest.as_ref().map(|c| c.created_at),
            status: status.to_string(),
        },
        daily,
        latest,
    })
}

/// Run a probe for an owned application and persist the result.
pub async fn run_application_check(
    state: &crate::state::AppState,
    owner_id: &str,
    app_id: &str,
) -> Result<Option<UptimeCheck>, ApiError> {
    let app = crate::applications::require_owned_application(&state.pool, owner_id, app_id).await?;
    let Some(origin) = app.origin_url.as_deref().filter(|o| !o.trim().is_empty()) else {
        // Nothing to probe: the application has no origin URL configured.
        return Ok(None);
    };
    let target = validate_probe_target(origin).await?;
    let check = run_probe(&target).await?;
    activity::record_standalone(
        &state.pool,
        app_id,
        UPTIME_EVENT_TYPE,
        check.success,
        check.metadata.clone().unwrap_or_else(|| json!({})),
    )
    .await?;
    Ok(Some(check))
}

// ---------------------------------------------------------------------------
// End-user sessions on an application
// ---------------------------------------------------------------------------

pub fn parse_session_status(raw: Option<&str>) -> String {
    match raw.map(str::trim) {
        Some("all") => "all".to_string(),
        Some("revoked") => "revoked".to_string(),
        _ => "active".to_string(),
    }
}

pub async fn app_sessions(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
    status: &str,
    limit: i64,
) -> Result<Vec<SessionRecord>, ApiError> {
    crate::applications::require_owned_application(pool, owner_id, app_id).await?;
    let rows = sqlx::query_as::<_, crate::analytics::SessionRow>(
        r#"
        SELECT s.id::text, s.user_id::text, u.email, u.username, u.display_name, u.avatar_url,
               s.created_at, s.last_seen_at, s.expires_at, s.revoked_at, s.user_agent, s.authenticated_at
        FROM aceid_sessions s
        JOIN aceid_users u ON u.id = s.user_id
        WHERE s.user_id IN (
            SELECT c.user_id FROM aceid_consents c
            JOIN applications a ON a.client_id = c.client_id
            WHERE a.id = $1::uuid AND a.owner_id = $2::uuid
        )
        AND (
            $3 = 'all'
            OR ($3 = 'active' AND s.revoked_at IS NULL AND s.expires_at > now())
            OR ($3 = 'revoked' AND s.revoked_at IS NOT NULL)
        )
        ORDER BY s.created_at DESC
        LIMIT $4
        "#,
    )
    .bind(app_id)
    .bind(owner_id)
    .bind(status)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(crate::analytics::map_session)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn private_and_special_addresses_are_blocked() {
        for addr in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "127.8.9.10",
            "169.254.169.254", // cloud metadata
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.5",
            "192.88.99.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.51.100.7",
            "203.0.113.9",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            assert!(!is_public_ip(ip(addr)), "{addr} must be blocked");
        }
    }

    #[test]
    fn public_addresses_pass() {
        for addr in [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "172.15.0.1",
            "172.32.0.1",
        ] {
            assert!(is_public_ip(ip(addr)), "{addr} must pass");
        }
    }

    #[test]
    fn ipv6_special_ranges_are_blocked() {
        for addr in [
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "2001:db8::1",
            "64:ff9b::1",
            "100::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
        ] {
            assert!(!is_public_ip(ip(addr)), "{addr} must be blocked");
        }
        assert!(is_public_ip(ip("2606:4700:4700::1111")));
        assert!(is_public_ip(ip("::ffff:8.8.8.8")));
    }

    #[tokio::test]
    async fn probe_target_rejects_non_https_and_blocked_hosts() {
        assert!(validate_probe_target("ftp://example.com").await.is_err());
        assert!(validate_probe_target("https://user:pass@example.com")
            .await
            .is_err());
        assert!(validate_probe_target("http://example.com").await.is_err());
        // Literal blocked IPs short-circuit without DNS.
        assert!(validate_probe_target("https://127.0.0.1/x").await.is_err());
        assert!(validate_probe_target("https://169.254.169.254/latest")
            .await
            .is_err());
        assert!(validate_probe_target("https://10.0.0.8/x").await.is_err());
        assert!(validate_probe_target("https://[::1]/x").await.is_err());
        assert!(validate_probe_target("https://[::ffff:127.0.0.1]/x")
            .await
            .is_err());
        // Plain-http loopback stays available for local development.
        let dev = validate_probe_target("http://127.0.0.1:5173/health")
            .await
            .unwrap();
        assert_eq!(dev.port, 5173);
        assert!(validate_probe_target("http://10.0.0.8/x").await.is_err());
    }

    #[test]
    fn session_status_filter_defaults_to_active() {
        assert_eq!(parse_session_status(None), "active");
        assert_eq!(parse_session_status(Some("all")), "all");
        assert_eq!(parse_session_status(Some("revoked")), "revoked");
        assert_eq!(parse_session_status(Some("weird")), "active");
    }
}
