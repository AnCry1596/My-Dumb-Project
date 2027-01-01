use chrono::Utc;
use futures_util::TryStreamExt;
use mongodb::{
    Client, Collection, Database, IndexModel,
    bson::{Document, doc, oid::ObjectId, to_bson},
    options::FindOptions,
};
use std::collections::HashMap;

use crate::{
    error::AppError,
    models::{
        DeviceAccessRole, DeviceDoc, DoorLogResponse, LogDoc, MobilePlatform, MobilePushTokenDoc,
        PushKeys, PushSubscriptionDoc, ScheduleRule, ShareRole, SharedUser, UserDoc,
        generate_wifi_config_code,
    },
};

#[derive(Clone)]
pub struct Db {
    db: Database,
}

impl Db {
    pub async fn connect(uri: &str, db_name: &str) -> Result<Self, mongodb::error::Error> {
        let client = Client::with_uri_str(uri).await?;
        let db = client.database(db_name);
        // Ping once at startup so misconfigured MONGODB_URI fails fast
        db.run_command(doc! { "ping": 1 }).await?;
        let repo = Self { db };
        repo.ensure_indexes().await;
        Ok(repo)
    }

    async fn ensure_indexes(&self) {
        let index_tasks: Vec<(&str, Document)> = vec![
            ("users", doc! { "email": 1 }),
            ("devices", doc! { "ownerId": 1 }),
            ("devices", doc! { "sharedWith.userId": 1 }),
            ("devices", doc! { "deviceId": 1 }),
            ("devices", doc! { "claimCode": 1 }),
            ("logs", doc! { "deviceId": 1, "time": -1 }),
            ("pushSubscriptions", doc! { "ownerId": 1 }),
            ("pushSubscriptions", doc! { "endpoint": 1 }),
            ("mobilePushTokens", doc! { "userId": 1 }),
            ("mobilePushTokens", doc! { "token": 1 }),
        ];

        for (coll_name, keys) in index_tasks {
            let model = IndexModel::builder().keys(keys).build();
            if let Err(err) = self
                .db
                .collection::<Document>(coll_name)
                .create_index(model)
                .await
            {
                tracing::warn!(collection = coll_name, error = %err, "Failed to ensure index");
            }
        }
    }

    fn users(&self) -> Collection<UserDoc> {
        self.db.collection("users")
    }

    fn devices(&self) -> Collection<DeviceDoc> {
        self.db.collection("devices")
    }

    fn logs(&self) -> Collection<LogDoc> {
        self.db.collection("logs")
    }

    fn push_subscriptions(&self) -> Collection<PushSubscriptionDoc> {
        self.db.collection("pushSubscriptions")
    }

    fn mobile_push_tokens(&self) -> Collection<MobilePushTokenDoc> {
        self.db.collection("mobilePushTokens")
    }

    // ---- Users ----

    pub async fn find_user_by_email(&self, email: &str) -> Result<Option<UserDoc>, AppError> {
        Ok(self
            .users()
            .find_one(doc! { "email": email.trim().to_lowercase() })
            .await?)
    }

    pub async fn find_user_by_id(&self, id_hex: &str) -> Result<Option<UserDoc>, AppError> {
        let Ok(oid) = ObjectId::parse_str(id_hex) else {
            return Ok(None);
        };
        Ok(self.users().find_one(doc! { "_id": oid }).await?)
    }

    pub async fn find_users_by_ids(
        &self,
        id_hexes: &[String],
    ) -> Result<HashMap<String, (String, Option<String>)>, AppError> {
        let oids: Vec<ObjectId> = id_hexes
            .iter()
            .filter_map(|s| ObjectId::parse_str(s).ok())
            .collect();
        if oids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut cursor = self
            .users()
            .find(doc! { "_id": { "$in": oids } })
            .await?;
        let mut map = HashMap::new();
        while let Some(user) = cursor.try_next().await? {
            map.insert(user.id.to_hex(), (user.email, user.name));
        }
        Ok(map)
    }

    pub async fn create_user(
        &self,
        email: &str,
        password_hash: String,
        name: Option<String>,
    ) -> Result<UserDoc, AppError> {
        let user = UserDoc {
            id: ObjectId::new(),
            email: email.trim().to_lowercase(),
            password_hash,
            name: name.and_then(|n| {
                let t = n.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            }),
        };
        self.users().insert_one(&user).await?;
        Ok(user)
    }

