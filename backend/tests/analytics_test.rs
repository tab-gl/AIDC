//! Login and operations analytics aggregation.

mod common;

use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn login_analytics_bucket_by_day_and_classify_events() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;
    let app = common::create_app(&t, &user, "Analytics App").await;
    let client_id = app["client_id"].as_str().unwrap();

    let events = [
        ("login.success", Some("user-a"), r#"{"success": true}"#),
        ("login.success", Some("user-b"), "{}"),
        ("login.failed", Some("user-a"), "{}"),
        ("login.failed", None, "{}"),
        ("mfa.enrolled", Some("user-a"), "{}"), // outside the sign-in family
        ("token.invalid_grant", Some("user-c"), "{}"), // family + failure keyword
    ];
    for (event_type, uid, metadata) in events {
        sqlx::query(
            "INSERT INTO aceid_auth_events (client_id, user_id, event_type, metadata) VALUES ($1, $2, $3, $4::jsonb)",
        )
        .bind(client_id)
        .bind(uid)
        .bind(event_type)
        .bind(metadata)
        .execute(&t.pool)
        .await
        .unwrap();
    }

    let response = common::get(&t.app, &user, "/api/analytics/logins?days=7").await;
    common::assert_status(&response, StatusCode::OK);
    let body = &response.body;
    assert_eq!(body["days"], json!(7));
    assert_eq!(body["total"], json!(2), "two successful logins");
    assert_eq!(
        body["failedAttempts"],
        json!(3),
        "login.failed x2 + token.invalid_grant"
    );
    assert_eq!(body["uniqueUsers"], json!(3), "user-a, user-b, user-c");

    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "all events land on the same UTC day");
    assert_eq!(items[0]["count"], json!(2));
    assert_eq!(items[0]["failedAttempts"], json!(3));
    assert_eq!(items[0]["uniqueUsers"], json!(3));
    // Item keys are camelCase per the frontend contract.
    assert!(items[0].get("uniqueUsers").is_some());
    assert!(items[0].get("unique_users").is_none());

    // Invalid day values fall back to the documented default.
    let response = common::get(&t.app, &user, "/api/analytics/logins?days=99").await;
    assert_eq!(response.body["days"], json!(7));
    let response = common::get(&t.app, &user, "/api/analytics/operations?days=99").await;
    assert_eq!(response.body["days"], json!(30));
}

#[tokio::test]
async fn operations_analytics_report_sessions_and_application_health() {
    let t = common::setup().await;
    let user = common::make_user(&t, &format!("{}@example.test", common::unique("dev"))).await;
    let app = common::create_app(&t, &user, "Ops App").await;
    let app_id = app["id"].as_str().unwrap();
    let client_id = app["client_id"].as_str().unwrap();

    // A consented end user with an active session.
    let end_user_email = format!("{}@example.test", common::unique("opsuser"));
    sqlx::query("INSERT INTO aceid_users (email, username) VALUES ($1, 'opsuser')")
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
    sqlx::query(
        "INSERT INTO aceid_sessions (user_id, token_hash, expires_at) \
         VALUES ($1::uuid, $2, now() + interval '1 hour')",
    )
    .bind(&end_user.0)
    .bind(common::unique("ops-hash"))
    .execute(&t.pool)
    .await
    .unwrap();

    // Uptime history for the application.
    for success in [true, false, true, true] {
        sqlx::query(
            "INSERT INTO application_activity (application_id, event_type, success) \
             VALUES ($1::uuid, 'uptime.check', $2)",
        )
        .bind(app_id)
        .bind(success)
        .execute(&t.pool)
        .await
        .unwrap();
    }

    let response = common::get(&t.app, &user, "/api/analytics/operations?days=30").await;
    common::assert_status(&response, StatusCode::OK);
    let body = &response.body;

    assert_eq!(body["sessions"]["active"], json!(1));
    let recent = body["sessions"]["recent"].as_array().unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0]["email"], json!(end_user_email));

    let uptime = &body["uptime"];
    assert_eq!(uptime["total"], json!(1));
    assert_eq!(uptime["operational"], json!(1), "latest check succeeded");
    let apps = uptime["applications"].as_array().unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0]["name"], "Ops App");
    assert_eq!(apps[0]["status"], "operational");
    let pct = apps[0]["uptime_percent"].as_f64().unwrap();
    assert!((pct - 75.0).abs() < 0.01, "got {pct}");
}
