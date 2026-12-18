//! Ace ID OpenID Connect integration.
//!
//! The console signs developers in through Ace ID using Authorization Code + PKCE
//! (S256). All token and ID-token handling goes through the official `ace-id` Rust
//! SDK: signature verification against the issuer JWKS, issuer/audience/`exp`/`nonce`
//! checks and algorithm allowlisting are its responsibility, never ours.
//!
//! Two client modes, selected by configuration:
//!
//! * **Confidential** (`AIDC_OIDC_CLIENT_SECRET` set): the SDK's `AidServerClient`
//!   performs the code exchange with HTTP Basic client authentication.
//! * **Public** (no secret): the console is a PKCE-only client with token endpoint
//!   auth method `none` — the standard configuration for the console's bootstrap
//!   (and what `chyme-web` uses in the live registry). The code exchange is a plain
//!   form POST as defined by OAuth 2.0, and ID token verification still runs through
//!   the SDK's JWKS verification.

use std::time::Duration;

use ace_id::{
    normalize_token_response, user_from_claims, AidError, AidServerClient, AidServerConfig,
    AidUser, DiscoveryCache, JwksCache, RetryPolicy, VerifyIdTokenOptions,
};
use serde_json::{Map, Value};

use crate::error::ApiError;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const CLOCK_TOLERANCE_SECONDS: i64 = 60;

pub struct OidcClient {
    issuer: String,
    client_id: String,
    confidential: Option<AidServerClient>,
    http: reqwest::Client,
    /// Token-endpoint client. Identical to `http` except that it never follows a redirect: the
    /// code exchange carries the authorization code and the PKCE verifier, and reqwest preserves
    /// the method and body across a 307/308. Discovery and JWKS keep the permissive client.
    token_http: reqwest::Client,
    discovery: DiscoveryCache,
    jwks: JwksCache,
}

