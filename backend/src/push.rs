use axum::http::Uri;
use base64::{Engine as _, engine::general_purpose};
use chrono::Utc;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::RwLock;
use web_push_native::{
    Auth, WebPushBuilder, jwt_simple::algorithms::ES256KeyPair, p256::PublicKey,
};

use crate::{
    config::{ApnsEnvConfig, Config, FcmEnvConfig},
    db::Db,
    models::{
        DeviceDoc, MobilePlatform, MobilePushTokenDoc, NotificationKind, PushSubscriptionDoc,
        UserNotificationPayload,
    },
    user_ws::UserPushHub,
};

const RETRY_DELAYS_MS: [u64; 2] = [500, 2000];

struct VapidConfig {
    key_pair: ES256KeyPair,
    subject: String,
}

struct CachedToken {
    value: String,
    expires_at: Instant,
}

struct ApnsClient {
    key_id: String,
    team_id: String,
    bundle_id: String,
    encoding_key: EncodingKey,
    default_sandbox: bool,
    cached_jwt: RwLock<Option<CachedToken>>,
}

struct FcmClient {
    project_id: String,
    client_email: String,
    encoding_key: EncodingKey,
    cached_access_token: RwLock<Option<CachedToken>>,
}

#[derive(Clone)]
pub struct PushService {
    vapid: Option<Arc<VapidConfig>>,
    apns: Option<Arc<ApnsClient>>,
    fcm: Option<Arc<FcmClient>>,
    user_hub: UserPushHub,
    client: reqwest::Client,
}

impl PushService {
    pub fn from_config(config: &Config, user_hub: UserPushHub) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let vapid = match (
            config.vapid_public_key.as_deref(),
            config.vapid_private_key.as_deref(),
            config.vapid_subject.as_deref(),
        ) {
            (Some(_pub_key), Some(priv_key), Some(subject)) => {
                match decode_base64_flexible(priv_key)
                    .and_then(|bytes| ES256KeyPair::from_bytes(&bytes).map_err(|e| e.to_string()))
                {
                    Ok(key_pair) => {
                        tracing::info!("Web Push (VAPID) notifications enabled");
                        Some(Arc::new(VapidConfig {
                            key_pair,
                            subject: subject.to_string(),
                        }))
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Invalid VAPID_PRIVATE_KEY — Web Push disabled");
                        None
                    }
                }
            }
            _ => {
                tracing::info!("VAPID keys not configured — browser Web Push disabled");
                None
            }
        };

        let apns = config.apns.as_ref().and_then(init_apns_client);
        let fcm = config.fcm.as_ref().and_then(init_fcm_client);

