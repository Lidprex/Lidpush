use axum::{
    extract::{Json, State},
    http::StatusCode,
    response::IntoResponse,
};
use std::collections::HashSet;
use std::sync::Arc;

use super::super::{validate_local_path, ListFilesRequest, ScanRequest};
use crate::cleaner;
use crate::server::AppState;

pub async fn scan_project(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ScanRequest>,
) -> impl IntoResponse {
    if req.secret != *state.secret {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(serde_json::json!({ "error": "Unauthorized" })),
        )
            .into_response();
    }

    let validated_path = match validate_local_path(&req.local_path) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({ "error": e })),
            )
                .into_response()
        }
    };

    let keep: HashSet<String> = req.keep_files.unwrap_or_default().into_iter().collect();
    let handle = state.handle.clone();
    let result = tokio::task::spawn_blocking(move || {
        cleaner::scan_project(validated_path.to_str().unwrap_or(""), Some(handle), &keep)
    })
    .await;

    match result {
        Ok(stats) => (StatusCode::OK, axum::Json(stats)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn list_push_files(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ListFilesRequest>,
) -> impl IntoResponse {
    if req.secret != *state.secret {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(serde_json::json!({ "error": "Unauthorized" })),
        )
            .into_response();
    }

    let validated_path = match validate_local_path(&req.local_path) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({ "error": e })),
            )
                .into_response()
        }
    };

    let result = tokio::task::spawn_blocking(move || {
        cleaner::list_project_files(validated_path.to_str().unwrap_or(""))
    })
    .await;

    match result {
        Ok(files) => (StatusCode::OK, axum::Json(files)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}
