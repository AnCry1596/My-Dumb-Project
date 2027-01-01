use axum::{Json, extract::State, response::IntoResponse};
use serde::Deserialize;
use serde_json::json;

use crate::{
    AppState,
    auth::AuthUser,
    error::AppError,
    models::{MobilePlatform, PushKeys},
};

#[derive(Debug, Deserialize)]
pub struct SubscribeRequest {
    pub endpoint: String,
    pub keys: PushKeys,
}

#[derive(Debug, Deserialize)]
pub struct UnsubscribeRequest {
    pub endpoint: String,
}

#[derive(Debug, Deserialize)]
pub struct MobileTokenRegisterRequest {
    pub platform: MobilePlatform,
    pub token: String,
    #[serde(default)]
    pub sandbox: bool,
}

#[derive(Debug, Deserialize)]
pub struct MobileTokenRemoveRequest {
    pub token: String,
}

pub async fn subscribe(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<SubscribeRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.endpoint.trim().is_empty()
        || body.keys.p256dh.trim().is_empty()
        || body.keys.auth.trim().is_empty()
    {
        return Err(AppError::bad_request("invalid subscription"));
    }

    state
        .db
        .save_push_subscription(&user.id, body.endpoint.trim(), body.keys)
        .await?;

    Ok(Json(json!({ "ok": true })))
}

pub async fn unsubscribe(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<UnsubscribeRequest>,
) -> Result<impl IntoResponse, AppError> {
    if body.endpoint.trim().is_empty() {
        return Err(AppError::bad_request("endpoint is required"));
    }

    state
        .db
        .remove_push_subscription_for_user(&user.id, body.endpoint.trim())
        .await?;

    Ok(Json(json!({ "ok": true })))
}

pub async fn register_mobile_token(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<MobileTokenRegisterRequest>,
) -> Result<impl IntoResponse, AppError> {
    let token = body.token.trim();
    if token.is_empty() {
        return Err(AppError::bad_request("token is required"));
    }

    state
        .db
        .save_mobile_push_token(&user.id, body.platform, token, body.sandbox)
        .await?;

    Ok(Json(json!({ "ok": true })))
}

pub async fn unregister_mobile_token(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<MobileTokenRemoveRequest>,
) -> Result<impl IntoResponse, AppError> {
    let token = body.token.trim();
    if token.is_empty() {
        return Err(AppError::bad_request("token is required"));
    }

    state
        .db
        .remove_mobile_push_token_for_user(&user.id, token)
        .await?;

    Ok(Json(json!({ "ok": true })))
}

pub async fn send_test_push(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<impl IntoResponse, AppError> {
    let ws_delivered = state.push.notify_user_test(&state.db, &user.id).await;
    Ok(Json(json!({ "ok": true, "wsDelivered": ws_delivered })))
}