    // ---- Devices ----

    pub async fn get_devices_for_user(&self, user_id: &str) -> Result<Vec<DeviceDoc>, AppError> {
        let filter = doc! {
            "$or": [
                { "ownerId": user_id },
                { "sharedWith.userId": user_id },
            ]
        };
        let options = FindOptions::builder()
            .sort(doc! { "createdAt": -1 })
            .build();
        let cursor = self.devices().find(filter).with_options(options).await?;
        Ok(cursor.try_collect().await?)
    }

    pub async fn get_device_by_object_id(&self, id_hex: &str) -> Result<Option<DeviceDoc>, AppError> {
        let Ok(oid) = ObjectId::parse_str(id_hex) else {
            return Ok(None);
        };
        Ok(self.devices().find_one(doc! { "_id": oid }).await?)
    }

    pub async fn get_device_by_device_id(&self, device_id: &str) -> Result<Option<DeviceDoc>, AppError> {
        if device_id.is_empty() {
            return Ok(None);
        }
        Ok(self
            .devices()
            .find_one(doc! { "deviceId": device_id })
            .await?)
    }

    pub async fn get_devices_by_device_ids(
        &self,
        device_ids: &[String],
    ) -> Result<Vec<DeviceDoc>, AppError> {
        if device_ids.is_empty() {
            return Ok(Vec::new());
        }
        let cursor = self
            .devices()
            .find(doc! { "deviceId": { "$in": device_ids } })
            .await?;
        Ok(cursor.try_collect().await?)
    }

    pub async fn verify_device_token(
        &self,
        device_id: &str,
        token: &str,
    ) -> Result<Option<DeviceDoc>, AppError> {
        if device_id.is_empty() || token.is_empty() {
            return Ok(None);
        }
        let Some(device) = self.get_device_by_device_id(device_id).await? else {
            return Ok(None);
        };
        let Some(ref stored) = device.token else {
            return Ok(None);
        };
        if constant_time_eq(stored.as_bytes(), token.as_bytes()) {
            Ok(Some(device))
        } else {
            Ok(None)
        }
    }

    pub async fn create_pending_device(
        &self,
        owner_id: &str,
        claim_code: &str,
        name: &str,
    ) -> Result<ObjectId, AppError> {
        let id = ObjectId::new();
        let doc = DeviceDoc {
            id,
            device_id: String::new(),
            owner_id: owner_id.to_string(),
            name: name.to_string(),
            claim_code: Some(claim_code.to_string()),
            wifi_config_code: None,
            token: None,
            created_at: Utc::now().to_rfc3339(),
            alarmed: true,
            timezone_offset_minutes: 0,
            schedule_rules: Vec::new(),
            temp_override_until: None,
            temp_override_alarmed: None,
            last_seen_at: None,
            offline_notified_at: None,
            shared_with: Vec::new(),
        };
        self.devices().insert_one(&doc).await?;
        Ok(id)
    }

    /// Claims a pending device row with the chip's deviceId and generated secret token.
    /// Removes any stale device doc that previously held this same physical `deviceId`.
    pub async fn claim_pending_device(
        &self,
        device_id: &str,
        claim_code: &str,
        token: &str,
    ) -> Result<Option<DeviceDoc>, AppError> {
        let Some(mut pending) = self
            .devices()
            .find_one(doc! { "claimCode": claim_code, "deviceId": "" })
            .await?
        else {
            return Ok(None);
        };

        // Remove any previous doc for the same physical ESP32 chip so deviceId stays unique
        self.devices()
            .delete_many(doc! { "deviceId": device_id, "_id": { "$ne": pending.id } })
            .await?;

        let now = Utc::now().to_rfc3339();
        let wifi_config_code = generate_wifi_config_code();
        self.devices()
            .update_one(
                doc! { "_id": pending.id },
                doc! {
                    "$set": {
                        "deviceId": device_id,
                        "token": token,
                        "wifiConfigCode": &wifi_config_code,
                        "lastSeenAt": &now,
                    },
                    "$unset": {
                        "claimCode": "",
                        "offlineNotifiedAt": "",
                    }
                },
            )
            .await?;

        pending.device_id = device_id.to_string();
        pending.token = Some(token.to_string());
        pending.wifi_config_code = Some(wifi_config_code);
        pending.claim_code = None;
        pending.last_seen_at = Some(now);
        pending.offline_notified_at = None;

        Ok(Some(pending))
    }

