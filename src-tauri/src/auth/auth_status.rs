use axum::{extract::State, response::IntoResponse, Json};
use std::sync::Arc;

use super::build_user::build_user;
use super::http::http_client;
use super::types::AuthStatus;
use crate::github::{
    delete_token, get_auth_mode, get_github_user, get_pat_repo, get_stored_token, AuthMode,
};
use crate::server::AppState;

pub async fn auth_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let Some(token) = get_stored_token() else {
        return Json(AuthStatus {
            authenticated: false,
            user: None,
            repo: None,
        })
        .into_response();
    };

    if get_auth_mode() == AuthMode::Pat {
        return match get_github_user(&token).await {
            Ok(user) => Json(AuthStatus {
                authenticated: true,
                user: Some(user),
                repo: get_pat_repo(),
            })
            .into_response(),
            Err(_) => {
                delete_token();
                Json(AuthStatus {
                    authenticated: false,
                    user: None,
                    repo: None,
                })
                .into_response()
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
            let json: serde_json::Value = r.json().await.unwrap_or_default();
            if json["authenticated"].as_bool().unwrap_or(false) {
                return Json(AuthStatus {
                    authenticated: true,
                    user: Some(build_user(&json["user"])),
                    repo: None,
                })
                .into_response();
            }
            delete_token();
            Json(AuthStatus {
                authenticated: false,
                user: None,
                repo: None,
            })
            .into_response()
        }
        Ok(r) if r.status().as_u16() == 401 => {
            delete_token();
            Json(AuthStatus {
                authenticated: false,
                user: None,
                repo: None,
            })
            .into_response()
        }
        Ok(_) => Json(AuthStatus {
            authenticated: false,
            user: None,
            repo: None,
        })
        .into_response(),
        Err(_) => Json(AuthStatus {
            authenticated: false,
            user: None,
            repo: None,
        })
        .into_response(),
    }
}
