use axum::{extract::State, response::IntoResponse, Json};
use std::sync::Arc;

use super::http::http_client;
use crate::github::{delete_token, get_auth_mode, get_stored_token, AuthMode};
use crate::server::AppState;

pub async fn logout(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    if get_auth_mode() == AuthMode::App {
        if let Some(token) = get_stored_token() {
            let _ = http_client()
                .post(format!("{}/api/auth/logout", state.backend_url))
                .bearer_auth(token)
                .send()
                .await;
        }
    }
    delete_token();
    Json(serde_json::json!({ "success": true }))
}
