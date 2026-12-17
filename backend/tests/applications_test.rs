//! Application CRUD and sub-resources through the HTTP surface.

mod common;

use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn application_lifecycle_and_subresources() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;

    // Create.
    let app = common::create_app(&t, &user, "Lifecycle App").await;
    let app_id = app["id"].as_str().unwrap().to_string();
    assert_eq!(app["name"], "Lifecycle App");
    assert_eq!(app["application_type"], "web");
    let client_id = app["client_id"].as_str().unwrap().to_string();
    assert!(client_id.starts_with("lifecycle-"), "{client_id}");

    // The OAuth client registration exists and starts PKCE-only with openid.
    let (token_method, scopes, uris): (String, Vec<String>, Vec<String>) = sqlx::query_as(
        "SELECT token_endpoint_auth_method, scopes, redirect_uris FROM aceid_clients WHERE client_id = $1",
    )
    .bind(&client_id)
    .fetch_one(&t.pool)
    .await
    .unwrap();
    assert_eq!(token_method, "none");
    assert!(scopes.contains(&"openid".to_string()));
    assert!(uris.is_empty());

    // Read back.
    let response = common::get(&t.app, &user, &format!("/api/applications/{app_id}")).await;
    common::assert_status(&response, StatusCode::OK);
    assert_eq!(response.body["application"]["id"], json!(app_id));

    // Update + registry sync.
    let response = common::patch(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}"),
        json!({"name": "Renamed App", "origin_url": "https://renamed.example.test", "application_type": "native"}),
    )
    .await;
    common::assert_status(&response, StatusCode::OK);
    assert_eq!(response.body["application"]["name"], "Renamed App");
    let (client_uri, application_type): (Option<String>, String) = sqlx::query_as(
        "SELECT client_uri, application_type FROM aceid_clients WHERE client_id = $1",
    )
    .bind(&client_id)
    .fetch_one(&t.pool)
    .await
    .unwrap();
    assert_eq!(client_uri.as_deref(), Some("https://renamed.example.test"));
    assert_eq!(application_type, "native");

    // Redirect URIs: add, list, registry sync, remove.
    let response = common::post(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/redirect-uris"),
        json!({"uri": "https://app.example.test/callback"}),
    )
    .await;
    common::assert_status(&response, StatusCode::CREATED);
    let uri_id = response.body["redirect_uri"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/redirect-uris"),
    )
    .await;
    assert_eq!(
        response.body["redirect_uris"][0]["uri"],
        "https://app.example.test/callback"
    );
    let uris: Vec<String> = sqlx::query_as::<_, (Vec<String>,)>(
        "SELECT redirect_uris FROM aceid_clients WHERE client_id = $1",
    )
    .bind(&client_id)
    .fetch_one(&t.pool)
    .await
    .unwrap()
    .0;
    assert_eq!(uris, vec!["https://app.example.test/callback".to_string()]);

    let response = common::delete(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/redirect-uris/{uri_id}"),
    )
    .await;
    assert_eq!(response.body["deleted"], json!(true));
    let uris: (Vec<String>,) =
        sqlx::query_as("SELECT redirect_uris FROM aceid_clients WHERE client_id = $1")
            .bind(&client_id)
            .fetch_one(&t.pool)
            .await
            .unwrap();
    assert!(uris.0.is_empty());

    // Scopes.
    let response = common::put(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/scopes"),
        json!({"scopes": ["openid", "profile"]}),
    )
    .await;
    assert_eq!(response.body["scopes"], json!(["openid", "profile"]));
    let scopes: (Vec<String>,) =
        sqlx::query_as("SELECT scopes FROM aceid_clients WHERE client_id = $1")
            .bind(&client_id)
            .fetch_one(&t.pool)
            .await
            .unwrap();
    assert_eq!(scopes.0, vec!["openid".to_string(), "profile".to_string()]);

    let response = common::put(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/scopes"),
        json!({"scopes": ["profile"]}),
    )
    .await;
    common::assert_status(&response, StatusCode::BAD_REQUEST);
    assert_eq!(response.body["code"], "INVALID_SCOPE");

    // Branding + presentation sync.
    let response = common::put(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/branding"),
        json!({"display_name": "Pretty App", "logo_url": "https://cdn.example.test/logo.png", "accent_color": "#f97316"}),
    )
    .await;
    assert_eq!(response.body["branding"]["display_name"], "Pretty App");
    assert_eq!(response.body["branding"]["accent_color"], "#F97316");
    let (name, logo): (String, Option<String>) =
        sqlx::query_as("SELECT name, logo_uri FROM aceid_clients WHERE client_id = $1")
            .bind(&client_id)
            .fetch_one(&t.pool)
            .await
            .unwrap();
    assert_eq!(name, "Pretty App");
    assert_eq!(logo.as_deref(), Some("https://cdn.example.test/logo.png"));

    // Credentials: rotate twice; the first secret is revoked by the second rotation.
    let response = common::post(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/credentials/rotate"),
        json!({}),
    )
    .await;
    let first_secret = response.body["credential"]["secret"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(first_secret.starts_with("aidcs_"));
    assert_eq!(
        response.body["credential"]["secret_prefix"]
            .as_str()
            .unwrap()
            .len(),
        18
    );
    let first_id = response.body["credential"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let response = common::post(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/credentials/rotate"),
        json!({}),
    )
    .await;
    let second_id = response.body["credential"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(first_id, second_id);

    // Listing shows no secret material and reports revocation state.
    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/credentials"),
    )
    .await;
    let credentials = response.body["credentials"].as_array().unwrap();
    assert_eq!(credentials.len(), 2);
    for credential in credentials {
        assert!(credential.get("secret").is_none());
    }

    // Revoke the live one.
    let response = common::delete(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/credentials/{second_id}"),
    )
    .await;
    assert_eq!(response.body["revoked"], json!(true));
    let response = common::delete(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/credentials/{second_id}"),
    )
    .await;
    assert_eq!(
        response.body["revoked"],
        json!(false),
        "revocation is idempotent"
    );

    // Secret hashes are stored, never raw secrets.
    let hashes: Vec<(String,)> = sqlx::query_as(
        "SELECT secret_hash FROM application_credentials WHERE application_id = $1::uuid",
    )
    .bind(&app_id)
    .fetch_all(&t.pool)
    .await
    .unwrap();
    assert_eq!(hashes.len(), 2);
    for (hash,) in hashes {
        assert_eq!(hash.len(), 64);
        assert!(!first_secret.contains(&hash));
    }

    // Activity feed records the lifecycle without uptime noise.
    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/activity?limit=50"),
    )
    .await;
    let events: Vec<&str> = response.body["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["event_type"].as_str().unwrap())
        .collect();
    assert!(events.contains(&"application.created"));
    assert!(events.contains(&"redirect_uri.added"));
    assert!(events.contains(&"scopes.updated"));
    assert!(events.contains(&"credential.rotated"));
    assert!(events.contains(&"credential.revoked"));
    assert!(events.contains(&"branding.updated"));

    // Delete removes the application and its OAuth registration.
    let response = common::delete(&t.app, &user, &format!("/api/applications/{app_id}")).await;
    assert_eq!(response.body["deleted"], json!(true));
    let (clients, apps): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM aceid_clients WHERE client_id = $1), \
                (SELECT count(*) FROM applications WHERE id = $2::uuid)",
    )
    .bind(&client_id)
    .bind(&app_id)
    .fetch_one(&t.pool)
    .await
    .unwrap();
    assert_eq!(
        clients, 0,
        "client registration must be removed with the app"
    );
    assert_eq!(apps, 0);
}

