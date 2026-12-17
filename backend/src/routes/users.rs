//! User search across users who consented to the developer's applications.

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::json;

use crate::middleware::auth::AuthContext;
use crate::models::parse_limit;
use crate::state::SharedState;

/// `GET /api/users/search`
pub async fn search(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let q = params.get("q").cloned().unwrap_or_default();
    let limit = parse_limit(params.get("limit").map(String::as_str), 20, 50);
    match crate::users::search_users(&state.pool, &ctx.user.id, &q, limit).await {
        Ok(users) => Json(json!({ "users": users })).into_response(),
        Err(err) => err.into_response(),
    }
}
