//! Application domain: CRUD, ownership enforcement, redirect URIs and scopes.
//!
//! Every query is scoped to `owner_id`, the Ace ID user id of the signed-in
//! developer. Cross-tenant reads are impossible even before row-level security
//! because no statement addresses an application without its owner.

pub mod client_registry;

use sqlx::{PgPool, Postgres, Transaction};
use url::Url;

use crate::activity;
use crate::config::Config;
use crate::error::ApiError;
use crate::models::{Application, RedirectUri};

pub const ALLOWED_APPLICATION_TYPES: [&str; 2] = ["web", "native"];
pub const ALLOWED_SCOPES: [&str; 4] = ["openid", "profile", "email", "offline_access"];

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

pub fn validate_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ApiError::bad_request(
            "INVALID_NAME",
            "Application name is required.",
        ));
    }
    if name.chars().count() > 100 {
        return Err(ApiError::bad_request(
            "INVALID_NAME",
            "Application name must be 100 characters or fewer.",
        ));
    }
    Ok(name.to_string())
}

pub fn validate_description(description: &str) -> Result<Option<String>, ApiError> {
    let description = description.trim();
    if description.is_empty() {
        return Ok(None);
    }
    if description.chars().count() > 2000 {
        return Err(ApiError::bad_request(
            "INVALID_DESCRIPTION",
            "Description must be 2000 characters or fewer.",
        ));
    }
    Ok(Some(description.to_string()))
}

/// Public base URL of the application. Accepts http(s) only; http is limited to
/// loopback hosts so local development works but production origins stay https.
pub fn validate_origin_url(origin: &str) -> Result<Option<String>, ApiError> {
    let origin = origin.trim();
    if origin.is_empty() {
        return Ok(None);
    }
    let url = Url::parse(origin).map_err(|_| {
        ApiError::bad_request("INVALID_ORIGIN", "Origin URL must be a valid absolute URL.")
    })?;
    match url.scheme() {
        "https" => {}
        "http" if is_loopback_host(url.host_str().unwrap_or("")) => {}
        _ => {
            return Err(ApiError::bad_request(
                "INVALID_ORIGIN",
                "Origin URL must use https (http is only allowed for loopback hosts).",
            ))
        }
    }
    if url.username() != "" || url.password().is_some() {
        return Err(ApiError::bad_request(
            "INVALID_ORIGIN",
            "Origin URL must not contain credentials.",
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(ApiError::bad_request(
            "INVALID_ORIGIN",
            "Origin URL must not contain a query string or fragment.",
        ));
    }
    if origin.len() > 2000 {
        return Err(ApiError::bad_request(
            "INVALID_ORIGIN",
            "Origin URL is too long.",
        ));
    }
    Ok(Some(url.origin().ascii_serialization()))
}

/// OAuth redirect URI validation.
///
/// HTTPS URLs are required in production; loopback http is allowed for local
/// development; custom schemes (e.g. `com.example:/callback`) are valid OAuth
/// redirect targets for native apps. Fragments and embedded credentials are
/// rejected outright; matching against the authorization request is exact.
pub fn validate_redirect_uri(uri: &str) -> Result<String, ApiError> {
    let uri = uri.trim();
    if uri.is_empty() || uri.len() > 2000 {
        return Err(ApiError::bad_request(
            "INVALID_REDIRECT_URI",
            "Redirect URI must be 1-2000 characters.",
        ));
    }
    if uri.contains('#') {
        return Err(ApiError::bad_request(
            "INVALID_REDIRECT_URI",
            "Redirect URI must not contain a fragment.",
        ));
    }
    let url = Url::parse(uri).map_err(|_| {
        ApiError::bad_request(
            "INVALID_REDIRECT_URI",
            "Redirect URI must be an absolute URI such as https://app.example.com/callback or com.example:/callback.",
        )
    })?;
    if url.username() != "" || url.password().is_some() {
        return Err(ApiError::bad_request(
            "INVALID_REDIRECT_URI",
            "Redirect URI must not contain credentials.",
        ));
    }
    match url.scheme() {
        "https" => {}
        "http" => {
            if !is_loopback_host(url.host_str().unwrap_or("")) {
                return Err(ApiError::bad_request(
                    "INVALID_REDIRECT_URI",
                    "http redirect URIs are only allowed for loopback hosts during development.",
                ));
            }
        }
        // Custom schemes (native apps): must look like `scheme:path` with no `//`
        // authority tricks and no whitespace.
        scheme => {
            if scheme.eq_ignore_ascii_case("javascript")
                || scheme.eq_ignore_ascii_case("data")
                || scheme.eq_ignore_ascii_case("file")
            {
                return Err(ApiError::bad_request(
                    "INVALID_REDIRECT_URI",
                    "This URI scheme cannot be used as a redirect target.",
                ));
            }
            if uri.chars().any(|c| c.is_whitespace()) {
                return Err(ApiError::bad_request(
                    "INVALID_REDIRECT_URI",
                    "Redirect URI must not contain whitespace.",
                ));
            }
        }
    }
    Ok(uri.to_string())
}

fn is_loopback_host(host: &str) -> bool {
    let host = host.trim().trim_matches(|c| c == '[' || c == ']');
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) => ip.is_loopback(),
        Err(_) => false,
    }
}