#[tokio::test]
async fn create_validates_input_and_enforces_the_application_limit() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;

    let response = common::post(&t.app, &user, "/api/applications", json!({"name": "   "})).await;
    common::assert_status(&response, StatusCode::BAD_REQUEST);

    let response = common::post(
        &t.app,
        &user,
        "/api/applications",
        json!({"name": "x", "origin_url": "http://not-loopback.example"}),
    )
    .await;
    common::assert_status(&response, StatusCode::BAD_REQUEST);
    assert_eq!(response.body["code"], "INVALID_ORIGIN");

    let response = common::post(
        &t.app,
        &user,
        "/api/applications",
        json!({"name": "x", "application_type": "desktop"}),
    )
    .await;
    common::assert_status(&response, StatusCode::BAD_REQUEST);
    assert_eq!(response.body["code"], "INVALID_APPLICATION_TYPE");

    // Fill up to the limit of 7.
    for i in 0..7 {
        let response = common::post(
            &t.app,
            &user,
            "/api/applications",
            json!({"name": format!("App {i}"), "description": ""}),
        )
        .await;
        common::assert_status(&response, StatusCode::CREATED);
    }
    let response = common::post(
        &t.app,
        &user,
        "/api/applications",
        json!({"name": "One too many"}),
    )
    .await;
    common::assert_status(&response, StatusCode::CONFLICT);
    assert_eq!(response.body["code"], "APPLICATION_LIMIT_REACHED");
}

#[tokio::test]
async fn redirect_uri_validation_is_enforced_server_side() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;
    let app = common::create_app(&t, &user, "Redirect Rules").await;
    let app_id = app["id"].as_str().unwrap();

    for (uri, code) in [
        ("http://evil.example/cb", "INVALID_REDIRECT_URI"),
        ("https://app.example/cb#frag", "INVALID_REDIRECT_URI"),
        ("javascript:alert(1)", "INVALID_REDIRECT_URI"),
        ("", "INVALID_REDIRECT_URI"),
    ] {
        let response = common::post(
            &t.app,
            &user,
            &format!("/api/applications/{app_id}/redirect-uris"),
            json!({"uri": uri}),
        )
        .await;
        common::assert_status(&response, StatusCode::BAD_REQUEST);
        assert_eq!(response.body["code"], json!(code), "for {uri}");
    }

    // Custom schemes (native apps) and loopback http are accepted.
    for uri in ["com.example:/callback", "http://127.0.0.1:7357/callback"] {
        let response = common::post(
            &t.app,
            &user,
            &format!("/api/applications/{app_id}/redirect-uris"),
            json!({"uri": uri}),
        )
        .await;
        common::assert_status(&response, StatusCode::CREATED);
    }

    // Duplicates are rejected by the schema.
    let response = common::post(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/redirect-uris"),
        json!({"uri": "com.example:/callback"}),
    )
    .await;
    common::assert_status(&response, StatusCode::CONFLICT);
}
