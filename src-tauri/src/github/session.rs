use std::path::PathBuf;

use super::{http_client, AuthMode, GitHubUser};
use zeroize::Zeroizing;

const LEGACY_SESSION_FILE: &str = "session.dat";

pub fn redact(text: &str) -> String {
    let mut result = text.to_string();
    for marker in ["ghp_", "github_pat_", "gho_", "ghu_", "ghs_", "ghr_"] {
        while let Some(start) = result.find(marker) {
            let remaining = &result[start..];
            let value_end = remaining
                .find(|c: char| c.is_whitespace() || matches!(c, '@' | '\'' | '"' | ',' | ';'))
                .unwrap_or(remaining.len());
            let absolute_end = start + value_end;
            result.replace_range(start..absolute_end, "[REDACTED]");
        }
    }
    for marker in ["Bearer ", "bearer ", "x-access-token:"] {
        while let Some(start) = result.find(marker) {
            let value_start = start + marker.len();
            let remaining = &result[value_start..];
            let value_end = remaining
                .find(|c: char| c.is_whitespace() || c == '@')
                .unwrap_or(remaining.len());
            let absolute_end = value_start + value_end;
            result.replace_range(value_start..absolute_end, "[REDACTED]");
        }
    }
    result
}

fn legacy_session_file_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base: Option<PathBuf> = None;

    base.map(|base| base.join("LidPush").join(LEGACY_SESSION_FILE))
}

/// One-time cleanup for the old XOR/base64 session file.
///
/// Tokens are only ever read from and written to the OS credential store.
pub fn remove_legacy_session_file() {
    if let Some(path) = legacy_session_file_path() {
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn store_token_with_mode(token: &str, mode: &str) {
    let token = Zeroizing::new(token.to_string());
    if let Ok(entry) = keyring::Entry::new("lidpush", "app_token") {
        let _ = entry.set_password(token.as_str());
    }
    if let Ok(entry) = keyring::Entry::new("lidpush", "auth_mode") {
        let _ = entry.set_password(mode);
    }
}

pub fn store_token(token: &str) {
    store_token_with_mode(token, "app");
}

pub fn store_pat(token: &str) {
    store_token_with_mode(token, "pat");
}

pub fn store_pat_repo(repo: Option<&str>) {
    if let Ok(entry) = keyring::Entry::new("lidpush", "pat_repo") {
        if let Some(repo) = repo {
            let _ = entry.set_password(repo);
        } else {
            let _ = entry.delete_password();
        }
    }
}

pub fn get_pat_repo() -> Option<String> {
    keyring::Entry::new("lidpush", "pat_repo")
        .ok()
        .and_then(|entry| entry.get_password().ok())
        .filter(|repo| !repo.is_empty())
}

pub fn get_auth_mode() -> AuthMode {
    if let Ok(entry) = keyring::Entry::new("lidpush", "auth_mode") {
        if entry.get_password().ok().as_deref() == Some("pat") {
            return AuthMode::Pat;
        }
    }
    AuthMode::App
}

pub fn get_stored_token() -> Option<String> {
    let entry = keyring::Entry::new("lidpush", "app_token").ok()?;
    let token = Zeroizing::new(entry.get_password().ok()?);
    if token.is_empty() {
        return None;
    }
    Some(token.as_str().to_string())
}

pub fn delete_token() {
    for key in ["app_token", "auth_mode", "pat_repo"] {
        if let Ok(entry) = keyring::Entry::new("lidpush", key) {
            let _ = entry.delete_password();
        }
    }
    remove_legacy_session_file();
}

pub async fn get_github_user(token: &str) -> Result<GitHubUser, String> {
    let response = http_client()
        .get("https://api.github.com/user")
        .bearer_auth(token)
        .header(reqwest::header::USER_AGENT, "LidPush")
        .send()
        .await
        .map_err(|e| redact(&format!("Cannot reach GitHub: {}", e)))?;

    if !response.status().is_success() {
        return Err(format!(
            "GitHub rejected the token (HTTP {})",
            response.status().as_u16()
        ));
    }

    let value: serde_json::Value = response
        .json()
        .await
        .map_err(|e| redact(&format!("Invalid GitHub response: {}", e)))?;

    let email = match value["email"].as_str() {
        Some(public) => Some(public.to_string()),
        None => primary_email(token).await,
    };

    Ok(GitHubUser {
        id: value["id"].as_i64().unwrap_or(0),
        login: value["login"].as_str().unwrap_or("").to_string(),
        name: value["name"].as_str().map(String::from),
        avatar_url: value["avatar_url"].as_str().unwrap_or("").to_string(),
        email,
    })
}

/// `/user` hides private emails. Needs the `user:email` scope.
async fn primary_email(token: &str) -> Option<String> {
    let response = http_client()
        .get("https://api.github.com/user/emails")
        .bearer_auth(token)
        .header(reqwest::header::USER_AGENT, "LidPush")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let emails: Vec<serde_json::Value> = response.json().await.ok()?;
    emails
        .iter()
        .find(|e| e["primary"] == true && e["verified"] == true)
        .and_then(|e| e["email"].as_str())
        .map(String::from)
}

pub async fn validate_github_repo(token: &str, repo: &str) -> Result<String, String> {
    let repo = repo.trim().trim_end_matches('/');
    let repo = repo
        .strip_prefix("https://github.com/")
        .or_else(|| repo.strip_prefix("http://github.com/"))
        .unwrap_or(repo)
        .trim_end_matches(".git");

    let mut parts = repo.split('/');
    let (Some(owner), Some(name)) = (
        parts.next().filter(|s| !s.is_empty()),
        parts.next().filter(|s| !s.is_empty()),
    ) else {
        return Err("Use owner/repository or a GitHub repository URL".to_string());
    };
    if parts.next().is_some() {
        return Err("Use owner/repository or a GitHub repository URL".to_string());
    }

    let full_name = format!("{}/{}", owner, name);
    let response = http_client()
        .get(format!(
            "https://api.github.com/repos/{}/{}",
            urlencoding::encode(owner),
            urlencoding::encode(name)
        ))
        .bearer_auth(token)
        .header(reqwest::header::USER_AGENT, "LidPush")
        .send()
        .await
        .map_err(|e| redact(&format!("Cannot reach GitHub: {}", e)))?;

    if !response.status().is_success() {
        return Err(format!(
            "Repository is not accessible with this token (HTTP {})",
            response.status().as_u16()
        ));
    }

    Ok(full_name)
}
