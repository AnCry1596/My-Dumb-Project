use chrono::{DateTime, Datelike, Duration, Timelike, Utc};
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

// ---- Users ----

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDoc {
    #[serde(rename = "_id")]
    pub id: ObjectId,
    pub email: String,
    pub password_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicUser {
    pub id: String,
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl From<&UserDoc> for PublicUser {
    fn from(user: &UserDoc) -> Self {
        Self {
            id: user.id.to_hex(),
            email: user.email.clone(),
            name: user.name.clone(),
        }
    }
}

// ---- Sharing / Roles ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareRole {
    Viewer,
    Controller,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceAccessRole {
    Owner,
    Controller,
    Viewer,
}

impl DeviceAccessRole {
    pub fn is_owner(self) -> bool {
        matches!(self, Self::Owner)
    }

    pub fn can_control_alarm(self) -> bool {
        matches!(self, Self::Owner | Self::Controller)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedUser {
    pub user_id: String,
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub role: ShareRole,
    pub added_at: String,
}

// ---- Devices ----

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScheduleRule {
    pub day: u8,       // 0=Sun..6=Sat
    pub start: String, // "HH:MM"
    pub end: String,   // "HH:MM"
}

impl ScheduleRule {
    pub fn validate(&self) -> Result<(), String> {
        if self.day > 6 {
            return Err("schedule rule day must be between 0 and 6".to_string());
        }
        parse_hh_mm(&self.start).ok_or_else(|| format!("invalid start time '{}'", self.start))?;
        parse_hh_mm(&self.end).ok_or_else(|| format!("invalid end time '{}'", self.end))?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDoc {
    #[serde(rename = "_id")]
    pub id: ObjectId,
    pub device_id: String,
    pub owner_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub created_at: String,
    pub alarmed: bool,
    #[serde(default)]
    pub timezone_offset_minutes: i32,
    #[serde(default)]
    pub schedule_rules: Vec<ScheduleRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_override_until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_override_alarmed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offline_notified_at: Option<String>,
    #[serde(default)]
    pub shared_with: Vec<SharedUser>,
}

impl DeviceDoc {
    /// Returns the effective role a user has on this device, if any.
    pub fn role_for_user(&self, user_id: &str) -> Option<DeviceAccessRole> {
        if self.owner_id == user_id {
            return Some(DeviceAccessRole::Owner);
        }
        self.shared_with
            .iter()
            .find(|su| su.user_id == user_id)
            .map(|su| match su.role {
                ShareRole::Controller => DeviceAccessRole::Controller,
                ShareRole::Viewer => DeviceAccessRole::Viewer,
            })
    }

    /// Returns deduplicated list of user IDs (owner + all shared users) who should receive notifications.
    pub fn notification_recipient_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut recipients = Vec::with_capacity(1 + self.shared_with.len());
        if seen.insert(self.owner_id.clone()) {
            recipients.push(self.owner_id.clone());
        }
        for su in &self.shared_with {
            if seen.insert(su.user_id.clone()) {
                recipients.push(su.user_id.clone());
            }
        }
        recipients
    }
}

/// Safe API representation of a device sent to authenticated users.
/// Never leaks the per-device secret `token`. Only owners see `claimCode` and `sharedWith`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceResponse {
    #[serde(rename = "_id")]
    pub id: String,
    pub device_id: String,
    pub owner_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_name: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim_code: Option<String>,
    pub created_at: String,
    pub alarmed: bool,
    pub timezone_offset_minutes: i32,
    pub schedule_rules: Vec<ScheduleRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_override_until: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_override_alarmed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<String>,
    pub currently_alarmed: bool,
    pub online: bool,
    pub role: DeviceAccessRole,
    pub shared_with: Vec<SharedUser>,
}

impl DeviceResponse {
    pub fn from_doc(
        doc: DeviceDoc,
        role: DeviceAccessRole,
        online: bool,
        now: DateTime<Utc>,
        owner_info: Option<(String, Option<String>)>,
    ) -> Self {
        let currently_alarmed = compute_alarmed_state(&doc, now);
        let is_owner = role.is_owner();
        let (owner_email, owner_name) = match owner_info {
            Some((email, name)) => (Some(email), name),
            None => (None, None),
        };
        Self {
            id: doc.id.to_hex(),
            device_id: doc.device_id,
            owner_id: doc.owner_id,
            owner_email,
            owner_name,
            name: doc.name,
            claim_code: if is_owner { doc.claim_code } else { None },
            created_at: doc.created_at,
            alarmed: doc.alarmed,
            timezone_offset_minutes: doc.timezone_offset_minutes,
            schedule_rules: doc.schedule_rules,
            temp_override_until: doc.temp_override_until,
            temp_override_alarmed: doc.temp_override_alarmed,
            last_seen_at: doc.last_seen_at,
            currently_alarmed,
            online,
            role,
            shared_with: if is_owner { doc.shared_with } else { Vec::new() },
        }
    }
}

// ---- Logs ----

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogDoc {
    #[serde(rename = "_id")]
    pub id: ObjectId,
    pub time: String,
    pub event: String,
    pub alarm: bool,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoorLogResponse {
    #[serde(rename = "_id")]
    pub id: String,
    pub time: String,
    pub event: String,
    pub alarm: bool,
    pub device_id: String,
    pub device_name: String,
    pub device_role: DeviceAccessRole,
}

// ---- Push Subscriptions ----

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushKeys {
    pub p256dh: String,
    pub auth: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushSubscriptionDoc {
    #[serde(rename = "_id")]
    pub id: ObjectId,
    pub owner_id: String, // kept as `ownerId` for backward compatibility with existing collection docs
    pub endpoint: String,
    pub keys: PushKeys,
}

// ---- Alarm State Calculation ----

fn parse_hh_mm(s: &str) -> Option<u32> {
    let mut parts = s.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || h > 23 || m > 59 {
        return None;
    }
    Some(h * 60 + m)
}

/// Resolves whether a device should currently be alarmed, in priority order:
/// 1. An active one-off override ("disalarm until 6pm") — wins until it expires
/// 2. A matching recurring weekly schedule rule — always disalarms during its window
/// 3. The manual base `alarmed` flag
pub fn compute_alarmed_state(device: &DeviceDoc, now: DateTime<Utc>) -> bool {
    if let Some(ref until_str) = device.temp_override_until
        && let Ok(until_dt) = DateTime::parse_from_rfc3339(until_str)
        && until_dt.with_timezone(&Utc) > now
    {
        return device.temp_override_alarmed.unwrap_or(device.alarmed);
    }

    let local = now + Duration::minutes(device.timezone_offset_minutes as i64);
    let day = local.weekday().num_days_from_sunday() as u8;
    let minutes_now = local.hour() * 60 + local.minute();

    for rule in &device.schedule_rules {
        if rule.day != day {
            continue;
        }
        let Some(start_min) = parse_hh_mm(&rule.start) else {
            continue;
        };
        let Some(end_min) = parse_hh_mm(&rule.end) else {
            continue;
        };
        if minutes_now >= start_min && minutes_now < end_min {
            return false;
        }
    }

    device.alarmed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_device() -> DeviceDoc {
        DeviceDoc {
            id: ObjectId::new(),
            device_id: "esp32-test".to_string(),
            owner_id: "owner-1".to_string(),
            name: "Front Door".to_string(),
            claim_code: None,
            token: Some("secret".to_string()),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            alarmed: true,
            timezone_offset_minutes: 420, // UTC+7
            schedule_rules: vec![ScheduleRule {
                day: 1, // Monday
                start: "09:00".to_string(),
                end: "17:00".to_string(),
            }],
            temp_override_until: None,
            temp_override_alarmed: None,
            last_seen_at: None,
            offline_notified_at: None,
            shared_with: vec![
                SharedUser {
                    user_id: "ctrl-1".to_string(),
                    email: "ctrl@example.com".to_string(),
                    name: Some("Controller".to_string()),
                    role: ShareRole::Controller,
                    added_at: "2026-01-01T00:00:00Z".to_string(),
                },
                SharedUser {
                    user_id: "view-1".to_string(),
                    email: "view@example.com".to_string(),
                    name: None,
                    role: ShareRole::Viewer,
                    added_at: "2026-01-01T00:00:00Z".to_string(),
                },
            ],
        }
    }

    #[test]
    fn schedule_disalarms_during_local_window() {
        let dev = sample_device();
        // 2026-12-07 is Monday. 03:00 UTC + 7h = 10:00 local Monday (inside 09:00-17:00)
        let inside = DateTime::parse_from_rfc3339("2026-12-07T03:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(!compute_alarmed_state(&dev, inside));

        // 11:00 UTC + 7h = 18:00 local Monday (outside 09:00-17:00)
        let outside = DateTime::parse_from_rfc3339("2026-12-07T11:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(compute_alarmed_state(&dev, outside));
    }

    #[test]
    fn override_beats_schedule_until_expiry() {
        let mut dev = sample_device();
        dev.temp_override_until = Some("2026-12-07T04:00:00Z".to_string());
        dev.temp_override_alarmed = Some(true);

        // Even during Monday 09:00-17:00 local, active override (alarmed=true) wins
        let during_override = DateTime::parse_from_rfc3339("2026-12-07T03:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(compute_alarmed_state(&dev, during_override));

        // After override expires, falls back to schedule (still Monday 11:30 local -> disalarmed)
        let after_override = DateTime::parse_from_rfc3339("2026-12-07T04:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(!compute_alarmed_state(&dev, after_override));
    }

    #[test]
    fn roles_and_recipients() {
        let dev = sample_device();
        assert_eq!(dev.role_for_user("owner-1"), Some(DeviceAccessRole::Owner));
        assert_eq!(
            dev.role_for_user("ctrl-1"),
            Some(DeviceAccessRole::Controller)
        );
        assert_eq!(dev.role_for_user("view-1"), Some(DeviceAccessRole::Viewer));
        assert_eq!(dev.role_for_user("stranger"), None);

        assert!(DeviceAccessRole::Owner.can_control_alarm());
        assert!(DeviceAccessRole::Controller.can_control_alarm());
        assert!(!DeviceAccessRole::Viewer.can_control_alarm());

        let recipients = dev.notification_recipient_ids();
        assert_eq!(recipients, vec!["owner-1", "ctrl-1", "view-1"]);
    }

    #[test]
    fn device_response_redacts_owner_only_fields_for_shared_users() {
        let mut dev = sample_device();
        dev.claim_code = Some("123456".to_string());
        let now = Utc::now();

        let owner_view = DeviceResponse::from_doc(
            dev.clone(),
            DeviceAccessRole::Owner,
            true,
            now,
            Some(("owner@example.com".to_string(), None)),
        );
        assert_eq!(owner_view.claim_code.as_deref(), Some("123456"));
        assert_eq!(owner_view.shared_with.len(), 2);

        let shared_view = DeviceResponse::from_doc(
            dev,
            DeviceAccessRole::Controller,
            true,
            now,
            Some(("owner@example.com".to_string(), None)),
        );
        assert_eq!(shared_view.claim_code, None);
        assert!(shared_view.shared_with.is_empty());
        assert_eq!(shared_view.owner_email.as_deref(), Some("owner@example.com"));
        // Verify serialized JSON never contains device secret token
        let serialized = serde_json::to_string(&shared_view).unwrap();
        assert!(!serialized.contains("secret"));
    }
}
