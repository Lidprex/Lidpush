use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{get_github_user, get_stored_token, http_client, validate_local_path};

static GITHUB_REPO_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"github\.com[/:]([\w.-]+)/([\w.-]+)").unwrap());

const MAX_SCAN_FILE_BYTES: u64 = 512 * 1024;
const MAX_MARKDOWN_FILES: usize = 6;

#[derive(Serialize, Clone)]
pub struct RepoCandidate {
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub html_url: String,
    pub source: String,
}

fn read_text(path: &Path) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_SCAN_FILE_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn push_candidate(
    text: &str,
    source: &str,
    candidates: &mut Vec<RepoCandidate>,
    seen: &mut HashSet<String>,
) {
    for caps in GITHUB_REPO_RE.captures_iter(text) {
        let Some(owner) = caps.get(1).map(|m| m.as_str().trim_matches('/')) else {
            continue;
        };
        let Some(name) = caps
            .get(2)
            .map(|m| m.as_str().trim_end_matches(".git").trim_end_matches('.'))
        else {
            continue;
        };
        if owner.is_empty()
            || name.is_empty()
            || matches!(owner, "." | "..")
            || matches!(name, "." | "..")
        {
            continue;
        }

        let full_name = format!("{}/{}", owner, name);
        if !seen.insert(full_name.to_lowercase()) {
            continue;
        }
        candidates.push(RepoCandidate {
            full_name,
            owner: owner.to_string(),
            name: name.to_string(),
            html_url: format!("https://github.com/{}/{}", owner, name),
            source: source.to_string(),
        });
    }
}

fn json_url_field(value: &serde_json::Value) -> Option<&str> {
    value.as_str().or_else(|| value["url"].as_str())
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
        } else if ch == '\'' && !in_double {
            in_single = !in_single;
        } else if ch == '#' && !in_single && !in_double {
            return &line[..idx];
        }
    }
    line
}

fn unquote_toml_value(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

fn collect_toml_values(
    text: &str,
    source: &str,
    targets: &[(&str, Option<&[&str]>)],
    candidates: &mut Vec<RepoCandidate>,
    seen: &mut HashSet<String>,
) {
    let mut section = String::new();
    for raw_line in text.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = unquote_toml_value(raw_key);
        let Some((_, allowed_keys)) = targets.iter().find(|(sec, _)| *sec == section) else {
            continue;
        };
        if let Some(keys) = allowed_keys {
            if !keys.contains(&key) {
                continue;
            }
        }
        push_candidate(unquote_toml_value(raw_val), source, candidates, seen);
    }
}

fn collect_go_mod(
    text: &str,
    candidates: &mut Vec<RepoCandidate>,
    seen: &mut HashSet<String>,
) {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("module")
            .filter(|r| r.starts_with(char::is_whitespace))
        {
            let module_path = rest.trim().trim_matches('"');
            push_candidate(module_path, "go.mod", candidates, seen);
        }
    }
}

fn markdown_files(root: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.eq_ignore_ascii_case("README.md") || name.eq_ignore_ascii_case("README") {
                continue;
            }
            files.push((name.to_string(), path));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files.truncate(MAX_MARKDOWN_FILES);
    files
}

fn collect_candidates(root: &Path) -> Vec<RepoCandidate> {
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();

    for (source, filename) in [("README.md", "README.md"), ("README", "README")] {
        if let Some(text) = read_text(&root.join(filename)) {
            push_candidate(&text, source, &mut candidates, &mut seen);
        }
    }

    for (name, path) in markdown_files(root) {
        if let Some(text) = read_text(&path) {
            push_candidate(&text, &name, &mut candidates, &mut seen);
        }
    }

    if let Some(text) = read_text(&root.join("package.json")) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            for key in ["repository", "homepage", "bugs", "description"] {
                if let Some(field) = json_url_field(&value[key]) {
                    push_candidate(field, "package.json", &mut candidates, &mut seen);
                }
            }
        }
    }

    if let Some(text) = read_text(&root.join("Cargo.toml")) {
        collect_toml_values(
            &text,
            "Cargo.toml",
            &[("package", Some(&["repository", "homepage"]))],
            &mut candidates,
            &mut seen,
        );
    }

    if let Some(text) = read_text(&root.join("pyproject.toml")) {
        collect_toml_values(
            &text,
            "pyproject.toml",
            &[
                ("project.urls", None),
                ("tool.poetry", Some(&["repository", "homepage"])),
            ],
            &mut candidates,
            &mut seen,
        );
    }

    if let Some(text) = read_text(&root.join("go.mod")) {
        collect_go_mod(&text, &mut candidates, &mut seen);
    }

    if let Some(text) = read_text(&root.join("composer.json")) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            for field in [
                value["homepage"].as_str(),
                value["support"]["source"].as_str(),
            ]
            .into_iter()
            .flatten()
            {
                push_candidate(field, "composer.json", &mut candidates, &mut seen);
            }
        }
    }

    if let Some(text) = read_text(&root.join(".git").join("config")) {
        push_candidate(&text, ".git/config", &mut candidates, &mut seen);
    }

    candidates
}

