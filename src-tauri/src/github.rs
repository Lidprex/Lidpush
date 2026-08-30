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

// Remote GitHub operations (repos/orgs/upload): pushes are done locally with
// git2 straight to GitHub using a one-time token issued by the backend. The
// backend records the activity and protects the real GitHub App secrets; no
// GitHub credentials ever live on this machine.

use axum::{
    extract::{State, Query, Json},
    response::IntoResponse,
    http::{StatusCode, HeaderMap},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::collections::{HashMap, HashSet};

use crate::server::{AppState, verify_secret};
use crate::cleaner;
use crate::progress::{self, PushProgressPayload};
use std::path::PathBuf;

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

fn validate_local_path(path: &str) -> Result<PathBuf, String> {
    let path_buf = PathBuf::from(path);

    if !path_buf.exists() {
        return Err(format!("Path does not exist: {}", path));
    }

    let canonical = path_buf
        .canonicalize()
        .map_err(|e| format!("Invalid path: {}", e))?;

    Ok(canonical)
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

#[derive(Serialize, Deserialize, Clone)]
pub struct GitHubUser {
    pub id: i64,
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: String,
    pub email: Option<String>,
}

#[derive(Deserialize)]
pub struct UploadRequest {
    pub repo_full_name: String,
    pub local_path: String,
    pub commit_message: Option<String>,
    pub upload_mode: Option<String>,
    #[serde(default)]
    pub force_push: Option<bool>,
    pub keep_files: Option<Vec<String>>,
    pub preview_secrets: Option<u32>,
    pub preview_lines_of_code: Option<u32>,
    pub preview_total_size_mb: Option<u32>,
    pub preview_clean_size_mb: Option<u32>,
}

#[derive(Deserialize)]
pub struct ScanRequest {
    pub secret: String,
    pub local_path: String,
    pub keep_files: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct ListFilesRequest {
    pub secret: String,
    pub local_path: String,
}

#[derive(Serialize)]
pub struct PushResult {
    pub success: bool,
    pub files_pushed: u32,
    pub files_cleaned: u32,
    pub secrets_blocked: u32,
    pub total_size_mb: u32,
    pub clean_size_mb: u32,
    pub lines_of_code: u32,
    pub commit_sha: Option<String>,
    pub error: Option<String>,
}

fn push_error(msg: &str) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        axum::Json(PushResult {
            success: false,
            files_pushed: 0,
            files_cleaned: 0,
            secrets_blocked: 0,
            total_size_mb: 0,
            clean_size_mb: 0,
            lines_of_code: 0,
            commit_sha: None,
            error: Some(msg.to_string()),
        }),
    )
        .into_response()
}

fn push_unauthorized(msg: &str) -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(PushResult {
            success: false,
            files_pushed: 0,
            files_cleaned: 0,
            secrets_blocked: 0,
            total_size_mb: 0,
            clean_size_mb: 0,
            lines_of_code: 0,
            commit_sha: None,
            error: Some(msg.to_string()),
        }),
    )
        .into_response()
}

async fn relay(resp: Result<reqwest::Response, reqwest::Error>) -> axum::response::Response {
    match resp {
        Ok(r) => {
            let status = r.status().as_u16();
            let body: serde_json::Value = r
                .json()
                .await
                .unwrap_or_else(|_| serde_json::json!({ "error": "bad upstream response" }));
            (
                StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
                axum::Json(body),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            axum::Json(serde_json::json!({ "error": format!("Backend unreachable: {}", e) })),
        )
            .into_response(),
    }
}


pub async fn list_repos(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let Some(token) = get_stored_token() else {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(serde_json::json!({ "error": "not authenticated" })),
        )
            .into_response();
    };
    relay(
        http_client()
            .get(format!("{}/api/github/repos", state.backend_url))
            .bearer_auth(token)
            .query(&build_gh_query(&params))
            .send()
            .await,
    )
    .await
}

pub async fn list_orgs(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(token) = get_stored_token() else {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(serde_json::json!({ "error": "not authenticated" })),
        )
            .into_response();
    };
    relay(
        http_client()
            .get(format!("{}/api/github/orgs", state.backend_url))
            .bearer_auth(token)
            .send()
            .await,
    )
    .await
}

