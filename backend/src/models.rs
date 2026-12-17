//! API data-transfer objects. Field names and casing mirror `src/types.ts` in the
//! frontend exactly; the console UI is the contract owner and nothing here may drift
//! from it.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------------------------------------------------------------------------
// Identity and sessions
// ---------------------------------------------------------------------------

/// Current developer (`GET /api/me`). Frontend type `User`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
}

/// End-user session on an owned application (`SessionRecord`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub user_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<chrono::DateTime<chrono::Utc>>,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authenticated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub status: String,
}

/// Authorized user record (`UserRecord`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRecord {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email_verified: Option<bool>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frozen_at: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onboarding_completed_at: Option<chrono::DateTime<chrono::Utc>>,
}

// ---------------------------------------------------------------------------
// Applications
// ---------------------------------------------------------------------------

/// Application (`Application`). `client_id` is the registered OAuth client id.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Application {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub application_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedirectUri {
    pub id: String,
    pub application_id: String,
    pub uri: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEvent {
    pub id: String,
    pub application_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub application_name: Option<String>,
    pub event_type: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppCredential {
    pub id: String,
    pub application_id: String,
    pub secret_prefix: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Present exactly once, in the rotation response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppBranding {
    pub application_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

// ---------------------------------------------------------------------------
// Analytics
// ---------------------------------------------------------------------------

/// Login analytics (`LoginAnalytics`). Note the camelCase interior keys: they are
/// part of the frontend contract.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginAnalytics {
    pub days: i32,
    pub items: Vec<LoginAnalyticsItem>,
    pub total: i64,
    #[serde(rename = "failedAttempts")]
    pub failed_attempts: i64,
    #[serde(rename = "uniqueUsers")]
    pub unique_users: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginAnalyticsItem {
    pub date: String,
    pub count: i64,
    #[serde(rename = "uniqueUsers")]
    pub unique_users: i64,
    #[serde(rename = "failedAttempts")]
    pub failed_attempts: i64,
}

/// Operations analytics (`OperationsAnalytics`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationsAnalytics {
    pub days: i32,
    pub sessions: OperationsSessions,
    pub uptime: OperationsUptime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationsSessions {
    pub active: i64,
    pub recent: Vec<SessionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationsUptime {
    pub operational: i64,
    pub total: i64,
    pub average_percent: Option<f64>,
    pub applications: Vec<UptimeAppRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UptimeAppRow {
    pub application_id: String,
    pub name: String,
    pub uptime_percent: Option<f64>,
    pub status: String,
}

// ---------------------------------------------------------------------------
// Monitoring
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UptimeReport {
    pub days: i32,
    pub summary: UptimeSummary,
    pub daily: Vec<UptimeDay>,
    pub latest: Option<UptimeCheck>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UptimeSummary {
    pub total_checks: i64,
    pub successful_checks: i64,
    pub uptime_percent: Option<f64>,
    pub last_checked_at: Option<chrono::DateTime<chrono::Utc>>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UptimeDay {
    pub day: String,
    pub checks: i64,
    pub successes: i64,
    pub uptime_percent: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UptimeCheck {
    pub success: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
}

// ---------------------------------------------------------------------------
// Integration
// ---------------------------------------------------------------------------

/// Ace ID discovery status (`DiscoveryStatus`, camelCase keys).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryStatus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(rename = "lastAttemptAt", skip_serializing_if = "Option::is_none")]
    pub last_attempt_at: Option<i64>,
    #[serde(rename = "lastError", skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

// ---------------------------------------------------------------------------
// Request bodies
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct CreateApplicationRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub origin_url: Option<String>,
    #[serde(default)]
    pub application_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UpdateApplicationRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub origin_url: Option<String>,
    pub application_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateRedirectUriRequest {
    pub uri: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateScopesRequest {
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateBrandingRequest {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub logo_url: Option<String>,
    #[serde(default)]
    pub accent_color: Option<String>,
}

/// A scoped, validated query window of 7, 14 or 30 days.
pub fn parse_days(raw: Option<&str>, default: i32) -> i32 {
    match raw.map(str::trim) {
        Some("7") => 7,
        Some("14") => 14,
        Some("30") => 30,
        _ => default,
    }
}

/// Parse a `limit` query parameter, clamped to `1..=max`.
pub fn parse_limit(raw: Option<&str>, default: i64, max: i64) -> i64 {
    raw.and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(default)
        .clamp(1, max)
}
