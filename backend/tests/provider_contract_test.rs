//! Provider contract checks against the real Ace ID deployment.
//!
//! These tests make outbound HTTPS requests to the configured issuer (default
//! `https://identity.ace-base.cc`) and verify the documented OIDC contract the
//! backend depends on: discovery metadata, PKCE support, and the authorization
//! request shape the console produces. They are isolated in their own binary so a
//! provider outage cannot make unrelated suites look broken.

mod common;

use axum::http::{header, StatusCode};
use serde_json::Value;

/// The live issuer to verify; override with AIDC_TEST_ISSUER for staging.
fn issuer() -> String {
    std::env::var("AIDC_TEST_ISSUER").unwrap_or_else(|_| "https://identity.ace-base.cc".to_string())
}

#[tokio::test]
async fn ace_id_discovery_advertises_the_contract_the_backend_uses() {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap();
    let doc: Value = client
        .get(format!(
            "{}/.well-known/openid-configuration",
            issuer().trim_end_matches('/')
        ))
        .send()
        .await
        .expect("issuer discovery must be reachable")
        .json()
        .await
        .expect("discovery must be JSON");

    assert_eq!(doc["issuer"], issuer().trim_end_matches('/'));
    assert_eq!(doc["response_types_supported"], Value::from(vec!["code"]));
    assert!(doc["code_challenge_methods_supported"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "S256"));
    // The console runs as a public client whenever AIDC_OIDC_CLIENT_SECRET is unset, so the
    // issuer must advertise `none`. If the aid-console registration drifts back to a
    // confidential client, sign-in breaks at the token endpoint with no obvious cause; pinning
    // it here turns that into a failing contract test instead of a reported outage.
    assert!(doc["token_endpoint_auth_methods_supported"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "none"));
    assert!(doc["grant_types_supported"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "authorization_code"));
    assert!(doc["id_token_signing_alg_values_supported"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "RS256"));
    for endpoint in ["authorization_endpoint", "token_endpoint", "jwks_uri"] {
        assert!(
            doc[endpoint].is_string(),
            "discovery must advertise {endpoint}"
        );
    }
    // The console's logout clears local cookies first, then may follow this.
    assert!(doc["end_session_endpoint"].is_string());

    // JWKS must expose at least one asymmetric key for ID token verification.
    let jwks: Value = client
        .get(doc["jwks_uri"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let keys = jwks["keys"].as_array().expect("jwks.keys array");
    assert!(!keys.is_empty());
    for key in keys {
        let kty = key["kty"].as_str().unwrap_or("");
        assert!(
            kty == "RSA" || kty == "EC" || kty == "OKP",
            "unexpected key type {kty}"
        );
    }
}

#[tokio::test]
async fn login_redirects_to_the_issuer_with_pkce_and_state() {
    // This app is wired to the real issuer: the login redirect is built from the
    // live discovery document.
    let t = common::setup_with_issuer(&issuer()).await;

    let req = axum::http::Request::builder()
        .method(axum::http::Method::GET)
        .uri("/auth/login")
        .body(axum::body::Body::empty())
        .unwrap();
    use tower::ServiceExt;
    let response = t.app.clone().oneshot(req).await.unwrap();

    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let location = response
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let url = url::Url::parse(&location).unwrap();
    assert_eq!(
        url.origin().ascii_serialization(),
        issuer().trim_end_matches('/')
    );
    let params: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(params["response_type"], "code");
    assert_eq!(params["client_id"], "aidc-test");
    assert_eq!(params["redirect_uri"], "http://console.test/auth/callback");
    assert_eq!(params["code_challenge_method"], "S256");
    assert_eq!(params["scope"], "openid profile email");
    assert!(params["code_challenge"].len() >= 43);
    assert!(params["state"].len() >= 32);
    assert!(params["nonce"].len() >= 32);

    // The transaction is parked in a sealed HttpOnly cookie.
    let cookies: Vec<String> = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect();
    let txn_cookie = cookies
        .iter()
        .find(|c| c.starts_with("aidc_oauth="))
        .expect("transaction cookie");
    assert!(txn_cookie.contains("HttpOnly"));
    assert!(txn_cookie.contains("SameSite=Lax"));
}

#[tokio::test]
async fn callback_rejects_forged_transactions_before_any_token_exchange() {
    let t = common::setup().await;

    // No transaction cookie at all.
    let req = axum::http::Request::builder()
        .method(axum::http::Method::GET)
        .uri("/auth/callback?code=abc&state=xyz")
        .body(axum::body::Body::empty())
        .unwrap();
    use tower::ServiceExt;
    let response = t.app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response.headers().get(header::LOCATION).unwrap(),
        "/?auth=failed"
    );

    // Garbage transaction cookie: rejected before any network round trip.
    let req = axum::http::Request::builder()
        .method(axum::http::Method::GET)
        .uri("/auth/callback?code=abc&state=xyz")
        .header(header::COOKIE, "aidc_oauth=not-a-sealed-payload")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = t.app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);

    // Provider-side error response is surfaced as a failed sign-in, not a crash.
    let req = axum::http::Request::builder()
        .method(axum::http::Method::GET)
        .uri("/auth/callback?error=access_denied&error_description=user+cancelled")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = t.app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response.headers().get(header::LOCATION).unwrap(),
        "/?auth=failed"
    );

    // Issuer response-parameter spoofing is rejected.
    let req = axum::http::Request::builder()
        .method(axum::http::Method::GET)
        .uri("/auth/callback?code=abc&state=xyz&iss=https://evil.example")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = t.app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response.headers().get(header::LOCATION).unwrap(),
        "/?auth=failed"
    );
}
