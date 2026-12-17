//! Health and readiness endpoints.
//!
//! * `GET /api/health` — console-facing contract: `{ "ok": bool }`.
//! * `GET /healthz` — liveness for the container orchestrator: always 200 while
//!   the process is up.
//! * `GET /readyz` — readiness: 200 only when the database answers.

use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::state::SharedState;

const PING_TIMEOUT: Duration = Duration::from_secs(3);

async fn database_ok(state: &SharedState) -> bool {
    matches!(
        tokio::time::timeout(PING_TIMEOUT, sqlx::query("SELECT 1").execute(&state.pool)).await,
        Ok(Ok(_))
    )
}

/// `GET /api/health`
pub async fn api_health(State(state): State<SharedState>) -> Response {
    let ok = database_ok(&state).await;
    Json(json!({ "ok": ok })).into_response()
}

/// `GET /healthz`
pub async fn healthz() -> Response {
    (StatusCode::OK, "ok").into_response()
}

/// `GET /readyz`
pub async fn readyz(State(state): State<SharedState>) -> Response {
    if database_ok(&state).await {
        (StatusCode::OK, "ready").into_response()
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response()
    }
}
