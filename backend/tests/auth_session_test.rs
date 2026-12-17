//! Authentication, session lifecycle and CSRF behavior.

mod common;

use axum::http::StatusCode;
use serde_json::json;

use aidc_backend::auth::session::{lookup_session, prune_expired, revoke_session};

#[tokio::test]
async fn me_requires_a_session_and_returns_the_developer() {
    let t = common::setup().await;

    let anonymous = common::get_unauthed(&t.app, "/api/me").await;
    common::assert_status(&anonymous, StatusCode::UNAUTHORIZED);
    assert_eq!(anonymous.body["code"], "AUTH_REQUIRED");

    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;
    let response = common::get(&t.app, &user, "/api/me").await;
    common::assert_status(&response, StatusCode::OK);
    assert_eq!(response.body["user"]["id"], json!(user.id));
    assert_eq!(response.body["user"]["email"], json!("dev@example.test"));
}

#[tokio::test]
async fn session_lookup_rejects_forged_and_revoked_tokens() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;

    assert!(lookup_session(&t.pool, &user.session_token)
        .await
        .unwrap()
        .is_some());
    assert!(lookup_session(&t.pool, "forged-token")
        .await
        .unwrap()
        .is_none());

    // Revoking the session drops it immediately.
    let session = lookup_session(&t.pool, &user.session_token)
        .await
        .unwrap()
        .unwrap();
    assert!(revoke_session(&t.pool, &session.id).await.unwrap());
    assert!(lookup_session(&t.pool, &user.session_token)
        .await
        .unwrap()
        .is_none());

    // Expired sessions never resolve.
    let (token, _) = aidc_backend::auth::session::create_session(
        &t.pool,
        &user.id,
        Some("dev@example.test"),
        Some("Dev"),
        -10,
    )
    .await
    .unwrap();
    assert!(lookup_session(&t.pool, &token).await.unwrap().is_none());
    let pruned = prune_expired(&t.pool).await.unwrap();
    assert!(pruned >= 1);
}

#[tokio::test]
async fn mutations_require_a_valid_csrf_token() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;
    let cookie = format!(
        "aidc_session={}; aidc_csrf={}",
        user.session_token, user.csrf_token
    );

    // Missing header.
    let response = common::post_raw(
        &t.app,
        Some(&cookie),
        None,
        None,
        "/api/applications",
        json!({"name": "x"}),
    )
    .await;
    common::assert_status(&response, StatusCode::FORBIDDEN);
    assert_eq!(response.body["code"], "CSRF_TOKEN");

    // Header/cookie pair that does not match the server-side session token.
    let response = common::post_raw(
        &t.app,
        Some(&cookie),
        Some("forged-token"),
        None,
        "/api/applications",
        json!({"name": "x"}),
    )
    .await;
    common::assert_status(&response, StatusCode::FORBIDDEN);

    // Cookie tampering (double-submit pair replaced wholesale) fails the binding.
    let tampered = format!("aidc_session={}; aidc_csrf=other", user.session_token);
    let response = common::post_raw(
        &t.app,
        Some(&tampered),
        Some("other"),
        None,
        "/api/applications",
        json!({"name": "x"}),
    )
    .await;
    common::assert_status(&response, StatusCode::FORBIDDEN);

    // Disallowed Origin.
    let response = common::post_raw(
        &t.app,
        Some(&cookie),
        Some(&user.csrf_token),
        Some("https://evil.example"),
        "/api/applications",
        json!({"name": "x"}),
    )
    .await;
    common::assert_status(&response, StatusCode::FORBIDDEN);
    assert_eq!(response.body["code"], "CSRF_ORIGIN");

    // Valid pair sails through validation far enough to hit field validation.
    let response = common::post_raw(
        &t.app,
        Some(&cookie),
        Some(&user.csrf_token),
        Some("http://console.test"),
        "/api/applications",
        json!({"name": ""}),
    )
    .await;
    common::assert_status(&response, StatusCode::BAD_REQUEST);
    assert_eq!(response.body["code"], "INVALID_NAME");
}

#[tokio::test]
async fn logout_is_idempotent_and_clears_cookies() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;

    // First logout invalidates the session.
    let response = common::post_raw(
        &t.app,
        Some(&format!(
            "aidc_session={}; aidc_csrf={}",
            user.session_token, user.csrf_token
        )),
        Some(&user.csrf_token),
        None,
        "/auth/logout",
        json!({}),
    )
    .await;
    common::assert_status(&response, StatusCode::NO_CONTENT);
    let cookies: Vec<String> = response
        .headers
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect();
    assert!(
        cookies.iter().any(|c| c.starts_with("aidc_session=;")),
        "{cookies:?}"
    );
    assert!(
        cookies.iter().any(|c| c.starts_with("aidc_csrf=;")),
        "{cookies:?}"
    );

    // Session is gone afterwards.
    let me = common::get(&t.app, &user, "/api/me").await;
    common::assert_status(&me, StatusCode::UNAUTHORIZED);

    // Second logout (stale cookies) still succeeds.
    let response = common::post_raw(
        &t.app,
        Some(&format!(
            "aidc_session={}; aidc_csrf={}",
            user.session_token, user.csrf_token
        )),
        Some(&user.csrf_token),
        None,
        "/auth/logout",
        json!({}),
    )
    .await;
    common::assert_status(&response, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn health_endpoints_answer_without_a_session() {
    let t = common::setup().await;

    let health = common::get_unauthed(&t.app, "/api/health").await;
    common::assert_status(&health, StatusCode::OK);
    assert_eq!(health.body["ok"], json!(true));

    let live = common::get_unauthed(&t.app, "/healthz").await;
    common::assert_status(&live, StatusCode::OK);

    let ready = common::get_unauthed(&t.app, "/readyz").await;
    common::assert_status(&ready, StatusCode::OK);

    // Security headers land on every response.
    assert_eq!(
        live.headers.get("x-content-type-options").unwrap(),
        "nosniff"
    );
    assert_eq!(live.headers.get("x-frame-options").unwrap(), "DENY");
    assert!(live.headers.get("x-request-id").is_some());
}
