use axum::{
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::IntoResponse,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{RwLock, mpsc, oneshot},
    task::JoinHandle,
};

use crate::{
    AppState,
    db::Db,
    models::{DeviceDoc, NotificationKind, compute_alarmed_state},
    push::PushService,
};

// ---- Wire protocol messages (ESP32 <-> Rust Server) ----

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientWsMessage {
    Claim {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "claimCode")]
        claim_code: String,
        token: String,
    },
    Auth {
        #[serde(rename = "deviceId")]
        device_id: String,
        token: String,
    },
    Event {
        event: String,
        #[serde(default)]
        time: Option<String>,
    },
    WifiCodeAck {
        #[serde(rename = "requestId")]
        request_id: String,
    },
    Ping,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerWsMessage {
    Claimed {
        name: String,
        alarmed: bool,
        #[serde(rename = "wifiConfigCode")]
        wifi_config_code: String,
        #[serde(rename = "serverTime")]
        server_time: String,
    },
    ClaimError {
        error: String,
    },
    State {
        alarmed: bool,
        #[serde(rename = "deviceName", skip_serializing_if = "Option::is_none")]
        device_name: Option<String>,
        #[serde(rename = "wifiConfigCode", skip_serializing_if = "Option::is_none")]
        wifi_config_code: Option<String>,
        #[serde(rename = "serverTime")]
        server_time: String,
    },
    SetWifiCode {
        #[serde(rename = "wifiConfigCode")]
        wifi_config_code: String,
        #[serde(rename = "requestId")]
        request_id: String,
    },
    Ack {
        event: String,
        alarm: bool,
    },
    Pong {
        #[serde(rename = "serverTime")]
        server_time: String,
    },
    Error {
        code: String,
        error: String,
    },
}

fn to_text_message(msg: &ServerWsMessage) -> Message {
    let json = serde_json::to_string(msg).unwrap_or_else(|_| "{}".to_string());
    Message::Text(json.into())
}

// ---- Active Device WebSocket Hub ----

struct ConnectedDevice {
    conn_id: u64,
    tx: mpsc::UnboundedSender<Message>,
    last_pushed_alarmed: bool,
}

#[derive(Default)]
struct HubInner {
    connected: HashMap<String, ConnectedDevice>,
    offline_timers: HashMap<String, JoinHandle<()>>,
    pending_wifi_code_acks: HashMap<String, (String, oneshot::Sender<()>)>,
}

#[derive(Clone, Default)]
pub struct DeviceHub {
    next_conn_id: Arc<AtomicU64>,
    next_req_id: Arc<AtomicU64>,
    inner: Arc<RwLock<HubInner>>,
}

