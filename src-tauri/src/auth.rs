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

// OAuth is handled entirely by the backend, which owns the GitHub App
// credentials. This module only relays the flow: open the backend URL,
// exchange the one-time login code for an app token, and forward status
// checks. No GitHub secrets exist in this binary.

use axum::{
    extract::{State, Query},
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::server::AppState;
use crate::github::{store_token, delete_token, get_stored_token, GitHubUser};

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

#[derive(Deserialize)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct AuthStatus {
    pub authenticated: bool,
    pub user: Option<GitHubUser>,
}

pub async fn get_oauth_url(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    Json(serde_json::json!({
        "url": format!("{}/api/auth/github/start?desktop=1", state.backend_url),
        "message": "Browser opened for authentication"
    }))
}

pub async fn oauth_callback(
    State(state): State<Arc<AppState>>,
    Query(params): Query<CallbackParams>,
) -> impl IntoResponse {
    if let Some(err) = params.error {
        return axum::response::Html(error_page(&format!("GitHub error: {}", err))).into_response();
    }

    let code = match params.code {
        Some(c) => c,
        None => {
            return axum::response::Html(error_page("No login code received")).into_response()
        }
    };

    let resp = http_client()
        .post(format!("{}/api/auth/app_token", state.backend_url))
        .json(&serde_json::json!({ "code": code }))
        .send()
        .await;

    let username = match resp {
        Ok(r) if r.status().is_success() => {
            let json: serde_json::Value = r.json().await.unwrap_or_default();
            match json["appToken"].as_str() {
                Some(t) => {
                    store_token(t);
                    json["user"]["username"]
                        .as_str()
                        .unwrap_or("Developer")
                        .to_string()
                }
                None => {
                    return axum::response::Html(error_page("Failed to obtain app token"))
                        .into_response()
                }
            }
        }
        Ok(r) => {
            return axum::response::Html(error_page(&format!(
                "Login failed (HTTP {})",
                r.status().as_u16()
            )))
            .into_response()
        }
        Err(e) => {
            return axum::response::Html(error_page(&format!(
                "Cannot reach backend: {}",
                e
            )))
            .into_response()
        }
    };

    axum::response::Html(success_page(&username)).into_response()
}

pub async fn auth_status(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(token) = get_stored_token() else {
        return Json(AuthStatus {
            authenticated: false,
            user: None,
        })
        .into_response();
    };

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
                })
                .into_response();
            }
            delete_token();
            Json(AuthStatus {
                authenticated: false,
                user: None,
            })
            .into_response()
        }
        Ok(r) if r.status().as_u16() == 401 => {
            delete_token();
            Json(AuthStatus {
                authenticated: false,
                user: None,
            })
            .into_response()
        }
        Ok(_) => Json(AuthStatus {
            authenticated: false,
            user: None,
        })
        .into_response(),
        Err(_) => {
            Json(AuthStatus {
                authenticated: false,
                user: None,
            })
            .into_response()
        }
    }
}

pub async fn logout(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if let Some(token) = get_stored_token() {
        let _ = http_client()
            .post(format!("{}/api/auth/logout", state.backend_url))
            .bearer_auth(token)
            .send()
            .await;
    }
    delete_token();
    Json(serde_json::json!({ "success": true }))
}

fn build_user(v: &serde_json::Value) -> GitHubUser {
    GitHubUser {
        id: v["githubId"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        login: v["username"].as_str().unwrap_or("").to_string(),
        name: v["name"].as_str().map(String::from),
        avatar_url: v["avatarUrl"].as_str().unwrap_or("").to_string(),
        email: v["email"].as_str().map(String::from),
    }
}

fn success_page(username: &str) -> String {
    let site = crate::SITE_URL.get().cloned().unwrap_or_else(|| "http://localhost:5500".to_string());
    let redirect = format!(
        "{}?auth=success&open=app&username={}",
        site,
        username.replace([' ', '#', '%', '?', '&'], "_")
    );
    format!(r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>LidPush — Authenticated</title>
<style>
  * {{ margin: 0; padding: 0; box-sizing: border-box; }}
  body {{ background: #080812; color: #e4e4f4; font-family: system-ui; display: flex; align-items: center; justify-content: center; height: 100vh; }}
  .card {{ background: #0f0f1e; border: 1px solid #24244a; border-radius: 16px; padding: 40px; text-align: center; max-width: 360px; }}
  .icon {{ font-size: 48px; margin-bottom: 16px; }}
  h1 {{ font-size: 22px; margin-bottom: 8px; color: #38e5a0; }}
  p {{ color: #7a7aaa; font-size: 14px; }}
</style>
</head>
<body>
<div class="card">
  <div class="icon">✓</div>
  <h1>Welcome, {}!</h1>
  <p>Authentication successful. Sending you to the main site…</p>
</div>
<script>document.addEventListener("DOMContentLoaded", () => setTimeout(() => location.replace({:?}), 1500));</script>
</body>
</html>"#, username, redirect)
}

fn error_page(msg: &str) -> String {
    format!(r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>LidPush — Error</title>
<style>
  * {{ margin: 0; padding: 0; box-sizing: border-box; }}
  body {{ background: #080812; color: #e4e4f4; font-family: system-ui; display: flex; align-items: center; justify-content: center; height: 100vh; }}
  .card {{ background: #0f0f1e; border: 1px solid #24244a; border-radius: 16px; padding: 40px; text-align: center; max-width: 360px; }}
  h1 {{ font-size: 22px; margin-bottom: 8px; color: #fa6d6d; }}
  p {{ color: #7a7aaa; font-size: 14px; margin-top: 8px; }}
</style>
</head>
<body>
<div class="card">
  <h1>Authentication Failed</h1>
  <p>{}</p>
</div>
</body>
</html>"#, msg)
}