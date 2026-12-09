use axum::{Json, extract::State, response::IntoResponse};
use serde::Deserialize;
use serde_json::json;

use crate::{AppState, auth::AuthUser, error::AppError, models::PushKeys};

#[derive(Debug, Deserialize)]
pub struct SubscribeRequest {
    pub endpoint: String,
    pub keys: PushKeys,
}

#[derive(Debug, Deserialize)]
pub struct UnsubscribeRequest {
    pub endpoint: String,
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