    /// Ensures a paired device has a stored WiFi verification code (lazily backfilling
    /// devices paired before this field existed).
    pub async fn ensure_wifi_config_code(&self, device: &mut DeviceDoc) -> Result<String, AppError> {
        if let Some(ref code) = device.wifi_config_code
            && !code.trim().is_empty()
        {
            return Ok(code.clone());
        }

        let generated = generate_wifi_config_code();
        self.devices()
            .update_one(
                doc! {
                    "_id": device.id,
                    "$or": [
                        { "wifiConfigCode": { "$exists": false } },
                        { "wifiConfigCode": mongodb::bson::Bson::Null },
                        { "wifiConfigCode": "" },
                    ]
                },
                doc! { "$set": { "wifiConfigCode": &generated } },
            )
            .await?;

        if let Some(fresh) = self.get_device_by_object_id(&device.id.to_hex()).await?
            && let Some(code) = fresh.wifi_config_code
            && !code.trim().is_empty()
        {
            device.wifi_config_code = Some(code.clone());
            return Ok(code);
        }

        device.wifi_config_code = Some(generated.clone());
        Ok(generated)
    }

    pub async fn set_device_wifi_config_code(
        &self,
        object_id: ObjectId,
        code: &str,
    ) -> Result<bool, AppError> {
        let res = self
            .devices()
            .update_one(
                doc! { "_id": object_id },
                doc! { "$set": { "wifiConfigCode": code } },
            )
            .await?;
        Ok(res.matched_count > 0)
    }

    pub async fn mark_device_seen(&self, device_id: &str) -> Result<(), AppError> {
        self.devices()
            .update_one(
                doc! { "deviceId": device_id },
                doc! {
                    "$set": { "lastSeenAt": Utc::now().to_rfc3339() },
                    "$unset": { "offlineNotifiedAt": "" }
                },
            )
            .await?;
        Ok(())
    }

    pub async fn mark_device_offline_notified(&self, device_id: &str) -> Result<(), AppError> {
        self.devices()
            .update_one(
                doc! { "deviceId": device_id },
                doc! { "$set": { "offlineNotifiedAt": Utc::now().to_rfc3339() } },
            )
            .await?;
        Ok(())
    }

    /// Finds paired devices that were previously seen, haven't been notified offline yet,
    /// and are not in the active WebSocket `connected_ids` list.
    pub async fn get_unnotified_disconnected_devices(
        &self,
        connected_ids: &[String],
        cutoff_iso: &str,
    ) -> Result<Vec<DeviceDoc>, AppError> {
        let mut filter = doc! {
            "deviceId": { "$ne": "" },
            "lastSeenAt": { "$exists": true, "$lt": cutoff_iso },
            "offlineNotifiedAt": { "$exists": false },
        };
        if !connected_ids.is_empty() {
            filter.insert(
                "deviceId",
                doc! { "$ne": "", "$nin": connected_ids },
            );
        }
        let cursor = self.devices().find(filter).await?;
        Ok(cursor.try_collect().await?)
    }

    pub async fn rename_device(&self, object_id: ObjectId, name: &str) -> Result<bool, AppError> {
        let res = self
            .devices()
            .update_one(doc! { "_id": object_id }, doc! { "$set": { "name": name } })
            .await?;
        Ok(res.matched_count > 0)
    }

    pub async fn delete_device(&self, object_id: ObjectId) -> Result<Option<DeviceDoc>, AppError> {
        Ok(self
            .devices()
            .find_one_and_delete(doc! { "_id": object_id })
            .await?)
    }

    pub async fn set_device_alarmed(
        &self,
        object_id: ObjectId,
        alarmed: bool,
    ) -> Result<bool, AppError> {
        let res = self
            .devices()
            .update_one(
                doc! { "_id": object_id },
                doc! {
                    "$set": { "alarmed": alarmed },
                    "$unset": { "tempOverrideUntil": "", "tempOverrideAlarmed": "" }
                },
            )
            .await?;
        Ok(res.matched_count > 0)
    }

