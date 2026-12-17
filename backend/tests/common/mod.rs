//! Shared test harness.
//!
//! Integration tests run against a real, **disposable** PostgreSQL database
//! (CI runs a `postgres` service container and exports `AIDC_TEST_DATABASE_URL`).
//!
//! The suite bootstraps minimal stand-ins for the Ace ID identity tables that the
//! AIDC schema references (`aceid_users`, `aceid_clients`, `aceid_sessions`,
//! `aceid_consents`, `aceid_auth_events`) when they are missing, then applies the
//! real migrations. A safety guard refuses to run against a database that carries
//! the full Ace ID identity schema (i.e. the shared production project): these
//! tests truncate and rewrite AIDC data and must only ever hit a scratch database.

#![allow(dead_code)]

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use axum::Router;
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

use aidc_backend::auth::session::{create_session, random_token};
use aidc_backend::config::{ClientSecretSync, Config};
use aidc_backend::state::{AppState, SharedState};

pub struct TestApp {
    pub app: Router,
    pub state: SharedState,
    pub pool: PgPool,
}

/// Identity table stand-ins for a scratch database. `CREATE TABLE IF NOT EXISTS`
/// keeps this a no-op where the real identity tables already exist.
const IDENTITY_STANDINS: &[&str] = &[
    // Each stand-in is a guarded DO block: concurrent test processes race on
    // first creation (`CREATE TABLE IF NOT EXISTS` still collides in pg_type),
    // so duplicate-object errors are swallowed.
    r#"DO $$ BEGIN
        CREATE TABLE IF NOT EXISTS aceid_users (
            id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
            email text NOT NULL,
            username text NOT NULL,
            display_name text,
            avatar_url text,
            email_verified boolean NOT NULL DEFAULT false,
            frozen_at timestamptz,
            onboarding_completed_at timestamptz,
            created_at timestamptz NOT NULL DEFAULT now(),
            updated_at timestamptz NOT NULL DEFAULT now()
        );
    EXCEPTION WHEN duplicate_table OR duplicate_object OR unique_violation THEN NULL; END $$;"#,
    r#"DO $$ BEGIN
        CREATE TABLE IF NOT EXISTS aceid_clients (
            client_id text PRIMARY KEY,
            client_secret text,
            name text NOT NULL,
            logo_uri text,
            client_uri text,
            policy_uri text,
            tos_uri text,
            owner_id uuid,
            redirect_uris text[] NOT NULL DEFAULT '{}',
            post_logout_redirect_uris text[] NOT NULL DEFAULT '{}',
            grant_types text[] NOT NULL DEFAULT '{authorization_code}',
            response_types text[] NOT NULL DEFAULT '{code}',
            scopes text[] NOT NULL DEFAULT '{openid}',
            application_type text NOT NULL DEFAULT 'web',
            token_endpoint_auth_method text NOT NULL DEFAULT 'client_secret_basic',
            is_official boolean NOT NULL DEFAULT false,
            created_at timestamptz NOT NULL DEFAULT now(),
            updated_at timestamptz NOT NULL DEFAULT now()
        );
    EXCEPTION WHEN duplicate_table OR duplicate_object OR unique_violation THEN NULL; END $$;"#,
    r#"DO $$ BEGIN
        CREATE TABLE IF NOT EXISTS aceid_sessions (
            id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
            user_id uuid NOT NULL,
            token_hash text NOT NULL,
            created_at timestamptz NOT NULL DEFAULT now(),
            expires_at timestamptz NOT NULL,
            last_seen_at timestamptz,
            authenticated_at timestamptz,
            revoked_at timestamptz,
            ip_address text,
            user_agent text,
            browser_id text,
            country text
        );
    EXCEPTION WHEN duplicate_table OR duplicate_object OR unique_violation THEN NULL; END $$;"#,
    r#"DO $$ BEGIN
        CREATE TABLE IF NOT EXISTS aceid_consents (
            id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
            user_id uuid NOT NULL,
            client_id text NOT NULL,
            scopes text[] NOT NULL DEFAULT '{}',
            created_at timestamptz NOT NULL DEFAULT now(),
            updated_at timestamptz NOT NULL DEFAULT now()
        );
    EXCEPTION WHEN duplicate_table OR duplicate_object OR unique_violation THEN NULL; END $$;"#,
    r#"DO $$ BEGIN
        CREATE TABLE IF NOT EXISTS aceid_auth_events (
            id bigserial PRIMARY KEY,
            client_id text NOT NULL,
            user_id text,
            event_type text NOT NULL,
            metadata jsonb NOT NULL DEFAULT '{}'::jsonb,
            created_at timestamptz NOT NULL DEFAULT now()
        );
    EXCEPTION WHEN duplicate_table OR duplicate_object OR unique_violation THEN NULL; END $$;"#,
];

