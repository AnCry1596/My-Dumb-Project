use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use rand::Rng;
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

use crate::{
    AppState,
    auth::AuthUser,
    error::AppError,
    models::{
        DeviceAccessRole, DeviceResponse, ScheduleRule, ShareRole, SharedUser,
        generate_wifi_config_code,
    },
};

#[derive(Debug, Deserialize)]
pub struct CreateDeviceRequest {
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchDeviceRequest {
    pub name: Option<String>,
    pub alarmed: Option<bool>,
    pub clear_override: Option<bool>,
    pub override_alarmed: Option<bool>,
    pub override_until: Option<String>,
    pub schedule_rules: Option<Vec<ScheduleRule>>,
    pub timezone_offset_minutes: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct AddShareRequest {
    pub email: String,
    #[serde(default = "default_share_role")]
    pub role: ShareRole,
}

#[derive(Debug, Deserialize)]
pub struct UpdateShareRoleRequest {
    pub role: ShareRole,
}

fn default_share_role() -> ShareRole {
    ShareRole::Viewer
}

fn generate_claim_code() -> String {
    let n: u32 = rand::thread_rng().gen_range(0..1_000_000);
    format!("{n:06}")
}

pub async fn list_devices(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<DeviceResponse>>, AppError> {
    let docs = state.db.get_devices_for_user(&user.id).await?;
    let now = Utc::now();

    // Look up owner info for devices shared with the current user
    let foreign_owner_ids: Vec<String> = docs
        .iter()
        .filter(|d| d.owner_id != user.id)
        .map(|d| d.owner_id.clone())
        .collect();
    let owners_map = state.db.find_users_by_ids(&foreign_owner_ids).await?;

    let mut responses = Vec::with_capacity(docs.len());
    for doc in docs {
        let Some(role) = doc.role_for_user(&user.id) else {
            continue;
        };
        let online = state.hub.is_connected(&doc.device_id).await;
        let owner_info = if role.is_owner() {
            Some((user.email.clone(), user.name.clone()))
        } else {
            owners_map.get(&doc.owner_id).cloned()
        };
        responses.push(DeviceResponse::from_doc(doc, role, online, now, owner_info));
    }

    Ok(Json(responses))
}

pub async fn create_device(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CreateDeviceRequest>,
) -> Result<impl IntoResponse, AppError> {
    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("New device");

    let claim_code = generate_claim_code();
    let device_object_id = state
        .db
        .create_pending_device(&user.id, &claim_code, name)
        .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "claimCode": claim_code,
            "deviceObjectId": device_object_id.to_hex(),
        })),
    ))
}

pub async fn patch_device(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<PatchDeviceRequest>,
) -> Result<impl IntoResponse, AppError> {
    let Some(device) = state.db.get_device_by_object_id(&id).await? else {
        return Err(AppError::not_found("device not found"));
    };
    let Some(role) = device.role_for_user(&user.id) else {
        return Err(AppError::not_found("device not found"));
    };

    if let Some(ref name) = body.name {
        if !role.is_owner() {
            return Err(AppError::forbidden("Only the device owner can rename this device"));
        }
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::bad_request("Device name cannot be empty"));
        }
        state.db.rename_device(device.id, trimmed).await?;
    } else if let Some(alarmed) = body.alarmed {
        if !role.can_control_alarm() {
            return Err(AppError::forbidden(
                "Viewers cannot change the alarm state of this device",
            ));
        }
        state.db.set_device_alarmed(device.id, alarmed).await?;
    } else if body.clear_override == Some(true) {
        if !role.can_control_alarm() {
            return Err(AppError::forbidden(
                "Viewers cannot modify overrides on this device",
            ));
        }
        state.db.clear_device_override(device.id).await?;
    } else if let (Some(override_alarmed), Some(override_until)) =
        (body.override_alarmed, &body.override_until)
    {
        if !role.can_control_alarm() {
            return Err(AppError::forbidden(
                "Viewers cannot set overrides on this device",
            ));
        }
        DateTime::parse_from_rfc3339(override_until)
            .map_err(|_| AppError::bad_request("overrideUntil must be a valid ISO-8601 timestamp"))?;
        state
            .db
            .set_device_override(device.id, override_alarmed, override_until)
            .await?;
    } else if let Some(ref rules) = body.schedule_rules {
        if !role.is_owner() {
            return Err(AppError::forbidden(
                "Only the device owner can edit the weekly schedule",
            ));
        }
        for rule in rules {
            rule.validate().map_err(AppError::bad_request)?;
        }
        let tz = body.timezone_offset_minutes.unwrap_or(0);
        if !(-840..=840).contains(&tz) {
            return Err(AppError::bad_request("invalid timezoneOffsetMinutes"));
        }
        state.db.set_device_schedule(device.id, rules, tz).await?;
    } else {
        return Err(AppError::bad_request("no recognized fields in request body"));
    }

    if let Ok(Some(updated)) = state.db.get_device_by_object_id(&id).await {
        state.hub.push_state_if_connected(&updated).await;
    }

    Ok(Json(json!({ "ok": true })))
}

