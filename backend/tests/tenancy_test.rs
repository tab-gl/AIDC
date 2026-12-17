//! Cross-tenant isolation: a developer can never observe or touch another
//! developer's applications, activity, credentials, users or sessions.

mod common;

use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn cross_tenant_access_is_denied_everywhere() {
    let t = common::setup().await;
    let alice = common::make_user(&t, &format!("{}@example.test", common::unique("alice"))).await;
    let mallory =
        common::make_user(&t, &format!("{}@example.test", common::unique("mallory"))).await;

    let app = common::create_app(&t, &alice, "Alice Private App").await;
    let app_id = app["id"].as_str().unwrap().to_string();

    // Add a redirect URI + credential + branding as Alice so there is something to steal.
    common::post(
        &t.app,
        &alice,
        &format!("/api/applications/{app_id}/redirect-uris"),
        json!({"uri": "https://alice.example.test/cb"}),
    )
    .await;
    common::post(
        &t.app,
        &alice,
        &format!("/api/applications/{app_id}/credentials/rotate"),
        json!({}),
    )
    .await;

    // Mallory sees nothing in her list and gets 404s on every direct probe.
    let response = common::get(&t.app, &mallory, "/api/applications").await;
    assert_eq!(response.body["applications"].as_array().unwrap().len(), 0);

    for (method, path) in [
        ("GET", format!("/api/applications/{app_id}")),
        ("GET", format!("/api/applications/{app_id}/activity")),
        ("GET", format!("/api/applications/{app_id}/redirect-uris")),
        ("GET", format!("/api/applications/{app_id}/scopes")),
        ("GET", format!("/api/applications/{app_id}/credentials")),
        ("GET", format!("/api/applications/{app_id}/branding")),
        ("GET", format!("/api/applications/{app_id}/sessions")),
        ("GET", format!("/api/applications/{app_id}/uptime")),
    ] {
        let response = match method {
            "GET" => common::get(&t.app, &mallory, &path).await,
            _ => unreachable!(),
        };
        common::assert_status(&response, StatusCode::NOT_FOUND);
        assert_eq!(
            response.body["code"], "NOT_FOUND",
            "{path} must 404 for other tenants"
        );
    }

    // Mutations are equally denied.
    let response = common::patch(
        &t.app,
        &mallory,
        &format!("/api/applications/{app_id}"),
        json!({"name": "stolen"}),
    )
    .await;
    common::assert_status(&response, StatusCode::NOT_FOUND);

    let response = common::post(
        &t.app,
        &mallory,
        &format!("/api/applications/{app_id}/credentials/rotate"),
        json!({}),
    )
    .await;
    common::assert_status(&response, StatusCode::NOT_FOUND);

    let response = common::delete(&t.app, &mallory, &format!("/api/applications/{app_id}")).await;
    common::assert_status(&response, StatusCode::NOT_FOUND);

    // Alice's data is untouched.
    let response = common::get(&t.app, &alice, &format!("/api/applications/{app_id}")).await;
    assert_eq!(response.body["application"]["name"], "Alice Private App");
}

