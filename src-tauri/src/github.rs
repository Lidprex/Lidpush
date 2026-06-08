use axum::{
    extract::{State, Query, Json},
    response::IntoResponse,
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::collections::HashMap;
use std::str::FromStr;
use base64::{Engine as _, engine::general_purpose};
use sha2::{Sha256, Digest};
use rand::Rng;

use crate::server::{AppState, verify_secret};
use crate::cleaner;
use crate::db;
use crate::progress::{self, PushProgressPayload};
use std::path::PathBuf;

fn validate_local_path(path: &str) -> Result<PathBuf, String> {
    let path_buf = PathBuf::from(path);
    
    if !path_buf.exists() {
        return Err(format!("Path does not exist: {}", path));
    }
    
    let canonical = path_buf.canonicalize()
        .map_err(|e| format!("Invalid path: {}", e))?;
    
    Ok(canonical)
}
const CLIENT_ID: &str = "YOUR_GITHUB_CLIENT_ID";
const REDIRECT_URI: &str = "http://localhost:52189/auth/callback";

#[derive(Serialize, Deserialize, Clone)]
pub struct GitHubUser {
    pub id: i64,
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: String,
    pub email: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Repo {
    pub id: i64,
    pub name: String,
    pub full_name: String,
    pub description: Option<String>,
    pub private: bool,
    pub html_url: String,
    pub updated_at: String,
    pub language: Option<String>,
    pub stargazers_count: u32,
    pub default_branch: String,
}

#[derive(Deserialize)]
pub struct PushRequest {
    pub secret: String,
    pub repo_full_name: String,  
    pub local_path: String,
    pub commit_message: Option<String>,
    pub clean_before_push: bool,
    pub is_private: Option<bool>,
    pub force_push: Option<bool>,
    pub preview_secrets: Option<u32>,
    pub preview_lines_of_code: Option<u32>,
    pub preview_total_size_mb: Option<u32>,
    pub preview_clean_size_mb: Option<u32>,
}

#[derive(Deserialize)]
pub struct CancelPushRequest {
    pub secret: String,
    pub repo_full_name: String,
}

#[derive(Deserialize)]
pub struct ScanRequest {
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


pub fn set_global_git_timeout() {
    std::env::set_var("GIT_HTTP_LOW_SPEED_LIMIT", "1000");
    std::env::set_var("GIT_HTTP_LOW_SPEED_TIME", "600");
}


pub fn check_force_push_needed_simple(
    local_path: &std::path::Path,
    repo_full_name: &str,
    token: &str,
    force: bool,
) -> Result<bool, String> {
    if force {
        return Ok(false);
    }

    let remote_sha = match get_remote_main_sha(repo_full_name, token) {
        Some(s) => s,
        None => return Ok(false),
    };

    let local_sha = if local_path.join(".git").exists() {
        use git2::Repository;
        Repository::open(local_path).ok().and_then(|repo| {
            repo.head().ok().and_then(|head| head.target().map(|o| o.to_string()))
        })
    } else {
        return Ok(false);
    };

    let Some(local) = local_sha else { return Ok(false); };
    
    if remote_sha == local {
        return Ok(false);
    }
    
    use git2::Repository;
    let repo = Repository::open(local_path).map_err(|e| e.to_string())?;
    let remote_oid = git2::Oid::from_str(&remote_sha).map_err(|e| e.to_string())?;
    let local_oid = git2::Oid::from_str(&local).map_err(|e| e.to_string())?;
    
    let remote_commit = repo.find_commit(remote_oid).ok();
    let local_commit = repo.find_commit(local_oid).ok();
    
    if let (Some(r), Some(l)) = (remote_commit, local_commit) {
        if let Ok(base) = repo.merge_base(r.id(), l.id()) {
            if base == l.id() {
                return Ok(true);
            }
        }
    } else if repo.find_commit(remote_oid).is_err() {
        return Ok(true);
    }
    
    Ok(false)
}

pub async fn list_repos(
    State(_state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let token = match get_stored_token() {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({"error": "not authenticated"}))).into_response(),
    };

    let page = params.get("page").cloned().unwrap_or_else(|| "1".to_string());
    let per_page = params.get("per_page").cloned().unwrap_or_else(|| "30".to_string());
    let visibility = params.get("visibility").cloned().unwrap_or_else(|| "all".to_string());
    let affiliation = params.get("affiliation").cloned().unwrap_or_else(|| "owner,collaborator".to_string());
    let org = params.get("org").cloned();

    let url = if let Some(org_name) = org {
        if !org_name.trim().is_empty() {
            let org_type = match visibility.as_str() {
                "public" => "public",
                "private" => "private",
                _ => "all",
            };
            format!(
                "https://api.github.com/orgs/{}/repos?sort=updated&per_page={}&page={}&type={}",
                org_name, per_page, page, org_type
            )
        } else {
            format!(
                "https://api.github.com/user/repos?sort=updated&per_page={}&page={}&visibility={}&affiliation={}",
                per_page, page, visibility, affiliation
            )
        }
    } else {
        format!(
            "https://api.github.com/user/repos?sort=updated&per_page={}&page={}&visibility={}&affiliation={}",
            per_page, page, visibility, affiliation
        )
    };

    let client = reqwest::Client::new();
    let res = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "LidPush/1.0")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await;

    match res {
        Ok(r) if r.status().is_success() => {
            let repos: Vec<serde_json::Value> = r.json().await.unwrap_or_default();
            (StatusCode::OK, axum::Json(serde_json::json!({"repos": repos}))).into_response()
        }
        Ok(r) => {
            let status = r.status().as_u16();
            (StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
             axum::Json(serde_json::json!({"error": "GitHub API error"}))).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR,
                   axum::Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

pub async fn list_orgs(
    State(_state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let token = match get_stored_token() {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({"error": "not authenticated"}))).into_response(),
    };

    let client = reqwest::Client::new();
    let res = client
        .get("https://api.github.com/user/orgs")
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "LidPush/1.0")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await;

    match res {
        Ok(r) if r.status().is_success() => {
            let orgs: Vec<serde_json::Value> = r.json().await.unwrap_or_default();
            (StatusCode::OK, axum::Json(serde_json::json!({"orgs": orgs}))).into_response()
        }
        Ok(r) => {
            let status = r.status().as_u16();
            (StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
             axum::Json(serde_json::json!({"error": "GitHub API error"}))).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR,
                   axum::Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

pub async fn get_repo(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let full_name = match params.get("full_name") {
        Some(n) => n.clone(),
        None => return (StatusCode::BAD_REQUEST, axum::Json(serde_json::json!({"error": "missing full_name"}))).into_response(),
    };

    let token = match get_stored_token() {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({"error": "not authenticated"}))).into_response(),
    };

    let client = reqwest::Client::new();
    let url = format!("https://api.github.com/repos/{}", full_name);
    let res = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "LidPush/1.0")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await;

    match res {
        Ok(r) if r.status().is_success() => {
            let repo: serde_json::Value = r.json().await.unwrap_or_default();
            (StatusCode::OK, axum::Json(repo)).into_response()
        }
        _ => (StatusCode::BAD_GATEWAY, axum::Json(serde_json::json!({"error": "failed"}))).into_response(),
    }
}

pub async fn push_project(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PushRequest>,
) -> impl IntoResponse {
    if req.secret != *state.secret {
        return (StatusCode::FORBIDDEN, axum::Json(PushResult {
            success: false,
            files_pushed: 0,
            files_cleaned: 0,
            secrets_blocked: 0,
            total_size_mb: 0,
            clean_size_mb: 0,
            lines_of_code: 0,
            commit_sha: None,
            error: Some("Unauthorized".to_string()),
        })).into_response();
    }

    let token = match get_stored_token() {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, axum::Json(PushResult {
            success: false, files_pushed: 0, files_cleaned: 0,
            secrets_blocked: 0, total_size_mb: 0, clean_size_mb: 0, lines_of_code: 0, commit_sha: None,
            error: Some("Not authenticated".to_string()),
        })).into_response(),
    };

    let user = crate::auth::fetch_github_user(&token).await;
    let github_id = user.as_ref().map(|u| u.id);
    let local_path = req.local_path.clone();
    let repo_full_name = req.repo_full_name.clone();
    let commit_msg = req.commit_message.clone()
        .unwrap_or_else(|| "Update via LidPush".to_string());
    let clean = req.clean_before_push;
    let is_private = req.is_private.unwrap_or(false);
    let force = req.force_push.unwrap_or(false);
    let preview_secrets = req.preview_secrets.unwrap_or(0);
    let preview_loc = req.preview_lines_of_code.unwrap_or(0);
    let preview_total_mb = req.preview_total_size_mb.unwrap_or(0);
    let preview_clean_mb = req.preview_clean_size_mb.unwrap_or(0);
    let app_handle = state.handle.clone();

    {
        let mut active = state.active_pushes.lock().unwrap();
        active.insert(repo_full_name.clone());
    }

    let repo_full_name_clone = repo_full_name.clone();
    let cancelled_pushes_clone = state.cancelled_pushes.clone();
    let result = tokio::task::spawn_blocking(move || {
        do_push(
            &local_path,
            &repo_full_name_clone,
            &token,
            &commit_msg,
            clean,
            user,
            force,
            cancelled_pushes_clone,
            Some(app_handle),
            preview_secrets,
            preview_loc,
            preview_total_mb,
            preview_clean_mb,
        )
    }).await;

    {
        let mut active = state.active_pushes.lock().unwrap();
        active.remove(&repo_full_name);
        let mut cancelled = state.cancelled_pushes.lock().unwrap();
        cancelled.remove(&repo_full_name);
    }

    match result {
        Ok(Ok(r)) => {
            match db::save_push_record(
                r.files_pushed,
                r.files_cleaned,
                r.secrets_blocked,
                &repo_full_name,
                &format!("https://github.com/{}", repo_full_name),
                is_private,
                r.total_size_mb,
                r.clean_size_mb,
                r.lines_of_code,
                github_id,
            ).await {
                Ok(()) => log::info!("Push record saved to database for {}", repo_full_name),
                Err(e) => log::error!("Failed to save push record: {}", e),
            }
            (StatusCode::OK, axum::Json(r)).into_response()
        }
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, axum::Json(PushResult {
            success: false, files_pushed: 0, files_cleaned: 0,
            secrets_blocked: 0, total_size_mb: 0, clean_size_mb: 0, lines_of_code: 0, commit_sha: None, error: Some(e),
        })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, axum::Json(PushResult {
            success: false, files_pushed: 0, files_cleaned: 0,
            secrets_blocked: 0, total_size_mb: 0, clean_size_mb: 0, lines_of_code: 0, commit_sha: None, error: Some(e.to_string()),
        })).into_response(),
    }
}