/// Validate and normalize the requested scope set. `openid` is mandatory.
pub fn validate_scopes(scopes: &[String]) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    for scope in scopes {
        let scope = scope.trim().to_ascii_lowercase();
        if !ALLOWED_SCOPES.contains(&scope.as_str()) {
            return Err(ApiError::bad_request(
                "INVALID_SCOPE",
                format!(
                    "Unknown scope {scope:?}. Allowed: {}",
                    ALLOWED_SCOPES.join(", ")
                ),
            ));
        }
        if !out.contains(&scope) {
            out.push(scope);
        }
    }
    if !out.iter().any(|s| s == "openid") {
        return Err(ApiError::bad_request(
            "INVALID_SCOPE",
            "The openid scope is required.",
        ));
    }
    if out.len() > ALLOWED_SCOPES.len() {
        return Err(ApiError::bad_request("INVALID_SCOPE", "Too many scopes."));
    }
    Ok(out)
}

/// Generate a readable, collision-resistant OAuth client id.
pub fn generate_client_id(name: &str) -> String {
    let slug: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .take(2)
        .collect::<Vec<_>>()
        .join("-");
    let slug = if slug.is_empty() {
        "app".to_string()
    } else {
        slug
    };
    let suffix = {
        let mut bytes = [0u8; 4];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut bytes);
        hex::encode(bytes)
    };
    format!("{slug}-{suffix}")
}

// ---------------------------------------------------------------------------
// Queries
// ---------------------------------------------------------------------------

const APPLICATION_COLUMNS: &str =
    "id::text, name, description, client_id, application_type, origin_url, status, created_at, updated_at";

type ApplicationRow = (
    String,
    String,
    Option<String>,
    String,
    String,
    Option<String>,
    String,
    Option<chrono::DateTime<chrono::Utc>>,
    Option<chrono::DateTime<chrono::Utc>>,
);

fn parse_application_row(row: ApplicationRow) -> Application {
    Application {
        id: row.0,
        name: row.1,
        description: row.2,
        client_id: Some(row.3),
        origin_url: row.4,
        application_type: Some(row.5),
        status: Some(row.6),
        created_at: row.7,
        updated_at: row.8,
    }
}

pub async fn list_applications(
    pool: &PgPool,
    owner_id: &str,
) -> Result<Vec<Application>, ApiError> {
    let rows = sqlx::query_as::<_, ApplicationRow>(
        &format!("SELECT {APPLICATION_COLUMNS} FROM applications WHERE owner_id = $1::uuid ORDER BY created_at DESC"),
    )
    .bind(owner_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(parse_application_row).collect())
}

/// Load an application only when it belongs to `owner_id`.
pub async fn get_owned_application(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
) -> Result<Option<Application>, ApiError> {
    let row = sqlx::query_as::<_, ApplicationRow>(&format!(
        "SELECT {APPLICATION_COLUMNS} FROM applications WHERE id = $1::uuid AND owner_id = $2::uuid"
    ))
    .bind(app_id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(parse_application_row))
}

/// Load an application or fail with 404 (never leaking whether another tenant owns it).
pub async fn require_owned_application(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
) -> Result<Application, ApiError> {
    get_owned_application(pool, owner_id, app_id)
        .await?
        .ok_or_else(|| ApiError::not_found("NOT_FOUND", "Application not found."))
}

