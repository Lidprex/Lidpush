use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
};
use std::collections::HashMap;
use std::sync::Arc;

use super::{
    build_gh_query, get_auth_mode, get_github_user, get_stored_token, http_client, relay,
    relay_list, relay_object, relay_search, AuthMode,
};
use crate::server::AppState;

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
    if get_auth_mode() == AuthMode::Pat {
        if let Some(search) = params.get("q").filter(|v| !v.trim().is_empty()) {
            let login = match get_github_user(&token).await {
                Ok(user) => user.login,
                Err(error) => {
                    return (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(serde_json::json!({ "error": error })),
                    )
                        .into_response();
                }
            };
            let scope = params
                .get("org")
                .map(|org| format!("org:{org}"))
                .unwrap_or_else(|| format!("user:{login}"));
            let query = format!("{} {}", search.trim(), scope);
            return relay_search(
                http_client()
                    .get("https://api.github.com/search/repositories")
                    .bearer_auth(token)
                    .header(reqwest::header::USER_AGENT, "LidPush")
                    .query(&[
                        ("q", query.as_str()),
                        ("sort", "updated"),
                        ("order", "desc"),
                        ("per_page", "100"),
                    ])
                    .send()
                    .await,
            )
            .await;
        }
        let org = params.get("org").map(String::as_str);
        let url = if let Some(org) = org {
            format!(
                "https://api.github.com/orgs/{}/repos",
                urlencoding::encode(org)
            )
        } else {
            "https://api.github.com/user/repos".to_string()
        };
        let query = build_gh_query(&params)
            .into_iter()
            .filter(|(key, _)| *key != "org" && *key != "q")
            .collect::<Vec<_>>();
        return relay_list(
            http_client()
                .get(url)
                .bearer_auth(token)
                .header(reqwest::header::USER_AGENT, "LidPush")
                .query(&query)
                .send()
                .await,
            "repos",
        )
        .await;
    }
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
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let Some(token) = get_stored_token() else {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(serde_json::json!({ "error": "not authenticated" })),
        )
            .into_response();
    };
    if get_auth_mode() == AuthMode::Pat {
        return relay_list(
            http_client()
                .get("https://api.github.com/user/orgs")
                .bearer_auth(token)
                .header(reqwest::header::USER_AGENT, "LidPush")
                .query(&build_gh_query(&params))
                .send()
                .await,
            "orgs",
        )
        .await;
    }
    relay(
        http_client()
            .get(format!("{}/api/github/orgs", state.backend_url))
            .bearer_auth(token)
            .query(&build_gh_query(&params))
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
    if get_auth_mode() == AuthMode::Pat {
        let Some((owner, name)) = full_name.split_once('/') else {
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({ "error": "invalid repository" })),
            )
                .into_response();
        };
        return relay_object(
            http_client()
                .get(format!(
                    "https://api.github.com/repos/{}/{}",
                    urlencoding::encode(owner),
                    urlencoding::encode(name)
                ))
                .bearer_auth(token)
                .header(reqwest::header::USER_AGENT, "LidPush")
                .send()
                .await,
            "repo",
        )
        .await;
    }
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

pub async fn push_history(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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
