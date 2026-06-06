use axum::{
    Router,
    routing::{get, post},
    extract::{State, Json, Query},
    http::{StatusCode, HeaderMap},
    response::IntoResponse,
    middleware,
};
use tower_http::cors::{CorsLayer, Any};
use std::sync::Arc;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::{github, cleaner, db, auth};

#[derive(Clone)]
pub struct AppState {
    pub secret: String,
    pub handle: AppHandle,
    pub active_pushes: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    pub cancelled_pushes: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
}

pub async fn start(port: u16, secret: String, handle: AppHandle) {
    if let Err(e) = db::init_db().await {
        log::error!("Database initialization failed: {}", e);
    }

    let state = Arc::new(AppState {
        secret,
        handle,
        active_pushes: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
        cancelled_pushes: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
    });

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/auth/url",         get(auth::get_oauth_url))
        .route("/auth/callback",    get(auth::oauth_callback))
        .route("/auth/status",      get(auth::auth_status))
        .route("/auth/logout",      post(auth::logout))
        .route("/github/repos",     get(github::list_repos))
        .route("/github/orgs",      get(github::list_orgs))
        .route("/github/repo",      get(github::get_repo))
        .route("/push/start",       post(github::push_project))
        .route("/push/cancel",      post(github::cancel_push))
        .route("/push/scan",        post(github::scan_project))
        .route("/push/history",     get(db::get_push_history))
        .route("/health",           get(health))
        .layer(cors)
        .with_state(state);

    let addr = format!("127.0.0.1:{}", port);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    log::info!("Internal server listening on {}", addr);
    axum::serve(listener, app).await.unwrap();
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
