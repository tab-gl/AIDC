//! Global activity feed across the developer's applications.

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::json;

use crate::middleware::auth::AuthContext;
use crate::models::parse_limit;
use crate::state::SharedState;

/// `GET /api/activity`
pub async fn list(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let limit = parse_limit(params.get("limit").map(String::as_str), 50, 100);
    match crate::activity::global_activity(&state.pool, &ctx.user.id, limit).await {
        Ok(events) => Json(json!({ "events": events })).into_response(),
        Err(err) => err.into_response(),
    }
}
