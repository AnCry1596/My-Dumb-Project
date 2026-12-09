use axum::http::Uri;
use base64::{Engine as _, engine::general_purpose};
use serde_json::json;
use std::{sync::Arc, time::Duration};
use web_push_native::{
    Auth, WebPushBuilder, jwt_simple::algorithms::ES256KeyPair, p256::PublicKey,
};

use crate::{
    config::Config,
    db::Db,
    models::{DeviceDoc, PushSubscriptionDoc},
};

const RETRY_DELAYS_MS: [u64; 2] = [500, 2000];

struct VapidConfig {
    key_pair: ES256KeyPair,
    subject: String,
}

#[derive(Clone)]
pub struct PushService {
    vapid: Option<Arc<VapidConfig>>,
    client: reqwest::Client,
}

impl PushService {
    pub fn from_config(config: &Config) -> Self {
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
                        tracing::info!("Web Push notifications enabled");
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
                tracing::info!("VAPID keys not configured — Web Push notifications disabled");
                None
            }
        };

        Self { vapid, client }
    }

    /// Sends a Web Push notification to the device's Owner and all Shared users.
    pub async fn notify_device_users(&self, db: &Db, device: &DeviceDoc, title: &str, body: &str) {
        let Some(ref vapid) = self.vapid else {
            return;
        };

        let recipients = device.notification_recipient_ids();
        let subs = match db.get_push_subscriptions_for_users(&recipients).await {
            Ok(s) => s,
            Err(err) => {
                tracing::error!(error = %err, "Failed to load push subscriptions");
                return;
            }
        };

        if subs.is_empty() {
            return;
        }

        let payload = json!({ "title": title, "body": body }).to_string();
        let tasks = subs.into_iter().map(|sub| {
            let client = self.client.clone();
            let vapid = vapid.clone();
            let db = db.clone();
            let payload = payload.clone();
            async move {
                send_with_retry(&client, &vapid, &db, &sub, &payload).await;
            }
        });

        futures_util::future::join_all(tasks).await;
    }
}

async fn send_with_retry(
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
                    // Subscription expired or revoked by the browser — remove it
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