pub async fn get_repo(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let Some(token) = get_stored_token() else {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(serde_json::json!({ "error": "not authenticated" })),
        )
            .into_response();
    };
    let full_name = params.get("full_name").cloned().unwrap_or_default();
    relay(
        http_client()
            .get(format!("{}/api/github/repo", state.backend_url))
            .bearer_auth(token)
            .query(&[("full_name", full_name)])
            .send()
            .await,
    )
    .await
}


pub async fn push_history(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(token) = get_stored_token() else {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(serde_json::json!({ "error": "not authenticated" })),
        )
            .into_response();
    };
    relay(
        http_client()
            .get(format!("{}/api/push/history", state.backend_url))
            .bearer_auth(token)
            .send()
            .await,
    )
    .await
}

fn build_gh_query(params: &HashMap<String, String>) -> Vec<(&str, &str)> {
    let mut out: Vec<(&str, &str)> = Vec::new();
    for key in ["org", "visibility", "affiliation", "type", "page", "per_page"] {
        if let Some(v) = params.get(key) {
            if !v.trim().is_empty() {
                out.push((key, v.trim()));
            }
        }
    }
    out
}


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
            return (StatusCode::BAD_REQUEST, axum::Json(serde_json::json!({ "error": e }))).into_response()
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
            return (StatusCode::BAD_REQUEST, axum::Json(serde_json::json!({ "error": e }))).into_response()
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