impl DeviceHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn is_connected(&self, device_id: &str) -> bool {
        if device_id.is_empty() {
            return false;
        }
        let guard = self.inner.read().await;
        guard.connected.contains_key(device_id)
    }

    pub async fn connected_snapshot(&self) -> Vec<(String, bool)> {
        let guard = self.inner.read().await;
        guard
            .connected
            .iter()
            .map(|(id, conn)| (id.clone(), conn.last_pushed_alarmed))
            .collect()
    }

    pub async fn register(
        &self,
        device_id: String,
        initial_alarmed: bool,
        tx: mpsc::UnboundedSender<Message>,
    ) -> u64 {
        let conn_id = self.next_conn_id.fetch_add(1, Ordering::Relaxed) + 1;
        let mut guard = self.inner.write().await;

        if let Some(handle) = guard.offline_timers.remove(&device_id) {
            handle.abort();
        }

        // Replacing an older entry drops its sender, which signals the old socket's writer to close.
        guard.connected.insert(
            device_id,
            ConnectedDevice {
                conn_id,
                tx,
                last_pushed_alarmed: initial_alarmed,
            },
        );
        conn_id
    }

    pub async fn disconnect_device(&self, device_id: &str) {
        if device_id.is_empty() {
            return;
        }
        let mut guard = self.inner.write().await;
        guard.connected.remove(device_id);
        if let Some(handle) = guard.offline_timers.remove(device_id) {
            handle.abort();
        }
        guard
            .pending_wifi_code_acks
            .retain(|_, (dev_id, _)| dev_id != device_id);
    }

    /// Immediately pushes the resolved alarmed state (plus metadata/WiFi code) to the ESP32 if connected.
    pub async fn push_state_if_connected(&self, device: &DeviceDoc) {
        if device.device_id.is_empty() {
            return;
        }
        let alarmed = compute_alarmed_state(device, Utc::now());
        let mut guard = self.inner.write().await;
        if let Some(conn) = guard.connected.get_mut(&device.device_id) {
            conn.last_pushed_alarmed = alarmed;
            let msg = ServerWsMessage::State {
                alarmed,
                device_name: Some(device.name.clone()),
                wifi_config_code: device.wifi_config_code.clone(),
                server_time: Utc::now().to_rfc3339(),
            };
            let _ = conn.tx.send(to_text_message(&msg));
        }
    }

    /// Pushes a new WiFi verification code to a live ESP32 and waits for its NVS persistence ack.
    /// Guarantees server DB and ESP32 flash never diverge on code rotation.
    pub async fn push_wifi_code_and_wait(
        &self,
        device_id: &str,
        new_code: &str,
        timeout: Duration,
    ) -> Result<(), &'static str> {
        if device_id.is_empty() {
            return Err("device is not paired");
        }
        let request_id = format!(
            "wc-{}",
            self.next_req_id.fetch_add(1, Ordering::Relaxed) + 1
        );
        let (ack_tx, ack_rx) = oneshot::channel();

        {
            let mut guard = self.inner.write().await;
            let Some(conn) = guard.connected.get(device_id) else {
                return Err("device is offline");
            };
            let msg = ServerWsMessage::SetWifiCode {
                wifi_config_code: new_code.to_string(),
                request_id: request_id.clone(),
            };
            if conn.tx.send(to_text_message(&msg)).is_err() {
                return Err("device connection closed");
            }
            guard
                .pending_wifi_code_acks
                .insert(request_id.clone(), (device_id.to_string(), ack_tx));
        }

        match tokio::time::timeout(timeout, ack_rx).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err("device disconnected before confirming code update"),
            Err(_) => {
                let mut guard = self.inner.write().await;
                guard.pending_wifi_code_acks.remove(&request_id);
                Err("device did not confirm code update in time (check firmware version)")
            }
        }
    }

    pub async fn ack_wifi_code(&self, device_id: &str, request_id: &str) -> bool {
        if device_id.is_empty() || request_id.is_empty() {
            return false;
        }
        let mut guard = self.inner.write().await;
        let matches = guard
            .pending_wifi_code_acks
            .get(request_id)
            .is_some_and(|(expected_id, _)| expected_id == device_id);
        if !matches {
            return false;
        }
        if let Some((_, tx)) = guard.pending_wifi_code_acks.remove(request_id) {
            let _ = tx.send(());
            return true;
        }
        false
    }

    pub async fn unregister_and_schedule_offline(
        &self,
        device_id: String,
        conn_id: u64,
        db: Db,
        push: PushService,
        grace_secs: u64,
    ) {
        let mut guard = self.inner.write().await;
        let is_current = guard
            .connected
            .get(&device_id)
            .is_some_and(|c| c.conn_id == conn_id);
        if !is_current {
            return;
        }
        guard.connected.remove(&device_id);
        guard
            .pending_wifi_code_acks
            .retain(|_, (dev_id, _)| dev_id != &device_id);

        if let Some(prev) = guard.offline_timers.remove(&device_id) {
            prev.abort();
        }

        let hub = self.clone();
        let dev_id = device_id.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(grace_secs)).await;
            if hub.is_connected(&dev_id).await {
                return;
            }
            match db.get_device_by_device_id(&dev_id).await {
                Ok(Some(device)) if device.offline_notified_at.is_none() => {
                    if let Err(err) = db.mark_device_offline_notified(&dev_id).await {
                        tracing::error!(device_id = %dev_id, error = %err, "Failed to mark device offline");
                        return;
                    }
                    tracing::info!(device_id = %dev_id, name = %device.name, "Device went offline — sending notifications");
                    push.notify_device_users(
                        &db,
                        &device,
                        NotificationKind::Offline,
                        &format!("{} offline", device.name),
                        "Device stopped responding — check its power and WiFi.",
                    )
                    .await;
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::error!(device_id = %dev_id, error = %err, "Failed to check offline device");
                }
            }
        });

        guard.offline_timers.insert(device_id, handle);
    }

    /// Spawns periodic state-sync (for schedules & temporary overrides) and post-restart offline catch-up.
    pub fn spawn_background_tasks(&self, db: Db, push: PushService, grace_secs: u64) {
        // 1. Sync schedule & override state transitions to connected ESP32 devices every 5s
        let hub = self.clone();
        let db_sync = db.clone();
        tokio::spawn(async move {
            let mut tick_count: u64 = 0;
            let mut interval = tokio::time::interval(Duration::from_secs(5));
            loop {
                interval.tick().await;
                tick_count = tick_count.wrapping_add(1);

                let snapshot = hub.connected_snapshot().await;
                if snapshot.is_empty() {
                    continue;
                }

                let ids: Vec<String> = snapshot.iter().map(|(id, _)| id.clone()).collect();
                let devices = match db_sync.get_devices_by_device_ids(&ids).await {
                    Ok(d) => d,
                    Err(err) => {
                        tracing::warn!(error = %err, "Background state sync failed to query devices");
                        continue;
                    }
                };

                let now = Utc::now();
                let last_pushed_map: HashMap<String, bool> = snapshot.into_iter().collect();

                for device in devices {
                    let computed = compute_alarmed_state(&device, now);
                    let prev = last_pushed_map.get(&device.device_id).copied();
                    if prev != Some(computed) {
                        tracing::info!(
                            device_id = %device.device_id,
                            alarmed = computed,
                            "Pushing scheduled/override state change to ESP32"
                        );
                        hub.push_state_if_connected(&device).await;
                    }

                    // Keep lastSeenAt reasonably fresh (~every 60s) during quiet long-lived sockets
                    if tick_count.is_multiple_of(12) {
                        let _ = db_sync.mark_device_seen(&device.device_id).await;
                    }
                }
            }
        });

        // 2. One-time post-restart catch-up: wait for ESP32s to reconnect after a server restart,
        //    then notify for any previously-online devices that never came back.
        let hub_boot = self.clone();
        tokio::spawn(async move {
            let startup_wait = (grace_secs * 2).max(30);
            tokio::time::sleep(Duration::from_secs(startup_wait)).await;

            let connected_ids: Vec<String> = hub_boot
                .connected_snapshot()
                .await
                .into_iter()
                .map(|(id, _)| id)
                .collect();
            let cutoff = (Utc::now() - ChronoDuration::seconds(grace_secs as i64)).to_rfc3339();

            match db
                .get_unnotified_disconnected_devices(&connected_ids, &cutoff)
                .await
            {
                Ok(devices) => {
                    for device in devices {
                        if hub_boot.is_connected(&device.device_id).await {
                            continue;
                        }
                        if db.mark_device_offline_notified(&device.device_id).await.is_ok() {
                            push.notify_device_users(
                                &db,
                                &device,
                                NotificationKind::Offline,
                                &format!("{} offline", device.name),
                                "Device stopped responding — check its power and WiFi.",
                            )
                            .await;
                        }
                    }
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Startup offline catch-up check failed");
                }
            }
        });
    }
}

