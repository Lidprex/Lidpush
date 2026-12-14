use super::http::http_client;
use crate::github::store_token;

pub(super) async fn exchange_callback_code(
    backend_url: &str,
    code: &str,
) -> Result<String, String> {
    let response = http_client()
        .post(format!("{}/api/auth/app_token", backend_url))
        .json(&serde_json::json!({ "code": code }))
        .send()
        .await
        .map_err(|error| format!("Cannot reach backend: {}", error))?;
    if !response.status().is_success() {
        return Err(format!(
            "Login failed (HTTP {})",
            response.status().as_u16()
        ));
    }
    let payload: serde_json::Value = response
        .json()
        .await
        .map_err(|error| format!("Invalid backend response: {}", error))?;
    let token = payload["appToken"]
        .as_str()
        .ok_or_else(|| "Failed to obtain app token".to_string())?;
    store_token(token);
    Ok(payload["user"]["username"]
        .as_str()
        .unwrap_or("Developer")
        .to_string())
}
