//! Shared application state.

use std::sync::Arc;

use sqlx::PgPool;
use tokio::sync::RwLock;

use crate::auth::oidc::OidcClient;
use crate::config::Config;
use crate::middleware::rate_limit::RateLimiter;
use crate::models::DiscoveryStatus;

pub struct AppState {
    pub config: Arc<Config>,
    pub pool: PgPool,
    /// Ace ID integration (authorization, code exchange, ID token verification).
    pub oidc: Arc<OidcClient>,
    /// Cached result of the most recent Ace ID discovery attempt.
    pub discovery: RwLock<DiscoveryStatus>,
    /// In-process rate limiting (single-instance deployment; documented).
    pub rate_limiter: Arc<RateLimiter>,
}

pub type SharedState = Arc<AppState>;

impl AppState {
    pub fn new(config: Config, pool: PgPool) -> Self {
        let oidc = Arc::new(OidcClient::new(
            config.issuer.clone(),
            config.oidc_client_id.clone(),
            config.oidc_client_secret.clone(),
        ));
        Self {
            config: Arc::new(config),
            pool,
            oidc,
            discovery: RwLock::new(DiscoveryStatus {
                status: Some("unknown".to_string()),
                issuer: None,
                last_attempt_at: None,
                last_error: None,
            }),
            rate_limiter: Arc::new(RateLimiter::new()),
        }
    }
}