fn do_local_push(
    src: &str,
    repo_full_name: &str,
    default_branch: &str,
    token: &str,
    commit_msg: &str,
    force: bool,
    keep: &HashSet<String>,
    preview_secrets: u32,
    preview_loc: u32,
    preview_total: u32,
    preview_clean: u32,
    user_name: &str,
    user_email: &str,
    handle: &Option<tauri::AppHandle>,
) -> Result<PushResult, String> {
    use git2::{Cred, FetchOptions, PushOptions, RemoteCallbacks, Repository, Signature};

    let validated = validate_local_path(src)?;
    let path = validated.as_path();
    if !path.exists() {
        return Err("Local path does not exist".to_string());
    }

    let folder_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project");

    let work_dir = std::env::temp_dir().join(format!("{}_lidpush_push", folder_name));
    if work_dir.exists() {
        let _ = std::fs::remove_dir_all(&work_dir);
    }
    std::fs::create_dir_all(&work_dir)
        .map_err(|e| format!("Failed to create work directory: {}", e))?;
    let work_str = work_dir.to_str().ok_or("Invalid temp path")?.to_string();

    progress::emit_log(handle, "git", "Preparing git working copy...");
    let repo = Repository::init(&work_str).map_err(|e| e.to_string())?;

    let remote_url = format!("https://github.com/{}.git", repo_full_name);
    repo.remote_set_url("origin", &remote_url)
        .map_err(|e| e.to_string())?;

    let remote_ref = format!("refs/remotes/origin/{}", default_branch);
    let mut parent_oid: Option<git2::Oid> = None;

    if !force {
        let mut fetch_cb = RemoteCallbacks::new();
        let token_fetch = token.to_string();
        fetch_cb.credentials(move |_url, _username, _cred| {
            Cred::userpass_plaintext("x-access-token", &token_fetch)
        });
        let mut fetch_opts = FetchOptions::new();
        fetch_opts.remote_callbacks(fetch_cb);
        let mut remote_fetch = repo.find_remote("origin").map_err(|e| e.to_string())?;
        let fetch_spec = format!("{}:{}", default_branch, remote_ref);
        if remote_fetch.fetch(&[&fetch_spec], Some(&mut fetch_opts), None).is_ok() {
            if let Ok(oid) = repo.refname_to_id(&remote_ref) {
                parent_oid = Some(oid);
                let object = repo
                    .find_object(oid, Some(git2::ObjectType::Any))
                    .map_err(|e| e.to_string())?;
                repo.checkout_tree(&object, None).map_err(|e| e.to_string())?;
                repo.set_head(&remote_ref).map_err(|e| e.to_string())?;
            }
        }
    }

    progress::emit_log(handle, "preparing", "Packaging clean project...");
    let skip_scan = preview_secrets > 0 && preview_loc > 0;
    let (files_cleaned, secrets_blocked, loc, total_mb, clean_mb, copied) =
        cleaner::copy_clean_project(
            src,
            &work_str,
            handle.clone(),
            skip_scan,
            preview_secrets,
            preview_loc,
            keep,
        )?;
    let (lines_of_code, blocked) = if skip_scan {
        (preview_loc, preview_secrets)
    } else {
        (loc, secrets_blocked)
    };
    let total_size_mb = if preview_total > 0 { preview_total } else { total_mb };
    let clean_size_mb = if preview_clean > 0 { preview_clean } else { clean_mb };

    progress::emit_log(handle, "git", "Staging files for commit...");
    let mut index = repo.index().map_err(|e| e.to_string())?;
    index
        .add_all(["."].iter(), git2::IndexAddOption::DEFAULT, None)
        .map_err(|e| e.to_string())?;
    index.write().map_err(|e| e.to_string())?;

    let tree_oid = index.write_tree().map_err(|e| e.to_string())?;
    let tree = repo.find_tree(tree_oid).map_err(|e| e.to_string())?;

    let sig = Signature::now(user_name, user_email).map_err(|e| e.to_string())?;
    let parent_commits: Vec<git2::Commit> = match parent_oid {
        Some(oid) => repo.find_commit(oid).ok().into_iter().collect(),
        None => vec![],
    };
    let parent_refs: Vec<&git2::Commit> = parent_commits.iter().collect();
    let commit_oid = repo
        .commit(Some("HEAD"), &sig, &sig, commit_msg, &tree, &parent_refs)
        .map_err(|e| e.to_string())?;

    let head = repo
        .find_commit(commit_oid)
        .and_then(|c| {
            let _ = repo.branch(default_branch, &c, true);
            repo.set_head(&format!("refs/heads/{}", default_branch))
        })
        .and_then(|_| repo.head())
        .map_err(|e| e.to_string())?;

    let commit_sha = head.target().map(|o| o.to_string()).unwrap_or_default();

    progress::emit_log(handle, "pushing", "Uploading to GitHub (git2, local)...");
    let mut callbacks = RemoteCallbacks::new();
    let token_push = token.to_string();
    callbacks.credentials(move |_url, _username, _cred| {
        Cred::userpass_plaintext("x-access-token", &token_push)
    });
    let was_rejected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let rejected_flag = was_rejected.clone();
    callbacks.push_update_reference(move |_, status| {
        if let Some(msg) = status {
            rejected_flag.store(true, std::sync::atomic::Ordering::Relaxed);
            return Err(git2::Error::from_str(msg));
        }
        Ok(())
    });

    let mut push_opts = PushOptions::new();
    push_opts.remote_callbacks(callbacks);

    let mut remote = repo.find_remote("origin").map_err(|e| e.to_string())?;
    let force_prefix = if force { "+" } else { "" };
    let refspec = format!("{force_prefix}refs/heads/{default_branch}:refs/heads/{default_branch}");
    remote.push(&[&refspec], Some(&mut push_opts)).map_err(|e| {
        if was_rejected.load(std::sync::atomic::Ordering::Relaxed) {
            format!(
                "Force Push Required: the remote repository has commits that are not present locally. {}",
                e
            )
        } else {
            format!("Push failed: {}", e)
        }
    })?;

    let _ = std::fs::remove_dir_all(&work_dir);

    progress::emit_log(
        handle,
        "pushing",
        &format!("Successfully uploaded {} files", copied),
    );
    progress::emit_progress(handle, PushProgressPayload {
        phase: "done".into(),
        current: 100,
        total: 100,
        percent: 100,
        message: "Push complete!".into(),
        file: String::new(),
    });

    Ok(PushResult {
        success: true,
        files_pushed: copied as u32,
        files_cleaned,
        secrets_blocked: blocked,
        total_size_mb,
        clean_size_mb,
        lines_of_code,
        commit_sha: Some(commit_sha),
        error: None,
    })
}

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
    let user_name = prepared["user_name"].as_str().unwrap_or("LidPush").to_string();
    let user_email = prepared["user_email"]
        .as_str()
        .unwrap_or("lidpush@users.noreply.github.com")
        .to_string();

    let repo_full_name = req.repo_full_name.clone();
    let commit_message = req
        .commit_message
        .clone()
        .unwrap_or_else(|| "Push via LidPush".to_string());
    let upload_mode = req.upload_mode.clone().unwrap_or_else(|| "update".to_string());
    let force = req.force_push.unwrap_or(false) || upload_mode == "replace";
    let keep_vec = req.keep_files.clone().unwrap_or_default();
    let keep: HashSet<String> = keep_vec.iter().cloned().collect();
    let preview_secrets = req.preview_secrets.unwrap_or(0);
    let preview_loc = req.preview_lines_of_code.unwrap_or(0);
    let preview_total = req.preview_total_size_mb.unwrap_or(0);
    let preview_clean = req.preview_clean_size_mb.unwrap_or(0);
    let local_path = req.local_path.clone();
    let repo_full_name_for_record = repo_full_name.clone();
    let handle = state.handle.clone();

    let pushed = tokio::task::spawn_blocking(move || {
        do_local_push(
            &local_path,
            &repo_full_name,
            &default_branch,
            &gh_token,
            &commit_message,
            force,
            &keep,
            preview_secrets,
            preview_loc,
            preview_total,
            preview_clean,
            &user_name,
            &user_email,
            &Some(handle.clone()),
        )
    })
    .await;

    let result = match pushed {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return push_error(&e),
        Err(e) => return push_error(&e.to_string()),
    };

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