    pub async fn set_device_override(
        &self,
        object_id: ObjectId,
        alarmed: bool,
        until: &str,
    ) -> Result<bool, AppError> {
        let res = self
            .devices()
            .update_one(
                doc! { "_id": object_id },
                doc! {
                    "$set": {
                        "tempOverrideAlarmed": alarmed,
                        "tempOverrideUntil": until,
                    }
                },
            )
            .await?;
        Ok(res.matched_count > 0)
    }

    pub async fn clear_device_override(&self, object_id: ObjectId) -> Result<bool, AppError> {
        let res = self
            .devices()
            .update_one(
                doc! { "_id": object_id },
                doc! { "$unset": { "tempOverrideUntil": "", "tempOverrideAlarmed": "" } },
            )
            .await?;
        Ok(res.matched_count > 0)
    }

    pub async fn set_device_schedule(
        &self,
        object_id: ObjectId,
        schedule_rules: &[ScheduleRule],
        timezone_offset_minutes: i32,
    ) -> Result<bool, AppError> {
        let rules_bson = to_bson(schedule_rules)
            .map_err(|e| AppError::internal(format!("Failed to serialize schedule rules: {e}")))?;
        let res = self
            .devices()
            .update_one(
                doc! { "_id": object_id },
                doc! {
                    "$set": {
                        "scheduleRules": rules_bson,
                        "timezoneOffsetMinutes": timezone_offset_minutes,
                    }
                },
            )
            .await?;
        Ok(res.matched_count > 0)
    }

    // ---- Device Sharing ----

    pub async fn add_shared_user(
        &self,
        object_id: ObjectId,
        shared_user: &SharedUser,
    ) -> Result<bool, AppError> {
        let user_bson = to_bson(shared_user)
            .map_err(|e| AppError::internal(format!("Failed to serialize shared user: {e}")))?;
        let res = self
            .devices()
            .update_one(
                doc! {
                    "_id": object_id,
                    "sharedWith.userId": { "$ne": &shared_user.user_id }
                },
                doc! { "$push": { "sharedWith": user_bson } },
            )
            .await?;
        Ok(res.modified_count > 0)
    }

    pub async fn update_shared_user_role(
        &self,
        object_id: ObjectId,
        target_user_id: &str,
        role: ShareRole,
    ) -> Result<bool, AppError> {
        let role_bson = to_bson(&role)
            .map_err(|e| AppError::internal(format!("Failed to serialize share role: {e}")))?;
        let res = self
            .devices()
            .update_one(
                doc! {
                    "_id": object_id,
                    "sharedWith.userId": target_user_id,
                },
                doc! { "$set": { "sharedWith.$.role": role_bson } },
            )
            .await?;
        Ok(res.matched_count > 0)
    }

    pub async fn remove_shared_user(
        &self,
        object_id: ObjectId,
        target_user_id: &str,
    ) -> Result<bool, AppError> {
        let res = self
            .devices()
            .update_one(
                doc! { "_id": object_id },
                doc! { "$pull": { "sharedWith": { "userId": target_user_id } } },
            )
            .await?;
        Ok(res.modified_count > 0)
    }

    // ---- Logs ----

    pub async fn get_logs_for_user(
        &self,
        user_id: &str,
        page: u64,
        page_size: u64,
    ) -> Result<(Vec<DoorLogResponse>, u64), AppError> {
        let devices = self.get_devices_for_user(user_id).await?;
        let mut device_meta: HashMap<String, (String, DeviceAccessRole)> = HashMap::new();
        for d in devices {
            if d.device_id.is_empty() {
                continue;
            }
            if let Some(role) = d.role_for_user(user_id) {
                device_meta.insert(d.device_id, (d.name, role));
            }
        }

        if device_meta.is_empty() {
            return Ok((Vec::new(), 0));
        }

        let device_ids: Vec<String> = device_meta.keys().cloned().collect();
        let filter = doc! { "deviceId": { "$in": &device_ids } };

        let total = self.logs().count_documents(filter.clone()).await?;
        let skip = (page.saturating_sub(1)) * page_size;
        let options = FindOptions::builder()
            .sort(doc! { "time": -1 })
            .skip(skip)
            .limit(page_size as i64)
            .build();

        let cursor = self.logs().find(filter).with_options(options).await?;
        let docs: Vec<LogDoc> = cursor.try_collect().await?;

        let logs = docs
            .into_iter()
            .map(|log| {
                let (device_name, device_role) = device_meta
                    .get(&log.device_id)
                    .cloned()
                    .unwrap_or_else(|| (log.device_id.clone(), DeviceAccessRole::Viewer));
                DoorLogResponse {
                    id: log.id.to_hex(),
                    time: log.time,
                    event: log.event,
                    alarm: log.alarm,
                    device_id: log.device_id,
                    device_name,
                    device_role,
                }
            })
            .collect();

        Ok((logs, total))
    }

