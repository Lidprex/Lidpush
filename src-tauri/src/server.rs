// LidPush — Smart GitHub Sync
// Copyright (C) 2026 Lidprex Labs
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

use axum::{
    body::Body,
    extract::State as AxumState,
    http::{HeaderMap, Request, StatusCode},
    middleware::{from_fn_with_state, Next},
    response::IntoResponse,
    routing::{get, post},
    Router,
};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tauri::AppHandle;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::{auth, github};

#[derive(Clone)]
pub struct AppState {
    pub secret: String,
    pub handle: AppHandle,
    pub backend_url: String,
    pub callback_port: u16,
    pub push_cancelled: Arc<AtomicBool>,
}

pub fn resolve_backend_url() -> String {
    let default = "https://api-lidpush.onrender.com";
    std::env::var("LIDPUSH_BACKEND_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.to_string())
}

pub async fn start(port: u16, callback_port: u16, secret: String, handle: AppHandle) {
    let backend_url = resolve_backend_url();
    log::info!(
        "LidPush internal server on :{} — backend {}",
        port,
        backend_url
    );

    let state = Arc::new(AppState {
        secret,
        handle,
        backend_url,
        callback_port,
        push_cancelled: Arc::new(AtomicBool::new(false)),
    });

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list([
            "tauri://localhost".parse().unwrap(),
            "http://tauri.localhost".parse().unwrap(),
        ]))
        .allow_methods([
            axum::http::Method::GET,
            axum::http::Method::POST,
        ])
        .allow_headers([axum::http::header::CONTENT_TYPE, axum::http::HeaderName::from_static("x-lidpush-secret")]);

    let app: Router = Router::new()
        .route("/auth/url", get(auth::get_oauth_url))
        .route("/auth/callback", get(auth::oauth_callback))
        .route("/auth/status", get(auth::auth_status))
        .route("/auth/pat", post(auth::authenticate_pat))
        .route("/auth/logout", post(auth::logout))
        .route("/github/repos", get(github::list_repos))
        .route("/github/orgs", get(github::list_orgs))
        .route("/github/repo", get(github::get_repo))
        .route("/push/upload", post(github::upload_project))
        .route("/push/cancel", post(github::cancel_push))
        .route("/push/scan", post(github::scan_project))
        .route("/push/files", post(github::list_push_files))
        .route("/push/history", get(github::push_history))
        .route("/health", get(health))
        .route_layer(from_fn_with_state(state.clone(), require_local_secret))
        .layer(cors)
        .with_state(state);

    let main_addr = format!("127.0.0.1:{}", port);
    let main_listener = tokio::net::TcpListener::bind(&main_addr).await.unwrap();
    log::info!("Internal API listening on {}", main_addr);

    let callback_listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{}", callback_port))
        .await
        .unwrap();
    log::info!("OAuth callback listener on 127.0.0.1:{}", callback_port);

    let callback_ipv6 = tokio::net::TcpListener::bind(format!("[::1]:{}", callback_port))
        .await
        .ok();
    if callback_ipv6.is_some() {
        log::info!("OAuth callback listener on [::1]:{}", callback_port);
    }

    tokio::select! {
        result = axum::serve(main_listener, app.clone()) => {
            result.unwrap();
        }
        result = axum::serve(callback_listener, app.clone()) => {
            result.unwrap();
        }
        _ = async {
            if let Some(listener) = callback_ipv6 {
                let _ = axum::serve(listener, app).await;
            } else {
                std::future::pending::<()>().await
            }
        } => {}
    }
}

async fn health() -> impl IntoResponse {
    (StatusCode::OK, "LidPush OK")
}

pub fn verify_secret(headers: &HeaderMap, secret: &str) -> bool {
    headers
        .get("x-lidpush-secret")
        .and_then(|v| v.to_str().ok())
        .map(|v| v == secret)
        .unwrap_or(false)
}

async fn require_local_secret(
    AxumState(state): AxumState<Arc<AppState>>,
    request: Request<Body>,
    next: Next,
) -> impl IntoResponse {
    let path = request.uri().path();
    if matches!(path, "/health" | "/auth/callback") {
        return next.run(request).await;
    }
    if !verify_secret(request.headers(), &state.secret) {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(serde_json::json!({ "error": "invalid local API secret" })),
        )
            .into_response();
    }
    next.run(request).await
}
