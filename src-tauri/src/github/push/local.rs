use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use git2::{
    Cred, Direction, FetchOptions, ObjectFormat, PushOptions, RemoteCallbacks, Repository,
    RepositoryInitOptions, Signature,
};
use zeroize::Zeroizing;

use super::super::{validate_local_path, PushResult};
use crate::cleaner;
use crate::progress::{self, PushProgressPayload};

fn work_dir_for(path: &Path) -> Result<PathBuf, String> {
    let folder_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project");
    Ok(std::env::temp_dir().join(format!(
        "{}_lidpush_push_{}_{}",
        folder_name,
        std::process::id(),
        uuid::Uuid::new_v4()
    )))
}

fn init_work_repo(path: &Path, format: ObjectFormat) -> Result<Repository, String> {
    if path.exists() {
        let _ = std::fs::remove_dir_all(path);
    }
    std::fs::create_dir_all(path).map_err(|e| format!("Failed to create work directory: {}", e))?;

    let mut options = RepositoryInitOptions::new();
    options.object_format(format);
    Repository::init_opts(path, &options).map_err(|e| e.to_string())
}

fn detect_remote_object_format(repo: &Repository, token: &str) -> Option<ObjectFormat> {
    let token = Zeroizing::new(token.to_string());
    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |_url, _username, _cred| {
        Cred::userpass_plaintext("x-access-token", token.as_str())
    });

    let mut remote = repo.find_remote("origin").ok()?;
    let mut connection = remote
        .connect_auth(Direction::Push, Some(callbacks), None)
        .ok()?;
    connection.remote().object_format().ok()
}

fn is_sha256_format_error(error: &str) -> bool {
    let error = error.to_lowercase();
    error.contains("unknown remote object format") && error.contains("sha256")
}

