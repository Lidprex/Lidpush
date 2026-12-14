use std::path::PathBuf;

use super::{http_client, AuthMode, GitHubUser};

fn token_file_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var("LOCALAPPDATA").ok();
    #[cfg(not(windows))]
    let base = std::env::var("XDG_DATA_HOME").ok();

    base.map(|b| PathBuf::from(b).join("LidPush").join("session.dat"))
}

const TOKEN_XOR_KEY: &[u8] = b"LidPushLocalSessionV1";

fn obfuscate_token(data: &str) -> String {
    use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine as _};
    let bytes = data.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    for (i, b) in bytes.iter().enumerate() {
        out.push(b ^ TOKEN_XOR_KEY[i % TOKEN_XOR_KEY.len()]);
    }
    STANDARD_NO_PAD.encode(out)
}

fn deobfuscate_token(data: &str) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine as _};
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
    if let Ok(entry) = keyring::Entry::new("lidpush", "auth_mode") {
        let _ = entry.set_password("app");
    }
}

pub fn store_pat(token: &str) {
    save_token_file(token);
    if let Ok(entry) = keyring::Entry::new("lidpush", "app_token") {
        let _ = entry.set_password(token);
    }
    if let Ok(entry) = keyring::Entry::new("lidpush", "auth_mode") {
        let _ = entry.set_password("pat");
    }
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
    if let Ok(entry) = keyring::Entry::new("lidpush", "auth_mode") {
        let _ = entry.delete_password();
    }
    if let Ok(entry) = keyring::Entry::new("lidpush", "pat_repo") {
        let _ = entry.delete_password();
    }
}

pub async fn get_github_user(token: &str) -> Result<GitHubUser, String> {
    let response = http_client()
        .get("https://api.github.com/user")
        .bearer_auth(token)
        .header(reqwest::header::USER_AGENT, "LidPush")
        .send()
        .await
        .map_err(|e| format!("Cannot reach GitHub: {}", e))?;

    if !response.status().is_success() {
        return Err(format!(
            "GitHub rejected the token (HTTP {})",
            response.status().as_u16()
        ));
    }

    let value: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub response: {}", e))?;

    Ok(GitHubUser {
        id: value["id"].as_i64().unwrap_or(0),
        login: value["login"].as_str().unwrap_or("").to_string(),
        name: value["name"].as_str().map(String::from),
        avatar_url: value["avatar_url"].as_str().unwrap_or("").to_string(),
        email: value["email"].as_str().map(String::from),
    })
}

pub async fn validate_github_repo(token: &str, repo: &str) -> Result<String, String> {
    let repo = repo.trim().trim_end_matches('/');
    let repo = repo
        .strip_prefix("https://github.com/")
        .or_else(|| repo.strip_prefix("http://github.com/"))
        .unwrap_or(repo)
        .trim_end_matches(".git");

    let mut parts = repo.split('/');
    let owner = parts.next().filter(|s| !s.is_empty());
    let name = parts.next().filter(|s| !s.is_empty());
    if owner.is_none() || name.is_none() || parts.next().is_some() {
        return Err("Use owner/repository or a GitHub repository URL".to_string());
    }

    let full_name = format!("{}/{}", owner.unwrap(), name.unwrap());
    let response = http_client()
        .get(format!(
            "https://api.github.com/repos/{}/{}",
            urlencoding::encode(owner.unwrap()),
            urlencoding::encode(name.unwrap())
        ))
        .bearer_auth(token)
        .header(reqwest::header::USER_AGENT, "LidPush")
        .send()
        .await
        .map_err(|e| format!("Cannot reach GitHub: {}", e))?;

    if !response.status().is_success() {
        return Err(format!(
            "Repository is not accessible with this token (HTTP {})",
            response.status().as_u16()
        ));
    }

    Ok(full_name)
}
