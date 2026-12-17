//! Structured API errors. Every error response is JSON: `{"error": "...", "code": "..."}`.
//!
//! Client-visible messages are intentional (4xx are written for the developer); 5xx
//! bodies stay generic so internals never leak, matching the frontend's error handling.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("{1}")]
    BadRequest(&'static str, String),
    #[error("{1}")]
    Unauthorized(&'static str, String),
    #[error("{1}")]
    Forbidden(&'static str, String),
    #[error("{1}")]
    NotFound(&'static str, String),
    #[error("{1}")]
    Conflict(&'static str, String),
    #[error("{1}")]
    TooManyRequests(&'static str, String),
    #[error("{1}")]
    PayloadTooLarge(&'static str, String),
    #[error("{1}")]
    Upstream(&'static str, String),
    #[error("internal error")]
    Internal(String),
}

impl ApiError {
    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::BadRequest(code, message.into())
    }
    pub fn unauthorized(code: &'static str, message: impl Into<String>) -> Self {
        Self::Unauthorized(code, message.into())
    }
    pub fn forbidden(code: &'static str, message: impl Into<String>) -> Self {
        Self::Forbidden(code, message.into())
    }
    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self::NotFound(code, message.into())
    }
    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::Conflict(code, message.into())
    }
    pub fn too_many_requests(code: &'static str, message: impl Into<String>) -> Self {
        Self::TooManyRequests(code, message.into())
    }
    pub fn upstream(code: &'static str, message: impl Into<String>) -> Self {
        Self::Upstream(code, message.into())
    }

    /// 500-level errors keep a generic client message; details go to the log only.
    pub fn internal(context: impl std::fmt::Display) -> Self {
        tracing::error!(error = %context, "internal error");
        Self::Internal("The console couldn't reach Ace ID. Please try again in a moment.".to_string())
    }

    fn status_and_code(&self) -> (StatusCode, &'static str) {
        match self {
            Self::BadRequest(c, _) => (StatusCode::BAD_REQUEST, c),
            Self::Unauthorized(c, _) => (StatusCode::UNAUTHORIZED, c),
            Self::Forbidden(c, _) => (StatusCode::FORBIDDEN, c),
            Self::NotFound(c, _) => (StatusCode::NOT_FOUND, c),
            Self::Conflict(c, _) => (StatusCode::CONFLICT, c),
            Self::TooManyRequests(c, _) => (StatusCode::TOO_MANY_REQUESTS, c),
            Self::PayloadTooLarge(c, _) => (StatusCode::PAYLOAD_TOO_LARGE, c),
            Self::Upstream(c, _) => (StatusCode::BAD_GATEWAY, c),
            Self::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL"),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = self.status_and_code();
        if status.is_server_error() {
            tracing::error!(code, status = %status, "request failed");
        } else {
            tracing::debug!(code, status = %status, message = %self, "request rejected");
        }
        let message = match &self {
            Self::Internal(m) => m.clone(),
            other => other.to_string(),
        };
        (status, Json(json!({ "error": message, "code": code }))).into_response()
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        match &err {
            sqlx::Error::Database(db) if db.is_unique_violation() => Self::Conflict(
                "DUPLICATE",
                "A record with these details already exists.".to_string(),
            ),
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => Self::BadRequest(
                "REFERENCE",
                "The referenced record does not exist.".to_string(),
            ),
            sqlx::Error::Database(db) if db.is_check_violation() => Self::BadRequest(
                "CONSTRAINT",
                "The request violates a data constraint.".to_string(),
            ),
            sqlx::Error::PoolTimedOut => {
                Self::Internal("database pool exhausted".to_string())
            }
            sqlx::Error::RowNotFound => Self::NotFound("NOT_FOUND", "Not found.".to_string()),
            _ => Self::Internal(err.to_string()),
        }
    }
}

impl From<ace_id::AidError> for ApiError {
    fn from(err: ace_id::AidError) -> Self {
        Self::Internal(err.to_string())
    }
}

impl From<reqwest::Error> for ApiError {
    fn from(err: reqwest::Error) -> Self {
        Self::Internal(err.to_string())
    }
}