pub async fn delete_device(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let Some(device) = state.db.get_device_by_object_id(&id).await? else {
        return Err(AppError::not_found("device not found"));
    };
    let Some(role) = device.role_for_user(&user.id) else {
        return Err(AppError::not_found("device not found"));
    };
    if !role.is_owner() {
        return Err(AppError::forbidden("Only the device owner can remove this device"));
    }

    if let Some(deleted) = state.db.delete_device(device.id).await?
        && !deleted.device_id.is_empty()
    {
        state.hub.disconnect_device(&deleted.device_id).await;
    }

    Ok(Json(json!({ "ok": true })))
}

pub async fn rotate_wifi_code(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let Some(device) = state.db.get_device_by_object_id(&id).await? else {
        return Err(AppError::not_found("device not found"));
    };
    let Some(role) = device.role_for_user(&user.id) else {
        return Err(AppError::not_found("device not found"));
    };
    if !role.is_owner() {
        return Err(AppError::forbidden(
            "Only the device owner can rotate the WiFi verification code",
        ));
    }
    if device.device_id.is_empty() {
        return Err(AppError::bad_request(
            "Device must finish pairing before rotating its WiFi verification code",
        ));
    }

    let new_code = generate_wifi_config_code();
    state
        .hub
        .push_wifi_code_and_wait(&device.device_id, &new_code, Duration::from_secs(5))
        .await
        .map_err(|reason| {
            AppError::conflict(format!(
                "Cannot rotate WiFi code: {reason}. Device must be online so both sides stay in sync."
            ))
        })?;

    state
        .db
        .set_device_wifi_config_code(device.id, &new_code)
        .await?;

    Ok(Json(json!({
        "ok": true,
        "wifiConfigCode": new_code,
    })))
}

// ---- Device Sharing Endpoints ----

pub async fn add_share(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<AddShareRequest>,
) -> Result<impl IntoResponse, AppError> {
    let Some(device) = state.db.get_device_by_object_id(&id).await? else {
        return Err(AppError::not_found("device not found"));
    };
    let Some(role) = device.role_for_user(&user.id) else {
        return Err(AppError::not_found("device not found"));
    };
    if !role.is_owner() {
        return Err(AppError::forbidden("Only the device owner can share this device"));
    }

    let email = body.email.trim().to_lowercase();
    if email.is_empty() || !email.contains('@') {
        return Err(AppError::bad_request("A valid user email is required"));
    }

    let Some(target) = state.db.find_user_by_email(&email).await? else {
        return Err(AppError::not_found("No account found with that email"));
    };

    let target_id = target.id.to_hex();
    if target_id == device.owner_id {
        return Err(AppError::bad_request("You already own this device"));
    }

    let shared_user = SharedUser {
        user_id: target_id,
        email: target.email,
        name: target.name,
        role: body.role,
        added_at: Utc::now().to_rfc3339(),
    };

    let added = state.db.add_shared_user(device.id, &shared_user).await?;
    if !added {
        return Err(AppError::conflict("This device is already shared with that user"));
    }

    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "sharedUser": shared_user }))))
}

pub async fn update_share_role(
    State(state): State<AppState>,
    user: AuthUser,
    Path((id, target_user_id)): Path<(String, String)>,
    Json(body): Json<UpdateShareRoleRequest>,
) -> Result<impl IntoResponse, AppError> {
    let Some(device) = state.db.get_device_by_object_id(&id).await? else {
        return Err(AppError::not_found("device not found"));
    };
    let Some(role) = device.role_for_user(&user.id) else {
        return Err(AppError::not_found("device not found"));
    };
    if !role.is_owner() {
        return Err(AppError::forbidden(
            "Only the device owner can change shared user permissions",
        ));
    }

    let updated = state
        .db
        .update_shared_user_role(device.id, &target_user_id, body.role)
        .await?;
    if !updated {
        return Err(AppError::not_found("shared user not found on this device"));
    }

    Ok(Json(json!({ "ok": true })))
}

pub async fn remove_share(
    State(state): State<AppState>,
    user: AuthUser,
    Path((id, target_user_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let Some(device) = state.db.get_device_by_object_id(&id).await? else {
        return Err(AppError::not_found("device not found"));
    };
    let Some(role) = device.role_for_user(&user.id) else {
        return Err(AppError::not_found("device not found"));
    };
    if !role.is_owner() {
        return Err(AppError::forbidden(
            "Only the device owner can revoke shared access",
        ));
    }

    let removed = state.db.remove_shared_user(device.id, &target_user_id).await?;
    if !removed {
        return Err(AppError::not_found("shared user not found on this device"));
    }

    Ok(Json(json!({ "ok": true })))
}

pub async fn leave_shared_device(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let Some(device) = state.db.get_device_by_object_id(&id).await? else {
        return Err(AppError::not_found("device not found"));
    };
    let Some(role) = device.role_for_user(&user.id) else {
        return Err(AppError::not_found("device not found"));
    };
    if role == DeviceAccessRole::Owner {
        return Err(AppError::bad_request(
            "Owners cannot leave their own device — delete it instead",
        ));
    }

    state.db.remove_shared_user(device.id, &user.id).await?;
    Ok(Json(json!({ "ok": true })))
}
