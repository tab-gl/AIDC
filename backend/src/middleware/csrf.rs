//! CSRF guard middleware for cookie-authenticated mutations.

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::auth::csrf::{origin_allowed, verify_double_submit};
use crate::auth::session::CSRF_COOKIE;
use crate::error::ApiError;
use crate::middleware::auth::AuthContext;
use crate::state::SharedState;

/// Rejects state-changing requests that lack a valid double-submit CSRF token or
/// arrive from a disallowed `Origin`. Safe methods pass through untouched.
pub async fn csrf_guard(
    State(state): State<SharedState>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method().clone();
    if matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(request).await;
    }
    if !origin_allowed(request.headers(), &state.config.allowed_origins) {
        return ApiError::forbidden("CSRF_ORIGIN", "Request origin is not allowed.")
            .into_response();
    }
    let bound = request
        .extensions()
        .get::<AuthContext>()
        .map(|ctx| ctx.csrf_token.clone());
    if !verify_double_submit(request.headers(), CSRF_COOKIE, bound.as_deref()) {
        return ApiError::forbidden(
            "CSRF_TOKEN",
            "Missing or invalid CSRF token. Reload the console and try again.",
        )
        .into_response();
    }
    next.run(request).await
}
