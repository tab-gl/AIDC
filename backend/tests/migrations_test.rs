//! Migration behavior: the baseline applies to a scratch database, is idempotent,
//! and leaves row-level security enabled without permissive policies.

mod common;

use aidc_backend::database::run_migrations;

#[tokio::test]
async fn migrations_apply_and_are_idempotent() {
    let t = common::setup().await;

    // Running the full migration set again must be a clean no-op.
    run_migrations(&t.pool)
        .await
        .expect("second run is idempotent");

    let (tables,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM information_schema.tables WHERE table_schema='public' \
         AND table_name IN ('applications','redirect_uris','application_credentials', \
           'application_scopes','application_branding','application_activity','sessions', \
           'aidc_schema_migrations')",
    )
    .fetch_one(&t.pool)
    .await
    .unwrap();
    assert_eq!(tables, 8, "all AIDC tables must exist");
}

#[tokio::test]
async fn row_level_security_is_enabled_without_policies() {
    let t = common::setup().await;

    let rows: Vec<(String, bool)> = sqlx::query_as(
        "SELECT c.relname, c.relrowsecurity FROM pg_class c \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'public' AND c.relname IN ('applications','redirect_uris', \
           'application_credentials','application_scopes','application_branding', \
           'application_activity','sessions')",
    )
    .fetch_all(&t.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 7);
    for (name, enabled) in &rows {
        assert!(*enabled, "RLS must be enabled on {name}");
    }

    // No policies: privileged server role only; anon/authenticated get nothing.
    let (policies,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM pg_policies WHERE schemaname='public' \
         AND tablename IN ('applications','redirect_uris','application_credentials', \
           'application_scopes','application_branding','application_activity','sessions')",
    )
    .fetch_one(&t.pool)
    .await
    .unwrap();
    assert_eq!(policies, 0, "AIDC tables must not expose RLS policies");
}

#[tokio::test]
async fn ownership_constraints_are_enforced() {
    let t = common::setup().await;
    let owner = common::seed_user(
        &t.pool,
        &format!("{}@example.test", common::unique("owner")),
    )
    .await;

    // Inserting an application with a dangling client reference must fail.
    let result = sqlx::query(
        "INSERT INTO applications (name, client_id, owner_id) VALUES ('x', 'missing-client', $1::uuid)",
    )
    .bind(&owner)
    .execute(&t.pool)
    .await;
    assert!(result.is_err(), "client_id foreign key must be enforced");

    // Deleting the owner cascades to their applications.
    let client_row = sqlx::query(
        "INSERT INTO aceid_clients (client_id, name, owner_id, scopes) VALUES ($1, 'x', $2::uuid, '{openid}')",
    )
    .bind(common::unique("client"))
    .bind(&owner)
    .execute(&t.pool)
    .await
    .unwrap();
    assert_eq!(client_row.rows_affected(), 1);
    let client_id: (String,) =
        sqlx::query_as("SELECT client_id FROM aceid_clients WHERE owner_id = $1::uuid")
            .bind(&owner)
            .fetch_one(&t.pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO applications (name, client_id, owner_id) VALUES ('x', $1, $2::uuid)")
        .bind(&client_id.0)
        .bind(&owner)
        .execute(&t.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM aceid_users WHERE id = $1::uuid")
        .bind(&owner)
        .execute(&t.pool)
        .await
        .unwrap();
    let (left,): (i64,) = sqlx::query_as("SELECT count(*) FROM applications WHERE client_id = $1")
        .bind(&client_id.0)
        .fetch_one(&t.pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "applications must cascade with their owner");
}
