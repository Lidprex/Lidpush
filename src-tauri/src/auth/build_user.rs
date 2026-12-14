use crate::github::GitHubUser;

pub(super) fn build_user(v: &serde_json::Value) -> GitHubUser {
    GitHubUser {
        id: v["githubId"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        login: v["username"].as_str().unwrap_or("").to_string(),
        name: v["name"].as_str().map(String::from),
        avatar_url: v["avatarUrl"].as_str().unwrap_or("").to_string(),
        email: v["email"].as_str().map(String::from),
    }
}
