//! Developer sign-in: Ace ID Authorization Code + PKCE, console sessions, logout.

use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Extension;
use serde_json::json;

use crate::auth::csrf::{cookie_header, cookie_value, SET_COOKIE};
use crate::auth::session::{
    create_session, revoke_session, CSRF_COOKIE, OAUTH_COOKIE, SESSION_COOKIE,
};
use crate::error::ApiError;
use crate::middleware::auth::AuthContext;
use crate::middleware::rate_limit::{self, Policy};
use crate::middleware::security::client_ip;
use crate::models::User;
use crate::state::SharedState;

/// Short-lived transaction record sealed into the OAuth state cookie.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct OauthTxn {
    state: String,
    nonce: String,
    code_verifier: String,
    /// User pressed "switch account": force a fresh authentication at the IdP.
    switch: bool,
}

const TXN_TTL: std::time::Duration = std::time::Duration::from_secs(600);

fn rate_limit(
    state: &SharedState,
    headers: &HeaderMap,
    connect: Option<std::net::SocketAddr>,
    policy: Policy,
    bucket: &str,
) -> Result<(), ApiError> {
    let ip = client_ip(headers, connect, state.config.trust_proxy);
    if state.rate_limiter.check(&format!("{bucket}:{ip}"), policy) {
        Ok(())
    } else {
        Err(ApiError::too_many_requests(
            "RATE_LIMITED",
            "Too many attempts. Please wait a moment and try again.",
        ))
    }
}

fn redirect_with_cookies(location: &str, cookies: Vec<HeaderValue>) -> Response {
    let mut response = Redirect::to(location).into_response();
    let headers = response.headers_mut();
    for cookie in cookies {
        headers.append(SET_COOKIE.clone(), cookie);
    }
    response
}

fn clear_response_cookies(state: &SharedState) -> Vec<HeaderValue> {
    let secure = state.config.cookie_secure;
    vec![
        cookie_header(SESSION_COOKIE, "", "/", Some(0), true, secure, true),
        cookie_header(CSRF_COOKIE, "", "/", Some(0), false, secure, true),
    ]
}

/// `GET /auth/login` — start the Ace ID authorization code flow.
pub async fn login(
    State(state): State<SharedState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    connect: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
) -> Response {
    if let Err(err) = rate_limit(
        &state,
        &headers,
        connect.map(|Extension(c)| c.0),
        rate_limit::AUTH,
        "auth",
    ) {
        return err.into_response();
    }

    let switch = params
        .get("switch")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);
    let redirect_uri = format!("{}/auth/callback", state.config.public_origin);

    let state_value = crate::auth::session::random_token();
    let nonce = crate::auth::session::random_token();
    let code_verifier = match ace_id::create_code_verifier(32) {
        Ok(v) => v,
        Err(err) => return ApiError::internal(err).into_response(),
    };
    let code_challenge = match ace_id::create_code_challenge(&code_verifier) {
        Ok(c) => c,
        Err(err) => return ApiError::internal(err).into_response(),
    };

    let txn = OauthTxn {
        state: state_value.clone(),
        nonce: nonce.clone(),
        code_verifier,
        switch,
    };
    let sealed = match ace_id::seal_payload(&state.config.session_secret, &txn, TXN_TTL) {
        Ok(s) => s,
        Err(err) => return ApiError::internal(err).into_response(),
    };

    let prompt = if switch { Some("login") } else { None };
    let auth_url = match state
        .oidc
        .authorization_url(&redirect_uri, &state_value, &nonce, &code_challenge, prompt)
        .await
    {
        Ok(url) => url,
        Err(err) => return err.into_response(),
    };

    let cookie = cookie_header(
        OAUTH_COOKIE,
        &sealed,
        "/",
        Some(TXN_TTL.as_secs() as i64),
        true,
        state.config.cookie_secure,
        true,
    );
    redirect_with_cookies(&auth_url, vec![cookie])
}