#[tokio::test]
async fn feeds_and_searches_are_owner_scoped() {
    let t = common::setup().await;
    let alice = common::make_user(&t, &format!("{}@example.test", common::unique("alice"))).await;
    let mallory =
        common::make_user(&t, &format!("{}@example.test", common::unique("mallory"))).await;

    common::create_app(&t, &alice, "Alice Scopes App").await;

    // Global activity shows Alice's events for Alice only.
    let response = common::get(&t.app, &alice, "/api/activity?limit=50").await;
    let events = response.body["events"].as_array().unwrap();
    assert!(!events.is_empty());
    let response = common::get(&t.app, &mallory, "/api/activity?limit=50").await;
    assert_eq!(response.body["events"].as_array().unwrap().len(), 0);

    // Users who consented to Alice's client are visible to Alice only.
    let client_id: (String,) =
        sqlx::query_as("SELECT client_id FROM applications WHERE owner_id = $1::uuid LIMIT 1")
            .bind(&alice.id)
            .fetch_one(&t.pool)
            .await
            .unwrap();
    let consented_name = common::unique("consented");
    let consented_email = format!("{consented_name}@example.test");
    sqlx::query("INSERT INTO aceid_users (email, username) VALUES ($1, $2)")
        .bind(&consented_email)
        .bind(&consented_name)
        .execute(&t.pool)
        .await
        .unwrap();
    let consented: (String,) = sqlx::query_as("SELECT id::text FROM aceid_users WHERE email = $1")
        .bind(&consented_email)
        .fetch_one(&t.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO aceid_consents (user_id, client_id) VALUES ($1::uuid, $2)")
        .bind(&consented.0)
        .bind(&client_id.0)
        .execute(&t.pool)
        .await
        .unwrap();

    let response = common::get(
        &t.app,
        &alice,
        &format!("/api/users/search?q={consented_name}"),
    )
    .await;
    let users = response.body["users"].as_array().unwrap();
    assert_eq!(
        users.len(),
        1,
        "Alice sees the user who consented to her app"
    );
    assert_eq!(users[0]["email"], json!(consented_email));

    let response = common::get(
        &t.app,
        &mallory,
        &format!("/api/users/search?q={consented_name}"),
    )
    .await;
    assert_eq!(
        response.body["users"].as_array().unwrap().len(),
        0,
        "Mallory must not see Alice's audience"
    );

    // Session visibility is scoped through consents too.
    let session_id: (String,) = sqlx::query_as(
        "INSERT INTO aceid_sessions (user_id, token_hash, expires_at) \
         VALUES ($1::uuid, $2, now() + interval '1 hour') RETURNING id::text",
    )
    .bind(&consented.0)
    .bind(common::unique("hash"))
    .fetch_one(&t.pool)
    .await
    .unwrap();
    let _ = session_id;

    let app_id: (String,) =
        sqlx::query_as("SELECT id::text FROM applications WHERE owner_id = $1::uuid LIMIT 1")
            .bind(&alice.id)
            .fetch_one(&t.pool)
            .await
            .unwrap();
    let response = common::get(
        &t.app,
        &alice,
        &format!("/api/applications/{}/sessions?status=active", app_id.0),
    )
    .await;
    assert_eq!(response.body["sessions"].as_array().unwrap().len(), 1);

    let response = common::get(
        &t.app,
        &mallory,
        &format!("/api/applications/{}/sessions?status=active", app_id.0),
    )
    .await;
    common::assert_status(&response, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn auth_events_are_bucketed_per_owner() {
    let t = common::setup().await;
    let alice = common::make_user(&t, &format!("{}@example.test", common::unique("alice"))).await;
    let mallory =
        common::make_user(&t, &format!("{}@example.test", common::unique("mallory"))).await;

    let alice_app = common::create_app(&t, &alice, "Alice Events App").await;
    let mallory_app = common::create_app(&t, &mallory, "Mallory Events App").await;
    let alice_client = alice_app["client_id"].as_str().unwrap();
    let mallory_client = mallory_app["client_id"].as_str().unwrap();

    for (client, event, user) in [
        (alice_client, "login.success", "user-1"),
        (alice_client, "login.failed", "user-2"),
        (mallory_client, "login.success", "user-3"),
    ] {
        sqlx::query(
            "INSERT INTO aceid_auth_events (client_id, user_id, event_type) VALUES ($1, $2, $3)",
        )
        .bind(client)
        .bind(user)
        .bind(event)
        .execute(&t.pool)
        .await
        .unwrap();
    }

    let response = common::get(&t.app, &alice, "/api/analytics/logins?days=7").await;
    assert_eq!(response.body["total"], json!(1));
    assert_eq!(response.body["failedAttempts"], json!(1));
    assert_eq!(response.body["uniqueUsers"], json!(2));

    let response = common::get(&t.app, &mallory, "/api/analytics/logins?days=7").await;
    assert_eq!(response.body["total"], json!(1));
    assert_eq!(response.body["failedAttempts"], json!(0));
    assert_eq!(response.body["uniqueUsers"], json!(1));
}
