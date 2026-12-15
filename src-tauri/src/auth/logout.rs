use axum::{extract::State, response::IntoResponse, Json};
use std::sync::Arc;

use super::http::http_client;
use crate::github::{delete_token, get_auth_mode, get_stored_token, redact, AuthMode};
use crate::server::AppState;
use crate::{update_tray_auth_state, TrayAuthState};

pub async fn logout(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    if get_auth_mode() == AuthMode::App {
        if let Some(token) = get_stored_token() {
            if let Err(err) = http_client()
                .post(format!("{}/api/auth/logout", state.backend_url))
                .bearer_auth(token)
                .send()
                .await
            {
                log::warn!(
                    "Backend logout request failed: {}",
                    redact(&err.to_string())
                );
            }
        }
    }
    delete_token();
    let _ = update_tray_auth_state(&state.handle, TrayAuthState::SignedOut);
    Json(serde_json::json!({ "success": true }))
}