    pub async fn insert_log(
        &self,
        event: &str,
        alarm: bool,
        device_id: &str,
        time: Option<String>,
    ) -> Result<(), AppError> {
        let log_doc = LogDoc {
            id: ObjectId::new(),
            time: time.unwrap_or_else(|| Utc::now().to_rfc3339()),
            event: event.to_string(),
            alarm,
            device_id: device_id.to_string(),
        };
        self.logs().insert_one(&log_doc).await?;
        Ok(())
    }

    // ---- Push Subscriptions ----

    pub async fn save_push_subscription(
        &self,
        user_id: &str,
        endpoint: &str,
        keys: PushKeys,
    ) -> Result<(), AppError> {
        let keys_bson = to_bson(&keys)
            .map_err(|e| AppError::internal(format!("Failed to serialize push keys: {e}")))?;
        self.push_subscriptions()
            .update_one(
                doc! { "endpoint": endpoint },
                doc! {
                    "$set": {
                        "ownerId": user_id,
                        "endpoint": endpoint,
                        "keys": keys_bson,
                    }
                },
            )
            .upsert(true)
            .await?;
        Ok(())
    }

    pub async fn remove_push_subscription_for_user(
        &self,
        user_id: &str,
        endpoint: &str,
    ) -> Result<(), AppError> {
        self.push_subscriptions()
            .delete_one(doc! { "ownerId": user_id, "endpoint": endpoint })
            .await?;
        Ok(())
    }

    pub async fn remove_push_subscription_by_endpoint(&self, endpoint: &str) -> Result<(), AppError> {
        self.push_subscriptions()
            .delete_one(doc! { "endpoint": endpoint })
            .await?;
        Ok(())
    }

    pub async fn get_push_subscriptions_for_users(
        &self,
        user_ids: &[String],
    ) -> Result<Vec<PushSubscriptionDoc>, AppError> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }
        let cursor = self
            .push_subscriptions()
            .find(doc! { "ownerId": { "$in": user_ids } })
            .await?;
        Ok(cursor.try_collect().await?)
    }

    // ---- Mobile Push Tokens (APNs / FCM) ----

    pub async fn save_mobile_push_token(
        &self,
        user_id: &str,
        platform: MobilePlatform,
        token: &str,
        sandbox: bool,
    ) -> Result<(), AppError> {
        let platform_bson = to_bson(&platform)
            .map_err(|e| AppError::internal(format!("Failed to serialize platform: {e}")))?;
        self.mobile_push_tokens()
            .update_one(
                doc! { "token": token },
                doc! {
                    "$set": {
                        "userId": user_id,
                        "platform": platform_bson,
                        "token": token,
                        "sandbox": sandbox,
                        "updatedAt": Utc::now().to_rfc3339(),
                    }
                },
            )
            .upsert(true)
            .await?;
        Ok(())
    }

    pub async fn remove_mobile_push_token_for_user(
        &self,
        user_id: &str,
        token: &str,
    ) -> Result<(), AppError> {
        self.mobile_push_tokens()
            .delete_one(doc! { "userId": user_id, "token": token })
            .await?;
        Ok(())
    }

    pub async fn remove_mobile_push_token_by_value(&self, token: &str) -> Result<(), AppError> {
        self.mobile_push_tokens()
            .delete_one(doc! { "token": token })
            .await?;
        Ok(())
    }

    pub async fn get_mobile_push_tokens_for_users(
        &self,
        user_ids: &[String],
    ) -> Result<Vec<MobilePushTokenDoc>, AppError> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }
        let cursor = self
            .mobile_push_tokens()
            .find(doc! { "userId": { "$in": user_ids } })
            .await?;
        Ok(cursor.try_collect().await?)
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
