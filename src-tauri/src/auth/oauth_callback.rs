use axum::{
    extract::{Query, State},
    response::IntoResponse,
};
use std::sync::Arc;
use tauri::Emitter;

use super::error_page::error_page;
use super::exchange_callback_code::exchange_callback_code;
use super::opening_page::opening_page;
use super::types::CallbackParams;
use crate::github::{get_stored_token, redact};
use crate::server::AppState;
use crate::{show_main_window, update_tray_auth_state, TrayAuthState};

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn reset_tray_to_stored_auth(app: &tauri::AppHandle) {
    let state = if get_stored_token().is_some() {
        TrayAuthState::SignedIn
    } else {
        TrayAuthState::SignedOut
    };
    let _ = update_tray_auth_state(app, state);
}

pub async fn oauth_callback(
    State(state): State<Arc<AppState>>,
    Query(params): Query<CallbackParams>,
) -> impl IntoResponse {
    if let Some(error) = params.error {
        let message = redact(&format!("GitHub error: {}", error));
        log::warn!("OAuth callback returned error: {}", message);
        reset_tray_to_stored_auth(&state.handle);
        let _ = state.handle.emit("lidpush-auth-error", &message);
        return axum::response::Html(error_page(&escape_html(&message))).into_response();
    }
    let Some(code) = params
        .code
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_string)
    else {
        reset_tray_to_stored_auth(&state.handle);
        let _ = state.handle.emit("lidpush-auth-error", "No login code received");
        return axum::response::Html(error_page("No login code received")).into_response();
    };

    let callback_state = state.as_ref().clone();
    tauri::async_runtime::spawn(async move {
        match exchange_callback_code(&callback_state.backend_url, &code).await {
            Ok(username) => {
                let _ = update_tray_auth_state(&callback_state.handle, TrayAuthState::SignedIn);
                let _ = callback_state
                    .handle
                    .emit("lidpush-auth-complete", &username);
                show_main_window(&callback_state.handle);
            }
            Err(error) => {
                let redacted = redact(&error);
                log::error!("OAuth callback exchange failed: {}", redacted);
                reset_tray_to_stored_auth(&callback_state.handle);
                let _ = callback_state.handle.emit("lidpush-auth-error", redacted);
                show_main_window(&callback_state.handle);
            }
        }
    });

    axum::response::Html(opening_page(params.username.as_deref())).into_response()
}
