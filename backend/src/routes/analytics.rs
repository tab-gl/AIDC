//! Analytics endpoints: login trends and operations health.

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};

use crate::analytics;
use crate::middleware::auth::AuthContext;
use crate::models::parse_days;
use crate::state::SharedState;

/// `GET /api/analytics/logins`
pub async fn logins(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let days = parse_days(params.get("days").map(String::as_str), 7);
    match analytics::login_analytics(&state.pool, &ctx.user.id, days).await {
        Ok(report) => Json(report).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/analytics/operations`
pub async fn operations(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let days = parse_days(params.get("days").map(String::as_str), 30);
    match analytics::operations_analytics(&state.pool, &ctx.user.id, days).await {
        Ok(report) => Json(report).into_response(),
        Err(err) => err.into_response(),
    }
}
