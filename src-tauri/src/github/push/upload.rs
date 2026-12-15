use axum::{
    extract::{Json, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::super::{
    delete_token, get_stored_token, http_client, push_error, push_unauthorized, PushResult,
    UploadRequest,
};
use super::local::do_local_push;
use crate::server::{verify_secret, AppState};

pub async fn upload_project(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<UploadRequest>,
) -> impl IntoResponse {
    if !verify_secret(&headers, &state.secret) {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(PushResult {
                success: false,
                files_pushed: 0,
                files_cleaned: 0,
                secrets_blocked: 0,
                total_size_mb: 0,
                clean_size_mb: 0,
                lines_of_code: 0,
                commit_sha: None,
                error: Some("Unauthorized".to_string()),
            }),
        )
            .into_response();
    }

    state.push_cancelled.store(false, Ordering::SeqCst);

    let Some(jwt) = get_stored_token() else {
        return push_unauthorized("Not authenticated");
    };
    let prepare_resp = http_client()
        .post(format!("{}/api/push/prepare", state.backend_url))
        .bearer_auth(&jwt)
        .json(&serde_json::json!({ "repo_full_name": req.repo_full_name }))
        .send()
        .await;

    let prepared: serde_json::Value = match prepare_resp {
        Ok(r) => {
            let status = r.status().as_u16();
            let body: serde_json::Value = r.json().await.unwrap_or_default();
            if status == 401 {
                delete_token();
                return push_unauthorized("Session expired — please log in again");
            }
            if status != 200 {
                let msg = body["message"]
                    .as_str()
                    .or_else(|| body["error"].as_str())
                    .unwrap_or(&format!("Backend refused the push (HTTP {})", status))
                    .to_string();
                return push_error(&msg);
            }
            body
        }
        Err(e) => {
            return if e.is_timeout() {
                push_error("Backend request timed out. Please try again.")
            } else {
                push_error(&format!("Backend unreachable: {}", e))
            }
        }
    };

    let gh_token = match prepared["token"].as_str() {
        Some(t) => t.to_string(),
        None => return push_error("Backend did not return a push token"),
    };
    let default_branch = prepared["default_branch"]
        .as_str()
        .unwrap_or("main")
        .to_string();
    let repo_url = prepared["repo_url"].as_str().unwrap_or("").to_string();
    let is_private = prepared["is_private"].as_bool().unwrap_or(false);
    let user_name = prepared["user_name"]
        .as_str()
        .unwrap_or("LidPush")
        .to_string();
    let user_email = prepared["user_email"]
        .as_str()
        .unwrap_or("lidpush@users.noreply.github.com")
        .to_string();

    let repo_full_name = req.repo_full_name.clone();
    let commit_message = req
        .commit_message
        .clone()
        .unwrap_or_else(|| "Push via LidPush".to_string());
    let upload_mode = req
        .upload_mode
        .clone()
        .unwrap_or_else(|| "update".to_string());
    let force = req.force_push.unwrap_or(false) || upload_mode == "replace";
    let keep_vec = req.keep_files.clone().unwrap_or_default();
    let keep: HashSet<String> = keep_vec.iter().cloned().collect();
    let clean_before_push = req.clean_before_push.unwrap_or(true);
    let preview_secrets = req.preview_secrets.unwrap_or(0);
    let preview_loc = req.preview_lines_of_code.unwrap_or(0);
    let preview_total = req.preview_total_size_mb.unwrap_or(0);
    let preview_clean = req.preview_clean_size_mb.unwrap_or(0);
    let local_path = req.local_path.clone();
    let repo_full_name_for_record = repo_full_name.clone();
    let handle = state.handle.clone();
    let push_cancelled = state.push_cancelled.clone();
    state.push_cancelled.store(false, Ordering::SeqCst);

    let pushed = tokio::task::spawn_blocking(move || {
        do_local_push(
            &local_path,
            &repo_full_name,
            &default_branch,
            &gh_token,
            &commit_message,
            force,
            &keep,
            clean_before_push,
            preview_secrets,
            preview_loc,
            preview_total,
            preview_clean,
            &user_name,
            &user_email,
            &Some(handle.clone()),
            &push_cancelled,
        )
    })
    .await;

    let result = match pushed {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return push_error(&e),
        Err(e) => return push_error(&e.to_string()),
    };

    if state.push_cancelled.load(Ordering::SeqCst) {
        return push_error("Push cancelled");
    }

    let report = http_client()
        .post(format!("{}/api/push/record", state.backend_url))
        .bearer_auth(&jwt)
        .json(&serde_json::json!({
            "repo_full_name": repo_full_name_for_record,
            "repo_url": repo_url,
            "is_private": is_private,
            "files_pushed": result.files_pushed,
            "files_cleaned": result.files_cleaned,
            "secrets_blocked": result.secrets_blocked,
            "total_size_mb": result.total_size_mb,
            "clean_size_mb": result.clean_size_mb,
            "lines_of_code": result.lines_of_code,
            "upload_mode": upload_mode,
        }))
        .send()
        .await;
    match report {
        Ok(r) if r.status().is_success() => {
            log::info!("Push activity recorded for {}", repo_full_name_for_record);
        }
        Ok(r) => log::error!(
            "Failed to record push activity (HTTP {})",
            r.status().as_u16()
        ),
        Err(e) => log::error!("Failed to record push activity: {}", e),
    }

    (StatusCode::OK, axum::Json(result)).into_response()
}

pub async fn cancel_push(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state.push_cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
    (
        StatusCode::OK,
        axum::Json(serde_json::json!({ "success": true })),
    )
        .into_response()
}