async fn allowed_owners(token: &str) -> HashSet<String> {
    let mut owners = HashSet::new();

    if let Ok(user) = get_github_user(token).await {
        if !user.login.is_empty() {
            owners.insert(user.login.to_lowercase());
        }
    }

    let resp = http_client()
        .get("https://api.github.com/user/orgs")
        .query(&[("per_page", "100")])
        .bearer_auth(token)
        .header(reqwest::header::USER_AGENT, "LidPush")
        .send()
        .await;

    if let Ok(response) = resp {
        if response.status().is_success() {
            let orgs: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
            for org in orgs {
                if let Some(login) = org["login"].as_str() {
                    if !login.is_empty() {
                        owners.insert(login.to_lowercase());
                    }
                }
            }
        }
    }

    owners
}

async fn verify_candidate(candidate: &RepoCandidate, token: &str) -> bool {
    let response = http_client()
        .get(format!(
            "https://api.github.com/repos/{}/{}",
            urlencoding::encode(&candidate.owner),
            urlencoding::encode(&candidate.name)
        ))
        .bearer_auth(token)
        .header(reqwest::header::USER_AGENT, "LidPush")
        .send()
        .await;

    matches!(response, Ok(response) if response.status().is_success())
}

#[tauri::command]
pub async fn detect_repo_for_path(path: String) -> Result<Option<RepoCandidate>, String> {
    let Some(token) = get_stored_token() else {
        return Ok(None);
    };
    let Ok(root) = validate_local_path(&path) else {
        return Ok(None);
    };

    let candidates = collect_candidates(&root);
    if candidates.is_empty() {
        return Ok(None);
    }

    let owners = allowed_owners(&token).await;
    for candidate in candidates {
        if !owners.contains(&candidate.owner.to_lowercase()) {
            continue;
        }
        if verify_candidate(&candidate, &token).await {
            return Ok(Some(candidate));
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_project_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lidpush_detect_{}_{}_{}",
            name,
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_from_package_json_fields() {
        let dir = temp_project_dir("pkg");
        std::fs::write(
            dir.join("package.json"),
            r#"{
                "repository": { "type": "git", "url": "git+https://github.com/acme/web-app.git" },
                "homepage": "https://github.com/acme/web-home#readme",
                "bugs": { "url": "https://github.com/acme/web-bugs/issues" },
                "description": "See https://github.com/acme/web-desc."
            }"#,
        )
        .unwrap();

        let candidates = collect_candidates(&dir);
        let names: Vec<&str> = candidates.iter().map(|c| c.full_name.as_str()).collect();
        assert_eq!(
            names,
            vec!["acme/web-app", "acme/web-home", "acme/web-bugs", "acme/web-desc"]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_from_cargo_toml_and_ignores_dependencies() {
        let dir = temp_project_dir("cargo");
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"[package]
name = "demo"
repository = "https://github.com/lidprex/lidpush"
homepage = "https://github.com/lidprex/lidpush-docs" # comment

[dependencies]
other = { git = "https://github.com/thirdparty/ignored" }
"#,
        )
        .unwrap();

        let candidates = collect_candidates(&dir);
        let names: Vec<&str> = candidates.iter().map(|c| c.full_name.as_str()).collect();
        assert_eq!(names, vec!["lidprex/lidpush", "lidprex/lidpush-docs"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_from_pyproject_toml() {
        let dir = temp_project_dir("pyproject");
        std::fs::write(
            dir.join("pyproject.toml"),
            r#"[project]
name = "pydemo"

[project.urls]
"Source Code" = "https://github.com/pyorg/pyrepo"

[tool.poetry]
repository = "https://github.com/pyorg/poetry-repo"
homepage = "https://github.com/pyorg/poetry-home"
"#,
        )
        .unwrap();

        let candidates = collect_candidates(&dir);
        let names: Vec<&str> = candidates.iter().map(|c| c.full_name.as_str()).collect();
        assert_eq!(
            names,
            vec!["pyorg/pyrepo", "pyorg/poetry-repo", "pyorg/poetry-home"]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_from_go_mod_composer_and_git_config() {
        let dir = temp_project_dir("multi");
        std::fs::write(
            dir.join("go.mod"),
            "module github.com/gopher/service/v2\n\nrequire github.com/other/dep v1.0.0\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("composer.json"),
            r#"{
                "homepage": "https://github.com/phporg/site",
                "support": { "source": "https://github.com/phporg/pkg" }
            }"#,
        )
        .unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(
            dir.join(".git").join("config"),
            "[remote \"origin\"]\n\turl = git@github.com:gitorg/my-repo.git\n",
        )
        .unwrap();

        let candidates = collect_candidates(&dir);
        let names: Vec<&str> = candidates.iter().map(|c| c.full_name.as_str()).collect();
        assert_eq!(
            names,
            vec!["gopher/service", "phporg/site", "phporg/pkg", "gitorg/my-repo"]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_from_markdown_and_deduplicates_case_insensitively() {
        let dir = temp_project_dir("md");
        std::fs::write(
            dir.join("README.md"),
            "Repo: https://github.com/Acme/App.git",
        )
        .unwrap();
        std::fs::write(
            dir.join("CONTRIBUTING.md"),
            "Duplicate: https://github.com/acme/app\nOther: https://github.com/acme/docs",
        )
        .unwrap();

        let candidates = collect_candidates(&dir);
        let names: Vec<&str> = candidates.iter().map(|c| c.full_name.as_str()).collect();
        assert_eq!(names, vec!["Acme/App", "acme/docs"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
