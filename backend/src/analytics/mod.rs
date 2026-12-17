//! Analytics over the developer's applications.
//!
//! * Login analytics aggregate `aceid_auth_events` — rows the Ace ID identity
//!   service writes per OAuth client. The event-type vocabulary is defined by the
//!   identity service, so classification is centralized in `classify_auth_event`
//!   and tolerates the naming families documented there.
//! * Operations analytics combine live end-user sessions (via consents) with the
//!   uptime probe history in `application_activity`.

use serde_json::Value;

/// Row shapes for analytics aggregations (kept as aliases for readability).
type AuthEventRow = (
    String,
    Option<String>,
    String,
    Value,
    chrono::DateTime<chrono::Utc>,
);
type ApplicationUptimeRow = (
    String,
    String,
    i64,
    i64,
    Option<chrono::DateTime<chrono::Utc>>,
    bool,
);
use sqlx::PgPool;

use crate::activity::UPTIME_EVENT_TYPE;
use crate::error::ApiError;
use crate::models::{
    LoginAnalytics, LoginAnalyticsItem, OperationsAnalytics, OperationsSessions, OperationsUptime,
    SessionRecord, UptimeAppRow,
};

// ---------------------------------------------------------------------------
// Login analytics
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginOutcome {
    Success,
    Failure,
    /// Event types outside the sign-in family (or otherwise unclassifiable).
    Ignored,
}

/// Classify an `aceid_auth_events.event_type`.
///
/// The identity service emits machine identifiers such as `login.success` /
/// `login.failed` (the console UI renders exactly this family). Rules, in order:
///
/// 1. `metadata.success` (boolean) wins when present — the most explicit signal.
/// 2. Event types outside the sign-in family (`login*`, `signin*`, `token*`,
///    `authorize*`, `oauth*`) are ignored so unrelated audit rows never inflate
///    the charts.
/// 3. Failure keywords (`fail`, `error`, `denied`, `reject`, `invalid`, `blocked`)
///    mark failures; everything else in the family counts as a success.
pub fn classify_auth_event(event_type: &str, metadata: Option<&Value>) -> LoginOutcome {
    if let Some(success) = metadata
        .and_then(|m| m.get("success"))
        .and_then(Value::as_bool)
    {
        return if success {
            LoginOutcome::Success
        } else {
            LoginOutcome::Failure
        };
    }
    let et = event_type.trim().to_ascii_lowercase();
    let in_family = et.starts_with("login")
        || et.starts_with("signin")
        || et.starts_with("sign_in")
        || et.starts_with("token")
        || et.starts_with("authorize")
        || et.starts_with("oauth");
    if !in_family {
        return LoginOutcome::Ignored;
    }
    let is_failure = ["fail", "error", "denied", "reject", "invalid", "blocked"]
        .iter()
        .any(|k| et.contains(k));
    if is_failure {
        LoginOutcome::Failure
    } else {
        LoginOutcome::Success
    }
}

pub async fn login_analytics(
    pool: &PgPool,
    owner_id: &str,
    days: i32,
) -> Result<LoginAnalytics, ApiError> {
    let rows: Vec<AuthEventRow> = sqlx::query_as(
        r#"
        SELECT e.client_id, e.user_id, e.event_type, e.metadata, e.created_at
        FROM aceid_auth_events e
        WHERE e.client_id IN (SELECT client_id FROM applications WHERE owner_id = $1::uuid)
          AND e.created_at >= now() - make_interval(days => $2)
        ORDER BY e.created_at
        "#,
    )
    .bind(owner_id)
    .bind(days)
    .fetch_all(pool)
    .await?;

    use std::collections::BTreeMap;
    let mut per_day: BTreeMap<String, (i64, i64, std::collections::BTreeSet<String>)> =
        BTreeMap::new();
    let (mut total, mut failed) = (0i64, 0i64);
    let mut users_all: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    for (_client_id, user_id, event_type, metadata, created_at) in rows {
        match classify_auth_event(&event_type, Some(&metadata)) {
            LoginOutcome::Ignored => continue,
            outcome => {
                let day = created_at.format("%Y-%m-%d").to_string();
                let entry = per_day.entry(day).or_default();
                if outcome == LoginOutcome::Success {
                    entry.0 += 1;
                    total += 1;
                } else {
                    entry.1 += 1;
                    failed += 1;
                }
                if let Some(uid) = user_id {
                    entry.2.insert(uid.clone());
                    users_all.insert(uid);
                }
            }
        }
    }

    let items = per_day
        .into_iter()
        .map(
            |(date, (count, failed_attempts, users))| LoginAnalyticsItem {
                date,
                count,
                unique_users: users.len() as i64,
                failed_attempts,
            },
        )
        .collect();

    Ok(LoginAnalytics {
        days,
        items,
        total,
        failed_attempts: failed,
        unique_users: users_all.len() as i64,
    })
}

// ---------------------------------------------------------------------------
// Operations analytics
// ---------------------------------------------------------------------------