        Self {
            vapid,
            apns,
            fcm,
            user_hub,
            client,
        }
    }

    /// Sends a notification to the device's Owner and all Shared users across:
    /// 1. Live mobile/web WebSockets (/ws/user)
    /// 2. Browser Web Push (VAPID)
    /// 3. Native APNs & FCM tokens (when configured)
    pub async fn notify_device_users(
        &self,
        db: &Db,
        device: &DeviceDoc,
        kind: NotificationKind,
        title: &str,
        body: &str,
    ) {
        let recipients = device.notification_recipient_ids();
        let payload = UserNotificationPayload {
            id: ObjectId::new().to_hex(),
            kind,
            title: title.to_string(),
            body: body.to_string(),
            device_id: if device.device_id.is_empty() {
                None
            } else {
                Some(device.device_id.clone())
            },
            device_name: Some(device.name.clone()),
            time: Utc::now().to_rfc3339(),
        };

        self.dispatch_to_users(db, &recipients, &payload).await;
    }

    /// Sends a security/configuration notification to the device's Owner only.
    pub async fn notify_device_owner(
        &self,
        db: &Db,
        device: &DeviceDoc,
        kind: NotificationKind,
        title: &str,
        body: &str,
    ) {
        let recipients = vec![device.owner_id.clone()];
        let payload = UserNotificationPayload {
            id: ObjectId::new().to_hex(),
            kind,
            title: title.to_string(),
            body: body.to_string(),
            device_id: if device.device_id.is_empty() {
                None
            } else {
                Some(device.device_id.clone())
            },
            device_name: Some(device.name.clone()),
            time: Utc::now().to_rfc3339(),
        };

        self.dispatch_to_users(db, &recipients, &payload).await;
    }

    /// Sends a test notification to a single user across all active channels.
    /// Returns the number of live `/ws/user` sockets that received the event.
    pub async fn notify_user_test(&self, db: &Db, user_id: &str) -> usize {
        let recipients = vec![user_id.to_string()];
        let payload = UserNotificationPayload {
            id: ObjectId::new().to_hex(),
            kind: NotificationKind::Test,
            title: "SmartDoor test notification".to_string(),
            body: "Push alerts are working on this device.".to_string(),
            device_id: None,
            device_name: None,
            time: Utc::now().to_rfc3339(),
        };

        self.dispatch_to_users(db, &recipients, &payload).await
    }

    async fn dispatch_to_users(
        &self,
        db: &Db,
        recipients: &[String],
        payload: &UserNotificationPayload,
    ) -> usize {
        // 1. Live WebSocket push (/ws/user) — works out of the box for Android & iOS apps
        let ws_delivered = self.user_hub.broadcast(recipients, payload).await;

        // 2. Web Push (VAPID)
        let web_push_fut = async {
            let Some(ref vapid) = self.vapid else {
                return;
            };
            let subs = match db.get_push_subscriptions_for_users(recipients).await {
                Ok(s) => s,
                Err(err) => {
                    tracing::error!(error = %err, "Failed to load web push subscriptions");
                    return;
                }
            };
            if subs.is_empty() {
                return;
            }
            let body_json = json!({
                "title": payload.title,
                "body": payload.body,
            })
            .to_string();
            let tasks = subs.into_iter().map(|sub| {
                let client = self.client.clone();
                let vapid = Arc::clone(vapid);
                let db = db.clone();
                let body_json = body_json.clone();
                async move {
                    send_web_push_with_retry(&client, &vapid, &db, &sub, &body_json).await;
                }
            });
            futures_util::future::join_all(tasks).await;
        };

        // 3. Native mobile push (APNs + FCM) if configured
        let mobile_push_fut = async {
            if self.apns.is_none() && self.fcm.is_none() {
                return;
            }
            let tokens = match db.get_mobile_push_tokens_for_users(recipients).await {
                Ok(t) => t,
                Err(err) => {
                    tracing::error!(error = %err, "Failed to load mobile push tokens");
                    return;
                }
            };
            if tokens.is_empty() {
                return;
            }
            let tasks = tokens.into_iter().map(|tok| {
                let client = self.client.clone();
                let apns = self.apns.clone();
                let fcm = self.fcm.clone();
                let db = db.clone();
                let payload = payload.clone();
                async move {
                    match tok.platform {
                        MobilePlatform::Ios => {
                            if let Some(apns) = apns {
                                send_apns(&client, &apns, &db, &tok, &payload).await;
                            }
                        }
                        MobilePlatform::Android => {
                            if let Some(fcm) = fcm {
                                send_fcm(&client, &fcm, &db, &tok, &payload).await;
                            }
                        }
                    }
                }
            });
            futures_util::future::join_all(tasks).await;
        };

        tokio::join!(web_push_fut, mobile_push_fut);
        ws_delivered
    }
}

fn init_apns_client(cfg: &ApnsEnvConfig) -> Option<Arc<ApnsClient>> {
    match EncodingKey::from_ec_pem(cfg.private_key_pem.as_bytes()) {
        Ok(encoding_key) => {
            tracing::info!(bundle_id = %cfg.bundle_id, sandbox = cfg.sandbox, "APNs push enabled");
            Some(Arc::new(ApnsClient {
                key_id: cfg.key_id.clone(),
                team_id: cfg.team_id.clone(),
                bundle_id: cfg.bundle_id.clone(),
                encoding_key,
                default_sandbox: cfg.sandbox,
                cached_jwt: RwLock::new(None),
            }))
        }
        Err(err) => {
            tracing::warn!(error = %err, "Invalid APNs private key — APNs push disabled");
            None
        }
    }
}

fn init_fcm_client(cfg: &FcmEnvConfig) -> Option<Arc<FcmClient>> {
    match EncodingKey::from_rsa_pem(cfg.private_key_pem.as_bytes()) {
        Ok(encoding_key) => {
            tracing::info!(project_id = %cfg.project_id, "FCM v1 push enabled");
            Some(Arc::new(FcmClient {
                project_id: cfg.project_id.clone(),
                client_email: cfg.client_email.clone(),
                encoding_key,
                cached_access_token: RwLock::new(None),
            }))
        }
        Err(err) => {
            tracing::warn!(error = %err, "Invalid FCM private key — FCM push disabled");
            None
        }
    }
}

// ---- APNs HTTP/2 Sender ----

#[derive(Serialize)]
struct ApnsJwtClaims<'a> {
    iss: &'a str,
    iat: i64,
}

