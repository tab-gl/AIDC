//! AIDC backend library.
//!
//! The crate is split into a library (used by the integration tests) and a thin
//! binary. Module map:
//!
//! * `config` — environment configuration, validated at startup.
//! * `database` — pool construction and versioned migrations.
//! * `state` — shared application state.
//! * `error` — structured API error responses.
//! * `models` — API data-transfer objects (the frontend contract).
//! * `auth` — Ace ID OIDC integration, console sessions, CSRF primitives.
//! * `middleware` — authentication, CSRF guard, rate limiting, security headers.
//! * `applications`, `credentials`, `branding`, `activity`, `analytics`, `users`,
//!   `monitoring` — domain logic, all owner-scoped.
//! * `routes` — HTTP handlers and router assembly.

pub mod activity;
pub mod analytics;
pub mod applications;
pub mod auth;
pub mod branding;
pub mod config;
pub mod credentials;
pub mod database;
pub mod error;
pub mod middleware;
pub mod models;
pub mod monitoring;
pub mod routes;
pub mod state;
pub mod users;

use std::sync::Arc;

use axum::Router;

use crate::config::Config;
use crate::state::{AppState, SharedState};

/// Build the application: configuration in, ready-to-serve router out.
pub async fn build_app(config: Config) -> Result<(Router, SharedState), error::ApiError> {
    let pool = database::build_pool(&config.database_url)?;
    database::run_migrations(&pool).await?;
    let state: SharedState = Arc::new(AppState::new(config, pool));
    Ok((routes::router(state.clone()), state))
}
