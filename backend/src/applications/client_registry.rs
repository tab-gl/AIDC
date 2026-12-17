//! Write-through adapter for the Ace ID client registry (`aceid_clients`).
//!
//! An AIDC application *is* a registered OAuth/OIDC client: `applications.client_id`
//! references `aceid_clients.client_id`. Everything a developer changes in the
//! console must reach the registry or the identity provider will not honour it:
//! redirect URIs, scopes, the user-facing name/logo, and the application type.
//!
//! ## Client secrets
//!
//! The identity service stores `aceid_clients.client_secret` as an **encrypted
//! envelope** (`{"v","alg","ct","iv","aad"}` AES-GCM) produced by the private Ace ID
//! service. That envelope contract is not part of the public SDK or documentation,
//! so AIDC cannot reproduce it. Rather than inventing a format, secret mirroring is
//! isolated here with an explicit strategy (`AIDC_CLIENT_SECRET_SYNC`):
//!
//! * `record_only` (default): the console stores the SHA-256 hash in
//!   `application_credentials` and leaves `aceid_clients.client_secret` untouched.
//!   Rotated secrets remain valid for clients using PKCE public flows (the default
//!   registry configuration created by AIDC) and for anything that verifies against
//!   `application_credentials`.
//! * `plaintext`: also writes the raw secret into `aceid_clients.client_secret`,
//!   for identity deployments that compare the raw value.
//!
//! Producing the encrypted envelope requires the identity service's key and format
//! (see docs/blockers.md). This is the single seam where that support would land.

use serde_json::json;
use sqlx::{Postgres, Transaction};

use crate::config::ClientSecretSync;
use crate::error::ApiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretSyncOutcome {
    /// Registry secret left unchanged (record_only strategy).
    RecordedOnly,
    /// Raw secret mirrored into the registry (plaintext strategy).
    MirroredPlaintext,
}

/// Keep the non-secret registry columns in sync with the console record.
pub async fn sync_client_config(
    tx: &mut Transaction<'_, Postgres>,
    client_id: &str,
    name: &str,
    application_type: &str,
    client_uri: Option<&str>,
    redirect_uris: &[String],
    scopes: &[String],
) -> Result<(), ApiError> {
    sqlx::query(
        r#"
        UPDATE aceid_clients
        SET name = $2,
            application_type = $3,
            client_uri = $4,
            redirect_uris = $5,
            scopes = $6,
            updated_at = now()
        WHERE client_id = $1
        "#,
    )
    .bind(client_id)
    .bind(name)
    .bind(application_type)
    .bind(client_uri)
    .bind(redirect_uris)
    .bind(scopes)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Mirror branding into the user-facing client presentation.
pub async fn sync_client_presentation(
    tx: &mut Transaction<'_, Postgres>,
    client_id: &str,
    display_name: &str,
    logo_uri: Option<&str>,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"
        UPDATE aceid_clients
        SET name = $2, logo_uri = $3, updated_at = now()
        WHERE client_id = $1
        "#,
    )
    .bind(client_id)
    .bind(display_name)
    .bind(logo_uri)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Mirror a rotated client secret into the registry according to the configured
/// strategy. See the module docs for why `record_only` is the default.
pub async fn sync_client_secret(
    tx: &mut Transaction<'_, Postgres>,
    client_id: &str,
    secret: Option<&str>,
    strategy: ClientSecretSync,
) -> Result<SecretSyncOutcome, ApiError> {
    match strategy {
        ClientSecretSync::RecordOnly => {
            tracing::warn!(
                client_id,
                "client secret rotation recorded in application_credentials only; \
                 aceid_clients.client_secret sync is disabled (AIDC_CLIENT_SECRET_SYNC=record_only). \
                 See docs/blockers.md for the Ace ID envelope contract gap."
            );
            Ok(SecretSyncOutcome::RecordedOnly)
        }
        ClientSecretSync::Plaintext => {
            sqlx::query(
                "UPDATE aceid_clients SET client_secret = $2, token_endpoint_auth_method = 'client_secret_basic', updated_at = now() WHERE client_id = $1",
            )
            .bind(client_id)
            .bind(secret)
            .execute(&mut **tx)
            .await?;
            if secret.is_some() {
                tracing::info!(
                    client_id,
                    "client secret mirrored into aceid_clients (plaintext sync)"
                );
            } else {
                tracing::info!(
                    client_id,
                    "client secret cleared in aceid_clients (credential revoked)"
                );
            }
            Ok(SecretSyncOutcome::MirroredPlaintext)
        }
    }
}

/// Metadata attached to credential activity events never contains secret material.
pub fn credential_event_metadata(outcome: SecretSyncOutcome) -> serde_json::Value {
    json!({
        "registry_sync": match outcome {
            SecretSyncOutcome::RecordedOnly => "record_only",
            SecretSyncOutcome::MirroredPlaintext => "plaintext",
        }
    })
}