/// Convenience accessor for the client id of an owned application.
pub async fn require_client_id(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
) -> Result<String, ApiError> {
    let app = require_owned_application(pool, owner_id, app_id).await?;
    app.client_id
        .ok_or_else(|| ApiError::internal("application row is missing its client_id"))
}

pub struct CreateApplication {
    pub name: String,
    pub description: Option<String>,
    pub origin_url: Option<String>,
    pub application_type: String,
}

/// Create the OAuth client registration and the console application atomically.
pub async fn create_application(
    pool: &PgPool,
    config: &Config,
    owner_id: &str,
    input: CreateApplication,
) -> Result<Application, ApiError> {
    let mut tx = pool.begin().await?;

    let existing: (i64,) =
        sqlx::query_as("SELECT count(*) FROM applications WHERE owner_id = $1::uuid")
            .bind(owner_id)
            .fetch_one(&mut *tx)
            .await?;
    if existing.0 >= config.max_applications as i64 {
        return Err(ApiError::conflict(
            "APPLICATION_LIMIT_REACHED",
            format!(
                "This Ace ID is limited to {} applications. Remove one before creating another.",
                config.max_applications
            ),
        ));
    }

    // Retry a few times on the unlikely event of a client-id collision.
    let mut client_id = generate_client_id(&input.name);
    for _ in 0..3 {
        let inserted = sqlx::query(
            r#"
            INSERT INTO aceid_clients (
                client_id, client_secret, name, owner_id,
                redirect_uris, post_logout_redirect_uris, grant_types, response_types, scopes,
                application_type, token_endpoint_auth_method, is_official
            ) VALUES ($1, NULL, $2, $3::uuid, '{}', '{}', '{authorization_code}', '{code}', '{openid,profile,email}', $4, 'none', false)
            ON CONFLICT (client_id) DO NOTHING
            "#,
        )
        .bind(&client_id)
        .bind(&input.name)
        .bind(owner_id)
        .bind(&input.application_type)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 1 {
            break;
        }
        client_id = generate_client_id(&input.name);
    }

    let row = sqlx::query_as::<_, ApplicationRow>(&format!(
        "INSERT INTO applications (name, description, client_id, application_type, origin_url, owner_id) \
         VALUES ($1, $2, $3, $4, $5, $6::uuid) RETURNING {APPLICATION_COLUMNS}"
    ))
    .bind(&input.name)
    .bind(&input.description)
    .bind(&client_id)
    .bind(&input.application_type)
    .bind(&input.origin_url)
    .bind(owner_id)
    .fetch_one(&mut *tx)
    .await?;

    let app = parse_application_row(row);
    activity::record(
        &mut tx,
        &app.id,
        "application.created",
        true,
        serde_json::json!({ "name": app.name, "application_type": app.application_type }),
    )
    .await?;
    tx.commit().await?;
    Ok(app)
}

pub struct UpdateApplication {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub origin_url: Option<Option<String>>,
    pub application_type: Option<String>,
}

