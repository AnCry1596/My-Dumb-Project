use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use axum_extra::extract::CookieJar;
use serde::Deserialize;
use serde_json::json;

use crate::{
    AppState,
    auth::{AuthUser, build_logout_cookie, build_session_cookie_with_token},
    error::AppError,
    models::PublicUser,
};

#[derive(Debug, Deserialize)]
pub struct SignupRequest {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

pub async fn signup(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<SignupRequest>,
) -> Result<impl IntoResponse, AppError> {
    let email = body.email.trim().to_lowercase();
    if email.is_empty() || !email.contains('@') || body.password.len() < 8 {
        return Err(AppError::bad_request(
            "Valid email and a password of at least 8 characters are required",
        ));
    }

    if state.db.find_user_by_email(&email).await?.is_some() {
        return Err(AppError::conflict("An account with that email already exists"));
    }

    let password = body.password;
    let password_hash = tokio::task::spawn_blocking(move || bcrypt::hash(password, 10))
        .await
        .map_err(|e| AppError::internal(format!("bcrypt join error: {e}")))?
        .map_err(|e| AppError::internal(format!("bcrypt hash error: {e}")))?;

    let user = state.db.create_user(&email, password_hash, body.name).await?;
    let public_user = PublicUser::from(&user);
    let (cookie, token) = build_session_cookie_with_token(&state.config, &public_user)?;

    Ok((
        StatusCode::CREATED,
        jar.add(cookie),
        Json(json!({ "ok": true, "user": public_user, "token": token })),
    ))
}

pub async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<LoginRequest>,
) -> Result<impl IntoResponse, AppError> {
    let email = body.email.trim().to_lowercase();
    if email.is_empty() || body.password.is_empty() {
        return Err(AppError::unauthorized("Invalid email or password"));
    }

    let Some(user) = state.db.find_user_by_email(&email).await? else {
        return Err(AppError::unauthorized("Invalid email or password"));
    };

    let password = body.password;
    let hash = user.password_hash.clone();
    let valid = tokio::task::spawn_blocking(move || bcrypt::verify(password, &hash))
        .await
        .map_err(|e| AppError::internal(format!("bcrypt join error: {e}")))?
        .unwrap_or(false);

    if !valid {
        return Err(AppError::unauthorized("Invalid email or password"));
    }

    let public_user = PublicUser::from(&user);
    let (cookie, token) = build_session_cookie_with_token(&state.config, &public_user)?;

    Ok((
        jar.add(cookie),
        Json(json!({ "ok": true, "user": public_user, "token": token })),
    ))
}

pub async fn logout(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let cookie = build_logout_cookie(&state.config);
    (jar.add(cookie), Json(json!({ "ok": true })))
}

pub async fn me(user: AuthUser) -> impl IntoResponse {
    Json(json!({ "user": PublicUser::from(user) }))
}

pub async fn public_config(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "vapidPublicKey": state.config.vapid_public_key,
    }))
}

pub async fn health() -> impl IntoResponse {
    Json(json!({ "ok": true }))
}
