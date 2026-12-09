use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{AppState, auth::AuthUser, error::AppError};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogsQuery {
    pub page: Option<u64>,
    pub page_size: Option<u64>,
}

pub async fn list_logs(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<LogsQuery>,
) -> Result<Json<Value>, AppError> {
    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(25).clamp(1, 100);

    let (logs, total) = state.db.get_logs_for_user(&user.id, page, page_size).await?;

    Ok(Json(json!({
        "logs": logs,
        "total": total,
        "page": page,
        "pageSize": page_size,
    })))
}
