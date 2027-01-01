use axum::{
    extract::{
        Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::HeaderMap,
    response::IntoResponse,
};
use axum_extra::extract::CookieJar;
use chrono::Utc;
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
use tokio::sync::{RwLock, mpsc};

use crate::{
    AppState,
    auth::{SESSION_COOKIE_NAME, extract_bearer_token, verify_session_token},
    models::UserNotificationPayload,
};

#[derive(Debug, Deserialize)]
pub struct UserWsQuery {
    pub token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum UserClientMessage {
    Auth { token: String },
    Ping,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum UserServerMessage<'a> {
    Connected {
        #[serde(rename = "userId")]
        user_id: &'a str,
        #[serde(rename = "serverTime")]
        server_time: String,
    },
    Notification {
        #[serde(flatten)]
        payload: &'a UserNotificationPayload,
    },
    Pong {
        #[serde(rename = "serverTime")]
        server_time: String,
    },
    Error {
        code: &'a str,
        error: &'a str,
    },
}

fn to_text(msg: &UserServerMessage<'_>) -> Message {
    let s = serde_json::to_string(msg).unwrap_or_else(|_| "{}".to_string());
    Message::Text(s.into())
}

type UserConnMap = HashMap<String, HashMap<u64, mpsc::UnboundedSender<Message>>>;

#[derive(Clone, Default)]
pub struct UserPushHub {
    next_id: Arc<AtomicU64>,
    connections: Arc<RwLock<UserConnMap>>,
}

impl UserPushHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn register(&self, user_id: String, tx: mpsc::UnboundedSender<Message>) -> u64 {
        let conn_id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let mut guard = self.connections.write().await;
        guard.entry(user_id).or_default().insert(conn_id, tx);
        conn_id
    }

    pub async fn unregister(&self, user_id: &str, conn_id: u64) {
        let mut guard = self.connections.write().await;
        if let Some(map) = guard.get_mut(user_id) {
            map.remove(&conn_id);
            if map.is_empty() {
                guard.remove(user_id);
            }
        }
    }

    /// Broadcasts a real-time notification to every connected mobile/web client of `user_ids`.
    /// Returns the number of open client sockets that received the event.
    pub async fn broadcast(&self, user_ids: &[String], payload: &UserNotificationPayload) -> usize {
        let msg = to_text(&UserServerMessage::Notification { payload });
        let guard = self.connections.read().await;
        let mut delivered = 0usize;
        for uid in user_ids {
            if let Some(conns) = guard.get(uid) {
                for tx in conns.values() {
                    if tx.send(msg.clone()).is_ok() {
                        delivered += 1;
                    }
                }
            }
        }
        delivered
    }
}

pub async fn user_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Query(query): Query<UserWsQuery>,
) -> impl IntoResponse {
    // Allow auth via Authorization: Bearer, ?token=..., or HttpOnly cookie (or post-upgrade auth message)
    let initial_token = extract_bearer_token(&headers)
        .map(str::to_string)
        .or(query.token)
        .or_else(|| jar.get(SESSION_COOKIE_NAME).map(|c| c.value().to_string()));

    ws.on_upgrade(move |socket| handle_user_socket(socket, state, initial_token))
}