pub async fn cancel_push(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CancelPushRequest>,
) -> impl IntoResponse {
    if req.secret != state.secret {
        return (StatusCode::FORBIDDEN, "Unauthorized").into_response();
    }

    let mut cancelled = state.cancelled_pushes.lock().unwrap();
    cancelled.insert(req.repo_full_name.clone());

    (StatusCode::OK, "Cancelled").into_response()
}

pub async fn scan_project(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ScanRequest>,
) -> impl IntoResponse {
    if req.secret != *state.secret {
        return (StatusCode::FORBIDDEN, axum::Json(serde_json::json!({"error": "Unauthorized"}))).into_response();
    }

    let validated_path = match validate_local_path(&req.local_path) {
        Ok(p) => p,
        Err(e) => return (StatusCode::BAD_REQUEST, axum::Json(serde_json::json!({"error": e}))).into_response(),
    };
    
    let handle = state.handle.clone();
    let result = tokio::task::spawn_blocking(move || {
        cleaner::scan_project(validated_path.to_str().unwrap_or(""), Some(handle))
    }).await;

    match result {
        Ok(stats) => (StatusCode::OK, axum::Json(stats)).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, axum::Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

fn get_remote_main_sha(repo_full_name: &str, token: &str) -> Option<String> {
    let client = reqwest::blocking::Client::new();
    let url = format!("https://api.github.com/repos/{}/git/ref/heads/main", repo_full_name);
    let res = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "LidPush/1.0")
        .header("Accept", "application/vnd.github+json")
        .send()
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let json: serde_json::Value = res.json().ok()?;
    json["object"]["sha"].as_str().map(String::from)
}

fn run_git_operations(
    path: &std::path::Path,
    repo_full_name: &str,
    token: &str,
    commit_msg: &str,
    user: Option<GitHubUser>,
    files_cleaned: u32,
    secrets_blocked: u32,
    force: bool,
    cancelled_pushes: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    handle: Option<tauri::AppHandle>,
) -> Result<PushResult, String> {
    set_global_git_timeout();
    
    use git2::{Repository, Signature, PushOptions, RemoteCallbacks};
    
    if cancelled_pushes.lock().unwrap().contains(repo_full_name) {
        return Err("Push cancelled by user".to_string());
    }

    progress::emit_log(&handle, "git", "Staging files for commit...");
    progress::emit_progress(&handle, PushProgressPayload {
        phase: "git".into(),
        current: 0,
        total: 100,
        percent: 70,
        message: "Staging files...".into(),
        file: String::new(),
    });

    let repo = if path.join(".git").exists() {
        Repository::open(path).map_err(|e| e.to_string())?
    } else {
        Repository::init(path).map_err(|e| e.to_string())?
    };

    let remote_url = format!("https://github.com/{}.git", repo_full_name);
    let _ = repo.remote_set_url("origin", &remote_url);
    let mut remote = repo.find_remote("origin").map_err(|e| e.to_string())?;

    let mut index = repo.index().map_err(|e| e.to_string())?;
    index.add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)
        .map_err(|e| e.to_string())?;

    let mut to_remove = Vec::new();
    for i in 0..index.len() {
        if let Some(entry) = index.get(i) {
            let path_str = String::from_utf8_lossy(&entry.path);
            let full_file_path = path.join(path_str.as_ref());
            if !full_file_path.exists() {
                to_remove.push(std::path::PathBuf::from(path_str.into_owned()));
            }
        }
    }
    for p in to_remove {
        let _ = index.remove(&p, 0);
    }

    index.write().map_err(|e| e.to_string())?;

    let files_pushed = index.len() as u32;

    progress::emit_log(&handle, "git", &format!("Committing {} files...", files_pushed));
    progress::emit_progress(&handle, PushProgressPayload {
        phase: "git".into(),
        current: files_pushed as u64,
        total: files_pushed as u64,
        percent: 80,
        message: format!("Committing {} files", files_pushed),
        file: String::new(),
    });

    if cancelled_pushes.lock().unwrap().contains(repo_full_name) {
        return Err("Push cancelled by user".to_string());
    }

    let oid = index.write_tree().map_err(|e| e.to_string())?;
    let tree = repo.find_tree(oid).map_err(|e| e.to_string())?;

    let sig_name = user.as_ref()
        .and_then(|u| u.name.clone())
        .unwrap_or_else(|| user.as_ref().map(|u| u.login.clone()).unwrap_or_else(|| "LidPush".to_string()));

    let sig_email = user.as_ref()
        .and_then(|u| u.email.clone())
        .unwrap_or_else(|| user.as_ref().map(|u| format!("{}@users.noreply.github.com", u.login)).unwrap_or_else(|| "lidpush@lidprex.com".to_string()));

    let sig = Signature::now(&sig_name, &sig_email)
        .map_err(|e| e.to_string())?;

    let commit_sha = match repo.head() {
        Ok(head) => {
            let parent = repo.find_commit(head.target().unwrap())
                .map_err(|e| e.to_string())?;
            let oid = repo.commit(Some("HEAD"), &sig, &sig, commit_msg, &tree, &[&parent])
                .map_err(|e| e.to_string())?;
            oid.to_string()
        }
        Err(_) => {
            let oid = repo.commit(Some("HEAD"), &sig, &sig, commit_msg, &tree, &[])
                .map_err(|e| e.to_string())?;
            oid.to_string()
        }
    };

    if let Ok(commit) = repo.head().and_then(|h| h.peel_to_commit()) {
        let _ = repo.branch("main", &commit, true);
        let _ = repo.set_head("refs/heads/main");
    }

    if cancelled_pushes.lock().unwrap().contains(repo_full_name) {
        return Err("Push cancelled by user".to_string());
    }

    progress::emit_log(&handle, "pushing", "Uploading to GitHub...");
    progress::emit_progress(&handle, PushProgressPayload {
        phase: "pushing".into(),
        current: 0,
        total: 100,
        percent: 85,
        message: "Uploading to GitHub...".into(),
        file: String::new(),
    });

    let token_clone = token.to_string();
    let cancelled_pushes_clone1 = cancelled_pushes.clone();
    let cancelled_pushes_clone2 = cancelled_pushes.clone();
    let repo_name_clone1 = repo_full_name.to_string();
    let repo_name_clone2 = repo_full_name.to_string();
    let handle_clone = handle.clone();

    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |_, _, _| {
        if cancelled_pushes_clone1.lock().unwrap().contains(&repo_name_clone1) {
            return Err(git2::Error::from_str("Push cancelled by user"));
        }
        git2::Cred::userpass_plaintext("x-access-token", &token_clone)
    });

    callbacks.transfer_progress(move |stats| {
        let pct = if stats.total_objects() > 0 {
            ((stats.received_objects() + stats.indexed_objects()) * 100 / stats.total_objects()).min(99) as u8
        } else {
            90
        };
        progress::emit_progress(&handle_clone, PushProgressPayload {
            phase: "pushing".into(),
            current: stats.received_objects() as u64,
            total: stats.total_objects() as u64,
            percent: pct.max(85),
            message: format!("Uploading {}/{} objects", stats.received_objects(), stats.total_objects()),
            file: String::new(),
        });
        true
    });

    callbacks.push_update_reference(move |_, status| {
        if cancelled_pushes_clone2.lock().unwrap().contains(&repo_name_clone2) {
            return Err(git2::Error::from_str("Push cancelled by user"));
        }
        if let Some(msg) = status {
            return Err(git2::Error::from_str(msg));
        }
        Ok(())
    });

    let mut push_opts = PushOptions::new();
    push_opts.remote_callbacks(callbacks);
    push_opts.packbuilder_parallelism(4);

    let refspec = if force {
        "+refs/heads/main:refs/heads/main"
    } else {
        "refs/heads/main:refs/heads/main"
    };

    remote.push(
        &[refspec],
        Some(&mut push_opts),
    ).map_err(|e| format!("Push failed: {}", e))?;

    progress::emit_progress(&handle, PushProgressPayload {
        phase: "done".into(),
        current: 100,
        total: 100,
        percent: 100,
        message: "Push complete!".into(),
        file: String::new(),
    });
    progress::emit_log(&handle, "pushing", &format!("Successfully uploaded {} files", files_pushed));

    Ok(PushResult {
        success: true,
        files_pushed,
        files_cleaned,
        secrets_blocked,
        total_size_mb: 0,
        clean_size_mb: 0,
        lines_of_code: 0,
        commit_sha: Some(commit_sha),
        error: None,
    })
}

