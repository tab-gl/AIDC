//! User search: people who consented to the developer's applications.
//!
//! Tenant isolation is structural: a user is only visible to a developer when a
//! consent row links that user to one of the developer's OAuth clients. The query
//! never touches `aceid_users` outside that join.

use sqlx::PgPool;

use crate::error::ApiError;
use crate::models::UserRecord;

type UserRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<bool>,
    chrono::DateTime<chrono::Utc>,
    Option<chrono::DateTime<chrono::Utc>>,
    Option<chrono::DateTime<chrono::Utc>>,
    Option<chrono::DateTime<chrono::Utc>>,
);

fn map_user(row: UserRow) -> UserRecord {
    UserRecord {
        id: row.0,
        email: row.1,
        username: row.2,
        display_name: row.3,
        avatar_url: row.4,
        email_verified: row.5,
        created_at: row.6,
        updated_at: row.7,
        frozen_at: row.8,
        onboarding_completed_at: row.9,
    }
}

/// Escape LIKE metacharacters so a search term can never turn into a pattern scan.
fn like_pattern(q: &str) -> String {
    let mut out = String::with_capacity(q.len() + 2);
    out.push('%');
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

pub async fn search_users(
    pool: &PgPool,
    owner_id: &str,
    query: &str,
    limit: i64,
) -> Result<Vec<UserRecord>, ApiError> {
    let query = query.trim();
    if query.len() > 120 {
        return Err(ApiError::bad_request(
            "INVALID_QUERY",
            "Search query must be 120 characters or fewer.",
        ));
    }
    let pattern = like_pattern(query);
    let rows = sqlx::query_as::<_, UserRow>(
        r#"
        SELECT u.id::text, u.email, u.username, u.display_name, u.avatar_url, u.email_verified,
               u.created_at, u.updated_at, u.frozen_at, u.onboarding_completed_at
        FROM aceid_users u
        WHERE EXISTS (
            SELECT 1 FROM aceid_consents c
            JOIN applications a ON a.client_id = c.client_id
            WHERE c.user_id = u.id AND a.owner_id = $1::uuid
        )
        AND (
            $2 = ''
            OR u.email ILIKE $3 ESCAPE '\'
            OR u.username ILIKE $3 ESCAPE '\'
            OR u.display_name ILIKE $3 ESCAPE '\'
            OR u.id::text ILIKE $3 ESCAPE '\'
        )
        ORDER BY u.created_at DESC
        LIMIT $4
        "#,
    )
    .bind(owner_id)
    .bind(query)
    .bind(&pattern)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(map_user).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_pattern_escapes_metacharacters() {
        assert_eq!(like_pattern("abc"), "%abc%");
        assert_eq!(like_pattern("a%b_c\\d"), "%a\\%b\\_c\\\\d%");
        assert_eq!(like_pattern(""), "%%");
    }
}
