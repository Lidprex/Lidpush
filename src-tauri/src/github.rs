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

mod push;
mod repos;
mod session;

use axum::{http::StatusCode, response::IntoResponse};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub use push::{cancel_push, list_push_files, scan_project, upload_project};
pub use repos::{get_repo, list_orgs, list_repos, push_history};
pub use session::{
    delete_token, get_auth_mode, get_github_user, get_pat_repo, get_stored_token, store_pat,
    store_pat_repo, store_token, validate_github_repo,
};

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

#[derive(Serialize, Deserialize, Clone)]
pub struct GitHubUser {
    pub id: i64,
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: String,
    pub email: Option<String>,
}

#[derive(PartialEq, Eq)]
pub enum AuthMode {
    App,
    Pat,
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

pub(super) fn validate_local_path(path: &str) -> Result<PathBuf, String> {
    let path_buf = PathBuf::from(path);
    if !path_buf.exists() {
        return Err(format!("Path does not exist: {}", path));
    }
    path_buf
        .canonicalize()
        .map_err(|e| format!("Invalid path: {}", e))
}

pub(super) fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

pub(super) fn push_error(msg: &str) -> axum::response::Response {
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

pub(super) fn push_unauthorized(msg: &str) -> axum::response::Response {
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

pub(super) async fn relay(
    resp: Result<reqwest::Response, reqwest::Error>,
) -> axum::response::Response {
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

pub(super) async fn relay_list(
    resp: Result<reqwest::Response, reqwest::Error>,
    key: &str,
) -> axum::response::Response {
    match resp {
        Ok(r) => {
            let status = r.status();
            let body: serde_json::Value = r
                .json()
                .await
                .unwrap_or_else(|_| serde_json::json!({ "error": "bad GitHub response" }));
            if status.is_success() {
                (status, axum::Json(serde_json::json!({ key: body }))).into_response()
            } else {
                (status, axum::Json(body)).into_response()
            }
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            axum::Json(serde_json::json!({ "error": format!("GitHub unreachable: {}", e) })),
        )
            .into_response(),
    }
}

pub(super) async fn relay_object(
    resp: Result<reqwest::Response, reqwest::Error>,
    key: &str,
) -> axum::response::Response {
    match resp {
        Ok(r) => {
            let status = r.status();
            let body: serde_json::Value = r
                .json()
                .await
                .unwrap_or_else(|_| serde_json::json!({ "error": "bad GitHub response" }));
            if status.is_success() {
                (status, axum::Json(serde_json::json!({ key: body }))).into_response()
            } else {
                (status, axum::Json(body)).into_response()
            }
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            axum::Json(serde_json::json!({ "error": format!("GitHub unreachable: {}", e) })),
        )
            .into_response(),
    }
}

pub(super) async fn relay_search(
    resp: Result<reqwest::Response, reqwest::Error>,
) -> axum::response::Response {
    match resp {
        Ok(r) => {
            let status = r.status();
            let body: serde_json::Value = r
                .json()
                .await
                .unwrap_or_else(|_| serde_json::json!({ "error": "bad GitHub response" }));
            if status.is_success() {
                let items = body["items"].as_array().cloned().unwrap_or_default();
                (status, axum::Json(serde_json::json!({ "repos": items }))).into_response()
            } else {
                (status, axum::Json(body)).into_response()
            }
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            axum::Json(serde_json::json!({ "error": format!("GitHub unreachable: {}", e) })),
        )
            .into_response(),
    }
}

pub(super) fn build_gh_query(params: &HashMap<String, String>) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    for key in [
        "org",
        "visibility",
        "affiliation",
        "type",
        "page",
        "per_page",
        "q",
        "sort",
        "direction",
    ] {
        if let Some(v) = params.get(key) {
            if !v.trim().is_empty() {
                out.push((key, v.trim()));
            }
        }
    }
    out
}
