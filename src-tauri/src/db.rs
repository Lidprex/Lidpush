use serde::{Deserialize, Serialize};
use axum::{extract::State, response::IntoResponse, Json, http::StatusCode};
use std::sync::Arc;
use crate::server::AppState;
use crate::github::GitHubUser;
use tauri::Manager;

const NEON_URL: &str = "postgresql://user:password@host.neon.tech/lidpush?sslmode=require";

#[derive(Serialize, Deserialize)]
pub struct PushRecord {
    pub id: i64,
    pub repo_name: String,
    pub repo_url: String,
    pub is_private: bool,
    pub files_pushed: i32,
    pub files_cleaned: i32,
    pub secrets_blocked: i32,
    pub total_size_mb: i32,
    pub clean_size_mb: i32,
    pub lines_of_code: i32,
    pub created_at: String,
}

pub async fn init_db() -> Result<(), String> {
    let client = get_client().await?;

    client.execute(
        "CREATE TABLE IF NOT EXISTS users (
            id          SERIAL PRIMARY KEY,
            github_id   BIGINT UNIQUE NOT NULL,
            username    TEXT NOT NULL,
            avatar_url  TEXT,
            last_seen   TIMESTAMP DEFAULT NOW(),
            created_at  TIMESTAMP DEFAULT NOW()
         );",
        &[],
    ).await.map_err(|e| format!("Failed to create users table: {}", e))?;

    client.execute(
        "CREATE TABLE IF NOT EXISTS pushes (
            id               SERIAL PRIMARY KEY,
            repo_name        TEXT NOT NULL,
            files_pushed     INTEGER DEFAULT 0,
            files_cleaned    INTEGER DEFAULT 0,
            secrets_blocked  INTEGER DEFAULT 0,
            created_at       TIMESTAMP DEFAULT NOW()
         );",
        &[],
    ).await.map_err(|e| format!("Failed to create pushes table: {}", e))?;

    let _ = client.execute("ALTER TABLE users ADD COLUMN IF NOT EXISTS name TEXT;", &[]).await;
    let _ = client.execute("ALTER TABLE users ADD COLUMN IF NOT EXISTS email TEXT;", &[]).await;
    let _ = client.execute("ALTER TABLE pushes ADD COLUMN IF NOT EXISTS repo_url TEXT NOT NULL DEFAULT '';", &[]).await;
    let _ = client.execute("ALTER TABLE pushes ADD COLUMN IF NOT EXISTS is_private BOOLEAN DEFAULT FALSE;", &[]).await;
    let _ = client.execute("ALTER TABLE pushes ADD COLUMN IF NOT EXISTS total_size_mb INTEGER DEFAULT 0;", &[]).await;
    let _ = client.execute("ALTER TABLE pushes ADD COLUMN IF NOT EXISTS clean_size_mb INTEGER DEFAULT 0;", &[]).await;
    let _ = client.execute("ALTER TABLE pushes ADD COLUMN IF NOT EXISTS lines_of_code INTEGER DEFAULT 0;", &[]).await;
    let _ = client.execute("ALTER TABLE pushes ADD COLUMN IF NOT EXISTS github_id BIGINT;", &[]).await;

    log::info!("Database tables and migrations initialized successfully.");
    Ok(())
}

pub async fn save_user(user: &GitHubUser) -> Result<(), String> {
    let client = get_client().await?;
    client.execute(
        "INSERT INTO users (github_id, username, name, email, avatar_url)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (github_id) DO UPDATE
         SET username = $2, name = $3, email = $4, avatar_url = $5, last_seen = NOW()",
        &[&user.id, &user.login, &user.name, &user.email, &user.avatar_url],
    ).await.map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn save_push_record(
    files_pushed: u32,
    files_cleaned: u32,
    secrets_blocked: u32,
    repo_name: &str,
    repo_url: &str,
    is_private: bool,
    total_size_mb: u32,
    clean_size_mb: u32,
    lines_of_code: u32,
    github_id: Option<i64>,
) -> Result<(), String> {
    let client = get_client().await?;
    client.execute(
        "INSERT INTO pushes (repo_name, repo_url, is_private, files_pushed, files_cleaned, secrets_blocked, total_size_mb, clean_size_mb, lines_of_code, github_id, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, NOW())",
        &[
            &repo_name,
            &repo_url,
            &is_private,
            &(files_pushed as i32),
            &(files_cleaned as i32),
            &(secrets_blocked as i32),
            &(total_size_mb as i32),
            &(clean_size_mb as i32),
            &(lines_of_code as i32),
            &github_id,
        ],
    ).await.map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn get_push_history(
    State(_state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let token = crate::github::get_stored_token();
    let github_id = match token {
        Some(t) => {
            if let Some(user) = crate::auth::fetch_github_user(&t).await {
                Some(user.id)
            } else {
                None
            }
        }
        None => None,
    };

    match fetch_history(github_id).await {
        Ok(records) => (StatusCode::OK, Json(serde_json::json!({ "history": records }))).into_response(),
        Err(e) => {
            log::error!("Failed to fetch push history: {}", e);
            (StatusCode::OK, Json(serde_json::json!({ "history": [] }))).into_response()
        }
    }
}


async fn fetch_history(github_id: Option<i64>) -> Result<Vec<PushRecord>, String> {
    let client = get_client().await?;
    let rows = if let Some(gid) = github_id {
        client.query(
            "SELECT id::BIGINT, repo_name, repo_url, is_private, files_pushed, files_cleaned, secrets_blocked, total_size_mb, clean_size_mb, lines_of_code, created_at::text
             FROM pushes
             WHERE github_id = $1 OR github_id IS NULL
             ORDER BY created_at DESC LIMIT 50",
            &[&gid],
        ).await.map_err(|e| e.to_string())?
    } else {
        client.query(
            "SELECT id::BIGINT, repo_name, repo_url, is_private, files_pushed, files_cleaned, secrets_blocked, total_size_mb, clean_size_mb, lines_of_code, created_at::text
             FROM pushes ORDER BY created_at DESC LIMIT 50",
            &[],
        ).await.map_err(|e| e.to_string())?
    };

    let records = rows.iter().map(|row| PushRecord {
        id:               row.get(0),
        repo_name:        row.get(1),
        repo_url:         row.get(2),
        is_private:       row.get(3),
        files_pushed:     row.get(4),
        files_cleaned:    row.get(5),
        secrets_blocked:  row.get(6),
        total_size_mb:    row.get(7),
        clean_size_mb:    row.get(8),
        lines_of_code:    row.get(9),
        created_at:       row.get(10),
    }).collect();

    Ok(records)
}


async fn get_client() -> Result<tokio_postgres::Client, String> {
    let connector = native_tls::TlsConnector::builder()
        .build()
        .map_err(|e| e.to_string())?;
    let connector = postgres_native_tls::MakeTlsConnector::new(connector);

    let (client, connection) = tokio_postgres::connect(NEON_URL, connector)
        .await
        .map_err(|e| format!("DB connection failed: {}", e))?;

    tokio::spawn(async move {
        if let Err(e) = connection.await {
            log::error!("DB connection error: {}", e);
        }
    });

    Ok(client)
}

pub const SCHEMA: &str = "";
