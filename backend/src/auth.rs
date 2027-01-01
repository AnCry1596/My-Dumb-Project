use axum::extract::FromRequestParts;
use axum::http::{HeaderMap, header, request::Parts};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use chrono::{Duration, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};

use crate::{AppState, config::Config, error::AppError, models::PublicUser};

pub const SESSION_COOKIE_NAME: &str = "smartdoor_session";
const SESSION_DAYS: i64 = 30;

#[derive(Debug, Serialize, Deserialize)]
pub struct SessionClaims {
    pub sub: String,
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub iat: usize,
    pub exp: usize,
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: String,
    pub email: String,
    pub name: Option<String>,
}

impl From<AuthUser> for PublicUser {
    fn from(u: AuthUser) -> Self {
        Self {
            id: u.id,
            email: u.email,
            name: u.name,
        }
    }
}

pub fn create_session_token(secret: &str, user: &PublicUser) -> Result<String, AppError> {
    let now = Utc::now();
    let exp = now + Duration::days(SESSION_DAYS);
    let claims = SessionClaims {
        sub: user.id.clone(),
        email: user.email.clone(),
        name: user.name.clone(),
        iat: now.timestamp() as usize,
        exp: exp.timestamp() as usize,
    };

    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|e| AppError::internal(format!("Failed to sign session JWT: {e}")))
}

pub fn verify_session_token(secret: &str, token: &str) -> Result<SessionClaims, AppError> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;
    decode::<SessionClaims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )
    .map(|data| data.claims)
    .map_err(|_| AppError::unauthorized("unauthorized"))
}

pub fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty() {
        Some(token.trim())
    } else {
        None
    }
}

pub fn build_session_cookie_with_token(
    config: &Config,
    user: &PublicUser,
) -> Result<(Cookie<'static>, String), AppError> {
    let token = create_session_token(&config.auth_secret, user)?;
    let mut cookie = Cookie::new(SESSION_COOKIE_NAME, token.clone());
    cookie.set_http_only(true);
    cookie.set_same_site(SameSite::Lax);
    cookie.set_path("/");
    cookie.set_max_age(time::Duration::days(SESSION_DAYS));
    cookie.set_secure(config.secure_cookies());
    Ok((cookie, token))
}

pub fn build_logout_cookie(config: &Config) -> Cookie<'static> {
    let mut cookie = Cookie::new(SESSION_COOKIE_NAME, "");
    cookie.set_http_only(true);
    cookie.set_same_site(SameSite::Lax);
    cookie.set_path("/");
    cookie.set_max_age(time::Duration::seconds(0));
    cookie.set_secure(config.secure_cookies());
    cookie
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = if let Some(bearer) = extract_bearer_token(&parts.headers) {
            bearer.to_string()
        } else {
            let jar = CookieJar::from_request_parts(parts, state)
                .await
                .map_err(|_| AppError::unauthorized("unauthorized"))?;
            let Some(cookie) = jar.get(SESSION_COOKIE_NAME) else {
                return Err(AppError::unauthorized("unauthorized"));
            };
            cookie.value().to_string()
        };

        let claims = verify_session_token(&state.config.auth_secret, &token)?;
        Ok(AuthUser {
            id: claims.sub,
            email: claims.email,
            name: claims.name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jwt_session_roundtrip_and_tamper_rejection() {
        let user = PublicUser {
            id: "507f1f77bcf86cd799439011".to_string(),
            email: "alice@example.com".to_string(),
            name: Some("Alice".to_string()),
        };
        let secret = "super-secret-signing-key-for-tests";
        let token = create_session_token(secret, &user).unwrap();
        let claims = verify_session_token(secret, &token).unwrap();
        assert_eq!(claims.sub, user.id);
        assert_eq!(claims.email, user.email);
        assert_eq!(claims.name, user.name);

        assert!(verify_session_token("wrong-secret-key-for-tests", &token).is_err());
    }
}
