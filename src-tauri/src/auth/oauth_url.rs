use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use std::sync::Arc;

use super::http::oauth_start_client;
use crate::server::AppState;

pub async fn get_oauth_url(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let callback_url = urlencoding::encode(&format!(
        "http://localhost:{}/auth/callback",
        state.callback_port
    ))
    .into_owned();
    let start_url = format!(
        "{}/api/auth/github/start?desktop=1&callback_url={}",
        state.backend_url, callback_url
    );
    let response = match oauth_start_client().get(start_url).send().await {
        Ok(response) => response,
        Err(error) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({
                    "error": format!("Cannot start GitHub authentication: {}", error)
                })),
            )
                .into_response();
        }
    };

    if !response.status().is_redirection() {
        return (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({
                "error": format!(
                    "GitHub authentication start returned HTTP {}",
                    response.status().as_u16()
                )
            })),
        )
            .into_response();
    }

    let Some(location) = response.headers().get(reqwest::header::LOCATION) else {
        return (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({
                "error": "GitHub authentication redirect is missing"
            })),
        )
            .into_response();
    };
    let Ok(location) = location.to_str() else {
        return (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({
                "error": "GitHub authentication redirect is invalid"
            })),
        )
            .into_response();
    };
    let Ok(mut authorize_url) = url::Url::parse(location) else {
        return (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({
                "error": "GitHub authentication URL is invalid"
            })),
        )
            .into_response();
    };

    let query_pairs = authorize_url
        .query_pairs()
        .filter(|(key, _)| key != "scope")
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    authorize_url.query_pairs_mut().clear();
    for (key, value) in query_pairs {
        authorize_url.query_pairs_mut().append_pair(&key, &value);
    }
    authorize_url
        .query_pairs_mut()
        .append_pair("scope", "repo user read:org");

    Json(serde_json::json!({
        "url": authorize_url.to_string(),
        "message": "Browser opened for authentication"
    }))
    .into_response()
}
