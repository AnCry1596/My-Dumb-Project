use std::{env, fs};

#[derive(Debug, Clone)]
pub struct ApnsEnvConfig {
    pub key_id: String,
    pub team_id: String,
    pub bundle_id: String,
    pub private_key_pem: String,
    pub sandbox: bool,
}

#[derive(Debug, Clone)]
pub struct FcmEnvConfig {
    pub project_id: String,
    pub client_email: String,
    pub private_key_pem: String,
}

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
    pub apns: Option<ApnsEnvConfig>,
    pub fcm: Option<FcmEnvConfig>,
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

        let apns = load_apns_env();
        let fcm = load_fcm_env();

        let offline_grace_secs = env::var("OFFLINE_GRACE_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .or_else(|| {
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
            apns,
            fcm,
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

fn load_apns_env() -> Option<ApnsEnvConfig> {
    let key_id = non_empty_env("APNS_KEY_ID")?;
    let team_id = non_empty_env("APNS_TEAM_ID")?;
    let bundle_id = non_empty_env("APNS_BUNDLE_ID")?;
    let private_key_pem = non_empty_env("APNS_PRIVATE_KEY_PATH")
        .and_then(|path| fs::read_to_string(&path).ok())
        .or_else(|| non_empty_env("APNS_PRIVATE_KEY").map(|k| k.replace("\\n", "\n")))?;
    let sandbox = env::var("APNS_SANDBOX")
        .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);

    Some(ApnsEnvConfig {
        key_id,
        team_id,
        bundle_id,
        private_key_pem,
        sandbox,
    })
}

fn load_fcm_env() -> Option<FcmEnvConfig> {
    if let Some(path) = non_empty_env("FCM_SERVICE_ACCOUNT_PATH")
        && let Ok(raw) = fs::read_to_string(&path)
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        && let (Some(project_id), Some(client_email), Some(private_key)) = (
            val.get("project_id").and_then(|v| v.as_str()),
            val.get("client_email").and_then(|v| v.as_str()),
            val.get("private_key").and_then(|v| v.as_str()),
        )
    {
        return Some(FcmEnvConfig {
            project_id: project_id.to_string(),
            client_email: client_email.to_string(),
            private_key_pem: private_key.to_string(),
        });
    }

    let project_id = non_empty_env("FCM_PROJECT_ID")?;
    let client_email = non_empty_env("FCM_CLIENT_EMAIL")?;
    let private_key_pem = non_empty_env("FCM_PRIVATE_KEY")?.replace("\\n", "\n");
    Some(FcmEnvConfig {
        project_id,
        client_email,
        private_key_pem,
    })
}

fn non_empty_env(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