// ---- Axum WebSocket Upgrade Handler ----

pub async fn device_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.protocols(["arduino"])
        .on_upgrade(move |socket| handle_device_socket(socket, state))
}

async fn handle_device_socket(socket: WebSocket, state: AppState) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Message>();

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if ws_tx.send(msg).await.is_err() {
                break;
            }
        }
        let _ = ws_tx.send(Message::Close(None)).await;
    });

    let ping_interval_secs = state.config.ws_ping_interval_secs.max(5);
    let pong_timeout = Duration::from_secs(state.config.ws_pong_timeout_secs.max(ping_interval_secs + 5));
    let auth_deadline = Instant::now() + Duration::from_secs(15);

    let mut ping_ticker = tokio::time::interval(Duration::from_secs(ping_interval_secs));
    ping_ticker.tick().await; // consume immediate initial tick

    let mut last_activity = Instant::now();
    let mut authed: Option<(String, u64)> = None;

    loop {
        tokio::select! {
            _ = ping_ticker.tick() => {
                if authed.is_none() && Instant::now() >= auth_deadline {
                    let _ = out_tx.send(to_text_message(&ServerWsMessage::Error {
                        code: "auth_timeout".to_string(),
                        error: "authentication timed out".to_string(),
                    }));
                    break;
                }
                if last_activity.elapsed() > pong_timeout {
                    tracing::info!(device = ?authed.as_ref().map(|(id, _)| id), "ESP32 WebSocket heartbeat timed out");
                    break;
                }
                if out_tx.send(Message::Ping(Vec::new().into())).is_err() {
                    break;
                }
            }

            incoming = ws_rx.next() => {
                let Some(Ok(msg)) = incoming else {
                    break;
                };
                last_activity = Instant::now();

                match msg {
                    Message::Ping(payload) => {
                        let _ = out_tx.send(Message::Pong(payload));
                    }
                    Message::Pong(_) => {}
                    Message::Close(_) => break,
                    Message::Binary(_) => {
                        let _ = out_tx.send(to_text_message(&ServerWsMessage::Error {
                            code: "bad_message".to_string(),
                            error: "binary frames are not supported; send JSON text".to_string(),
                        }));
                    }
                    Message::Text(text) => {
                        let parsed: ClientWsMessage = match serde_json::from_str(&text) {
                            Ok(m) => m,
                            Err(err) => {
                                let _ = out_tx.send(to_text_message(&ServerWsMessage::Error {
                                    code: "invalid_json".to_string(),
                                    error: format!("invalid message: {err}"),
                                }));
                                continue;
                            }
                        };

                        match parsed {
                            ClientWsMessage::Claim { device_id, claim_code, token } => {
                                let device_id = device_id.trim().to_string();
                                let claim_code = claim_code.trim().to_string();
                                let token = token.trim().to_string();

                                if device_id.is_empty() || claim_code.is_empty() || token.is_empty() {
                                    let _ = out_tx.send(to_text_message(&ServerWsMessage::ClaimError {
                                        error: "deviceId, claimCode, and token are required".to_string(),
                                    }));
                                    continue;
                                }

                                // Disconnect any previous socket for this physical chip before re-claiming
                                state.hub.disconnect_device(&device_id).await;

                                match state.db.claim_pending_device(&device_id, &claim_code, &token).await {
                                    Ok(Some(device)) => {
                                        let alarmed = compute_alarmed_state(&device, Utc::now());
                                        let conn_id = state.hub.register(
                                            device.device_id.clone(),
                                            alarmed,
                                            out_tx.clone(),
                                        ).await;
                                        authed = Some((device.device_id.clone(), conn_id));
                                        tracing::info!(
                                            device_id = %device.device_id,
                                            name = %device.name,
                                            "ESP32 claimed and connected via WebSocket"
                                        );
                                        let wifi_config_code = device
                                            .wifi_config_code
                                            .clone()
                                            .unwrap_or_default();
                                        let _ = out_tx.send(to_text_message(&ServerWsMessage::Claimed {
                                            name: device.name,
                                            alarmed,
                                            wifi_config_code,
                                            server_time: Utc::now().to_rfc3339(),
                                        }));
                                    }
                                    Ok(None) => {
                                        let _ = out_tx.send(to_text_message(&ServerWsMessage::ClaimError {
                                            error: "invalid or expired pairing code".to_string(),
                                        }));
                                    }
                                    Err(err) => {
                                        tracing::error!(error = %err, "Error claiming device");
                                        let _ = out_tx.send(to_text_message(&ServerWsMessage::ClaimError {
                                            error: "server error during claim".to_string(),
                                        }));
                                    }
                                }
                            }

                            ClientWsMessage::Auth { device_id, token } => {
                                let device_id = device_id.trim().to_string();
                                let token = token.trim().to_string();

                                match state.db.verify_device_token(&device_id, &token).await {
                                    Ok(Some(mut device)) => {
                                        let was_notified_offline = device.offline_notified_at.is_some();
                                        let prev_last_seen = device.last_seen_at.clone();

                                        let wifi_config_code = match state
                                            .db
                                            .ensure_wifi_config_code(&mut device)
                                            .await
                                        {
                                            Ok(code) => Some(code),
                                            Err(err) => {
                                                tracing::error!(
                                                    device_id = %device_id,
                                                    error = %err,
                                                    "Failed to ensure WiFi verification code"
                                                );
                                                device.wifi_config_code.clone()
                                            }
                                        };

                                        let _ = state.db.mark_device_seen(&device_id).await;

                                        let alarmed = compute_alarmed_state(&device, Utc::now());
                                        let conn_id = state.hub.register(
                                            device_id.clone(),
                                            alarmed,
                                            out_tx.clone(),
                                        ).await;
                                        authed = Some((device_id.clone(), conn_id));

                                        tracing::info!(
                                            device_id = %device_id,
                                            name = %device.name,
                                            alarmed,
                                            "ESP32 authenticated via WebSocket"
                                        );

                                        let _ = out_tx.send(to_text_message(&ServerWsMessage::State {
                                            alarmed,
                                            device_name: Some(device.name.clone()),
                                            wifi_config_code,
                                            server_time: Utc::now().to_rfc3339(),
                                        }));

                                        if was_notified_offline {
                                            let body = format_back_online_body(prev_last_seen.as_deref());
                                            let db = state.db.clone();
                                            let push = state.push.clone();
                                            let title = format!("{} back online", device.name);
                                            tokio::spawn(async move {
                                                push.notify_device_users(
                                                    &db,
                                                    &device,
                                                    NotificationKind::Online,
                                                    &title,
                                                    &body,
                                                )
                                                .await;
                                            });
                                        }
                                    }
                                    Ok(None) => {
                                        let _ = out_tx.send(to_text_message(&ServerWsMessage::Error {
                                            code: "unauthorized".to_string(),
                                            error: "invalid deviceId or token".to_string(),
                                        }));
                                        break;
                                    }
                                    Err(err) => {
                                        tracing::error!(error = %err, "Error verifying device token");
                                        let _ = out_tx.send(to_text_message(&ServerWsMessage::Error {
                                            code: "server_error".to_string(),
                                            error: "authentication failed".to_string(),
                                        }));
                                        break;
                                    }
                                }
                            }

                            ClientWsMessage::Event { event, time } => {
                                let Some((ref device_id, _)) = authed else {
                                    let _ = out_tx.send(to_text_message(&ServerWsMessage::Error {
                                        code: "unauthorized".to_string(),
                                        error: "authenticate before sending events".to_string(),
                                    }));
                                    break;
                                };

                                let event = event.trim().to_string();
                                if event.is_empty() {
                                    let _ = out_tx.send(to_text_message(&ServerWsMessage::Error {
                                        code: "bad_event".to_string(),
                                        error: "event name cannot be empty".to_string(),
                                    }));
                                    continue;
                                }

                                let device = match state.db.get_device_by_device_id(device_id).await {
                                    Ok(Some(d)) => d,
                                    Ok(None) => {
                                        let _ = out_tx.send(to_text_message(&ServerWsMessage::Error {
                                            code: "unauthorized".to_string(),
                                            error: "device no longer exists".to_string(),
                                        }));
                                        break;
                                    }
                                    Err(err) => {
                                        tracing::error!(error = %err, "Failed to fetch device on event");
                                        continue;
                                    }
                                };

                                // The server's schedule/override state is the authority on whether
                                // a DOOR_OPEN event is alarm-worthy; tamper/auth failures are always flagged.
                                let currently_alarmed = compute_alarmed_state(&device, Utc::now());
                                let is_door_alarm = event == "DOOR_OPEN" && currently_alarmed;
                                let is_security_alarm = matches!(
                                    event.as_str(),
                                    "WIFI_AUTH_FAILED" | "FACTORY_RESET"
                                );
                                let alarm = is_door_alarm || is_security_alarm;

                                let clean_time = time
                                    .map(|t| t.trim().to_string())
                                    .filter(|t| !t.is_empty() && DateTime::parse_from_rfc3339(t).is_ok());

                                if let Err(err) = state
                                    .db
                                    .insert_log(&event, alarm, &device.device_id, clean_time)
                                    .await
                                {
                                    tracing::error!(error = %err, "Failed to insert door log");
                                    continue;
                                }

                                let _ = state.db.mark_device_seen(&device.device_id).await;
                                let _ = out_tx.send(to_text_message(&ServerWsMessage::Ack {
                                    event: event.clone(),
                                    alarm,
                                }));

                                if is_door_alarm {
                                    let db = state.db.clone();
                                    let push = state.push.clone();
                                    let title = format!("Alarm: {}", device.name);
                                    tokio::spawn(async move {
                                        push.notify_device_users(
                                            &db,
                                            &device,
                                            NotificationKind::Alarm,
                                            &title,
                                            "Door opened while system is alarmed!",
                                        )
                                        .await;
                                    });
                                } else if event == "WIFI_AUTH_FAILED" {
                                    let db = state.db.clone();
                                    let push = state.push.clone();
                                    let title = format!("Security alert: {}", device.name);
                                    tokio::spawn(async move {
                                        push.notify_device_owner(
                                            &db,
                                            &device,
                                            NotificationKind::Security,
                                            &title,
                                            "Repeated invalid WiFi verification code attempts on device AP.",
                                        )
                                        .await;
                                    });
                                } else if event == "FACTORY_RESET" {
                                    let db = state.db.clone();
                                    let push = state.push.clone();
                                    let title = format!("Security alert: {}", device.name);
                                    tokio::spawn(async move {
                                        push.notify_device_owner(
                                            &db,
                                            &device,
                                            NotificationKind::Security,
                                            &title,
                                            "Physical BOOT factory reset was triggered on this device.",
                                        )
                                        .await;
                                    });
                                } else if event == "WIFI_CHANGED" {
                                    let db = state.db.clone();
                                    let push = state.push.clone();
                                    let title = format!("WiFi updated: {}", device.name);
                                    tokio::spawn(async move {
                                        push.notify_device_owner(
                                            &db,
                                            &device,
                                            NotificationKind::Security,
                                            &title,
                                            "Device connected to a new WiFi network via verified AP portal.",
                                        )
                                        .await;
                                    });
                                }
                            }

                            ClientWsMessage::WifiCodeAck { request_id } => {
                                let Some((ref device_id, _)) = authed else {
                                    let _ = out_tx.send(to_text_message(&ServerWsMessage::Error {
                                        code: "unauthorized".to_string(),
                                        error: "authenticate before acknowledging commands".to_string(),
                                    }));
                                    break;
                                };
                                let acked = state
                                    .hub
                                    .ack_wifi_code(device_id, request_id.trim())
                                    .await;
                                tracing::info!(
                                    device_id = %device_id,
                                    request_id = %request_id,
                                    acked,
                                    "Received ESP32 WiFi verification code ack"
                                );
                            }

                            ClientWsMessage::Ping => {
                                if let Some((ref device_id, _)) = authed {
                                    let _ = state.db.mark_device_seen(device_id).await;
                                }
                                let _ = out_tx.send(to_text_message(&ServerWsMessage::Pong {
                                    server_time: Utc::now().to_rfc3339(),
                                }));
                            }
                        }
                    }
                }
            }
        }
    }

    drop(out_tx);
    let _ = writer_task.await;

    if let Some((device_id, conn_id)) = authed {
        tracing::info!(device_id = %device_id, "ESP32 WebSocket disconnected");
        state
            .hub
            .unregister_and_schedule_offline(
                device_id,
                conn_id,
                state.db.clone(),
                state.push.clone(),
                state.config.offline_grace_secs,
            )
            .await;
    }
}