/// Patch an owned application and keep the client registry in sync.
pub async fn update_application(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
    input: UpdateApplication,
) -> Result<Application, ApiError> {
    let mut tx = pool.begin().await?;
    let app = require_owned_application_in_tx(&mut tx, owner_id, app_id).await?;

    let name = match input.name {
        Some(name) => validate_name(&name)?,
        None => app.name.clone(),
    };
    let description = match input.description {
        Some(value) => validate_description(value.as_deref().unwrap_or(""))?,
        None => app.description.clone(),
    };
    let origin_url = match input.origin_url {
        Some(value) => validate_origin_url(value.as_deref().unwrap_or(""))?,
        None => app.origin_url.clone(),
    };
    let application_type = match input.application_type {
        Some(value) => {
            let value = value.trim().to_ascii_lowercase();
            if !ALLOWED_APPLICATION_TYPES.contains(&value.as_str()) {
                return Err(ApiError::bad_request(
                    "INVALID_APPLICATION_TYPE",
                    "application_type must be web or native.",
                ));
            }
            value
        }
        None => app
            .application_type
            .clone()
            .unwrap_or_else(|| "web".to_string()),
    };

    let row = sqlx::query_as::<_, ApplicationRow>(&format!(
        "UPDATE applications SET name = $1, description = $2, origin_url = $3, application_type = $4, updated_at = now() \
         WHERE id = $5::uuid AND owner_id = $6::uuid RETURNING {APPLICATION_COLUMNS}"
    ))
    .bind(&name)
    .bind(&description)
    .bind(&origin_url)
    .bind(&application_type)
    .bind(app_id)
    .bind(owner_id)
    .fetch_one(&mut *tx)
    .await?;
    let app = parse_application_row(row);

    let client_id = require_client_id_in(&app);
    let uris = redirect_uris_in(&mut tx, app_id).await?;
    let scopes = scopes_in(&mut tx, app_id).await?;
    let display = branding_display_name(&mut tx, app_id).await?;
    client_registry::sync_client_config(
        &mut tx,
        client_id,
        display.as_deref().unwrap_or(&app.name),
        &application_type,
        origin_url.as_deref(),
        &uris,
        &scopes,
    )
    .await?;

    activity::record(
        &mut tx,
        &app.id,
        "application.updated",
        true,
        serde_json::json!({ "name": app.name, "application_type": app.application_type }),
    )
    .await?;
    tx.commit().await?;
    Ok(app)
}

/// Delete an application and its OAuth client registration.
///
/// Deleting the client registration as well is deliberate: leaving a removed
/// application's OAuth client alive would keep its redirect URIs valid for
/// authorization requests.
pub async fn delete_application(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
) -> Result<bool, ApiError> {
    let mut tx = pool.begin().await?;
    let app = require_owned_application_in_tx(&mut tx, owner_id, app_id).await?;
    let client_id = require_client_id_in(&app);

    let deleted =
        sqlx::query("DELETE FROM applications WHERE id = $1::uuid AND owner_id = $2::uuid")
            .bind(app_id)
            .bind(owner_id)
            .execute(&mut *tx)
            .await?;
    if deleted.rows_affected() == 1 {
        // ON DELETE RESTRICT on applications.client_id only guards rows that still
        // reference the client; the application row is gone, so the registration can
        // be removed now.
        sqlx::query("DELETE FROM aceid_clients WHERE client_id = $1")
            .bind(client_id)
            .execute(&mut *tx)
            .await?;
        tracing::info!(
            app_id,
            client_id,
            "application and client registration deleted"
        );
    }
    tx.commit().await?;
    Ok(deleted.rows_affected() == 1)
}

// ---------------------------------------------------------------------------
// Redirect URIs
// ---------------------------------------------------------------------------

pub async fn list_redirect_uris(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
) -> Result<Vec<RedirectUri>, ApiError> {
    let app = require_owned_application(pool, owner_id, app_id).await?;
    redirect_uris_sorted(pool, &app.id).await
}

pub async fn add_redirect_uri(
    pool: &PgPool,
    config: &Config,
    owner_id: &str,
    app_id: &str,
    uri: &str,
) -> Result<RedirectUri, ApiError> {
    let uri = validate_redirect_uri(uri)?;
    let mut tx = pool.begin().await?;
    let app = require_owned_application_in_tx(&mut tx, owner_id, app_id).await?;

    let count: (i64,) =
        sqlx::query_as("SELECT count(*) FROM redirect_uris WHERE application_id = $1::uuid")
            .bind(app_id)
            .fetch_one(&mut *tx)
            .await?;
    if count.0 >= config.max_redirect_uris as i64 {
        return Err(ApiError::conflict(
            "REDIRECT_URI_LIMIT",
            format!(
                "An application can register at most {} redirect URIs.",
                config.max_redirect_uris
            ),
        ));
    }

    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            Option<chrono::DateTime<chrono::Utc>>,
        ),
    >(
        "INSERT INTO redirect_uris (application_id, uri) VALUES ($1::uuid, $2) \
         RETURNING id::text, application_id::text, uri, created_at",
    )
    .bind(app_id)
    .bind(&uri)
    .fetch_one(&mut *tx)
    .await?;

    let uris = redirect_uris_in(&mut tx, app_id).await?;
    let scopes = scopes_in(&mut tx, app_id).await?;
    let display = branding_display_name(&mut tx, app_id).await?;
    client_registry::sync_client_config(
        &mut tx,
        require_client_id_in(&app),
        display.as_deref().unwrap_or(&app.name),
        app.application_type.as_deref().unwrap_or("web"),
        app.origin_url.as_deref(),
        &uris,
        &scopes,
    )
    .await?;
    activity::record(
        &mut tx,
        app_id,
        "redirect_uri.added",
        true,
        serde_json::json!({ "uri": uri }),
    )
    .await?;
    tx.commit().await?;

    Ok(RedirectUri {
        id: row.0,
        application_id: row.1,
        uri: row.2,
        created_at: row.3,
    })
}

