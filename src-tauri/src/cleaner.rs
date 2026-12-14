use crate::progress::{self, PushProgressPayload};
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use tauri::Emitter;
use walkdir::WalkDir;

static SKIP_DIRS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
        ".git",
        ".svn",
        ".hg",
        ".github",
        "__pycache__",
        ".pytest_cache",
        ".mypy_cache",
        "node_modules",
        ".npm",
        ".yarn",
        ".pnpm-store",
        "dist",
        "build",
        "target",
        "out",
        "bin",
        "obj",
        ".next",
        ".nuxt",
        ".gatsby",
        "venv",
        ".venv",
        "env",
        "ENV",
        "virtualenv",
        ".gradle",
        ".m2",
        "Pods",
        ".xcworkspace",
        "site-packages",
        ".nyc_output",
        "coverage",
        "__MACOSX",
    ]
    .iter()
    .cloned()
    .collect()
});

static SKIP_EXTENSIONS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
        ".log", ".tmp", ".bak", ".swp", ".swo", ".pyc", ".pyo", ".pyd", ".so", ".class", ".jar",
        ".o", ".a", ".lib", ".lock", ".zip", ".tar", ".gz", ".rar", ".7z", ".mp4", ".mp3", ".avi",
        ".mov", ".mkv", ".ttf", ".woff", ".woff2", ".eot",
    ]
    .iter()
    .cloned()
    .collect()
});

static SKIP_FILES: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
        ".DS_Store",
        "Thumbs.db",
        "desktop.ini",
        "package-lock.json",
        "yarn.lock",
        "pnpm-lock.yaml",
        ".env.local",
        ".env.production",
        ".env.development",
    ]
    .iter()
    .cloned()
    .collect()
});

fn is_skippable(name: &str, ext: &str, rel: &str, keep: &HashSet<String>) -> bool {
    if keep.contains(name) || keep.contains(rel) {
        return false;
    }
    SKIP_FILES.contains(name) || SKIP_EXTENSIONS.contains(ext)
}