impl ApnsClient {
    async fn provider_jwt(&self) -> Result<String, String> {
        {
            let guard = self.cached_jwt.read().await;
            if let Some(ref cached) = *guard
                && Instant::now() < cached.expires_at
            {
                return Ok(cached.value.clone());
            }
        }

        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.key_id.clone());
        let claims = ApnsJwtClaims {
            iss: &self.team_id,
            iat: Utc::now().timestamp(),
        };
        let token = encode(&header, &claims, &self.encoding_key)
            .map_err(|e| format!("APNs JWT sign failed: {e}"))?;

        let mut guard = self.cached_jwt.write().await;
        *guard = Some(CachedToken {
            value: token.clone(),
            // Apple allows provider tokens up to 60 minutes; refresh after 50 minutes
            expires_at: Instant::now() + Duration::from_secs(50 * 60),
        });
        Ok(token)
    }
}

async fn send_apns(
    client: &reqwest::Client,
    apns: &ApnsClient,
    db: &Db,
    tok: &MobilePushTokenDoc,
    payload: &UserNotificationPayload,
) {
    let jwt = match apns.provider_jwt().await {
        Ok(j) => j,
        Err(err) => {
            tracing::error!(error = %err, "Failed to generate APNs JWT");
            return;
        }
    };

    let host = if tok.sandbox || apns.default_sandbox {
        "api.sandbox.push.apple.com"
    } else {
        "api.push.apple.com"
    };
    let url = format!("https://{host}/3/device/{}", tok.token);
    let body = json!({
        "aps": {
            "alert": {
                "title": payload.title,
                "body": payload.body,
            },
            "sound": "default",
            "interruption-level": if matches!(payload.kind, NotificationKind::Alarm | NotificationKind::Security) { "time-sensitive" } else { "active" },
        },
        "kind": payload.kind,
        "deviceId": payload.device_id,
        "deviceName": payload.device_name,
    });

    match client
        .post(&url)
        .header("authorization", format!("bearer {jwt}"))
        .header("apns-topic", &apns.bundle_id)
        .header("apns-push-type", "alert")
        .header("apns-priority", "10")
        .json(&body)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {}
        Ok(resp) => {
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            if status == 410 || text.contains("BadDeviceToken") || text.contains("Unregistered") {
                let _ = db.remove_mobile_push_token_by_value(&tok.token).await;
            } else {
                tracing::warn!(status, body = %text, "APNs delivery rejected");
            }
        }
        Err(err) => {
            tracing::error!(error = %err, "APNs request error");
        }
    }
}

// ---- FCM HTTP v1 Sender ----

#[derive(Serialize)]
struct FcmOAuthClaims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

#[derive(Deserialize)]
struct GoogleOAuthResponse {
    access_token: String,
    expires_in: Option<u64>,
}

impl FcmClient {
    async fn access_token(&self, client: &reqwest::Client) -> Result<String, String> {
        {
            let guard = self.cached_access_token.read().await;
            if let Some(ref cached) = *guard
                && Instant::now() < cached.expires_at
            {
                return Ok(cached.value.clone());
            }
        }

        let now = Utc::now().timestamp();
        let claims = FcmOAuthClaims {
            iss: &self.client_email,
            scope: "https://www.googleapis.com/auth/firebase.messaging",
            aud: "https://oauth2.googleapis.com/token",
            iat: now,
            exp: now + 3600,
        };
        let assertion = encode(&Header::new(Algorithm::RS256), &claims, &self.encoding_key)
            .map_err(|e| format!("FCM OAuth JWT sign failed: {e}"))?;

        let resp = client
            .post("https://oauth2.googleapis.com/token")
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("FCM OAuth HTTP error: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("FCM OAuth rejected ({status}): {text}"));
        }

        let oauth: GoogleOAuthResponse = resp
            .json()
            .await
            .map_err(|e| format!("FCM OAuth JSON decode error: {e}"))?;
        let ttl = oauth.expires_in.unwrap_or(3600).saturating_sub(120).max(60);

        let mut guard = self.cached_access_token.write().await;
        *guard = Some(CachedToken {
            value: oauth.access_token.clone(),
            expires_at: Instant::now() + Duration::from_secs(ttl),
        });
        Ok(oauth.access_token)
    }
}