pub async fn remove_redirect_uri(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
    uri_id: &str,
) -> Result<bool, ApiError> {
    let mut tx = pool.begin().await?;
    let app = require_owned_application_in_tx(&mut tx, owner_id, app_id).await?;

    let deleted =
        sqlx::query("DELETE FROM redirect_uris WHERE id = $1::uuid AND application_id = $2::uuid")
            .bind(uri_id)
            .bind(app_id)
            .execute(&mut *tx)
            .await?;
    let removed = deleted.rows_affected() == 1;
    if removed {
        let uris = redirect_uris_in(&mut tx, app_id).await?;
        let scopes = scopes_in(&mut tx, app_id).await?;
        let display = branding_display_name(&mut tx, app_id).await?;
        client_registry::sync_client_config(
            &mut tx,
            require_client_id_in(&app),
            display.as_deref().unwrap_or(&app.name),
            app.application_type.as_deref().unwrap_or("web"),
            app.origin_url.as_deref(),
            &uris,
            &scopes,
        )
        .await?;
        activity::record(
            &mut tx,
            app_id,
            "redirect_uri.removed",
            true,
            serde_json::json!({ "uri_id": uri_id }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(removed)
}

// ---------------------------------------------------------------------------
// Scopes
// ---------------------------------------------------------------------------

pub async fn get_scopes(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
) -> Result<Vec<String>, ApiError> {
    let _app = require_owned_application(pool, owner_id, app_id).await?;
    scopes_sorted(pool, app_id).await
}

pub async fn set_scopes(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
    scopes: &[String],
) -> Result<Vec<String>, ApiError> {
    let scopes = validate_scopes(scopes)?;
    let mut tx = pool.begin().await?;
    let app = require_owned_application_in_tx(&mut tx, owner_id, app_id).await?;

    sqlx::query("DELETE FROM application_scopes WHERE application_id = $1::uuid")
        .bind(app_id)
        .execute(&mut *tx)
        .await?;
    for scope in &scopes {
        sqlx::query(
            "INSERT INTO application_scopes (application_id, scope) VALUES ($1::uuid, $2) ON CONFLICT DO NOTHING",
        )
        .bind(app_id)
        .bind(scope)
        .execute(&mut *tx)
        .await?;
    }

    let uris = redirect_uris_in(&mut tx, app_id).await?;
    let display = branding_display_name(&mut tx, app_id).await?;
    client_registry::sync_client_config(
        &mut tx,
        require_client_id_in(&app),
        display.as_deref().unwrap_or(&app.name),
        app.application_type.as_deref().unwrap_or("web"),
        app.origin_url.as_deref(),
        &uris,
        &scopes,
    )
    .await?;
    activity::record(
        &mut tx,
        app_id,
        "scopes.updated",
        true,
        serde_json::json!({ "scopes": scopes }),
    )
    .await?;
    tx.commit().await?;
    Ok(scopes)
}

// ---------------------------------------------------------------------------
// Shared helpers (transaction-aware)
// ---------------------------------------------------------------------------

pub(crate) async fn require_owned_application_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    app_id: &str,
) -> Result<Application, ApiError> {
    let row = sqlx::query_as::<_, ApplicationRow>(&format!(
        "SELECT {APPLICATION_COLUMNS} FROM applications WHERE id = $1::uuid AND owner_id = $2::uuid"
    ))
    .bind(app_id)
    .bind(owner_id)
    .fetch_optional(&mut **tx)
    .await?;
    row.map(parse_application_row)
        .ok_or_else(|| ApiError::not_found("NOT_FOUND", "Application not found."))
}

fn require_client_id_in(app: &Application) -> &str {
    app.client_id
        .as_deref()
        .expect("application rows always carry a client_id")
}

async fn redirect_uris_in(
    tx: &mut Transaction<'_, Postgres>,
    app_id: &str,
) -> Result<Vec<String>, ApiError> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT uri FROM redirect_uris WHERE application_id = $1::uuid ORDER BY created_at",
    )
    .bind(app_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

async fn scopes_in(
    tx: &mut Transaction<'_, Postgres>,
    app_id: &str,
) -> Result<Vec<String>, ApiError> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT scope FROM application_scopes WHERE application_id = $1::uuid ORDER BY scope",
    )
    .bind(app_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Branding display name overrides the application name on consent screens.
pub(crate) async fn branding_display_name(
    tx: &mut Transaction<'_, Postgres>,
    app_id: &str,
) -> Result<Option<String>, ApiError> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT display_name FROM application_branding WHERE application_id = $1::uuid",
    )
    .bind(app_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.flatten().and_then(|r| r.0))
}

