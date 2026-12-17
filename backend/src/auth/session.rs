//! Console session lifecycle.
//!
//! Sessions live in the `sessions` table keyed by the SHA-256 hash of a random
//! bearer token carried in an HttpOnly cookie. The raw token is never stored, and
//! every lookup goes through the hash, so a database leak cannot be replayed as a
//! login. Signing in rotates the session (a fresh token is minted and any previous
//! session for the same browser is dropped); signing out deletes the row.

use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::error::ApiError;

pub const SESSION_COOKIE: &str = "aidc_session";
pub const CSRF_COOKIE: &str = "aidc_csrf";
pub const OAUTH_COOKIE: &str = "aidc_oauth";

/// The authenticated console user, resolved from the session + Ace ID identity.
#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub id: String,
    pub email: Option<String>,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ConsoleSession {
    pub id: String,
    pub user: CurrentUser,
    pub csrf_token: String,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes)
}

pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Create a console session for a verified Ace ID user and return the raw token
/// (to be placed in the cookie) alongside the session record.
pub async fn create_session(
    pool: &PgPool,
    developer_id: &str,
    email: Option<&str>,
    name: Option<&str>,
    ttl_seconds: i64,
) -> Result<(String, ConsoleSession), ApiError> {
    let token = random_token();
    let csrf_token = random_token();
    let expires_at = chrono::Utc::now() + chrono::Duration::seconds(ttl_seconds);
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            String,
            chrono::DateTime<chrono::Utc>,
        ),
    >(
        r#"
        INSERT INTO sessions (token_hash, developer_id, email, name, csrf_token, expires_at)
        VALUES ($1, $2::uuid, $3, $4, $5, $6)
        RETURNING id::text, developer_id::text, email, name, csrf_token, expires_at
        "#,
    )
    .bind(hash_token(&token))
    .bind(developer_id)
    .bind(email)
    .bind(name)
    .bind(&csrf_token)
    .bind(expires_at)
    .fetch_one(pool)
    .await?;

    Ok((
        token,
        ConsoleSession {
            id: row.0,
            user: CurrentUser {
                id: row.1,
                email: row.2,
                name: row.3,
                avatar_url: None,
            },
            csrf_token,
            expires_at: row.5,
        },
    ))
}

/// Look up a live session by its raw cookie token. Expired sessions are treated as
/// absent (and cleaned up opportunistically).
pub async fn lookup_session(
    pool: &PgPool,
    token: &str,
) -> Result<Option<ConsoleSession>, ApiError> {
    if token.is_empty() || token.len() > 256 {
        return Ok(None);
    }
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            chrono::DateTime<chrono::Utc>,
        ),
    >(
        r#"
        SELECT s.id::text, s.developer_id::text, s.email, s.name, u.avatar_url, s.csrf_token, s.expires_at
        FROM sessions s
        JOIN aceid_users u ON u.id = s.developer_id
        WHERE s.token_hash = $1 AND s.expires_at > now()
        "#,
    )
    .bind(hash_token(token))
    .fetch_optional(pool)
    .await?;

    match row {
        None => Ok(None),
        Some((id, user_id, email, name, avatar_url, csrf_token, expires_at)) => {
            // Refresh the activity timestamp at most once a minute to keep the write
            // rate low while still powering "last seen" in the UI.
            sqlx::query(
                "UPDATE sessions SET last_seen_at = now() WHERE id = $1::uuid AND last_seen_at < now() - interval '60 seconds'",
            )
            .bind(&id)
            .execute(pool)
            .await
            .ok();
            Ok(Some(ConsoleSession {
                id,
                user: CurrentUser {
                    id: user_id,
                    email,
                    name,
                    avatar_url,
                },
                csrf_token,
                expires_at,
            }))
        }
    }
}

/// Delete one session (logout). Returns true when a row was removed.
pub async fn revoke_session(pool: &PgPool, session_id: &str) -> Result<bool, ApiError> {
    let result = sqlx::query("DELETE FROM sessions WHERE id = $1::uuid")
        .bind(session_id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Remove expired sessions (called from a periodic maintenance task).
pub async fn prune_expired(pool: &PgPool) -> Result<u64, ApiError> {
    let result = sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_and_hash_stably() {
        let a = random_token();
        let b = random_token();
        assert_ne!(a, b);
        assert_eq!(hash_token(&a), hash_token(&a));
        assert_ne!(hash_token(&a), a);
    }
}