static SECRET_PATTERNS: Lazy<Vec<(&'static str, Regex)>> = Lazy::new(|| {
    vec![
        ("GitHub Token",    Regex::new(r"ghp_[a-zA-Z0-9]{36}").unwrap()),
        ("GitHub OAuth",    Regex::new(r"gho_[a-zA-Z0-9]{36}").unwrap()),
        ("AWS Key",         Regex::new(r"AKIA[0-9A-Z]{16}").unwrap()),
        ("AWS Secret",      Regex::new(r"[A-Za-z0-9/+=]{40}").unwrap()),
        ("Private Key",     Regex::new(r"-----BEGIN (RSA |EC )?PRIVATE KEY-----").unwrap()),
        ("Generic API Key", Regex::new(r#"(?i)(api[_-]?key|secret[_-]?key|access[_-]?token)\s*[:=]\s*['""]?[a-zA-Z0-9_\-]{20,}"#).unwrap()),
        ("Discord Token",   Regex::new(r"[MN][a-zA-Z0-9]{23}\.[a-zA-Z0-9-_]{6}\.[a-zA-Z0-9-_]{27}").unwrap()),
        ("Stripe Key",      Regex::new(r"sk_(live|test)_[a-zA-Z0-9]{24}").unwrap()),
    ]
});

pub struct CleanResult {
    pub files_removed: u32,
    pub dirs_removed: u32,
    pub secrets_found: Vec<SecretMatch>,
}

pub struct SecretMatch {
    pub file: String,
    pub pattern_name: String,
    pub line: u32,
}

pub fn clean_project(project_path: &str) -> Result<(u32, u32, u32), String> {
    let path = Path::new(project_path);
    if !path.exists() {
        return Err("Path does not exist".to_string());
    }

    let mut files_cleaned = 0u32;

    let mut dirs_to_remove: Vec<std::path::PathBuf> = Vec::new();
    let mut files_to_remove: Vec<std::path::PathBuf> = Vec::new();

    for entry in WalkDir::new(path).into_iter().filter_map(|e| e.ok()) {
        let entry_path = entry.path();
        let name = entry.file_name().to_str().unwrap_or("");

        if entry.file_type().is_dir() {
            if SKIP_DIRS.contains(name) && entry_path != path {
                dirs_to_remove.push(entry_path.to_path_buf());
            }
        } else if entry.file_type().is_file() {
            let ext = entry_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{}", e))
                .unwrap_or_default();

            if SKIP_FILES.contains(name) || SKIP_EXTENSIONS.contains(ext.as_str()) {
                files_to_remove.push(entry_path.to_path_buf());
            }
        }
    }

    for f in files_to_remove {
        if std::fs::remove_file(&f).is_ok() {
            files_cleaned += 1;
        }
    }

    dirs_to_remove.sort_by(|a, b| b.components().count().cmp(&a.components().count()));
    for d in dirs_to_remove {
        if std::fs::remove_dir_all(&d).is_ok() {
            files_cleaned += 1;
        }
    }

    let (secrets_blocked, lines_of_code) = scan_secrets(path);

    Ok((files_cleaned, secrets_blocked, lines_of_code))
}

fn scan_secrets(path: &Path) -> (u32, u32) {
    let mut count = 0u32;
    let mut lines_of_code = 0u32;
    let text_extensions: HashSet<&str> = [
        ".js", ".ts", ".jsx", ".tsx", ".py", ".rs", ".go", ".java", ".php", ".rb", ".env", ".yaml",
        ".yml", ".json", ".toml", ".ini", ".cfg", ".conf",
    ]
    .iter()
    .cloned()
    .collect();

    let mut it = WalkDir::new(path).into_iter();
    loop {
        let entry = match it.next() {
            None => break,
            Some(Err(_)) => continue,
            Some(Ok(e)) => e,
        };
        let file_path = entry.path();
        let name = entry.file_name().to_str().unwrap_or("");

        if entry.file_type().is_dir() {
            if SKIP_DIRS.contains(name) && file_path != path {
                it.skip_current_dir();
                continue;
            }
        } else if entry.file_type().is_file() {
            let ext = file_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{}", e))
                .unwrap_or_default();

            if !text_extensions.contains(ext.as_str()) && !name.starts_with(".env") {
                continue;
            }

            let sz = file_path.metadata().map(|m| m.len()).unwrap_or(0);
            if sz > 500_000 {
                continue;
            }

            if let Ok(file) = File::open(file_path) {
                let reader = BufReader::new(file);
                for line_res in reader.lines() {
                    if let Ok(line) = line_res {
                        lines_of_code += 1;
                        for (_, pattern) in SECRET_PATTERNS.iter() {
                            if pattern.is_match(&line) {
                                count += 1;
                                log::warn!("Secret detected in: {}", file_path.display());
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    (count, lines_of_code)
}

pub fn scan_project(
    project_path: &str,
    handle: Option<tauri::AppHandle>,
    keep_files: &HashSet<String>,
) -> serde_json::Value {
    let path = Path::new(project_path);
    let mut total_files = 0u64;
    let mut clean_files = 0u64;
    let mut total_size = 0u64;
    let mut clean_size = 0u64;
    let mut skipped_dirs = 0u64;
    let mut skipped_files = 0u64;
    let mut secrets_found = 0u64;
    let mut lines_of_code = 0u64;

    let text_extensions: HashSet<&str> = [
        ".js", ".ts", ".jsx", ".tsx", ".py", ".rs", ".go", ".java", ".php", ".rb", ".env", ".yaml",
        ".yml", ".json", ".toml", ".ini", ".cfg", ".conf",
    ]
    .iter()
    .cloned()
    .collect();

    #[derive(serde::Serialize, Clone)]
    struct ScanProgressPayload {
        total_files: u64,
        current_file: String,
    }

    let mut it = WalkDir::new(path).into_iter();
    loop {
        let entry = match it.next() {
            None => break,
            Some(Err(_)) => continue,
            Some(Ok(e)) => e,
        };
        let entry_path = entry.path();
        let name = entry.file_name().to_str().unwrap_or("");

        if entry.file_type().is_dir() {
            if SKIP_DIRS.contains(name) && entry_path != path {
                it.skip_current_dir();
                skipped_dirs += 1;
                continue;
            }
        } else if entry.file_type().is_file() {
            let sz = entry_path.metadata().map(|m| m.len()).unwrap_or(0);
            total_files += 1;
            total_size += sz;

            let ext = entry_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{}", e))
                .unwrap_or_default();

            let rel = entry_path
                .strip_prefix(path)
                .unwrap_or(entry_path)
                .to_string_lossy()
                .replace('\\', "/");

            let is_skipped = is_skippable(name, &ext, &rel, keep_files);

            if is_skipped {
                skipped_files += 1;
            } else {
                clean_files += 1;
                clean_size += sz;

                if let Some(ref h) = handle {
                    if total_files % 10 == 0 {
                        let rel_path = entry_path
                            .strip_prefix(path)
                            .unwrap_or(entry_path)
                            .to_string_lossy()
                            .to_string();
                        let _ = h.emit(
                            "scan-progress",
                            ScanProgressPayload {
                                total_files,
                                current_file: rel_path,
                            },
                        );
                    }
                }

                if text_extensions.contains(ext.as_str()) || name.starts_with(".env") {
                    if sz <= 500_000 {
                        if let Ok(file) = File::open(entry_path) {
                            let reader = BufReader::new(file);
                            for line_res in reader.lines() {
                                if let Ok(line) = line_res {
                                    lines_of_code += 1;
                                    for (_, pattern) in SECRET_PATTERNS.iter() {
                                        if pattern.is_match(&line) {
                                            secrets_found += 1;
                                            log::warn!(
                                                "Secret detected in: {}",
                                                entry_path.display()
                                            );
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    serde_json::json!({
        "total_files": total_files,
        "clean_files": clean_files,
        "total_size_mb": total_size / 1_048_576,
        "clean_size_mb": clean_size / 1_048_576,
        "skipped_dirs": skipped_dirs,
        "skipped_files": skipped_files,
        "secrets_found": secrets_found,
        "lines_of_code": lines_of_code,
    })
}

pub fn copy_clean_project(
    src_path: &str,
    dst_path: &str,
    handle: Option<tauri::AppHandle>,
    skip_secret_scan: bool,
    preview_secrets: u32,
    preview_loc: u32,
    keep_files: &HashSet<String>,
) -> Result<(u32, u32, u32, u32, u32, u32), String> {
    use std::fs;
    let src = Path::new(src_path);
    let dst = Path::new(dst_path);

    if !src.exists() {
        return Err("Source path does not exist".to_string());
    }

    fs::create_dir_all(dst).map_err(|e| format!("Failed to create destination folder: {}", e))?;

    let mut total_to_copy = 0u64;
    let mut count_it = WalkDir::new(src).into_iter();
    loop {
        let entry = match count_it.next() {
            None => break,
            Some(Err(_)) => continue,
            Some(Ok(e)) => e,
        };
        let entry_path = entry.path();
        let name = entry.file_name().to_str().unwrap_or("");
        if entry.file_type().is_dir() {
            if SKIP_DIRS.contains(name) && entry_path != src {
                count_it.skip_current_dir();
            }
        } else if entry.file_type().is_file() {
            let ext = entry_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{}", e))
                .unwrap_or_default();
            let rel = entry_path
                .strip_prefix(src)
                .unwrap_or(entry_path)
                .to_string_lossy()
                .replace('\\', "/");
            if !is_skippable(name, &ext, &rel, keep_files) {
                total_to_copy += 1;
            }
        }
    }

    progress::emit_log(
        &handle,
        "copying",
        &format!("Copying {} clean files to cache...", total_to_copy),
    );
    progress::emit_progress(
        &handle,
        PushProgressPayload {
            phase: "copying".into(),
            current: 0,
            total: total_to_copy,
            percent: 0,
            message: "Preparing clean copy...".into(),
            file: String::new(),
        },
    );

    let mut files_cleaned = 0u32;
    let mut copied = 0u64;
    let mut total_size = 0u64;
    let mut clean_size = 0u64;
    let mut junk_skipped = 0u32;

    let mut it = WalkDir::new(src).into_iter();
    loop {
        let entry = match it.next() {
            None => break,
            Some(Err(_)) => continue,
            Some(Ok(e)) => e,
        };
        let entry_path = entry.path();
        let name = entry.file_name().to_str().unwrap_or("");

        if entry.file_type().is_dir() {
            if SKIP_DIRS.contains(name) && entry_path != src {
                it.skip_current_dir();
                files_cleaned += 1;
                let rel = entry_path
                    .strip_prefix(src)
                    .unwrap_or(entry_path)
                    .to_string_lossy()
                    .to_string();
                progress::emit_log(&handle, "cleaning", &format!("Skipped folder: {}", rel));
                continue;
            }
            let rel_path = entry_path.strip_prefix(src).map_err(|e| e.to_string())?;
            let dest_dir = dst.join(rel_path);
            let _ = fs::create_dir_all(&dest_dir);
        } else if entry.file_type().is_file() {
            let sz = entry_path.metadata().map(|m| m.len()).unwrap_or(0);
            total_size += sz;

            let ext = entry_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{}", e))
                .unwrap_or_default();

            let rel_copy = entry_path.strip_prefix(src).map_err(|e| e.to_string())?;
            let rel_str_copy = rel_copy.to_string_lossy().replace('\\', "/");

            if is_skippable(name, &ext, &rel_str_copy, keep_files) {
                files_cleaned += 1;
                junk_skipped += 1;
                if junk_skipped == 1 || junk_skipped % 25 == 0 {
                    let rel = entry_path
                        .strip_prefix(src)
                        .unwrap_or(entry_path)
                        .to_string_lossy()
                        .to_string();
                    progress::emit_log(
                        &handle,
                        "cleaning",
                        &format!(
                            "Removed junk: {} (+{} more)",
                            rel,
                            junk_skipped.saturating_sub(1)
                        ),
                    );
                }
                continue;
            }

            let rel_path = entry_path.strip_prefix(src).map_err(|e| e.to_string())?;
            let rel_str = rel_path.to_string_lossy().to_string();
            let dest_file = dst.join(rel_path);
            if let Some(parent) = dest_file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::copy(entry_path, &dest_file).is_err() {
                continue;
            }

            copied += 1;
            clean_size += sz;

            if copied == 1 || copied % 5 == 0 || copied == total_to_copy {
                let pct = progress::phase_percent(copied, total_to_copy);
                let overall = 5 + (pct as u32 * 60 / 100) as u8;
                progress::emit_progress(
                    &handle,
                    PushProgressPayload {
                        phase: "copying".into(),
                        current: copied,
                        total: total_to_copy,
                        percent: overall,
                        message: format!("Copied {}/{} files", copied, total_to_copy),
                        file: rel_str.clone(),
                    },
                );
                progress::emit_log(&handle, "copying", &format!("Copied: {}", rel_str));
            }
        }
    }

    let secrets_blocked = if skip_secret_scan {
        preview_secrets
    } else {
        let (s, _) = scan_secrets(dst);
        s
    };

    let lines_of_code = if skip_secret_scan {
        preview_loc
    } else {
        let (_, loc) = scan_secrets(dst);
        loc
    };

    Ok((
        files_cleaned,
        secrets_blocked,
        lines_of_code,
        (total_size / 1_048_576) as u32,
        (clean_size / 1_048_576) as u32,
        copied as u32,
    ))
}

pub fn copy_all_overlay(
    src_path: &str,
    dst_path: &str,
    handle: Option<tauri::AppHandle>,
) -> Result<u32, String> {
    use std::fs;
    let src = Path::new(src_path);
    let dst = Path::new(dst_path);

    if !src.exists() {
        return Err("Source path does not exist".to_string());
    }

    fs::create_dir_all(dst).map_err(|e| format!("Failed to create destination folder: {}", e))?;

    let mut copied = 0u32;
    for entry in WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
        let entry_path = entry.path();
        let rel = entry_path.strip_prefix(src).unwrap_or(entry_path);
        if entry.file_type().is_dir() {
            let _ = fs::create_dir_all(dst.join(rel));
        } else if entry.file_type().is_file() {
            let dest_file = dst.join(rel);
            if let Some(parent) = dest_file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::copy(entry_path, &dest_file).is_ok() {
                copied += 1;
            }
            if copied % 5 == 0 {
                progress::emit_log(
                    &handle,
                    "copying",
                    &format!("Copied: {}", rel.to_string_lossy()),
                );
            }
        }
    }

    Ok(copied)
}

pub fn list_project_files(project_path: &str) -> Vec<serde_json::Value> {
    let root = Path::new(project_path).to_path_buf();
    let mut out: Vec<serde_json::Value> = Vec::new();
    let mut it = WalkDir::new(&root).into_iter();

    while out.len() < 5000 {
        let entry = match it.next() {
            None => break,
            Some(Err(_)) => continue,
            Some(Ok(e)) => e,
        };
        let name = entry.file_name().to_str().unwrap_or("");

        if entry.file_type().is_dir() {
            if SKIP_DIRS.contains(name) && entry.path() != root {
                it.skip_current_dir();
                continue;
            }
        } else if entry.file_type().is_file() {
            let rel = entry
                .path()
                .strip_prefix(&root)
                .unwrap_or(entry.path())
                .to_string_lossy()
                .replace('\\', "/");
            if !rel.is_empty() {
                out.push(serde_json::json!({
                    "name": name.to_string(),
                    "path": rel,
                }));
            }
        }
    }

    out
}