#[allow(clippy::too_many_arguments)]
fn push_once(
    src: &str,
    repo_full_name: &str,
    default_branch: &str,
    token: &str,
    commit_msg: &str,
    force: bool,
    keep: &HashSet<String>,
    clean_before_push: bool,
    preview_secrets: u32,
    preview_loc: u32,
    preview_total: u32,
    preview_clean: u32,
    user_name: &str,
    user_email: &str,
    handle: &Option<tauri::AppHandle>,
    work_dir: &Path,
    format: ObjectFormat,
    cancelled: &Arc<AtomicBool>,
) -> Result<PushResult, String> {
    if cancelled.load(Ordering::SeqCst) {
        return Err("Push cancelled".to_string());
    }
    progress::emit_log(handle, "git", "Preparing git working copy...");
    let repo = init_work_repo(work_dir, format)?;
    let work_str = work_dir.to_str().ok_or("Invalid temp path")?.to_string();
    let remote_url = format!("https://github.com/{}.git", repo_full_name);
    match repo.find_remote("origin") {
        Ok(_) => {
            repo.remote_set_url("origin", &remote_url)
                .map_err(|e| e.to_string())?;
        }
        Err(_) => {
            repo.remote("origin", &remote_url)
                .map_err(|e| e.to_string())?;
        }
    }

    if format == ObjectFormat::Sha1 {
        if let Some(remote_format) = detect_remote_object_format(&repo, token) {
            if remote_format != format {
                return Err("unknown remote object format 'sha256'".to_string());
            }
        }
    }

    let remote_ref = format!("refs/remotes/origin/{}", default_branch);
    let mut parent_oid: Option<git2::Oid> = None;
    if !force {
        let mut fetch_cb = RemoteCallbacks::new();
        let token_fetch = Zeroizing::new(token.to_string());
        fetch_cb.credentials(move |_url, _username, _cred| {
            Cred::userpass_plaintext("x-access-token", token_fetch.as_str())
        });
        let mut fetch_opts = FetchOptions::new();
        fetch_opts.remote_callbacks(fetch_cb);
        let mut remote_fetch = repo.find_remote("origin").map_err(|e| e.to_string())?;
        let fetch_spec = format!("{}:{}", default_branch, remote_ref);
        if remote_fetch
            .fetch(&[&fetch_spec], Some(&mut fetch_opts), None)
            .is_ok()
        {
            if let Ok(oid) = repo.refname_to_id(&remote_ref) {
                parent_oid = Some(oid);
                let object = repo
                    .find_object(oid, Some(git2::ObjectType::Any))
                    .map_err(|e| e.to_string())?;
                repo.checkout_tree(&object, None)
                    .map_err(|e| e.to_string())?;
                repo.set_head(&remote_ref).map_err(|e| e.to_string())?;
            }
        }
    }

    progress::emit_log(handle, "preparing", "Packaging clean project...");
    let skip_scan = preview_secrets > 0 && preview_loc > 0;
    let (files_cleaned, secrets_blocked, loc, total_mb, clean_mb, copied) =
        cleaner::copy_clean_project(
            src,
            &work_str,
            handle.clone(),
            skip_scan,
            preview_secrets,
            preview_loc,
            keep,
            clean_before_push,
        )?;
    if cancelled.load(Ordering::SeqCst) {
        let _ = std::fs::remove_dir_all(work_dir);
        return Err("Push cancelled".to_string());
    }
    let (lines_of_code, blocked) = if skip_scan {
        (preview_loc, preview_secrets)
    } else {
        (loc, secrets_blocked)
    };
    let total_size_mb = if preview_total > 0 {
        preview_total
    } else {
        total_mb
    };
    let clean_size_mb = if preview_clean > 0 {
        preview_clean
    } else {
        clean_mb
    };

    progress::emit_log(handle, "git", "Staging files for commit...");
    let mut index = repo.index().map_err(|e| e.to_string())?;
    index
        .add_all(["."].iter(), git2::IndexAddOption::DEFAULT, None)
        .map_err(|e| e.to_string())?;
    index.write().map_err(|e| e.to_string())?;
    let tree_oid = index.write_tree().map_err(|e| e.to_string())?;
    let tree = repo.find_tree(tree_oid).map_err(|e| e.to_string())?;
    let sig = Signature::now(user_name, user_email).map_err(|e| e.to_string())?;
    let parent_commits: Vec<git2::Commit> = match parent_oid {
        Some(oid) => repo.find_commit(oid).ok().into_iter().collect(),
        None => vec![],
    };
    let parent_refs: Vec<&git2::Commit> = parent_commits.iter().collect();
    let commit_oid = repo
        .commit(Some("HEAD"), &sig, &sig, commit_msg, &tree, &parent_refs)
        .map_err(|e| e.to_string())?;
    if cancelled.load(Ordering::SeqCst) {
        let _ = std::fs::remove_dir_all(work_dir);
        return Err("Push cancelled".to_string());
    }
    let head = repo
        .find_commit(commit_oid)
        .and_then(|c| {
            let _ = repo.branch(default_branch, &c, true);
            repo.set_head(&format!("refs/heads/{}", default_branch))
        })
        .and_then(|_| repo.head())
        .map_err(|e| e.to_string())?;
    let commit_sha = head.target().map(|o| o.to_string()).unwrap_or_default();

    progress::emit_log(handle, "pushing", "Uploading to GitHub (git2, local)...");
    let mut callbacks = RemoteCallbacks::new();
    let token_push = Zeroizing::new(token.to_string());
    let cancel_transfer = cancelled.clone();
    callbacks.transfer_progress(move |_| {
        !cancel_transfer.load(Ordering::SeqCst)
    });
    callbacks.credentials(move |_url, _username, _cred| {
        Cred::userpass_plaintext("x-access-token", token_push.as_str())
    });
    let was_rejected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let rejected_flag = was_rejected.clone();
    callbacks.push_update_reference(move |_, status| {
        if let Some(msg) = status {
            rejected_flag.store(true, std::sync::atomic::Ordering::Relaxed);
            return Err(git2::Error::from_str(msg));
        }
        Ok(())
    });

    let mut push_opts = PushOptions::new();
    push_opts.remote_callbacks(callbacks);
    let mut remote = repo.find_remote("origin").map_err(|e| e.to_string())?;
    let force_prefix = if force { "+" } else { "" };
    let refspec = format!("{force_prefix}refs/heads/{default_branch}:refs/heads/{default_branch}");
    remote.push(&[&refspec], Some(&mut push_opts)).map_err(|e| {
        if was_rejected.load(std::sync::atomic::Ordering::Relaxed) {
            format!(
                "Force Push Required: the remote repository has commits that are not present locally. {}",
                e
            )
        } else {
            format!("Push failed: {}", e)
        }
    })?;

    let _ = std::fs::remove_dir_all(work_dir);
    progress::emit_log(
        handle,
        "pushing",
        &format!("Successfully uploaded {} files", copied),
    );
    progress::emit_progress(
        handle,
        PushProgressPayload {
            phase: "done".into(),
            current: 100,
            total: 100,
            percent: 100,
            message: "Push complete!".into(),
            file: String::new(),
        },
    );

    Ok(PushResult {
        success: true,
        files_pushed: copied as u32,
        files_cleaned,
        secrets_blocked: blocked,
        total_size_mb,
        clean_size_mb,
        lines_of_code,
        commit_sha: Some(commit_sha),
        error: None,
    })
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn do_local_push(
    src: &str,
    repo_full_name: &str,
    default_branch: &str,
    token: &str,
    commit_msg: &str,
    force: bool,
    keep: &HashSet<String>,
    clean_before_push: bool,
    preview_secrets: u32,
    preview_loc: u32,
    preview_total: u32,
    preview_clean: u32,
    user_name: &str,
    user_email: &str,
    handle: &Option<tauri::AppHandle>,
    cancelled: &Arc<AtomicBool>,
) -> Result<PushResult, String> {
    let validated = validate_local_path(src)?;
    let work_dir = work_dir_for(validated.as_path())?;
    let _cleanup = TempDirGuard(work_dir.clone());

    let run = |format| {
        push_once(
            src,
            repo_full_name,
            default_branch,
            token,
            commit_msg,
            force,
            keep,
            clean_before_push,
            preview_secrets,
            preview_loc,
            preview_total,
            preview_clean,
            user_name,
            user_email,
            handle,
            &work_dir,
            format,
            cancelled,
        )
    };

    match run(ObjectFormat::Sha1) {
        Ok(result) => Ok(result),
        Err(error) if is_sha256_format_error(&error) => {
            progress::emit_log(
                handle,
                "git",
                "Remote uses SHA-256; rebuilding working copy with SHA-256 objects...",
            );
            run(ObjectFormat::Sha256)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_work_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "lidpush_{}_{}_{}",
            name,
            std::process::id(),
            uuid::Uuid::new_v4()
        ))
    }

    #[test]
    fn initializes_sha1_repository() {
        let path = test_work_dir("sha1");
        let repo = init_work_repo(&path, ObjectFormat::Sha1).unwrap();
        assert!(repo.path().exists());
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn initializes_sha256_repository() {
        let path = test_work_dir("sha256");
        let repo = init_work_repo(&path, ObjectFormat::Sha256).unwrap();
        assert!(repo.path().exists());
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn detects_sha256_format_error() {
        assert!(is_sha256_format_error(
            "unknown remote object format 'sha256'; class=Invalid"
        ));
        assert!(!is_sha256_format_error("authentication failed"));
    }
}
