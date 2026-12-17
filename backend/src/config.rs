//! Centralized configuration. Every environment variable is parsed and validated at
//! startup; the process refuses to boot with an invalid or missing setting.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::time::Duration;

use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable {0}")]
    Missing(&'static str),
    #[error("invalid value for {name}: {reason}")]
    Invalid { name: &'static str, reason: String },
}

fn raw(name: &'static str) -> Result<String, ConfigError> {
    std::env::var(name).map_err(|_| ConfigError::Missing(name))
}

fn raw_default(name: &'static str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

/// Bind-address resolution with hosting-platform portability.
///
/// Precedence: an explicit `AIDC_BIND_ADDR` always wins; otherwise the
/// platform-assigned `PORT` (Reverhost and the common PaaS convention) is used
/// on all interfaces; otherwise the documented default `0.0.0.0:8080`.
fn resolve_bind_addr(
    explicit: Option<String>,
    port_env: Option<String>,
) -> Result<SocketAddr, ConfigError> {
    if let Some(value) = explicit {
        return value
            .trim()
            .parse::<SocketAddr>()
            .map_err(|e| ConfigError::Invalid {
                name: "AIDC_BIND_ADDR",
                reason: format!("not a valid socket address: {e}"),
            });
    }
    if let Some(port) = port_env {
        let port = port
            .trim()
            .parse::<u16>()
            .map_err(|e| ConfigError::Invalid {
                name: "PORT",
                reason: format!("not a valid port: {e}"),
            })?;
        return Ok(SocketAddr::from(([0, 0, 0, 0], port)));
    }
    Ok(SocketAddr::from(([0, 0, 0, 0], 8080)))
}

fn parse_bool(name: &'static str, value: &str) -> Result<bool, ConfigError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(ConfigError::Invalid {
            name,
            reason: format!("expected a boolean, got {other:?}"),
        }),
    }
}

/// An absolute http(s) origin such as `https://console.ace-base.cc`.
fn parse_origin(name: &'static str, value: &str) -> Result<String, ConfigError> {
    let url = Url::parse(value.trim()).map_err(|e| ConfigError::Invalid {
        name,
        reason: format!("not a valid URL: {e}"),
    })?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err(ConfigError::Invalid {
            name,
            reason: "must use https (or http for local development)".into(),
        });
    }
    if url.username() != "" || url.password().is_some() {
        return Err(ConfigError::Invalid {
            name,
            reason: "must not contain credentials".into(),
        });
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(ConfigError::Invalid {
            name,
            reason: "must not contain a query string or fragment".into(),
        });
    }
    Ok(url.origin().ascii_serialization())
}

/// Issuer URL for Ace ID, e.g. `https://identity.ace-base.cc`. Trailing slashes are
/// stripped so it compares cleanly with the `iss` claim.
fn parse_issuer(value: &str) -> Result<String, ConfigError> {
    let origin = parse_origin("AIDC_ISSUER", value)?;
    Ok(origin.trim_end_matches('/').to_string())
}

#[derive(Debug, Clone)]
pub struct Config {
    /// PostgreSQL connection string (Supabase pooler or direct connection).
    pub database_url: String,
    /// Socket the API listens on.
    pub bind_addr: SocketAddr,
    /// Public origin of the console, e.g. `https://console.ace-base.cc`.
    pub public_origin: String,
    /// Ace ID issuer.
    pub issuer: String,
    /// OAuth client used for developer sign-in (the console's own client).
    pub oidc_client_id: String,
    /// Client secret for a confidential console client. When empty, the console runs
    /// as a public client with PKCE S256 and client authentication method `none`.
    pub oidc_client_secret: Option<String>,
    /// Secret used to seal short-lived OAuth transaction cookies (AES-256-GCM).
    pub session_secret: String,
    /// Extra browser origins allowed to call the API with credentials (CORS).
    pub allowed_origins: Vec<String>,
    /// Trust `X-Forwarded-For` / `X-Forwarded-Proto` from the hosting proxy.
    pub trust_proxy: bool,
    /// Emit `Secure` cookies (disable only for plain-HTTP local development).
    pub cookie_secure: bool,
    /// Absolute console-session lifetime.
    pub session_ttl: Duration,
    /// Maximum applications per developer (matches the console UI limit).
    pub max_applications: u32,
    /// Maximum redirect URIs per application.
    pub max_redirect_uris: u32,
    /// Global request budget per client IP (requests per minute).
    pub rate_limit_per_minute: u32,
    /// Sign-in attempts per client IP per minute (login + callback).
    pub auth_rate_limit_per_minute: u32,
    /// Uptime checks per developer per minute.
    pub uptime_rate_limit_per_minute: u32,
    /// Maximum accepted request body size.
    pub max_body_bytes: usize,
    /// How rotated client secrets are mirrored into `aceid_clients.client_secret`.
    /// `record_only` (default) keeps the console record only — see docs/blockers.md.
    pub client_secret_sync: ClientSecretSync,
}

