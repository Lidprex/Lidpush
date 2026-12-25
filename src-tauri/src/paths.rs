use std::path::Path;

/// Canonical project folder for `path` (a file resolves to its parent),
/// without the Windows `\\?\` prefix.
pub fn display_path(path: &str) -> Option<String> {
    let mut full = std::fs::canonicalize(Path::new(path)).ok()?;
    if full.is_file() {
        full.pop();
    }
    let full = full.to_str()?;
    if let Some(share) = full.strip_prefix(r"\\?\UNC\") {
        return Some(format!(r"\\{share}"));
    }
    Some(full.strip_prefix(r"\\?\").unwrap_or(full).to_string())
}
