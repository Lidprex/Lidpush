use std::collections::HashSet;

use super::super::{validate_local_path, PushResult};
use crate::cleaner;
use crate::progress::{self, PushProgressPayload};

pub(super) fn do_local_push(
    src: &str,
    repo_full_name: &str,
    default_branch: &str,
    token: &str,
    commit_msg: &str,
    force: bool,
    keep: &HashSet<String>,
    preview_secrets: u32,
    preview_loc: u32,
    preview_total: u32,
    preview_clean: u32,
    user_name: &str,
    user_email: &str,
    handle: &Option<tauri::AppHandle>,
) -> Result<PushResult, String> {
    use git2::{Cred, FetchOptions, PushOptions, RemoteCallbacks, Repository, Signature};

    let validated = validate_local_path(src)?;
    let path = validated.as_path();
    if !path.exists() {
        return Err("Local path does not exist".to_string());
    }

    let folder_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project");
    let work_dir = std::env::temp_dir().join(format!("{}_lidpush_push", folder_name));
    if work_dir.exists() {
        let _ = std::fs::remove_dir_all(&work_dir);
    }
    std::fs::create_dir_all(&work_dir)
        .map_err(|e| format!("Failed to create work directory: {}", e))?;
    let work_str = work_dir.to_str().ok_or("Invalid temp path")?.to_string();

    progress::emit_log(handle, "git", "Preparing git working copy...");
    let repo = Repository::init(&work_str).map_err(|e| e.to_string())?;
    let remote_url = format!("https://github.com/{}.git", repo_full_name);
    repo.remote_set_url("origin", &remote_url)
        .map_err(|e| e.to_string())?;

    let remote_ref = format!("refs/remotes/origin/{}", default_branch);
    let mut parent_oid: Option<git2::Oid> = None;
    if !force {
        let mut fetch_cb = RemoteCallbacks::new();
        let token_fetch = token.to_string();
        fetch_cb.credentials(move |_url, _username, _cred| {
            Cred::userpass_plaintext("x-access-token", &token_fetch)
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
        )?;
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
    let token_push = token.to_string();
    callbacks.credentials(move |_url, _username, _cred| {
        Cred::userpass_plaintext("x-access-token", &token_push)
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

    let _ = std::fs::remove_dir_all(&work_dir);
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