/// Client-secret mirroring strategy for the Ace ID client registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientSecretSync {
    /// Store the secret hash in `application_credentials` only. Safe default: the
    /// Ace ID service encrypts `aceid_clients.client_secret` with a private
    /// envelope format AIDC cannot reproduce, so the registry is left untouched.
    RecordOnly,
    /// Additionally write the raw secret into `aceid_clients.client_secret`.
    /// Opt-in for identity-service deployments that verify the raw value.
    Plaintext,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let database_url = raw("AIDC_DATABASE_URL")?;
        if !database_url.starts_with("postgres://") && !database_url.starts_with("postgresql://") {
            return Err(ConfigError::Invalid {
                name: "AIDC_DATABASE_URL",
                reason: "must be a postgres:// or postgresql:// connection string".into(),
            });
        }

        let bind_addr = resolve_bind_addr(
            std::env::var("AIDC_BIND_ADDR").ok(),
            std::env::var("PORT").ok(),
        )?;

        let public_origin = parse_origin("AIDC_PUBLIC_ORIGIN", &raw("AIDC_PUBLIC_ORIGIN")?)?;
        let issuer = parse_issuer(&raw_default("AIDC_ISSUER", "https://identity.ace-base.cc"))?;

        let oidc_client_id = raw("AIDC_OIDC_CLIENT_ID")?.trim().to_string();
        if oidc_client_id.is_empty() || oidc_client_id.len() > 128 {
            return Err(ConfigError::Invalid {
                name: "AIDC_OIDC_CLIENT_ID",
                reason: "must be 1-128 characters".into(),
            });
        }
        let oidc_client_secret = match raw_default("AIDC_OIDC_CLIENT_SECRET", "").trim() {
            "" => None,
            s => Some(s.to_string()),
        };

        let session_secret = raw("AIDC_SESSION_SECRET")?;
        if session_secret.len() < 32 {
            return Err(ConfigError::Invalid {
                name: "AIDC_SESSION_SECRET",
                reason: "must be at least 32 characters (generate with `openssl rand -base64 48`)"
                    .into(),
            });
        }

        // The console origin is always allowed to talk to itself.
        let mut allowed: BTreeSet<String> = BTreeSet::new();
        allowed.insert(public_origin.clone());
        for entry in raw_default("AIDC_ALLOWED_ORIGINS", "").split(',') {
            let entry = entry.trim();
            if entry.is_empty() {
                continue;
            }
            allowed.insert(parse_origin("AIDC_ALLOWED_ORIGINS", entry)?);
        }
        let allowed_origins: Vec<String> = allowed.into_iter().collect();

        let trust_proxy = parse_bool(
            "AIDC_TRUST_PROXY",
            &raw_default("AIDC_TRUST_PROXY", "false"),
        )?;
        let cookie_secure = parse_bool(
            "AIDC_COOKIE_SECURE",
            &raw_default("AIDC_COOKIE_SECURE", "true"),
        )?;

        let session_ttl_hours = raw_default("AIDC_SESSION_TTL_HOURS", "168")
            .trim()
            .parse::<u64>()
            .map_err(|e| ConfigError::Invalid {
                name: "AIDC_SESSION_TTL_HOURS",
                reason: format!("expected an integer number of hours: {e}"),
            })?;
        if session_ttl_hours == 0 || session_ttl_hours > 24 * 90 {
            return Err(ConfigError::Invalid {
                name: "AIDC_SESSION_TTL_HOURS",
                reason: "must be between 1 and 2160".into(),
            });
        }

        let max_applications = parse_u32("AIDC_MAX_APPLICATIONS", 7, 1, 100)?;
        let max_redirect_uris = parse_u32("AIDC_MAX_REDIRECT_URIS", 20, 1, 100)?;
        let rate_limit_per_minute = parse_u32("AIDC_RATE_LIMIT_PER_MINUTE", 300, 10, 100_000)?;
        let auth_rate_limit_per_minute =
            parse_u32("AIDC_AUTH_RATE_LIMIT_PER_MINUTE", 20, 2, 10_000)?;
        let uptime_rate_limit_per_minute =
            parse_u32("AIDC_UPTIME_RATE_LIMIT_PER_MINUTE", 10, 1, 1_000)?;
        let max_body_bytes = parse_u32("AIDC_MAX_BODY_BYTES", 65_536, 1_024, 1_048_576)? as usize;

        let client_secret_sync = match raw_default("AIDC_CLIENT_SECRET_SYNC", "record_only")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "record_only" => ClientSecretSync::RecordOnly,
            "plaintext" => ClientSecretSync::Plaintext,
            other => {
                return Err(ConfigError::Invalid {
                    name: "AIDC_CLIENT_SECRET_SYNC",
                    reason: format!("expected \"record_only\" or \"plaintext\", got {other:?}"),
                })
            }
        };

        Ok(Self {
            database_url,
            bind_addr,
            public_origin,
            issuer,
            oidc_client_id,
            oidc_client_secret,
            session_secret,
            allowed_origins,
            trust_proxy,
            cookie_secure,
            session_ttl: Duration::from_secs(session_ttl_hours * 3600),
            max_applications,
            max_redirect_uris,
            rate_limit_per_minute,
            auth_rate_limit_per_minute,
            uptime_rate_limit_per_minute,
            max_body_bytes,
            client_secret_sync,
        })
    }
}

