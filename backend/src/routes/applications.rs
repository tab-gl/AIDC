//! Application routes: CRUD and per-application sub-resources.

use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::json;

use crate::applications::{self, CreateApplication, UpdateApplication};
use crate::credentials;
use crate::error::ApiError;
use crate::middleware::auth::AuthContext;
use crate::middleware::rate_limit::Policy;
use crate::middleware::security::client_ip;
use crate::models::{
    parse_days, parse_limit, CreateRedirectUriRequest, UpdateBrandingRequest, UpdateScopesRequest,
};
use crate::monitoring;
use crate::state::SharedState;

fn owner(ctx: &AuthContext) -> &str {
    &ctx.user.id
}

/// `GET /api/applications`
pub async fn list(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
) -> Response {
    match applications::list_applications(&state.pool, owner(&ctx)).await {
        Ok(applications) => Json(json!({ "applications": applications })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `POST /api/applications`
pub async fn create(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Json(input): Json<crate::models::CreateApplicationRequest>,
) -> Response {
    let name = match applications::validate_name(&input.name) {
        Ok(name) => name,
        Err(err) => return err.into_response(),
    };
    let description = match applications::validate_description(&input.description) {
        Ok(d) => d,
        Err(err) => return err.into_response(),
    };
    let origin_url =
        match applications::validate_origin_url(input.origin_url.as_deref().unwrap_or("")) {
            Ok(o) => o,
            Err(err) => return err.into_response(),
        };
    let application_type = match input.application_type {
        Some(value) => {
            let value = value.trim().to_ascii_lowercase();
            if !applications::ALLOWED_APPLICATION_TYPES.contains(&value.as_str()) {
                return ApiError::bad_request(
                    "INVALID_APPLICATION_TYPE",
                    "application_type must be web or native.",
                )
                .into_response();
            }
            value
        }
        None => "web".to_string(),
    };

    let created = applications::create_application(
        &state.pool,
        &state.config,
        owner(&ctx),
        CreateApplication {
            name,
            description,
            origin_url,
            application_type,
        },
    )
    .await;
    match created {
        Ok(application) => (
            axum::http::StatusCode::CREATED,
            Json(json!({ "application": application })),
        )
            .into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/applications/{id}`
pub async fn get(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Response {
    match applications::require_owned_application(&state.pool, owner(&ctx), &id).await {
        Ok(application) => Json(json!({ "application": application })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `PATCH /api/applications/{id}`
pub async fn update(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
    Json(input): Json<crate::models::UpdateApplicationRequest>,
) -> Response {
    let parsed = UpdateApplication {
        name: input.name,
        description: input.description.map(Some),
        origin_url: input.origin_url.map(Some),
        application_type: input.application_type,
    };
    match applications::update_application(&state.pool, owner(&ctx), &id, parsed).await {
        Ok(application) => Json(json!({ "application": application })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `DELETE /api/applications/{id}`
pub async fn remove(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Response {
    match applications::delete_application(&state.pool, owner(&ctx), &id).await {
        Ok(deleted) => Json(json!({ "deleted": deleted })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/applications/{id}/activity`
pub async fn activity(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let limit = parse_limit(params.get("limit").map(String::as_str), 50, 100);
    match crate::activity::app_activity(&state.pool, owner(&ctx), &id, limit).await {
        Ok(events) => Json(json!({ "events": events })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/applications/{id}/redirect-uris`
pub async fn redirect_uris(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Response {
    match applications::list_redirect_uris(&state.pool, owner(&ctx), &id).await {
        Ok(uris) => Json(json!({ "redirect_uris": uris })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `POST /api/applications/{id}/redirect-uris`
pub async fn add_redirect_uri(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
    Json(input): Json<CreateRedirectUriRequest>,
) -> Response {
    match applications::add_redirect_uri(&state.pool, &state.config, owner(&ctx), &id, &input.uri)
        .await
    {
        Ok(redirect_uri) => (
            axum::http::StatusCode::CREATED,
            Json(json!({ "redirect_uri": redirect_uri })),
        )
            .into_response(),
        Err(err) => err.into_response(),
    }
}

/// `DELETE /api/applications/{id}/redirect-uris/{uriId}`
pub async fn remove_redirect_uri(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path((id, uri_id)): Path<(String, String)>,
) -> Response {
    match applications::remove_redirect_uri(&state.pool, owner(&ctx), &id, &uri_id).await {
        Ok(deleted) => Json(json!({ "deleted": deleted })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/applications/{id}/sessions`
pub async fn sessions(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let status = monitoring::parse_session_status(params.get("status").map(String::as_str));
    let limit = parse_limit(params.get("limit").map(String::as_str), 50, 100);
    match monitoring::app_sessions(&state.pool, owner(&ctx), &id, &status, limit).await {
        Ok(sessions) => Json(json!({ "sessions": sessions })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/applications/{id}/uptime`
pub async fn uptime(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let days = parse_days(params.get("days").map(String::as_str), 30);
    match monitoring::uptime_report(&state.pool, owner(&ctx), &id, days).await {
        Ok(report) => Json(report).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `POST /api/applications/{id}/uptime/check`
pub async fn check_uptime(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    headers: HeaderMap,
    connect: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
    Path(id): Path<String>,
) -> Response {
    let ip = client_ip(
        &headers,
        connect.map(|Extension(c)| c.0),
        state.config.trust_proxy,
    );
    let key = format!("uptime:{}:{}", owner(&ctx), ip);
    let policy = Policy {
        // Bucket size equals the per-minute budget so the documented limit is
        // what callers actually experience.
        capacity: (state.config.uptime_rate_limit_per_minute as f64).max(1.0),
        per_minute: state.config.uptime_rate_limit_per_minute as f64,
    };
    if !state.rate_limiter.check(&key, policy) {
        return ApiError::too_many_requests(
            "RATE_LIMITED",
            "Too many uptime checks. Please wait a moment.",
        )
        .into_response();
    }
    match monitoring::run_application_check(&state, owner(&ctx), &id).await {
        Ok(check) => Json(json!({ "check": check })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/applications/{id}/scopes`
pub async fn scopes(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Response {
    match applications::get_scopes(&state.pool, owner(&ctx), &id).await {
        Ok(scopes) => Json(json!({ "scopes": scopes })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `PUT /api/applications/{id}/scopes`
pub async fn update_scopes(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
    Json(input): Json<UpdateScopesRequest>,
) -> Response {
    match applications::set_scopes(&state.pool, owner(&ctx), &id, &input.scopes).await {
        Ok(scopes) => Json(json!({ "scopes": scopes })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/applications/{id}/credentials`
pub async fn credentials_list(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Response {
    match credentials::list_credentials(&state.pool, owner(&ctx), &id).await {
        Ok(credentials) => Json(json!({ "credentials": credentials })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `POST /api/applications/{id}/credentials/rotate`
pub async fn rotate_credentials(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Response {
    match credentials::rotate_credential(&state.pool, &state.config, owner(&ctx), &id).await {
        Ok(credential) => Json(json!({ "credential": credential })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `DELETE /api/applications/{id}/credentials/{credentialId}`
pub async fn revoke_credential(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path((id, credential_id)): Path<(String, String)>,
) -> Response {
    match credentials::revoke_credential(
        &state.pool,
        &state.config,
        owner(&ctx),
        &id,
        &credential_id,
    )
    .await
    {
        Ok(revoked) => Json(json!({ "revoked": revoked })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `GET /api/applications/{id}/branding`
pub async fn branding(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Response {
    match crate::branding::get_branding(&state.pool, owner(&ctx), &id).await {
        Ok(branding) => Json(json!({ "branding": branding })).into_response(),
        Err(err) => err.into_response(),
    }
}

/// `PUT /api/applications/{id}/branding`
pub async fn update_branding(
    State(state): State<SharedState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<String>,
    Json(input): Json<UpdateBrandingRequest>,
) -> Response {
    match crate::branding::update_branding(
        &state.pool,
        owner(&ctx),
        &id,
        input.display_name.as_deref().unwrap_or(""),
        input.logo_url.as_deref().unwrap_or(""),
        input.accent_color.as_deref().unwrap_or(""),
    )
    .await
    {
        Ok(branding) => Json(json!({ "branding": branding })).into_response(),
        Err(err) => err.into_response(),
    }
}
