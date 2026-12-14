use axum::{response::IntoResponse, Json};

use super::types::PatRequest;
use crate::github::{get_github_user, store_pat, store_pat_repo, validate_github_repo};

pub async fn authenticate_pat(Json(request): Json<PatRequest>) -> impl IntoResponse {
    let token = request.token.trim();
    if token.is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Personal access token is required" })),
        )
            .into_response();
    }

    let user = match get_github_user(token).await {
        Ok(user) => user,
        Err(e) => {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "error": e })),
            )
                .into_response();
        }
    };

    let repo = match request.repo.as_deref().filter(|v| !v.trim().is_empty()) {
        Some(repo) => match validate_github_repo(token, repo).await {
            Ok(repo) => Some(repo),
            Err(e) => {
                return (
                    axum::http::StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": e })),
                )
                    .into_response();
            }
        },
        None => None,
    };

    store_pat(token);
    store_pat_repo(repo.as_deref());
    Json(serde_json::json!({ "user": user, "repo": repo })).into_response()
}
