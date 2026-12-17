//! Integration diagnostics: live Ace ID discovery status for the console UI.

use std::time::Duration;

use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::models::DiscoveryStatus;
use crate::state::SharedState;

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(6);

/// `GET /api/integration/discovery`
pub async fn discovery(State(state): State<SharedState>) -> Response {
    let attempt = tokio::time::timeout(DISCOVERY_TIMEOUT, state.oidc.discovery()).await;
    let mut status = state.discovery.write().await;
    status.last_attempt_at = Some(now_ms());
    match attempt {
        Ok(Ok(doc)) => {
            status.status = Some("ready".to_string());
            status.issuer = Some(doc.issuer);
            status.last_error = None;
        }
        Ok(Err(err)) => {
            status.status = Some("failed".to_string());
            status.last_error = Some(err.to_string());
        }
        Err(_) => {
            status.status = Some("failed".to_string());
            status.last_error = Some("Ace ID discovery timed out.".to_string());
        }
    }
    let snapshot: DiscoveryStatus = status.clone();
    drop(status);
    Json(snapshot).into_response()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