async fn send_fcm(
    client: &reqwest::Client,
    fcm: &FcmClient,
    db: &Db,
    tok: &MobilePushTokenDoc,
    payload: &UserNotificationPayload,
) {
    let access_token = match fcm.access_token(client).await {
        Ok(t) => t,
        Err(err) => {
            tracing::error!(error = %err, "Failed to obtain FCM access token");
            return;
        }
    };

    let url = format!(
        "https://fcm.googleapis.com/v1/projects/{}/messages:send",
        fcm.project_id
    );
    let channel_id = if matches!(payload.kind, NotificationKind::Alarm | NotificationKind::Security) {
        "smartdoor_alarms"
    } else {
        "smartdoor_status"
    };
    let body = json!({
        "message": {
            "token": tok.token,
            "notification": {
                "title": payload.title,
                "body": payload.body,
            },
            "android": {
                "priority": "high",
                "notification": {
                    "channel_id": channel_id,
                }
            },
            "data": {
                "kind": serde_json::to_string(&payload.kind).unwrap_or_default().trim_matches('"'),
                "deviceId": payload.device_id.clone().unwrap_or_default(),
                "deviceName": payload.device_name.clone().unwrap_or_default(),
            }
        }
    });

    match client
        .post(&url)
        .bearer_auth(&access_token)
        .json(&body)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {}
        Ok(resp) => {
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            if status == 404 || text.contains("UNREGISTERED") {
                let _ = db.remove_mobile_push_token_by_value(&tok.token).await;
            } else {
                tracing::warn!(status, body = %text, "FCM delivery rejected");
            }
        }
        Err(err) => {
            tracing::error!(error = %err, "FCM request error");
        }
    }
}

// ---- Browser Web Push (VAPID) Sender ----

async fn send_web_push_with_retry(
    client: &reqwest::Client,
    vapid: &VapidConfig,
    db: &Db,
    sub: &PushSubscriptionDoc,
    payload: &str,
) {
    let Ok(endpoint_uri) = sub.endpoint.parse::<Uri>() else {
        tracing::warn!(endpoint = %sub.endpoint, "Invalid push endpoint URI");
        return;
    };
    let Ok(p256dh_bytes) = decode_base64_flexible(&sub.keys.p256dh) else {
        tracing::warn!(endpoint = %sub.endpoint, "Invalid push p256dh key");
        return;
    };
    let Ok(pub_key) = PublicKey::from_sec1_bytes(&p256dh_bytes) else {
        tracing::warn!(endpoint = %sub.endpoint, "Invalid push SEC1 public key");
        return;
    };
    let Ok(auth_bytes) = decode_base64_flexible(&sub.keys.auth) else {
        tracing::warn!(endpoint = %sub.endpoint, "Invalid push auth secret");
        return;
    };
    if auth_bytes.len() != 16 {
        tracing::warn!(endpoint = %sub.endpoint, len = auth_bytes.len(), "Invalid push auth length");
        return;
    }
    let auth = Auth::clone_from_slice(&auth_bytes);

    for attempt in 0..=RETRY_DELAYS_MS.len() {
        let http_req = match WebPushBuilder::new(endpoint_uri.clone(), pub_key, auth)
            .with_vapid(&vapid.key_pair, &vapid.subject)
            .build(payload.as_bytes())
        {
            Ok(req) => req,
            Err(err) => {
                tracing::error!(error = ?err, "Failed to build web push payload");
                return;
            }
        };

        let mut req_builder = client.request(
            http_req.method().clone(),
            http_req.uri().to_string(),
        );
        for (name, value) in http_req.headers() {
            req_builder = req_builder.header(name, value);
        }
        req_builder = req_builder.body(http_req.into_body());

        match req_builder.send().await {
            Ok(resp) if resp.status().is_success() => return,
            Ok(resp) => {
                let status = resp.status().as_u16();
                if status == 404 || status == 410 {
                    let _ = db.remove_push_subscription_by_endpoint(&sub.endpoint).await;
                    return;
                }
                if status < 500 {
                    tracing::warn!(status, endpoint = %sub.endpoint, "Push rejected by service");
                    return;
                }
                let Some(&delay_ms) = RETRY_DELAYS_MS.get(attempt) else {
                    tracing::error!(status, endpoint = %sub.endpoint, "Push failed after retries");
                    return;
                };
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            Err(err) => {
                let Some(&delay_ms) = RETRY_DELAYS_MS.get(attempt) else {
                    tracing::error!(error = %err, endpoint = %sub.endpoint, "Push network error after retries");
                    return;
                };
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
        }
    }
}

fn decode_base64_flexible(input: &str) -> Result<Vec<u8>, String> {
    let trimmed = input.trim().trim_end_matches('=');
    general_purpose::URL_SAFE_NO_PAD
        .decode(trimmed)
        .or_else(|_| general_purpose::STANDARD_NO_PAD.decode(trimmed))
        .map_err(|e| format!("base64 decode error: {e}"))
}
