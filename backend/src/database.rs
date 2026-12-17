//! Database connectivity and migration bootstrap.

use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

use crate::error::ApiError;

/// Build the connection pool. The pool is intentionally small: a single backend
/// instance on free-tier hosting, and Supabase Free caps direct connections.
pub fn build_pool(database_url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(300))
        .connect_lazy(database_url)
}

/// Apply versioned SQLx migrations from `migrations/`.
///
/// The statements are idempotent, so this is safe against a database that already
/// carries the schema (the live Ace ID project) as well as a fresh one. Migration
/// history lives in `_sqlx_migrations`; the legacy `aidc_schema_migrations` table is
/// preserved untouched for provenance.
pub async fn run_migrations(pool: &PgPool) -> Result<(), ApiError> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .map_err(|e| ApiError::Internal(format!("database migration failed: {e}")))
}
