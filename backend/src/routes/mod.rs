//! Router assembly: middleware pipeline and every API route.

pub mod activity;
pub mod analytics;
pub mod applications;
pub mod auth;
pub mod health;
pub mod integration;
pub mod users;

use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderName, HeaderValue, Method};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use tower::ServiceBuilder;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::error::ApiError;
use crate::middleware::auth::require_auth;
use crate::middleware::csrf::csrf_guard;
use crate::middleware::rate_limit;
use crate::middleware::security::{client_ip, security_headers};
use crate::state::SharedState;

/// Global per-IP request budget. Stricter budgets for sign-in and uptime checks
/// are enforced inside those handlers.
async fn global_rate_limit(
    State(state): State<SharedState>,
    request: Request,
    next: Next,
) -> Response {
    let connect = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| *addr);
    let ip = client_ip(request.headers(), connect, state.config.trust_proxy);
    if state
        .rate_limiter
        .check(&format!("global:{ip}"), rate_limit::GLOBAL)
    {
        next.run(request).await
    } else {
        ApiError::too_many_requests(
            "RATE_LIMITED",
            "Too many requests. Please slow down and try again shortly.",
        )
        .into_response()
    }
}

pub fn router(state: SharedState) -> Router {
    // Authenticated console API. `require_auth` runs before `csrf_guard` so the
    // CSRF check can bind the token to the server-side session record.
    let api = Router::new()
        .route("/me", get(auth::me))
        .route(
            "/applications",
            get(applications::list).post(applications::create),
        )
        .route(
            "/applications/{id}",
            get(applications::get)
                .patch(applications::update)
                .delete(applications::remove),
        )
        .route("/applications/{id}/activity", get(applications::activity))
        .route(
            "/applications/{id}/redirect-uris",
            get(applications::redirect_uris).post(applications::add_redirect_uri),
        )
        .route(
            "/applications/{id}/redirect-uris/{uri_id}",
            axum::routing::delete(applications::remove_redirect_uri),
        )
        .route("/applications/{id}/sessions", get(applications::sessions))
        .route("/applications/{id}/uptime", get(applications::uptime))
        .route(
            "/applications/{id}/uptime/check",
            post(applications::check_uptime),
        )
        .route(
            "/applications/{id}/scopes",
            get(applications::scopes).put(applications::update_scopes),
        )
        .route(
            "/applications/{id}/credentials",
            get(applications::credentials_list),
        )
        .route(
            "/applications/{id}/credentials/rotate",
            post(applications::rotate_credentials),
        )
        .route(
            "/applications/{id}/credentials/{credential_id}",
            axum::routing::delete(applications::revoke_credential),
        )
        .route(
            "/applications/{id}/branding",
            get(applications::branding).put(applications::update_branding),
        )
        .route("/activity", get(activity::list))
        .route("/analytics/logins", get(analytics::logins))
        .route("/analytics/operations", get(analytics::operations))
        .route("/integration/discovery", get(integration::discovery))
        .route("/users/search", get(users::search))
        .layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
        .layer(middleware::from_fn_with_state(state.clone(), require_auth));

    // Unauthenticated: health contract plus the browser sign-in flow. Logout is
    // CSRF-guarded but must work for stale sessions too.
    let open_api = Router::new().route("/health", get(health::api_health));
    let auth_routes = Router::new()
        .route("/login", get(auth::login))
        .route("/callback", get(auth::callback))
        .route("/logout", post(auth::logout))
        .layer(middleware::from_fn_with_state(state.clone(), csrf_guard));
    let probes = Router::new()
        .route("/healthz", get(health::healthz))
        .route("/readyz", get(health::readyz));

    let mut allowed_origins = Vec::new();
    for origin in &state.config.allowed_origins {
        if let Ok(value) = HeaderValue::from_str(origin) {
            allowed_origins.push(value);
        }
    }
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed_origins))
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            HeaderName::from_static("x-csrf-token"),
        ])
        .expose_headers([HeaderName::from_static("x-request-id")])
        .max_age(Duration::from_secs(600));

    let request_id_header = HeaderName::from_static("x-request-id");

    Router::new()
        .nest("/api", api.merge(open_api))
        .nest("/auth", auth_routes)
        .merge(probes)
        .layer(
            ServiceBuilder::new()
                // Outermost first: trace sees every request (including CORS
                // preflights), then CORS short-circuits OPTIONS, then the safety
                // nets below wrap the handlers.
                .layer(TraceLayer::new_for_http())
                .layer(cors)
                .layer(TimeoutLayer::with_status_code(
                    axum::http::StatusCode::REQUEST_TIMEOUT,
                    Duration::from_secs(30),
                ))
                .layer(CatchPanicLayer::new())
                .layer(SetRequestIdLayer::new(
                    request_id_header.clone(),
                    MakeRequestUuid,
                ))
                .layer(PropagateRequestIdLayer::new(request_id_header))
                .layer(middleware::from_fn(security_headers))
                .layer(middleware::from_fn_with_state(
                    state.clone(),
                    global_rate_limit,
                )),
        )
        .with_state(state)
}