fn format_back_online_body(prev_last_seen: Option<&str>) -> String {
    if let Some(ts) = prev_last_seen
        && let Ok(dt) = DateTime::parse_from_rfc3339(ts)
    {
        let mins = (Utc::now() - dt.with_timezone(&Utc)).num_minutes();
        if mins >= 1 {
            return format!("Was offline for ~{mins}m.");
        }
    }
    "Reconnected.".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_client_ws_messages() {
        let claim: ClientWsMessage = serde_json::from_str(
            r#"{"type":"claim","deviceId":"esp32-abc","claimCode":"123456","token":"deadbeef"}"#,
        )
        .unwrap();
        assert!(matches!(claim, ClientWsMessage::Claim { .. }));

        let auth: ClientWsMessage = serde_json::from_str(
            r#"{"type":"auth","deviceId":"esp32-abc","token":"deadbeef"}"#,
        )
        .unwrap();
        assert!(matches!(auth, ClientWsMessage::Auth { .. }));

        let ev: ClientWsMessage = serde_json::from_str(
            r#"{"type":"event","event":"DOOR_OPEN","time":"2026-12-08T13:00:00Z"}"#,
        )
        .unwrap();
        assert!(matches!(ev, ClientWsMessage::Event { .. }));

        let ack: ClientWsMessage = serde_json::from_str(
            r#"{"type":"wifi_code_ack","requestId":"wc-1"}"#,
        )
        .unwrap();
        assert!(matches!(ack, ClientWsMessage::WifiCodeAck { .. }));

        let ping: ClientWsMessage = serde_json::from_str(r#"{"type":"ping"}"#).unwrap();
        assert!(matches!(ping, ClientWsMessage::Ping));
    }

    #[tokio::test]
    async fn hub_handles_reconnect_and_state_push() {
        let hub = DeviceHub::new();
        let (tx1, mut rx1) = mpsc::unbounded_channel();
        let conn1 = hub.register("esp32-1".to_string(), true, tx1).await;
        assert!(hub.is_connected("esp32-1").await);

        // Reconnect replaces old connection cleanly
        let (tx2, mut rx2) = mpsc::unbounded_channel();
        let conn2 = hub.register("esp32-1".to_string(), true, tx2).await;
        assert_ne!(conn1, conn2);
        // Old sender should be dropped -> rx1 receives None
        assert!(rx1.recv().await.is_none());

        // Pushing state reaches the active socket (conn2)
        let dev = DeviceDoc {
            id: mongodb::bson::oid::ObjectId::new(),
            device_id: "esp32-1".to_string(),
            owner_id: "owner-1".to_string(),
            name: "Front Door".to_string(),
            claim_code: None,
            wifi_config_code: Some("K7M4-9P2X".to_string()),
            token: None,
            created_at: Utc::now().to_rfc3339(),
            alarmed: false,
            timezone_offset_minutes: 0,
            schedule_rules: vec![],
            temp_override_until: None,
            temp_override_alarmed: None,
            last_seen_at: None,
            offline_notified_at: None,
            shared_with: vec![],
        };
        hub.push_state_if_connected(&dev).await;
        let msg = rx2.recv().await.expect("expected state push");
        let Message::Text(txt) = msg else {
            panic!("expected text frame");
        };
        assert!(txt.contains(r#""type":"state""#));
        assert!(txt.contains(r#""alarmed":false"#));
        assert!(txt.contains(r#""wifiConfigCode":"K7M4-9P2X""#));

        hub.disconnect_device("esp32-1").await;
        assert!(!hub.is_connected("esp32-1").await);
    }

    #[tokio::test]
    async fn hub_rotates_wifi_code_with_ack_and_rejects_wrong_device() {
        let hub = DeviceHub::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        hub.register("esp32-1".to_string(), true, tx).await;

        let hub_clone = hub.clone();
        let rotate_task = tokio::spawn(async move {
            hub_clone
                .push_wifi_code_and_wait("esp32-1", "ABCD-EFGH", Duration::from_secs(2))
                .await
        });

        let msg = rx.recv().await.expect("expected set_wifi_code frame");
        let Message::Text(txt) = msg else {
            panic!("expected text frame");
        };
        let parsed: serde_json::Value = serde_json::from_str(&txt).unwrap();
        assert_eq!(parsed["type"], "set_wifi_code");
        assert_eq!(parsed["wifiConfigCode"], "ABCD-EFGH");
        let req_id = parsed["requestId"].as_str().unwrap().to_string();

        // A different device cannot spoof an ack for esp32-1
        assert!(!hub.ack_wifi_code("esp32-other", &req_id).await);
        // Correct device ack resolves rotation cleanly
        assert!(hub.ack_wifi_code("esp32-1", &req_id).await);

        let res = rotate_task.await.unwrap();
        assert!(res.is_ok());

        // Offline device rejects rotation immediately
        assert!(
            hub.push_wifi_code_and_wait("esp32-offline", "WXYZ-2345", Duration::from_millis(50))
                .await
                .is_err()
        );
    }
}