/// Session rows shared by the app-session endpoint and operations analytics.
pub(crate) type SessionRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    chrono::DateTime<chrono::Utc>,
    Option<chrono::DateTime<chrono::Utc>>,
    chrono::DateTime<chrono::Utc>,
    Option<chrono::DateTime<chrono::Utc>>,
    Option<String>,
    Option<chrono::DateTime<chrono::Utc>>,
);

pub(crate) fn map_session(row: SessionRow) -> SessionRecord {
    let revoked = row.9.is_some();
    let expired = row.8 <= chrono::Utc::now();
    let status = if revoked {
        "revoked"
    } else if expired {
        "expired"
    } else {
        "active"
    };
    SessionRecord {
        id: row.0,
        user_id: row.1,
        email: row.2,
        username: row.3,
        display_name: row.4,
        avatar_url: row.5,
        created_at: row.6,
        last_seen_at: row.7,
        expires_at: row.8,
        revoked_at: row.9,
        user_agent: row.10,
        authenticated_at: row.11,
        status: status.to_string(),
    }
}

pub async fn operations_analytics(
    pool: &PgPool,
    owner_id: &str,
    days: i32,
) -> Result<OperationsAnalytics, ApiError> {
    // Active + recent sessions of users who consented to any owned client.
    let session_rows = sqlx::query_as::<_, SessionRow>(
        r#"
        SELECT s.id::text, s.user_id::text, u.email, u.username, u.display_name, u.avatar_url,
               s.created_at, s.last_seen_at, s.expires_at, s.revoked_at, s.user_agent, s.authenticated_at
        FROM aceid_sessions s
        JOIN aceid_users u ON u.id = s.user_id
        WHERE s.revoked_at IS NULL AND s.expires_at > now()
          AND s.user_id IN (
            SELECT c.user_id FROM aceid_consents c
            JOIN applications a ON a.client_id = c.client_id
            WHERE a.owner_id = $1::uuid
          )
        ORDER BY s.created_at DESC
        LIMIT 100
        "#,
    )
    .bind(owner_id)
    .fetch_all(pool)
    .await?;

    let active = session_rows.len() as i64;
    let recent: Vec<SessionRecord> = session_rows.into_iter().take(5).map(map_session).collect();

    // Uptime per application from probe history inside the window.
    let app_rows: Vec<ApplicationUptimeRow> =
        sqlx::query_as(
            r#"
            SELECT a.id::text, a.name,
                   count(ev.id) AS checks,
                   count(*) FILTER (WHERE ev.success) AS successes,
                   max(ev.created_at) AS last_checked_at,
                   (array_agg(ev.success ORDER BY ev.created_at DESC, ev.id DESC))[1] AS latest_success
            FROM applications a
            JOIN application_activity ev
              ON ev.application_id = a.id AND ev.event_type = $2
             AND ev.created_at >= now() - make_interval(days => $3)
            WHERE a.owner_id = $1::uuid
            GROUP BY a.id, a.name
            ORDER BY a.name
            "#,
        )
        .bind(owner_id)
        .bind(UPTIME_EVENT_TYPE)
        .bind(days)
        .fetch_all(pool)
        .await?;

    let mut rows_out: Vec<UptimeAppRow> = Vec::new();
    let (mut operational, mut total) = (0i64, 0i64);
    let mut pct_sum = 0.0f64;
    for (application_id, name, checks, successes, _last, latest_success) in app_rows {
        total += 1;
        let pct = if checks > 0 {
            Some(round2(successes as f64 * 100.0 / checks as f64))
        } else {
            None
        };
        if let Some(p) = pct {
            pct_sum += p;
        }
        let status = if latest_success {
            operational += 1;
            "operational"
        } else {
            "degraded"
        };
        rows_out.push(UptimeAppRow {
            application_id,
            name,
            uptime_percent: pct,
            status: status.to_string(),
        });
    }
    let average_percent = if total > 0 {
        Some(round2(pct_sum / total as f64))
    } else {
        None
    };

    Ok(OperationsAnalytics {
        days,
        sessions: OperationsSessions { active, recent },
        uptime: OperationsUptime {
            operational,
            total,
            average_percent,
            applications: rows_out,
        },
    })
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classification_honours_metadata_then_family_then_keywords() {
        assert_eq!(
            classify_auth_event("login.failed", Some(&json!({"success": true}))),
            LoginOutcome::Success
        );
        assert_eq!(
            classify_auth_event("login.success", None),
            LoginOutcome::Success
        );
        assert_eq!(
            classify_auth_event("login.failed", None),
            LoginOutcome::Failure
        );
        assert_eq!(
            classify_auth_event("signin.blocked", None),
            LoginOutcome::Failure
        );
        assert_eq!(
            classify_auth_event("token.issued", None),
            LoginOutcome::Success
        );
        assert_eq!(
            classify_auth_event("mfa.enrolled", None),
            LoginOutcome::Ignored
        );
        assert_eq!(
            classify_auth_event("webhook.delivered", None),
            LoginOutcome::Ignored
        );
        assert_eq!(
            classify_auth_event("weird.event", Some(&json!({"success": false}))),
            LoginOutcome::Failure
        );
    }

    #[test]
    fn rounding_is_two_decimals() {
        assert_eq!(round2(66.666), 66.67);
        assert_eq!(round2(100.0), 100.0);
    }
}
