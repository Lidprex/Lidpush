use serde::{Deserialize, Serialize};

use crate::github::GitHubUser;

#[derive(Serialize)]
pub struct AuthStatus {
    pub authenticated: bool,
    pub user: Option<GitHubUser>,
    pub repo: Option<String>,
}

#[derive(Deserialize)]
pub struct PatRequest {
    pub token: String,
    pub repo: Option<String>,
}

#[derive(Deserialize)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub error: Option<String>,
    pub username: Option<String>,
}