async fn handle_user_socket(
    socket: WebSocket,
    state: AppState,
    initial_token: Option<String>,
) {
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

    let mut authed: Option<(String, u64)> = None;

    if let Some(token) = initial_token {
        match verify_session_token(&state.config.auth_secret, &token) {
            Ok(claims) => {
                let conn_id = state.user_hub.register(claims.sub.clone(), out_tx.clone()).await;
                let _ = out_tx.send(to_text(&UserServerMessage::Connected {
                    user_id: &claims.sub,
                    server_time: Utc::now().to_rfc3339(),
                }));
                authed = Some((claims.sub, conn_id));
            }
            Err(_) => {
                let _ = out_tx.send(to_text(&UserServerMessage::Error {
                    code: "unauthorized",
                    error: "invalid or expired session token",
                }));
                drop(out_tx);
                let _ = writer_task.await;
                return;
            }
        }
    }

    let ping_interval_secs = state.config.ws_ping_interval_secs.max(10);
    let pong_timeout = Duration::from_secs(state.config.ws_pong_timeout_secs.max(ping_interval_secs + 15));
    let auth_deadline = Instant::now() + Duration::from_secs(10);

    let mut ping_ticker = tokio::time::interval(Duration::from_secs(ping_interval_secs));
    ping_ticker.tick().await;
    let mut last_activity = Instant::now();

    loop {
        tokio::select! {
            _ = ping_ticker.tick() => {
                if authed.is_none() && Instant::now() >= auth_deadline {
                    let _ = out_tx.send(to_text(&UserServerMessage::Error {
                        code: "auth_timeout",
                        error: "authentication timed out",
                    }));
                    break;
                }
                if last_activity.elapsed() > pong_timeout {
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
                    Message::Binary(_) => {}
                    Message::Text(text) => {
                        let Ok(parsed) = serde_json::from_str::<UserClientMessage>(&text) else {
                            continue;
                        };
                        match parsed {
                            UserClientMessage::Auth { token } => {
                                if authed.is_some() {
                                    continue;
                                }
                                match verify_session_token(&state.config.auth_secret, token.trim()) {
                                    Ok(claims) => {
                                        let conn_id = state
                                            .user_hub
                                            .register(claims.sub.clone(), out_tx.clone())
                                            .await;
                                        let _ = out_tx.send(to_text(&UserServerMessage::Connected {
                                            user_id: &claims.sub,
                                            server_time: Utc::now().to_rfc3339(),
                                        }));
                                        authed = Some((claims.sub, conn_id));
                                    }
                                    Err(_) => {
                                        let _ = out_tx.send(to_text(&UserServerMessage::Error {
                                            code: "unauthorized",
                                            error: "invalid or expired session token",
                                        }));
                                        break;
                                    }
                                }
                            }
                            UserClientMessage::Ping => {
                                let _ = out_tx.send(to_text(&UserServerMessage::Pong {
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

    if let Some((user_id, conn_id)) = authed {
        state.user_hub.unregister(&user_id, conn_id).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::NotificationKind;

    #[tokio::test]
    async fn user_hub_broadcasts_to_multiple_devices_and_unregisters() {
        let hub = UserPushHub::new();
        let (tx1, mut rx1) = mpsc::unbounded_channel();
        let (tx2, mut rx2) = mpsc::unbounded_channel();
        let id1 = hub.register("owner-1".to_string(), tx1).await;
        let id2 = hub.register("shared-1".to_string(), tx2).await;

        let payload = UserNotificationPayload {
            id: "n1".to_string(),
            kind: NotificationKind::Alarm,
            title: "Alarm: Front Door".to_string(),
            body: "Door opened while system is alarmed!".to_string(),
            device_id: Some("esp32-1".to_string()),
            device_name: Some("Front Door".to_string()),
            time: Utc::now().to_rfc3339(),
        };

        let delivered = hub
            .broadcast(&["owner-1".to_string(), "shared-1".to_string()], &payload)
            .await;
        assert_eq!(delivered, 2);

        let Message::Text(t1) = rx1.recv().await.unwrap() else {
            panic!("expected text frame");
        };
        let Message::Text(t2) = rx2.recv().await.unwrap() else {
            panic!("expected text frame");
        };
        assert!(t1.contains(r#""type":"notification""#));
        assert!(t1.contains(r#""kind":"alarm""#));
        assert_eq!(t1, t2);

        hub.unregister("owner-1", id1).await;
        hub.unregister("shared-1", id2).await;
        let delivered_after = hub
            .broadcast(&["owner-1".to_string(), "shared-1".to_string()], &payload)
            .await;
        assert_eq!(delivered_after, 0);
    }
}
