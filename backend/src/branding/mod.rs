//! Application branding: the user-facing identity presentation.
//!
//! Branding is stored per application and mirrored into the OAuth client registry
//! (`aceid_clients.name`, `aceid_clients.logo_uri`) so consent screens and the
//! identity experience show what the developer configured here.

use sqlx::PgPool;
use url::Url;

use crate::applications::client_registry;
use crate::error::ApiError;
use crate::models::AppBranding;

type BrandingRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<chrono::DateTime<chrono::Utc>>,
);

fn map_branding(row: BrandingRow) -> AppBranding {
    AppBranding {
        application_id: row.0,
        display_name: row.1,
        logo_url: row.2,
        accent_color: row.3,
        updated_at: row.4,
    }
}

pub fn validate_display_name(name: &str) -> Result<Option<String>, ApiError> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if name.chars().count() > 100 {
        return Err(ApiError::bad_request(
            "INVALID_BRANDING",
            "Display name must be 100 characters or fewer.",
        ));
    }
    Ok(Some(name.to_string()))
}

pub fn validate_logo_url(url: &str) -> Result<Option<String>, ApiError> {
    let url = url.trim();
    if url.is_empty() {
        return Ok(None);
    }
    let parsed = Url::parse(url).map_err(|_| {
        ApiError::bad_request("INVALID_BRANDING", "Logo URL must be a valid absolute URL.")
    })?;
    if parsed.scheme() != "https" {
        return Err(ApiError::bad_request(
            "INVALID_BRANDING",
            "Logo URL must use https.",
        ));
    }
    if parsed.username() != "" || parsed.password().is_some() {
        return Err(ApiError::bad_request(
            "INVALID_BRANDING",
            "Logo URL must not contain credentials.",
        ));
    }
    if url.len() > 2000 {
        return Err(ApiError::bad_request(
            "INVALID_BRANDING",
            "Logo URL is too long.",
        ));
    }
    Ok(Some(url.to_string()))
}

/// Accept `#RGB` or `#RRGGBB` colors only.
pub fn validate_accent_color(color: &str) -> Result<Option<String>, ApiError> {
    let color = color.trim();
    if color.is_empty() {
        return Ok(None);
    }
    let hex = color.strip_prefix('#').unwrap_or("");
    let ok = (hex.len() == 3 || hex.len() == 6) && hex.chars().all(|c| c.is_ascii_hexdigit());
    if !ok {
        return Err(ApiError::bad_request(
            "INVALID_BRANDING",
            "Accent color must be a hex color such as #F97316.",
        ));
    }
    let hex = hex.to_ascii_uppercase();
    Ok(Some(format!("#{hex}")))
}

pub async fn get_branding(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
) -> Result<AppBranding, ApiError> {
    let app = crate::applications::require_owned_application(pool, owner_id, app_id).await?;
    let row = sqlx::query_as::<_, BrandingRow>(
        "SELECT application_id::text, display_name, logo_url, accent_color, updated_at \
         FROM application_branding WHERE application_id = $1::uuid",
    )
    .bind(app_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(map_branding).unwrap_or(AppBranding {
        application_id: app.id,
        display_name: None,
        logo_url: None,
        accent_color: None,
        updated_at: None,
    }))
}

pub async fn update_branding(
    pool: &PgPool,
    owner_id: &str,
    app_id: &str,
    display_name: &str,
    logo_url: &str,
    accent_color: &str,
) -> Result<AppBranding, ApiError> {
    let display_name = validate_display_name(display_name)?;
    let logo_url = validate_logo_url(logo_url)?;
    let accent_color = validate_accent_color(accent_color)?;

    let mut tx = pool.begin().await?;
    let app =
        crate::applications::require_owned_application_in_tx(&mut tx, owner_id, app_id).await?;
    let client_id = app
        .client_id
        .clone()
        .ok_or_else(|| ApiError::internal("application row is missing its client_id"))?;

    sqlx::query(
        r#"
        INSERT INTO application_branding (application_id, display_name, logo_url, accent_color)
        VALUES ($1::uuid, $2, $3, $4)
        ON CONFLICT (application_id) DO UPDATE
        SET display_name = EXCLUDED.display_name,
            logo_url = EXCLUDED.logo_url,
            accent_color = EXCLUDED.accent_color,
            updated_at = now()
        "#,
    )
    .bind(app_id)
    .bind(&display_name)
    .bind(&logo_url)
    .bind(&accent_color)
    .execute(&mut *tx)
    .await?;

    // The registry shows the branding name when set, otherwise the app name.
    client_registry::sync_client_presentation(
        &mut tx,
        &client_id,
        display_name.as_deref().unwrap_or(&app.name),
        logo_url.as_deref(),
    )
    .await?;

    crate::activity::record(
        &mut tx,
        app_id,
        "branding.updated",
        true,
        serde_json::json!({
            "display_name": display_name,
            "has_logo": logo_url.is_some(),
            "accent_color": accent_color,
        }),
    )
    .await?;

    let row = sqlx::query_as::<_, BrandingRow>(
        "SELECT application_id::text, display_name, logo_url, accent_color, updated_at \
         FROM application_branding WHERE application_id = $1::uuid",
    )
    .bind(app_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(map_branding(row))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branding_validation() {
        assert_eq!(
            validate_display_name("  Acme  ").unwrap().as_deref(),
            Some("Acme")
        );
        assert_eq!(validate_display_name("").unwrap(), None);
        assert!(validate_display_name(&"x".repeat(101)).is_err());
        assert!(validate_logo_url("https://cdn.example.com/logo.png").is_ok());
        assert!(validate_logo_url("http://cdn.example.com/logo.png").is_err());
        assert!(validate_logo_url("javascript:alert(1)").is_err());
        assert_eq!(
            validate_accent_color("#f97316").unwrap().as_deref(),
            Some("#F97316")
        );
        assert!(validate_accent_color("#12345").is_err());
        assert!(validate_accent_color("red").is_err());
    }
}
