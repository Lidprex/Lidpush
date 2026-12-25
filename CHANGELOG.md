# Changelog

All notable public releases of LidPush are documented in this file.

## [2.2.0] - 2026-12-25

### Added
- Home button that clears the selected repository and folder.
- "Scan this project" also appears when right-clicking a file (under "Show more options" on Windows 11).
- Builds for Windows, Linux and macOS through GitHub Actions (Linux and macOS are experimental).

### Changed
- Redesigned, more colorful "push complete" popup.
- Cleaner start screen with the logo, "Select Repository" and the folder button.
- The repository list shows 50 at a time and loads more on scroll.
- A selected folder is matched to a repository by a GitHub link in its files, then by its name.

### Fixed
- Push no longer fails on projects that contain Git worktrees (for example `.kilo/worktrees`).
- Repositories from a previous account no longer appear after switching accounts.
- All repositories are available, not only the first 200.
- Repository search is instant and no longer overwritten by slower requests.
- Folder paths no longer show the Windows `\\?\` prefix.
- Token sign-in reads a private primary email (requires the `user:email` scope).
- Results of an outdated folder scan are ignored.
- macOS Intel build no longer fails on OpenSSL.

## [2.1.0] - 2026-12-14

### Added
- Always-on Windows Explorer integration: registers the right-click action ("LidPush — Scan & Push this folder") for folders and folder backgrounds with the fixed app icon and top menu placement (automatically cleaned up on uninstall; manual settings toggle removed).
- Smart repository detection from selected folders using `README.md`, `package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`, `composer.json`, and `.git/config`, with an inline center repository search fallback when no match is confirmed.
- Updates & Changelog view and Lidprex website links with icons inside the Help & About dialog.
- SHA-1 and SHA-256 repository push support for `git2` when pushing to remotes using either object format.
- Windows bundle metadata configured with `DeveloperTool` category and `Lidprex` publisher details.

### Changed
- Scoped, fast repository search across both OAuth and PAT modes using debounced GitHub Search API queries, paginated results, and cache invalidation after push/account changes so newly created repositories appear immediately.
- System tray menu is now dynamically state-aware: it displays `Login` when signed out, `Cancel Login` while authentication is in progress, and `Logout` when signed in.
- Smooth animated collapsible Activity Log rail that can be expanded or collapsed from the UI, with visibility persisted locally.
- Footer branding simplified to Lidprex-only presentation.

### Fixed
- Fixed startup sign-in screen flash by waiting for the initial session and workspace check to settle before rendering the sign-in view.
- Repositories using SHA-256 object format no longer fail with `unknown remote object format 'sha256'` during `git2` push.
- Repository search no longer gets stuck on stale unfiltered results in OAuth or PAT modes; newly created repositories are discoverable immediately.
- System tray actions now accurately reflect live authentication state instead of showing a stale cancel-login item after sign-in.
- When no repository can be auto-detected from an Explorer launch or local folder, the app falls back smoothly to an inline center repository search prompt.

### Security
- Hardened token handling: tokens are stored in Windows Credential Manager (keyring/DPAPI-backed storage), legacy `session.dat` files are removed on startup/migration, sensitive values are zeroized in memory where applicable, and logs redact token-like values.
- Tightened desktop Content Security Policy (CSP) and kept the local API bound to loopback (`127.0.0.1`) with a per-launch `x-lidpush-secret` header; GitHub communication remains HTTPS.

## [2.0.1] - 2026-12-14

### Added
- "Show more accounts" pagination controls for organization/workspace discovery in setup and sidebar flows.
- Clearer personal access token (PAT) sign-in guidance, including optional single-repository restriction.

### Changed
- Repository search sends the query to GitHub Search API (`q`) and filters by repository name/full name, with a local fallback when a backend ignores the query parameter.
- Organization discovery uses authenticated membership APIs with `read:org`, requests organization repositories with `type=member`, and paginates through all pages.
- OAuth callback reliability improved: the internal API uses an OS-assigned free port at startup, while the OAuth callback keeps a dedicated `52189` port on both `127.0.0.1` and `[::1]`; the app window is focused after successful sign-in.
- Rust backend modules were split into focused auth/repository/push responsibilities for easier maintenance.

### Fixed
- Newly created repositories appear in search results without repeated "Load more" clicks.
- Sign-in callback no longer depends on a single localhost address family.
- Organization/private member repository visibility issues caused by incomplete membership discovery.

## [2.0.0] - 2026-08-30

### Added
- Rebuilt push engine using git2 for direct Git operations from the desktop app.
- Two push modes: **Update** (safe fast-forward based on remote branch head, keeps remote-only files) and **Replace** (fresh root commit and force-push).
- Pre-push preview with cleaned-file counts, clean size, line count, and secret detection warnings.
- Hosted OAuth sign-in flow and hosted push-history sync.
- Public website and release pages.

### Changed
- Push workflow now operates on a temporary cleaned copy; the original local folder is never modified.
- Authentication and push coordination moved to a hosted LidPush API while Git data is pushed directly to GitHub over HTTPS.
- The internal local API uses an OS-assigned free port at startup; the OAuth callback keeps a dedicated `52189` port on `127.0.0.1` and `[::1]`.
- UI expanded to five languages with RTL support for Arabic.

### Security
- Secret scanning before push for common token/key patterns (GitHub tokens, AWS keys, Stripe keys, private key blocks, and generic API key-style values).
- Local API bound to loopback and protected by a per-launch secret header.

## [1.1.0] - 2026-06-09

### Added
- Initial public Windows desktop release.
- GitHub sign-in and repository selection.
- Folder-based push flow with automatic cleanup of common dependency/build/cache artifacts on a temporary copy.
- Secret detection before upload.
- Project analytics and basic push progress/history UI.
- Multi-language UI (including RTL support).