pub async fn cancel_push() -> impl IntoResponse {
    (StatusCode::OK, axum::Json(serde_json::json!({ "success": true }))).into_response()
}


fn token_file_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var("LOCALAPPDATA").ok();
    #[cfg(not(windows))]
    let base = std::env::var("XDG_DATA_HOME").ok();

    let dir = match base {
        Some(b) => PathBuf::from(b).join("LidPush"),
        None => return None,
    };
    Some(dir.join("session.dat"))
}

const TOKEN_XOR_KEY: &[u8] = b"LidPushLocalSessionV1";

fn obfuscate_token(data: &str) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
    let bytes = data.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    for (i, b) in bytes.iter().enumerate() {
        out.push(b ^ TOKEN_XOR_KEY[i % TOKEN_XOR_KEY.len()]);
    }
    STANDARD_NO_PAD.encode(out)
}

fn deobfuscate_token(data: &str) -> Option<String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
    let bytes = STANDARD_NO_PAD.decode(data.trim()).ok()?;
    let mut out = Vec::with_capacity(bytes.len());
    for (i, b) in bytes.iter().enumerate() {
        out.push(b ^ TOKEN_XOR_KEY[i % TOKEN_XOR_KEY.len()]);
    }
    String::from_utf8(out).ok()
}

fn save_token_file(token: &str) {
    if let Some(path) = token_file_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, obfuscate_token(token));
    }
}

fn load_token_file() -> Option<String> {
    let path = token_file_path()?;
    let raw = std::fs::read_to_string(&path).ok()?;
    deobfuscate_token(&raw)
}

pub fn store_token(token: &str) {
    save_token_file(token);
    if let Ok(entry) = keyring::Entry::new("lidpush", "app_token") {
        let _ = entry.set_password(token);
    }
}

pub fn get_stored_token() -> Option<String> {
    if let Ok(entry) = keyring::Entry::new("lidpush", "app_token") {
        if let Ok(t) = entry.get_password() {
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    load_token_file()
}

pub fn delete_token() {
    if let Ok(entry) = keyring::Entry::new("lidpush", "app_token") {
        let _ = entry.delete_password();
    }
    if let Some(path) = token_file_path() {
        let _ = std::fs::remove_file(path);
    }
}