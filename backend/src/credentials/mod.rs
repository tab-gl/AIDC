//! Application credentials: issuance, rotation and revocation.
//!
//! Secrets are generated with a CSPRNG as `aidcs_<48 random bytes base64url>` and
//! shown to the developer exactly once. Only the SHA-256 hash and a short display
//! prefix are stored; the plaintext never touches a log or an activity event.
//! Rotation invalidates every previously issued credential for the application.

use serde_json::json;
use sqlx::PgPool;

use crate::applications::client_registry::{self, SecretSyncOutcome};
use crate::config::Config;
use crate::error::ApiError;
use crate::models::AppCredential;

pub const SECRET_PREFIX_LEN: usize = 18;

type CredentialRow = (
    String,
    String,
    String,
    chrono::DateTime<chrono::Utc>,
    Option<chrono::DateTime<chrono::Utc>>,
    Option<chrono::DateTime<chrono::Utc>>,
);

fn map_credential(row: CredentialRow, secret: Option<String>) -> AppCredential {
    AppCredential {
        id: row.0,
        application_id: row.1,
        secret_prefix: row.2,
        created_at: row.3,
        last_used_at: row.4,
        revoked_at: row.5,
        secret,
    }
}

/// Generate a fresh client secret. The `aidcs_` prefix matches the console's
/// existing credential format.
pub fn generate_secret() -> String {
    let mut bytes = [0u8; 48];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut bytes);
    let encoded = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes);
    format!("aidcs_{encoded}")
}

pub fn hash_secret(secret: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(secret.as_bytes()))
}

pub fn secret_prefix(secret: &str) -> String {
    secret.chars().take(SECRET_PREFIX_LEN).collect()
}

/// List credentials (never including secret material).
pub async fn list_credentials(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
) -> Result<Vec<AppCredential>, ApiError> {
    // Ownership check first: the join below must never reveal another tenant's rows.
    crate::applications::require_owned_application(pool, owner_id, app_id).await?;
    let rows = sqlx::query_as::<_, CredentialRow>(
        "SELECT id::text, application_id::text, secret_prefix, created_at, last_used_at, revoked_at \
         FROM application_credentials WHERE application_id = $1::uuid ORDER BY created_at DESC",
    )
    .bind(app_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| map_credential(r, None)).collect())
}

/// Rotate the application secret: revoke every live credential, issue a new one,
/// and mirror it into the client registry per the configured sync strategy.
pub async fn rotate_credential(
    pool: &PgPool,
    config: &Config,
    owner_id: &str,
    app_id: &str,
) -> Result<AppCredential, ApiError> {
    let mut tx = pool.begin().await?;
    let app =
        crate::applications::require_owned_application_in_tx(&mut tx, owner_id, app_id).await?;
    let client_id = app
        .client_id
        .clone()
        .ok_or_else(|| ApiError::internal("application row is missing its client_id"))?;

    sqlx::query(
        "UPDATE application_credentials SET revoked_at = now() \
         WHERE application_id = $1::uuid AND revoked_at IS NULL",
    )
    .bind(app_id)
    .execute(&mut *tx)
    .await?;

    let secret = generate_secret();
    let row = sqlx::query_as::<_, CredentialRow>(
        "INSERT INTO application_credentials (application_id, secret_hash, secret_prefix) \
         VALUES ($1::uuid, $2, $3) \
         RETURNING id::text, application_id::text, secret_prefix, created_at, last_used_at, revoked_at",
    )
    .bind(app_id)
    .bind(hash_secret(&secret))
    .bind(secret_prefix(&secret))
    .fetch_one(&mut *tx)
    .await?;

    let outcome = client_registry::sync_client_secret(
        &mut tx,
        &client_id,
        Some(&secret),
        config.client_secret_sync,
    )
    .await?;

    crate::activity::record(
        &mut tx,
        app_id,
        "credential.rotated",
        true,
        json!({ "secret_prefix": secret_prefix(&secret), "registry_sync": sync_label(outcome) }),
    )
    .await?;
    tx.commit().await?;

    Ok(map_credential(row, Some(secret)))
}

/// Revoke one credential. Idempotent: revoking an already revoked credential
/// reports `false` and changes nothing.
pub async fn revoke_credential(
    pool: &PgPool,
    config: &Config,
    owner_id: &str,
    app_id: &str,
    credential_id: &str,
) -> Result<bool, ApiError> {
    let mut tx = pool.begin().await?;
    let app =
        crate::applications::require_owned_application_in_tx(&mut tx, owner_id, app_id).await?;

    let updated = sqlx::query(
        "UPDATE application_credentials SET revoked_at = now() \
         WHERE id = $1::uuid AND application_id = $2::uuid AND revoked_at IS NULL",
    )
    .bind(credential_id)
    .bind(app_id)
    .execute(&mut *tx)
    .await?;

    let revoked = updated.rows_affected() == 1;
    if revoked {
        // A revoked live credential clears any mirrored registry secret.
        if let Some(client_id) = app.client_id.as_deref() {
            client_registry::sync_client_secret(
                &mut tx,
                client_id,
                None,
                config.client_secret_sync,
            )
            .await?;
        }
        crate::activity::record(
            &mut tx,
            app_id,
            "credential.revoked",
            true,
            json!({ "credential_id": credential_id }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(revoked)
}

fn sync_label(outcome: SecretSyncOutcome) -> &'static str {
    match outcome {
        SecretSyncOutcome::RecordedOnly => "record_only",
        SecretSyncOutcome::MirroredPlaintext => "plaintext",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_secrets_are_unique_and_prefixed() {
        let a = generate_secret();
        let b = generate_secret();
        assert!(a.starts_with("aidcs_"));
        assert_ne!(a, b);
        assert_eq!(secret_prefix(&a).len(), SECRET_PREFIX_LEN);
        assert_eq!(hash_secret(&a).len(), 64);
        assert_ne!(hash_secret(&a), hash_secret(&b));
    }
}
