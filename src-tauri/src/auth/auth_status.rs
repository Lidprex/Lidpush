use axum::{extract::State, response::IntoResponse, Json};
use std::sync::Arc;

use super::build_user::build_user;
use super::http::http_client;
use super::types::AuthStatus;
use crate::github::{
    delete_token, get_auth_mode, get_github_user, get_pat_repo, get_stored_token, redact,
    AuthMode,
};
use crate::server::AppState;
use crate::{update_tray_auth_state, TrayAuthState};

fn unauthenticated() -> axum::response::Response {
    Json(AuthStatus {
        authenticated: false,
        user: None,
        repo: None,
    })
    .into_response()
}

fn sign_out_unauthenticated(handle: &tauri::AppHandle) -> axum::response::Response {
    delete_token();
    let _ = update_tray_auth_state(handle, TrayAuthState::SignedOut);
    unauthenticated()
}

pub async fn auth_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let Some(token) = get_stored_token() else {
        return unauthenticated();
    };

    if get_auth_mode() == AuthMode::Pat {
        return match get_github_user(&token).await {
            Ok(user) => {
                let _ = update_tray_auth_state(&state.handle, TrayAuthState::SignedIn);
                Json(AuthStatus {
                    authenticated: true,
                    user: Some(user),
                    repo: get_pat_repo(),
                })
                .into_response()
            }
            Err(err) => {
                log::warn!("PAT auth status check failed: {}", redact(&err));
                if err.contains("HTTP 401") {
                    delete_token();
                    let _ = update_tray_auth_state(&state.handle, TrayAuthState::SignedOut);
                }
                unauthenticated()
            }
        };
    }

    let resp = http_client()
        .get(format!("{}/api/auth/status", state.backend_url))
        .bearer_auth(token)
        .send()
        .await;

    match resp {
        Ok(r) if r.status().is_success() => {
            let Ok(json) = r.json::<serde_json::Value>().await else {
                log::warn!("Invalid auth status JSON from backend");
                return unauthenticated();
            };
            if json["authenticated"].as_bool().unwrap_or(false) {
                let _ = update_tray_auth_state(&state.handle, TrayAuthState::SignedIn);
                return Json(AuthStatus {
                    authenticated: true,
                    user: Some(build_user(&json["user"])),
                    repo: None,
                })
                .into_response();
            }
            sign_out_unauthenticated(&state.handle)
        }
        Ok(r) if r.status().as_u16() == 401 => {
            sign_out_unauthenticated(&state.handle)
        }
        Ok(r) => {
            log::warn!("Backend auth status returned HTTP {}", r.status().as_u16());
            unauthenticated()
        }
        Err(err) => {
            log::warn!(
                "Backend auth status check failed: {}",
                redact(&err.to_string())
            );
            unauthenticated()
        }
    }
}
