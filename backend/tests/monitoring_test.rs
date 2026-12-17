//! Uptime monitoring: SSRF guard rails at the API boundary, probe bookkeeping,
//! and report aggregation.

mod common;

use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn uptime_reports_aggregate_probe_history() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;
    let app = common::create_app(&t, &user, "Uptime App").await;
    let app_id = app["id"].as_str().unwrap();

    // Seed probe history directly (the probe network path is covered by unit
    // tests; here the report math is under test).
    for success in [true, true, false] {
        sqlx::query(
            "INSERT INTO application_activity (application_id, event_type, success, metadata) \
             VALUES ($1::uuid, 'uptime.check', $2, '{}')",
        )
        .bind(app_id)
        .bind(success)
        .execute(&t.pool)
        .await
        .unwrap();
    }
    // An ordinary event must not pollute the uptime math.
    sqlx::query(
        "INSERT INTO application_activity (application_id, event_type, success) \
         VALUES ($1::uuid, 'application.updated', false)",
    )
    .bind(app_id)
    .execute(&t.pool)
    .await
    .unwrap();

    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/uptime?days=30"),
    )
    .await;
    common::assert_status(&response, StatusCode::OK);
    let report = &response.body;
    assert_eq!(report["days"], json!(30));
    assert_eq!(report["summary"]["total_checks"], json!(3));
    assert_eq!(report["summary"]["successful_checks"], json!(2));
    assert_eq!(
        report["summary"]["status"], "degraded",
        "latest check failed"
    );
    let pct = report["summary"]["uptime_percent"].as_f64().unwrap();
    assert!((pct - 66.67).abs() < 0.01, "got {pct}");
    assert!(report["latest"]["success"] == json!(false));
    assert!(!report["daily"].as_array().unwrap().is_empty());

    // The human activity feed excludes probe noise.
    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/activity?limit=50"),
    )
    .await;
    for event in response.body["events"].as_array().unwrap() {
        assert_ne!(event["event_type"], "uptime.check");
    }

    // A passing latest probe flips the summary to operational.
    sqlx::query(
        "INSERT INTO application_activity (application_id, event_type, success, metadata) \
         VALUES ($1::uuid, 'uptime.check', true, '{\"status_code\": 200}')",
    )
    .bind(app_id)
    .execute(&t.pool)
    .await
    .unwrap();
    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/uptime?days=7"),
    )
    .await;
    assert_eq!(response.body["summary"]["status"], "operational");
    assert_eq!(response.body["summary"]["total_checks"], json!(4));

    // An app with no history reports no_data.
    let empty = common::create_app(&t, &user, "No Checks App").await;
    let empty_id = empty["id"].as_str().unwrap();
    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{empty_id}/uptime?days=7"),
    )
    .await;
    assert_eq!(response.body["summary"]["status"], "no_data");
    assert_eq!(response.body["summary"]["uptime_percent"], json!(null));
}

#[tokio::test]
async fn uptime_checks_reject_ssrf_targets() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;

    // Applications whose origin points inside the network are rejected at probe time.
    for origin in [
        "https://127.0.0.1/secret",
        "https://169.254.169.254/latest/meta-data",
        "https://10.0.0.5/admin",
        "https://[::1]/x",
    ] {
        let app = common::create_app(&t, &user, &common::unique("ssrf")).await;
        let app_id = app["id"].as_str().unwrap().to_string();
        common::patch(
            &t.app,
            &user,
            &format!("/api/applications/{app_id}"),
            json!({"origin_url": origin}),
        )
        .await;

        let response = common::post(
            &t.app,
            &user,
            &format!("/api/applications/{app_id}/uptime/check"),
            json!({}),
        )
        .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "for {origin}");
        assert_eq!(
            response.body["code"], "PROBE_TARGET_BLOCKED",
            "for {origin}"
        );
    }
}

#[tokio::test]
async fn uptime_check_without_origin_reports_no_check() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;
    let app = common::create_app(&t, &user, "No Origin App").await;
    let app_id = app["id"].as_str().unwrap();
    // create_app sets an origin; clear it.
    common::patch(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}"),
        json!({"origin_url": ""}),
    )
    .await;

    let response = common::post(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/uptime/check"),
        json!({}),
    )
    .await;
    common::assert_status(&response, StatusCode::OK);
    assert_eq!(response.body["check"], json!(null));
}

#[tokio::test]
async fn sessions_endpoint_filters_by_status() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;
    let app = common::create_app(&t, &user, "Sessions App").await;
    let app_id = app["id"].as_str().unwrap();
    let client_id = app["client_id"].as_str().unwrap();

    // An end user with a consent to this client.
    let end_user_email = format!("{}@example.test", common::unique("enduser"));
    sqlx::query("INSERT INTO aceid_users (email, username) VALUES ($1, 'enduser')")
        .bind(&end_user_email)
        .execute(&t.pool)
        .await
        .unwrap();
    let end_user: (String,) = sqlx::query_as("SELECT id::text FROM aceid_users WHERE email = $1")
        .bind(&end_user_email)
        .fetch_one(&t.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO aceid_consents (user_id, client_id) VALUES ($1::uuid, $2)")
        .bind(&end_user.0)
        .bind(client_id)
        .execute(&t.pool)
        .await
        .unwrap();

    // One active session, one revoked session.
    sqlx::query(
        "INSERT INTO aceid_sessions (user_id, token_hash, expires_at, user_agent) \
         VALUES ($1::uuid, $2, now() + interval '1 hour', 'TestBrowser/1.0')",
    )
    .bind(&end_user.0)
    .bind(common::unique("hash-active"))
    .execute(&t.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO aceid_sessions (user_id, token_hash, expires_at, revoked_at) \
         VALUES ($1::uuid, $2, now() + interval '1 hour', now())",
    )
    .bind(&end_user.0)
    .bind(common::unique("hash-revoked"))
    .execute(&t.pool)
    .await
    .unwrap();

    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/sessions?status=active"),
    )
    .await;
    let sessions = response.body["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["status"], "active");
    assert_eq!(sessions[0]["user_agent"], "TestBrowser/1.0");
    assert_eq!(sessions[0]["email"], json!(end_user_email));

    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/sessions?status=revoked"),
    )
    .await;
    let sessions = response.body["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["status"], "revoked");

    let response = common::get(
        &t.app,
        &user,
        &format!("/api/applications/{app_id}/sessions?status=all"),
    )
    .await;
    assert_eq!(response.body["sessions"].as_array().unwrap().len(), 2);
}