impl OidcClient {
    pub fn new(issuer: String, client_id: String, client_secret: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .user_agent(concat!("aidc-backend/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("http client construction cannot fail with static options");
        // The token request is the one request whose contents must never be replayed at a
        // different location, so it gets a client that treats a redirect as an error.
        let token_http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("aidc-backend/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("http client construction cannot fail with static options");
        let confidential = client_secret.as_deref().map(|secret| {
            let mut cfg = AidServerConfig::new(issuer.clone(), client_id.clone(), secret);
            cfg.scope = "openid profile email".to_string();
            cfg.request_timeout = REQUEST_TIMEOUT;
            cfg.max_retries = 1;
            AidServerClient::new(cfg).expect("Ace ID server client configuration is validated")
        });
        Self {
            discovery: DiscoveryCache::new(
                Duration::from_secs(300),
                REQUEST_TIMEOUT,
                RetryPolicy {
                    max_retries: 1,
                    ..RetryPolicy::default()
                },
                http.clone(),
            ),
            jwks: JwksCache::new(REQUEST_TIMEOUT, http.clone()),
            issuer,
            client_id,
            confidential,
            http,
            token_http,
        }
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Fetch the issuer discovery document (cached).
    pub async fn discovery(&self) -> Result<ace_id::DiscoveryDocument, AidError> {
        match &self.confidential {
            Some(server) => server.discovery().await,
            None => self.discovery.get(&self.issuer, false).await,
        }
    }

    /// Build the authorization endpoint URL for the code flow with PKCE S256.
    /// `prompt` is used for forced re-authentication (account switching).
    pub async fn authorization_url(
        &self,
        redirect_uri: &str,
        state: &str,
        nonce: &str,
        code_challenge: &str,
        prompt: Option<&str>,
    ) -> Result<String, ApiError> {
        if let Some(server) = &self.confidential {
            let mut extra = std::collections::BTreeMap::new();
            if let Some(p) = prompt {
                extra.insert("prompt".to_string(), p.to_string());
            }
            let extra = if extra.is_empty() { None } else { Some(&extra) };
            return server
                .authorization_url(
                    redirect_uri,
                    state,
                    Some(nonce),
                    Some(code_challenge),
                    extra,
                )
                .await
                .map_err(Into::into);
        }

        // Public client: assemble the standard authorization request by hand.
        let doc = self.discovery().await.map_err(ApiError::from)?;
        let mut url = url::Url::parse(&doc.authorization_endpoint)
            .map_err(|e| ApiError::internal(format!("invalid authorization_endpoint: {e}")))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("response_type", "code");
            qp.append_pair("client_id", &self.client_id);
            qp.append_pair("redirect_uri", redirect_uri);
            qp.append_pair("scope", "openid profile email");
            qp.append_pair("state", state);
            qp.append_pair("nonce", nonce);
            qp.append_pair("code_challenge", code_challenge);
            qp.append_pair("code_challenge_method", "S256");
            if let Some(p) = prompt {
                qp.append_pair("prompt", p);
            }
        }
        Ok(url.to_string())
    }

    /// Exchange the authorization code and verify the resulting ID token.
    /// Returns the verified user claims (sub, email, name, picture, ...).
    pub async fn exchange_and_verify(
        &self,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
        nonce: &str,
    ) -> Result<AidUser, ApiError> {
        match &self.confidential {
            Some(server) => {
                let tokens = server
                    .exchange_code(code, redirect_uri, Some(code_verifier))
                    .await
                    .map_err(|e| token_error("code exchange failed", e))?;
                let id_token = tokens
                    .id_token
                    .as_deref()
                    .ok_or_else(|| ApiError::upstream("OIDC_NO_ID_TOKEN", "The identity provider did not return an ID token. Ensure the openid scope is configured."))?;
                server
                    .verify_id_token(id_token, Some(nonce), true, CLOCK_TOLERANCE_SECONDS, None)
                    .await
                    .map_err(|e| token_error("ID token verification failed", e))
            }
            None => {
                let doc = self.discovery().await.map_err(ApiError::from)?;
                let form = [
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                    ("code_verifier", code_verifier),
                    ("client_id", &self.client_id),
                ];
                let resp = self
                    .token_http
                    .post(&doc.token_endpoint)
                    .form(&form)
                    .send()
                    .await
                    .map_err(|e| {
                        ApiError::upstream(
                            "OIDC_TOKEN_UNREACHABLE",
                            format!("token endpoint unreachable: {e}"),
                        )
                    })?;
                let status = resp.status();
                // Read the body once, then decide from the status. A rejected exchange is the
                // common case and a provider error page is frequently not JSON at all, so parsing
                // first would replace the real HTTP status and OAuth error code with a generic
                // "was not JSON" and hide the actual cause of a failed sign-in.
                let body = resp.text().await.map_err(|e| {
                    ApiError::upstream(
                        "OIDC_TOKEN_INVALID",
                        format!("token response could not be read: {e}"),
                    )
                })?;
                if !status.is_success() {
                    let oauth_error = serde_json::from_str::<Value>(body.as_str())
                        .ok()
                        .and_then(|body| {
                            body.get("error")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        })
                        .unwrap_or_else(|| "unknown_error".to_string());
                    return Err(ApiError::upstream(
                        "OIDC_TOKEN_REJECTED",
                        format!("token endpoint returned {status}: {oauth_error}"),
                    ));
                }
                let body: Value = serde_json::from_str(body.as_str()).map_err(|e| {
                    ApiError::upstream(
                        "OIDC_TOKEN_INVALID",
                        format!("token response was not JSON: {e}"),
                    )
                })?;
                let raw: Map<String, Value> = serde_json::from_value(body).map_err(|e| {
                    ApiError::upstream("OIDC_TOKEN_INVALID", format!("token response shape: {e}"))
                })?;
                let tokens = normalize_token_response(&raw, None, now_ms())
                    .map_err(|e| token_error("token response normalization failed", e))?;
                let id_token = tokens
                    .id_token
                    .as_deref()
                    .ok_or_else(|| ApiError::upstream("OIDC_NO_ID_TOKEN", "The identity provider did not return an ID token. Ensure the openid scope is configured."))?;
                let jwks_uri = doc.jwks_uri.as_deref().ok_or_else(|| {
                    ApiError::upstream("OIDC_NO_JWKS", "Discovery document is missing jwks_uri")
                })?;
                let algorithms = ace_id::resolve_signing_algorithms(
                    &doc.id_token_signing_alg_values_supported,
                    None,
                )
                .map_err(|e| token_error("signing algorithm resolution failed", e))?;
                let claims = ace_id::verify_id_token(
                    &VerifyIdTokenOptions {
                        id_token,
                        jwks_uri,
                        issuer: &doc.issuer,
                        audience: &self.client_id,
                        nonce: Some(nonce),
                        nonce_required: true,
                        clock_tolerance_seconds: CLOCK_TOLERANCE_SECONDS,
                        max_age_seconds: None,
                        algorithms: &algorithms,
                    },
                    &self.jwks,
                )
                .await
                .map_err(|e| token_error("ID token verification failed", e))?;
                user_from_claims(&claims).map_err(|e| token_error("claims mapping failed", e))
            }
        }
    }
}

fn token_error(context: &str, err: AidError) -> ApiError {
    // `AidError` messages are written for developers and are safe to surface in a
    // 502 body; secrets are redacted by the SDK's error formatting.
    ApiError::upstream("OIDC_TOKEN_ERROR", format!("{context}: {err}"))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