/// `GET /auth/callback` — validate the transaction, exchange the code, verify the
/// ID token against the issuer JWKS, and mint the console session.
pub async fn callback(
    State(state): State<SharedState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    connect: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
) -> Response {
    if let Err(err) = rate_limit(
        &state,
        &headers,
        connect.map(|Extension(c)| c.0),
        rate_limit::AUTH,
        "auth",
    ) {
        return err.into_response();
    }

    // Fail closed to the console root with the transaction cookie cleared.
    let clear_txn = cookie_header(
        OAUTH_COOKIE,
        "",
        "/",
        Some(0),
        true,
        state.config.cookie_secure,
        true,
    );
    let fail = |detail: String| -> Response {
        tracing::warn!(error = %detail, "sign-in callback failed");
        redirect_with_cookies("/?auth=failed", vec![clear_txn.clone()])
    };

    if let Some(err) = params.get("error") {
        return fail(format!(
            "provider returned error {err}: {}",
            params.get("error_description").cloned().unwrap_or_default()
        ));
    }
    // `iss` response parameter hardening (the issuer advertises support).
    if let Some(iss) = params.get("iss") {
        if iss.trim_end_matches('/') != state.config.issuer {
            return fail("issuer mismatch in callback".to_string());
        }
    }
    let (Some(code), Some(returned_state)) = (params.get("code"), params.get("state")) else {
        return fail("callback is missing code or state".to_string());
    };

    let Some(sealed) = cookie_value(&headers, OAUTH_COOKIE) else {
        return fail("missing OAuth transaction cookie".to_string());
    };
    let txn = match ace_id::open_payload::<OauthTxn>(&state.config.session_secret, &sealed) {
        Ok(Some(txn)) => txn,
        Ok(None) => {
            return fail("OAuth transaction cookie expired or was tampered with".to_string())
        }
        Err(err) => return fail(err.to_string()),
    };
    if !crate::auth::csrf::tokens_equal(returned_state, &txn.state) {
        return fail("state mismatch".to_string());
    }

    let redirect_uri = format!("{}/auth/callback", state.config.public_origin);
    let user = match state
        .oidc
        .exchange_and_verify(code, &redirect_uri, &txn.code_verifier, &txn.nonce)
        .await
    {
        Ok(user) => user,
        Err(err) => return fail(err.to_string()),
    };

    // The ID token `sub` is the Ace ID user id; the row must exist in the shared
    // identity database. The profile comes from the database, not from the token.
    let developer_id = user.sub.clone();
    let profile = match load_developer(&state, &developer_id).await {
        Ok(Some(profile)) => profile,
        Ok(None) => return fail("Ace ID account is not provisioned in this project".to_string()),
        Err(err) => return err.into_response(),
    };

    // Session rotation: the browser's previous console session (if any) is
    // replaced by a freshly minted one.
    if let Some(old_token) = cookie_value(&headers, SESSION_COOKIE) {
        if let Ok(Some(old)) = crate::auth::session::lookup_session(&state.pool, &old_token).await {
            let _ = revoke_session(&state.pool, &old.id).await;
        }
    }

    let ttl_seconds = state.config.session_ttl.as_secs() as i64;
    let (raw_token, session) = match create_session(
        &state.pool,
        &developer_id,
        profile.email.as_deref(),
        profile.name.as_deref(),
        ttl_seconds,
    )
    .await
    {
        Ok(created) => created,
        Err(err) => return err.into_response(),
    };

    let cookies = vec![
        cookie_header(
            SESSION_COOKIE,
            &raw_token,
            "/",
            Some(ttl_seconds),
            true,
            state.config.cookie_secure,
            true,
        ),
        cookie_header(
            CSRF_COOKIE,
            &session.csrf_token,
            "/",
            Some(ttl_seconds),
            false,
            state.config.cookie_secure,
            true,
        ),
        clear_txn,
    ];
    tracing::info!(developer_id, "developer signed in");
    redirect_with_cookies("/", cookies)
}

struct DeveloperProfile {
    email: Option<String>,
    name: Option<String>,
    avatar_url: Option<String>,
}

async fn load_developer(
    state: &SharedState,
    developer_id: &str,
) -> Result<Option<DeveloperProfile>, ApiError> {
    // Validate the uuid shape before it reaches SQL so a malformed `sub` cannot
    // produce a database error.
    if uuid::Uuid::parse_str(developer_id).is_err() {
        return Ok(None);
    }
    let row = sqlx::query_as::<
        _,
        (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
    >(
        "SELECT email, username, display_name, avatar_url FROM aceid_users WHERE id = $1::uuid",
    )
    .bind(developer_id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row.map(
        |(email, username, display_name, avatar_url)| DeveloperProfile {
            email,
            name: display_name.or(username),
            avatar_url,
        },
    ))
}

/// `GET /api/me` — the current developer (401 is raised by `require_auth`).
pub async fn me(Extension(ctx): Extension<AuthContext>) -> Response {
    let user = User {
        id: ctx.user.id.clone(),
        email: ctx.user.email.clone(),
        name: ctx.user.name.clone(),
        picture: ctx.user.avatar_url.clone(),
        avatar_url: ctx.user.avatar_url.clone(),
    };
    axum::Json(json!({ "user": user })).into_response()
}

/// `POST /auth/logout` — invalidate the console session and clear cookies.
/// Works with or without a live session (idempotent), guarded by CSRF.
pub async fn logout(State(state): State<SharedState>, headers: HeaderMap) -> Response {
    if let Some(token) = cookie_value(&headers, SESSION_COOKIE) {
        if let Ok(Some(session)) = crate::auth::session::lookup_session(&state.pool, &token).await {
            match revoke_session(&state.pool, &session.id).await {
                Ok(_) => tracing::info!(session_id = %session.id, "developer signed out"),
                Err(err) => return err.into_response(),
            }
        }
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    for cookie in clear_response_cookies(&state) {
        response.headers_mut().append(SET_COOKIE.clone(), cookie);
    }
    response
}