fn parse_u32(name: &'static str, default: u32, min: u32, max: u32) -> Result<u32, ConfigError> {
    let value = raw_default(name, &default.to_string());
    let parsed = value
        .trim()
        .parse::<u32>()
        .map_err(|e| ConfigError::Invalid {
            name,
            reason: format!("expected an integer: {e}"),
        })?;
    if parsed < min || parsed > max {
        return Err(ConfigError::Invalid {
            name,
            reason: format!("must be between {min} and {max}"),
        });
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_origin_requires_clean_http_origin() {
        assert_eq!(
            parse_origin("X", "https://console.ace-base.cc/").unwrap(),
            "https://console.ace-base.cc"
        );
        assert!(parse_origin("X", "ftp://nope").is_err());
        assert!(parse_origin("X", "https://user:pass@nope").is_err());
        assert!(parse_origin("X", "https://nope?x=1").is_err());
        assert!(parse_origin("X", "not a url").is_err());
    }

    #[test]
    fn parse_issuer_strips_trailing_slash() {
        assert_eq!(
            parse_issuer("https://identity.ace-base.cc/").unwrap(),
            "https://identity.ace-base.cc"
        );
    }

    #[test]
    fn bind_addr_precedence() {
        use std::net::{IpAddr, Ipv4Addr};
        // Explicit address wins over the platform port.
        assert_eq!(
            resolve_bind_addr(Some("127.0.0.1:9000".into()), Some("3000".into())).unwrap(),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9000)
        );
        // Platform-assigned PORT is honoured on all interfaces (Reverhost).
        assert_eq!(
            resolve_bind_addr(None, Some("3000".into())).unwrap(),
            SocketAddr::from(([0, 0, 0, 0], 3000))
        );
        // Documented default otherwise.
        assert_eq!(
            resolve_bind_addr(None, None).unwrap(),
            SocketAddr::from(([0, 0, 0, 0], 8080))
        );
        // Garbage is rejected loudly, never guessed.
        assert!(resolve_bind_addr(None, Some("eighty".into())).is_err());
        assert!(resolve_bind_addr(Some("nope".into()), None).is_err());
    }

    #[test]
    fn parse_bool_accepts_documented_spellings() {
        assert!(parse_bool("X", "true").unwrap());
        assert!(!parse_bool("X", "0").unwrap());
        assert!(parse_bool("X", "maybe").is_err());
    }
}
