use axum::{
    extract::{State, Query},
    response::{IntoResponse, Redirect},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::collections::HashMap;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Sha256, Digest};
use rand::Rng;
use once_cell::sync::OnceCell;
use tauri::WebviewWindowBuilder;
use crate::server::AppState;
use std::sync::Mutex;
static OAUTH_LOCK: Mutex<()> = Mutex::new(());
use crate::github::{store_token, delete_token, get_stored_token, GitHubUser};
const CLIENT_ID: &str = "YOUR_GITHUB_CLIENT_ID";
const CLIENT_SECRET: &str = "YOUR_GITHUB_CLIENT_SECRET";
static OAUTH_STATE: OnceCell<parking_lot::Mutex<Option<String>>> = OnceCell::new();

fn get_state_store() -> &'static parking_lot::Mutex<Option<String>> {
    OAUTH_STATE.get_or_init(|| parking_lot::Mutex::new(None))
}

#[derive(Deserialize)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub state: Option<String>,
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
    let _lock = OAUTH_LOCK.lock().unwrap();
    
    let oauth_state: String = rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect();

    *get_state_store().lock() = Some(oauth_state.clone());

    let port = crate::SERVER_PORT.get().copied().unwrap_or(52189);
    let redirect_uri = format!("http://localhost:{}/auth/callback", port);

    let url = format!(
        "https://github.com/login/oauth/authorize?client_id={}&redirect_uri={}&scope=repo,user:email,read:org&state={}",
        CLIENT_ID,
        urlencoding::encode(&redirect_uri),
        oauth_state
    );

    let _ = open::that(&url);

    Json(serde_json::json!({
        "url": url,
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
        None => return axum::response::Html(error_page("No authorization code received")).into_response(),
    };

    let stored_state = get_state_store().lock().clone();
    if stored_state.as_deref() != params.state.as_deref() {
        return axum::response::Html(error_page("Invalid state — possible CSRF attack")).into_response();
    }
    *get_state_store().lock() = None;

    let port = crate::SERVER_PORT.get().copied().unwrap_or(52189);
    let redirect_uri = format!("http://localhost:{}/auth/callback", port);

    let client = reqwest::Client::new();
    let res = client
        .post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .header("User-Agent", "LidPush/1.0")
        .json(&serde_json::json!({
            "client_id": CLIENT_ID,
            "client_secret": CLIENT_SECRET,
            "code": code,
            "redirect_uri": redirect_uri
        }))
        .send()
        .await;

    let token = match res {
        Ok(r) => {
            let json: serde_json::Value = r.json().await.unwrap_or_default();
            match json["access_token"].as_str() {
                Some(t) => t.to_string(),
                None => return axum::response::Html(error_page("Failed to get access token")).into_response(),
            }
        }
        Err(e) => return axum::response::Html(error_page(&e.to_string())).into_response(),
    };

    store_token(&token);

    let mut user = fetch_github_user(&token).await;
    if let Some(ref mut u) = user {
        if u.email.is_none() {
            u.email = fetch_user_email(&token).await;
        }
        let _ = crate::db::save_user(u).await;
    }

    axum::response::Html(success_page(user.as_ref())).into_response()
}
pub async fn fetch_user_email(token: &str) -> Option<String> {
    let client = reqwest::Client::new();
    let emails: Vec<serde_json::Value> = client
        .get("https://api.github.com/user/emails")
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "LidPush/1.0")
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    
    emails.iter()
        .find(|e| e["primary"].as_bool().unwrap_or(false))
        .and_then(|e| e["email"].as_str().map(String::from))
}
pub async fn auth_status(
    State(_state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let token = get_stored_token();
    match token {
        Some(t) => {
            let mut user = fetch_github_user(&t).await;  
            if let Some(ref mut u) = user {
                if u.email.is_none() {
                    u.email = fetch_user_email(&t).await;  
                    let _ = crate::db::save_user(u).await;  
                }
            }
            Json(AuthStatus { authenticated: user.is_some(), user })
        }
        None => Json(AuthStatus { authenticated: false, user: None }),
    }
}
pub async fn logout(
    State(_state): State<Arc<AppState>>,
) -> impl IntoResponse {
    delete_token();
    Json(serde_json::json!({"success": true}))
}

pub async fn fetch_github_user(token: &str) -> Option<GitHubUser> {
    let client = reqwest::Client::new();
    client
        .get("https://api.github.com/user")
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "LidPush/1.0")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .ok()?
        .json::<GitHubUser>()
        .await
        .ok()
}

fn success_page(user: Option<&GitHubUser>) -> String {
    let name = user.map(|u| u.login.as_str()).unwrap_or("Developer");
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
  .close {{ margin-top: 24px; font-size: 12px; color: #50507a; }}
</style>
</head>
<body>
<div class="card">
  <div class="icon">✓</div>
  <h1>Welcome, {}!</h1>
  <p>Authentication successful. You can close this window.</p>
  <p class="close">This window will close automatically...</p>
</div>
<script>setTimeout(() => window.close(), 2000);</script>
</body>
</html>"#, name)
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