pub fn test_database_url() -> String {
    std::env::var("AIDC_TEST_DATABASE_URL").unwrap_or_else(|_| {
        panic!("AIDC_TEST_DATABASE_URL must point at a disposable PostgreSQL database")
    })
}

/// Refuse to run destructive tests against the shared identity database.
async fn assert_scratch_database(pool: &PgPool) {
    let (identity_tables,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM information_schema.tables \
         WHERE table_schema = 'public' AND table_name LIKE 'aceid\\_%'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    // The live identity project carries dozens of `aceid_*` tables; a scratch
    // database only has the five stand-ins created above.
    assert!(
        identity_tables <= 6,
        "refusing to run destructive tests: target database has {identity_tables} aceid_* tables \
         and looks like a full identity deployment"
    );
}

pub async fn setup() -> TestApp {
    setup_with_issuer("https://identity.test").await
}

/// Like [`setup`], but points the Ace ID issuer at the given URL. Used by the
/// provider-contract suite, which talks to the real deployment.
pub async fn setup_with_issuer(issuer: &str) -> TestApp {
    let database_url = test_database_url();
    let pool = aidc_backend::database::build_pool(&database_url).expect("test database pool");

    for stmt in IDENTITY_STANDINS {
        sqlx::query(stmt)
            .execute(&pool)
            .await
            .expect("identity stand-in DDL");
    }
    assert_scratch_database(&pool).await;
    aidc_backend::database::run_migrations(&pool)
        .await
        .expect("migrations apply to a scratch database");
    // Tests isolate through unique owner accounts, so parallel runs never share rows.

    let config = Config {
        database_url,
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        public_origin: "http://console.test".to_string(),
        issuer: issuer.trim_end_matches('/').to_string(),
        oidc_client_id: "aidc-test".to_string(),
        oidc_client_secret: None,
        session_secret: "test-session-secret-at-least-32-chars-long".to_string(),
        allowed_origins: vec!["http://console.test".to_string()],
        trust_proxy: false,
        cookie_secure: false,
        session_ttl: std::time::Duration::from_secs(3600),
        max_applications: 7,
        max_redirect_uris: 20,
        rate_limit_per_minute: 100_000,
        auth_rate_limit_per_minute: 10_000,
        uptime_rate_limit_per_minute: 1_000,
        max_body_bytes: 65_536,
        client_secret_sync: ClientSecretSync::RecordOnly,
    };
    let state: SharedState = Arc::new(AppState::new(config, pool.clone()));
    let app = aidc_backend::routes::router(state.clone());
    TestApp { app, state, pool }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Insert an Ace ID user and return its id (string).
pub async fn seed_user(pool: &PgPool, email: &str) -> String {
    let row: (String,) = sqlx::query_as(
        "INSERT INTO aceid_users (email, username) VALUES ($1, $2) RETURNING id::text",
    )
    .bind(email)
    .bind(email.split('@').next().unwrap_or("user"))
    .fetch_one(pool)
    .await
    .unwrap();
    row.0
}

/// Create a console session for the user; returns (session_token, csrf_token).
pub async fn seed_session(pool: &PgPool, user_id: &str) -> (String, String) {
    let (token, session) =
        create_session(pool, user_id, Some("dev@example.test"), Some("Dev"), 3600)
            .await
            .unwrap();
    (token, session.csrf_token)
}

/// A signed-in test user with ready-made cookie values.
pub struct TestUser {
    pub id: String,
    pub session_token: String,
    pub csrf_token: String,
}

pub async fn make_user(t: &TestApp, email: &str) -> TestUser {
    let id = seed_user(&t.pool, email).await;
    let (session_token, csrf_token) = seed_session(&t.pool, &id).await;
    TestUser {
        id,
        session_token,
        csrf_token,
    }
}

// ---------------------------------------------------------------------------
// Request helpers
// ---------------------------------------------------------------------------

pub struct TestResponse {
    pub status: StatusCode,
    pub body: Value,
    pub headers: header::HeaderMap,
}

impl TestResponse {
    pub fn json(&self) -> &Value {
        &self.body
    }
}

fn cookie_header(user: &TestUser) -> String {
    format!(
        "aidc_session={}; aidc_csrf={}",
        user.session_token, user.csrf_token
    )
}

async fn send(app: &Router, req: Request<Body>) -> TestResponse {
    let response: Response = app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    TestResponse {
        status,
        body,
        headers,
    }
}

pub async fn get(app: &Router, user: &TestUser, path: &str) -> TestResponse {
    let req = Request::builder()
        .method(Method::GET)
        .uri(path)
        .header(header::COOKIE, cookie_header(user))
        .body(Body::empty())
        .unwrap();
    send(app, req).await
}

pub async fn get_unauthed(app: &Router, path: &str) -> TestResponse {
    let req = Request::builder()
        .method(Method::GET)
        .uri(path)
        .body(Body::empty())
        .unwrap();
    send(app, req).await
}

fn mutation(
    _app: &Router,
    user: &TestUser,
    method: Method,
    path: &str,
    body: Value,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::COOKIE, cookie_header(user))
        .header("x-csrf-token", user.csrf_token.clone())
        .header(header::CONTENT_TYPE, "application/json");
    // Same-origin browser requests carry an Origin header; include one so the
    // origin check is exercised on every mutation.
    builder = builder.header(header::ORIGIN, "http://console.test");
    builder.body(Body::from(body.to_string())).unwrap()
}

pub async fn post(app: &Router, user: &TestUser, path: &str, body: Value) -> TestResponse {
    send(app, mutation(app, user, Method::POST, path, body)).await
}

pub async fn put(app: &Router, user: &TestUser, path: &str, body: Value) -> TestResponse {
    send(app, mutation(app, user, Method::PUT, path, body)).await
}

pub async fn patch(app: &Router, user: &TestUser, path: &str, body: Value) -> TestResponse {
    send(app, mutation(app, user, Method::PATCH, path, body)).await
}

pub async fn delete(app: &Router, user: &TestUser, path: &str) -> TestResponse {
    send(app, mutation(app, user, Method::DELETE, path, Value::Null)).await
}

/// Mutation request with explicit control over CSRF headers (for guard tests).
pub async fn post_raw(
    app: &Router,
    cookie: Option<&str>,
    csrf_header: Option<&str>,
    origin: Option<&str>,
    path: &str,
    body: Value,
) -> TestResponse {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if let Some(csrf) = csrf_header {
        builder = builder.header("x-csrf-token", csrf);
    }
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    send(app, builder.body(Body::from(body.to_string())).unwrap()).await
}

/// Create an application through the API and return its JSON object.
pub async fn create_app(t: &TestApp, user: &TestUser, name: &str) -> Value {
    let response = post(
        &t.app,
        user,
        "/api/applications",
        serde_json::json!({
            "name": name,
            "description": "test application",
            "origin_url": "https://app.example.test",
            "application_type": "web"
        }),
    )
    .await;
    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    response.body["application"].clone()
}

/// Random identifier helper for unique fixture names.
pub fn unique(prefix: &str) -> String {
    format!("{prefix}-{}", &random_token()[..8])
}

/// Status-code assertion helper with a useful message.
pub fn assert_status(response: &TestResponse, expected: StatusCode) {
    assert_eq!(
        response.status, expected,
        "expected {expected}, got {} with body {:?}",
        response.status, response.body
    );
}
