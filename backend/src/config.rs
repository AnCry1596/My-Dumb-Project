use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub mongodb_uri: String,
    pub mongodb_db: String,
    pub auth_secret: String,
    pub host: String,
    pub port: u16,
    pub public_origin: Option<String>,
    pub cors_origins: Vec<String>,
    pub frontend_dist: Option<String>,
    pub vapid_public_key: Option<String>,
    pub vapid_private_key: Option<String>,
    pub vapid_subject: Option<String>,
    pub offline_grace_secs: u64,
    pub ws_ping_interval_secs: u64,
    pub ws_pong_timeout_secs: u64,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let mongodb_uri = env::var("MONGODB_URI")
            .map_err(|_| "Missing MONGODB_URI environment variable".to_string())?;
        let mongodb_db = env::var("MONGODB_DB").unwrap_or_else(|_| "smartdoor".to_string());
        let auth_secret = env::var("AUTH_SECRET")
            .map_err(|_| "Missing AUTH_SECRET environment variable".to_string())?;
        if auth_secret.trim().len() < 16 {
            return Err("AUTH_SECRET must be at least 16 characters long".to_string());
        }

        let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
        let port = env::var("PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(3001);

        let public_origin = non_empty_env("PUBLIC_ORIGIN");
        let cors_origins = env::var("CORS_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let frontend_dist = non_empty_env("FRONTEND_DIST");

        // Accept either VAPID_PUBLIC_KEY or legacy NEXT_PUBLIC_VAPID_PUBLIC_KEY
        let vapid_public_key =
            non_empty_env("VAPID_PUBLIC_KEY").or_else(|| non_empty_env("NEXT_PUBLIC_VAPID_PUBLIC_KEY"));
        let vapid_private_key = non_empty_env("VAPID_PRIVATE_KEY");
        let vapid_subject = non_empty_env("VAPID_SUBJECT");

        let offline_grace_secs = env::var("OFFLINE_GRACE_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .or_else(|| {
                // Backward compatibility with ONLINE_THRESHOLD_MS
                env::var("ONLINE_THRESHOLD_MS")
                    .ok()
                    .and_then(|v| v.parse::<u64>().ok())
                    .map(|ms| (ms / 1000).max(5))
            })
            .unwrap_or(15);

        let ws_ping_interval_secs = env::var("WS_PING_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(15);

        let ws_pong_timeout_secs = env::var("WS_PONG_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(35);

        Ok(Self {
            mongodb_uri,
            mongodb_db,
            auth_secret,
            host,
            port,
            public_origin,
            cors_origins,
            frontend_dist,
            vapid_public_key,
            vapid_private_key,
            vapid_subject,
            offline_grace_secs,
            ws_ping_interval_secs,
            ws_pong_timeout_secs,
        })
    }

    pub fn secure_cookies(&self) -> bool {
        self.public_origin
            .as_deref()
            .is_some_and(|origin| origin.starts_with("https://"))
    }
}

fn non_empty_env(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
