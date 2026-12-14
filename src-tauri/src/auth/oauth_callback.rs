use axum::{
    extract::{Query, State},
    response::IntoResponse,
};
use std::sync::Arc;
use tauri::{Emitter, Manager};

use super::error_page::error_page;
use super::exchange_callback_code::exchange_callback_code;
use super::opening_page::opening_page;
use super::types::CallbackParams;
use crate::server::AppState;

pub async fn oauth_callback(
    State(state): State<Arc<AppState>>,
    Query(params): Query<CallbackParams>,
) -> impl IntoResponse {
    if let Some(error) = params.error {
        return axum::response::Html(error_page(&format!("GitHub error: {}", error)))
            .into_response();
    }
    let Some(code) = params.code else {
        return axum::response::Html(error_page("No login code received")).into_response();
    };

    let callback_state = state.as_ref().clone();
    tauri::async_runtime::spawn(async move {
        match exchange_callback_code(&callback_state.backend_url, &code).await {
            Ok(username) => {
                let _ = callback_state
                    .handle
                    .emit("lidpush-auth-complete", &username);
                if let Some(window) = callback_state.handle.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            Err(error) => {
                log::error!("OAuth callback exchange failed: {}", error);
                let _ = callback_state.handle.emit("lidpush-auth-error", error);
                if let Some(window) = callback_state.handle.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
        }
    });

    axum::response::Html(opening_page(params.username.as_deref())).into_response()
}
