mod auth;
mod config;
mod db;
mod error;
mod models;
mod push;
mod routes;
mod user_ws;
mod ws;

use axum::{
    Router,
    http::{HeaderValue, Method, header},
    routing::{get, patch, post},
};
use std::{net::SocketAddr, path::PathBuf};
use tower_http::{
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
use tracing_subscriber::{EnvFilter, fmt, prelude::*};

use crate::{config::Config, db::Db, push::PushService, user_ws::UserPushHub, ws::DeviceHub};

#[derive(Clone)]
pub struct AppState {
    pub config: Config,
    pub db: Db,
    pub push: PushService,
    pub hub: DeviceHub,
    pub user_hub: UserPushHub,
}

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();

    tracing_subscriber::registry()
        .with(fmt::layer())
        .with(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("smartdoor_backend=info,tower_http=info")),
        )
        .init();

    let config = match Config::from_env() {
        Ok(c) => c,
        Err(err) => {
            tracing::error!("Configuration error: {err}");
            std::process::exit(1);
        }
    };

    let db = match Db::connect(&config.mongodb_uri, &config.mongodb_db).await {
        Ok(db) => {
            tracing::info!(database = %config.mongodb_db, "Connected to MongoDB");
            db
        }
        Err(err) => {
            tracing::error!(error = %err, "Failed to connect to MongoDB");
            std::process::exit(1);
        }
    };

    let user_hub = UserPushHub::new();
    let push = PushService::from_config(&config, user_hub.clone());
    let hub = DeviceHub::new();
    hub.spawn_background_tasks(db.clone(), push.clone(), config.offline_grace_secs);

    let state = AppState {
        config: config.clone(),
        db,
        push,
        hub,
        user_hub,
    };

    let mut app = Router::new()
        // Health & public config
        .route("/api/health", get(routes::auth::health))
        .route("/api/config", get(routes::auth::public_config))
        // Auth
        .route("/api/auth/signup", post(routes::auth::signup))
        .route("/api/signup", post(routes::auth::signup))
        .route("/api/auth/login", post(routes::auth::login))
        .route("/api/auth/logout", post(routes::auth::logout))
        .route("/api/auth/me", get(routes::auth::me))
        // Devices & sharing
        .route(
            "/api/devices",
            get(routes::devices::list_devices).post(routes::devices::create_device),
        )
        .route(
            "/api/devices/{id}",
            patch(routes::devices::patch_device).delete(routes::devices::delete_device),
        )
        .route(
            "/api/devices/{id}/wifi-code/rotate",
            post(routes::devices::rotate_wifi_code),
        )
        .route("/api/devices/{id}/shares", post(routes::devices::add_share))
        .route(
            "/api/devices/{id}/shares/{user_id}",
            patch(routes::devices::update_share_role).delete(routes::devices::remove_share),
        )
        .route(
            "/api/devices/{id}/leave",
            post(routes::devices::leave_shared_device),
        )
        // Logs
        .route("/api/logs", get(routes::logs::list_logs))
        // Push subscriptions (Web Push + Mobile APNs/FCM + test trigger)
        .route(
            "/api/push/subscribe",
            post(routes::push::subscribe).delete(routes::push::unsubscribe),
        )
        .route(
            "/api/push/mobile",
            post(routes::push::register_mobile_token).delete(routes::push::unregister_mobile_token),
        )
        .route("/api/push/test", post(routes::push::send_test_push))
        // WebSocket endpoints (ESP32 devices + authenticated mobile/web alert streams)
        .route("/ws/device", get(ws::device_ws_handler))
        .route("/ws/user", get(user_ws::user_ws_handler))
        .with_state(state);

    // Optional built Vite frontend static serving (single-binary deploy behind Caddy)
    if let Some(ref dist_dir) = config.frontend_dist {
        let dist_path = PathBuf::from(dist_dir);
        let index_path = dist_path.join("index.html");
        if index_path.exists() {
            tracing::info!(dir = %dist_path.display(), "Serving static frontend files");
            let serve_dir = ServeDir::new(&dist_path).not_found_service(ServeFile::new(index_path));
            app = app.fallback_service(serve_dir);
        } else {
            tracing::warn!(
                dir = %dist_path.display(),
                "FRONTEND_DIST set but index.html not found; static serving skipped"
            );
        }
    }

    // Optional CORS allowlist (for cross-origin deployments)
    let mut allowed_origins: Vec<HeaderValue> = config
        .cors_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    if let Some(ref public_origin) = config.public_origin
        && let Ok(val) = HeaderValue::from_str(public_origin)
        && !allowed_origins.contains(&val)
    {
        allowed_origins.push(val);
    }

    if !allowed_origins.is_empty() {
        let cors = CorsLayer::new()
            .allow_origin(allowed_origins)
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
            .allow_credentials(true);
        app = app.layer(cors);
    }

    app = app.layer(TraceLayer::new_for_http());

    let addr: SocketAddr = format!("{}:{}", config.host, config.port)
        .parse()
        .expect("Invalid HOST:PORT");

    tracing::info!("SmartDoor Rust backend listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind TCP listener");
    axum::serve(listener, app)
        .await
        .expect("Server exited with error");
}
