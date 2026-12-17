//! Application activity: append-only event log and scoped feeds.
//!
//! Event types written by the console:
//! `application.created`, `application.updated`, `redirect_uri.added`,
//! `redirect_uri.removed`, `scopes.updated`, `credential.rotated`,
//! `credential.revoked`, `branding.updated`, `uptime.check`.
//!
//! `uptime.check` rows power the monitoring report and are deliberately excluded
//! from the human activity feeds so routine probes never drown real events.

use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};

use crate::error::ApiError;
use crate::models::ActivityEvent;

pub const UPTIME_EVENT_TYPE: &str = "uptime.check";

type ActivityRow = (
    String,
    String,
    Option<String>,
    String,
    bool,
    Option<Value>,
    chrono::DateTime<chrono::Utc>,
);

fn map_event(row: ActivityRow) -> ActivityEvent {
    ActivityEvent {
        id: row.0,
        application_id: row.1,
        application_name: row.2,
        event_type: row.3,
        success: row.4,
        metadata: row.5,
        created_at: row.6,
    }
}

/// Record an activity event inside the caller's transaction so events commit
/// atomically with the change they describe.
pub async fn record(
    tx: &mut Transaction<'_, Postgres>,
    application_id: &str,
    event_type: &str,
    success: bool,
    metadata: Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO application_activity (application_id, event_type, success, metadata) \
         VALUES ($1::uuid, $2, $3, $4)",
    )
    .bind(application_id)
    .bind(event_type)
    .bind(success)
    .bind(metadata)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Record an event outside a larger transaction (single statement).
pub async fn record_standalone(
    pool: &PgPool,
    application_id: &str,
    event_type: &str,
    success: bool,
    metadata: Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO application_activity (application_id, event_type, success, metadata) \
         VALUES ($1::uuid, $2, $3, $4)",
    )
    .bind(application_id)
    .bind(event_type)
    .bind(success)
    .bind(metadata)
    .execute(pool)
    .await?;
    Ok(())
}

/// Per-application feed (ownership enforced through the join).
pub async fn app_activity(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
    limit: i64,
) -> Result<Vec<ActivityEvent>, ApiError> {
    // Ownership is checked first: a cross-tenant application id must be
    // indistinguishable from a missing one (404, never an empty feed).
    crate::applications::get_owned_application(pool, owner_id, app_id)
        .await?
        .ok_or_else(|| ApiError::not_found("NOT_FOUND", "Application not found."))?;

    let rows = sqlx::query_as::<_, ActivityRow>(
        r#"
        SELECT ev.id::text, ev.application_id::text, a.name, ev.event_type, ev.success, ev.metadata, ev.created_at
        FROM application_activity ev
        JOIN applications a ON a.id = ev.application_id
        WHERE ev.application_id = $1::uuid AND a.owner_id = $2::uuid
          AND ev.event_type <> $3
        ORDER BY ev.created_at DESC, ev.id DESC
        LIMIT $4
        "#,
    )
    .bind(app_id)
    .bind(owner_id)
    .bind(UPTIME_EVENT_TYPE)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(map_event).collect())
}

/// Global feed across every application the developer owns.
pub async fn global_activity(
    pool: &PgPool,
    owner_id: &str,
    limit: i64,
) -> Result<Vec<ActivityEvent>, ApiError> {
    let rows = sqlx::query_as::<_, ActivityRow>(
        r#"
        SELECT ev.id::text, ev.application_id::text, a.name, ev.event_type, ev.success, ev.metadata, ev.created_at
        FROM application_activity ev
        JOIN applications a ON a.id = ev.application_id
        WHERE a.owner_id = $1::uuid
          AND ev.event_type <> $2
        ORDER BY ev.created_at DESC, ev.id DESC
        LIMIT $3
        "#,
    )
    .bind(owner_id)
    .bind(UPTIME_EVENT_TYPE)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(map_event).collect())
}