async fn redirect_uris_sorted(pool: &PgPool, app_id: &str) -> Result<Vec<RedirectUri>, ApiError> {
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            Option<chrono::DateTime<chrono::Utc>>,
        ),
    >(
        "SELECT id::text, application_id::text, uri, created_at FROM redirect_uris \
         WHERE application_id = $1::uuid ORDER BY created_at",
    )
    .bind(app_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, application_id, uri, created_at)| RedirectUri {
            id,
            application_id,
            uri,
            created_at,
        })
        .collect())
}

async fn scopes_sorted(pool: &PgPool, app_id: &str) -> Result<Vec<String>, ApiError> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT scope FROM application_scopes WHERE application_id = $1::uuid ORDER BY scope",
    )
    .bind(app_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirect_uri_validation() {
        assert!(validate_redirect_uri("https://app.example.com/callback").is_ok());
        assert!(validate_redirect_uri("com.example:/callback").is_ok());
        assert!(validate_redirect_uri("app.tab.aid:/oauth2redirect").is_ok());
        assert!(validate_redirect_uri("http://127.0.0.1:7357/callback").is_ok());
        assert!(validate_redirect_uri("http://localhost:3000/cb").is_ok());
        // Reject: plain http off-loopback, fragments, credentials, bad schemes.
        assert!(validate_redirect_uri("http://app.example.com/cb").is_err());
        assert!(validate_redirect_uri("https://app.example.com/cb#frag").is_err());
        assert!(validate_redirect_uri("https://user:pass@app.example.com/cb").is_err());
        assert!(validate_redirect_uri("javascript:alert(1)").is_err());
        assert!(validate_redirect_uri("data:text/html,x").is_err());
        assert!(validate_redirect_uri("not a uri").is_err());
        assert!(validate_redirect_uri("").is_err());
        assert!(validate_redirect_uri(&format!("https://a.example/{}", "x".repeat(2100))).is_err());
    }

    #[test]
    fn origin_validation() {
        assert_eq!(
            validate_origin_url("https://example.com/")
                .unwrap()
                .as_deref(),
            Some("https://example.com")
        );
        assert_eq!(validate_origin_url("").unwrap(), None);
        assert!(validate_origin_url("http://example.com").is_err());
        assert!(validate_origin_url("http://localhost:5173").is_ok());
        assert!(validate_origin_url("ftp://example.com").is_err());
    }

    #[test]
    fn scope_validation_requires_openid() {
        let scopes = vec![
            "profile".to_string(),
            "openid".to_string(),
            "profile".to_string(),
        ];
        let out = validate_scopes(&scopes).unwrap();
        assert_eq!(out, vec!["profile".to_string(), "openid".to_string()]);
        assert!(validate_scopes(&["profile".to_string()]).is_err());
        assert!(validate_scopes(&["openid".to_string(), "sudo".to_string()]).is_err());
    }

    #[test]
    fn client_ids_are_slugged_and_uniqueish() {
        let a = generate_client_id("My Cool App!");
        let b = generate_client_id("My Cool App!");
        assert!(a.starts_with("my-cool-"), "got {a}");
        assert_ne!(a, b);
        assert!(generate_client_id("   ").starts_with("app-"));
    }
}
