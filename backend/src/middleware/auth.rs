//! Authentication middleware: resolves the console session cookie into the
//! request extensions, or rejects with 401.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::auth::csrf::cookie_value;
use crate::auth::session::{lookup_session, CurrentUser, SESSION_COOKIE};
use crate::state::SharedState;

/// Everything a handler needs about the signed-in developer.
#[derive(Debug, Clone)]
pub struct AuthContext {
    pub user: CurrentUser,
    pub session_id: String,
    pub csrf_token: String,
}

fn unauthorized(message: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": message, "code": "AUTH_REQUIRED" })),
    )
        .into_response()
}

pub async fn require_auth(
    State(state): State<SharedState>,
    mut request: Request,
    next: Next,
) -> Response {
    let token = cookie_value(request.headers(), SESSION_COOKIE).unwrap_or_default();
    let session = match lookup_session(&state.pool, &token).await {
        Ok(Some(session)) => session,
        Ok(None) => return unauthorized("Sign in to continue."),
        Err(err) => return err.into_response(),
    };
    request.extensions_mut().insert(AuthContext {
        user: session.user,
        session_id: session.id,
        csrf_token: session.csrf_token,
    });
    next.run(request).await
}