fn do_push(
    local_path: &str,
    repo_full_name: &str,
    token: &str,
    commit_msg: &str,
    clean: bool,
    user: Option<GitHubUser>,
    force: bool,
    cancelled_pushes: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    handle: Option<tauri::AppHandle>,
    preview_secrets: u32,
    preview_loc: u32,
    preview_total_mb: u32,
    preview_clean_mb: u32,
) -> Result<PushResult, String> {
    let validated_path = validate_local_path(local_path)?;
    let path = validated_path.as_path(); 
    if !path.exists() {
        return Err("Local path does not exist".to_string());
    }

    if cancelled_pushes.lock().unwrap().contains(repo_full_name) {
        return Err("Push cancelled by user".to_string());
    }

    progress::emit_log(&handle, "preparing", &format!("Starting push to {}...", repo_full_name));
    progress::emit_progress(&handle, PushProgressPayload {
        phase: "preparing".into(),
        current: 0,
        total: 100,
        percent: 2,
        message: "Checking remote repository...".into(),
        file: String::new(),
    });

    match check_force_push_needed_simple(path, repo_full_name, token, force) {
        Ok(needs_force) => {
            if needs_force && !force {
                progress::emit_alert(&handle, "force_push",
                    "Force Push Required",
                    "Remote has commits not present locally. Confirm to overwrite.");
                return Err("FORCE_PUSH_REQUIRED".to_string());
            }
        }
        Err(e) => {
            progress::emit_log(&handle, "warning", &format!("Could not check force push: {}", e));
        }
    }

    if clean {
        let folder_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project");

        let temp_dir = std::env::temp_dir();
        let cache_dir = temp_dir.join(format!("{}_lidpush_clean_chas", folder_name));

        if cache_dir.exists() {
            let _ = std::fs::remove_dir_all(&cache_dir);
        }
        std::fs::create_dir_all(&cache_dir).map_err(|e| format!("Failed to create cache directory: {}", e))?;

        if cancelled_pushes.lock().unwrap().contains(repo_full_name) {
            let _ = std::fs::remove_dir_all(&cache_dir);
            return Err("Push cancelled by user".to_string());
        }

        let (files_cleaned, secrets_blocked, lines_of_code, total_size_mb, clean_size_mb, _clean_files) =
            cleaner::copy_clean_project(
                local_path,
                cache_dir.to_str().unwrap_or(""),
                handle.clone(),
                true,
                preview_secrets,
                preview_loc,
            )?;

        let total_size_mb = if preview_total_mb > 0 { preview_total_mb } else { total_size_mb };
        let clean_size_mb = if preview_clean_mb > 0 { preview_clean_mb } else { clean_size_mb };

        if cancelled_pushes.lock().unwrap().contains(repo_full_name) {
            let _ = std::fs::remove_dir_all(&cache_dir);
            return Err("Push cancelled by user".to_string());
        }

        let mut res = run_git_operations(
            &cache_dir,
            repo_full_name,
            token,
            commit_msg,
            user,
            files_cleaned,
            secrets_blocked,
            force,
            cancelled_pushes.clone(),
            handle.clone(),
        );

        if let Ok(ref mut r) = res {
            r.total_size_mb = total_size_mb;
            r.clean_size_mb = clean_size_mb;
            r.lines_of_code = lines_of_code;
            r.secrets_blocked = secrets_blocked;
        }

        let _ = std::fs::remove_dir_all(&cache_dir);
        res
    } else {
        let mut res = run_git_operations(
            path,
            repo_full_name,
            token,
            commit_msg,
            user,
            0,
            preview_secrets,
            force,
            cancelled_pushes.clone(),
            handle.clone(),
        );
        if let Ok(ref mut r) = res {
            r.total_size_mb = preview_total_mb;
            r.clean_size_mb = preview_total_mb;
            r.lines_of_code = preview_loc;
            r.secrets_blocked = preview_secrets;
        }
        res
    }
}

pub fn store_token(token: &str) {
    let entry = keyring::Entry::new("lidpush", "github_token").unwrap();
    let _ = entry.set_password(token);
}

pub fn get_stored_token() -> Option<String> {
    let entry = keyring::Entry::new("lidpush", "github_token").ok()?;
    entry.get_password().ok()
}

pub fn delete_token() {
    if let Ok(entry) = keyring::Entry::new("lidpush", "github_token") {
        let _ = entry.delete_password();
    }
}
