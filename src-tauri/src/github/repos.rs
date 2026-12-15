use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
};
use std::collections::HashMap;
use std::sync::Arc;

use super::{
    build_gh_query, get_auth_mode, get_stored_token, http_client, relay, relay_search,
    relay_wrapped, AuthMode,
};
use crate::server::AppState;

fn unauthorized() -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(serde_json::json!({ "error": "not authenticated" })),
    )
        .into_response()
}

pub async fn list_repos(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let Some(token) = get_stored_token() else {
        return unauthorized();
    };

    if get_auth_mode() == AuthMode::Pat {
        if let Some(q) = params.get("q").map(|q| q.trim()).filter(|q| !q.is_empty()) {
            let query = format!("{} in:name", q);
            let mut search_params = build_gh_query(&params)
                .into_iter()
                .filter(|(key, _)| matches!(*key, "sort" | "direction" | "per_page" | "page"))
                .collect::<Vec<_>>();
            search_params.push(("q", query.as_str()));
            return relay_search(
                http_client()
                    .get("https://api.github.com/search/repositories")
                    .bearer_auth(token)
                    .header(reqwest::header::USER_AGENT, "LidPush")
                    .query(&search_params)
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
        return relay_wrapped(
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
        return unauthorized();
    };
    if get_auth_mode() == AuthMode::Pat {
        return relay_wrapped(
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
        return unauthorized();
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
        return relay_wrapped(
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
        return unauthorized();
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
