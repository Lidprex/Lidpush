# LidPush

[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE.txt)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](CONTRIBUTING.md)
[![Donate](https://img.shields.io/badge/Donate-Buy%20Me%20a%20Coffee-orange?style=flat-square&logo=buy-me-a-coffee)](https://buymeacoffee.com/lidprex)

A small desktop app that cleans a local project before pushing it to GitHub.
You choose a folder and a repository; LidPush works on a temporary copy, strips
dependencies, build output and common secret patterns, then commits the clean
tree with git2. Your original folder is never rewritten.

**v2.2.0** — Apache-2.0 — built by [Lidprex](https://lidprex.onrender.com).

---

## Why it exists

A healthy project turns into a pile of `node_modules`, `target`, caches and
local configuration after a few installs. Those files do not belong in version
control, but deleting them by hand before every push is tedious and easy to get
wrong.

LidPush shows a preview first: how many files will be skipped, the clean size,
the line count, and anything that looks like a token. You confirm, then the app
pushes. Nothing leaves the machine until that preview is accepted.

Two push modes:

- **Update** (default) — bases the commit on the current remote branch head, so
  a normal push is a clean fast-forward. Files that exist only on the remote
  stay there.
- **Replace** — builds a fresh root commit and force-pushes the clean tree.
  Use it only when you want the remote branch to mirror your local folder.

New in 2.2.0: the full repository list with instant search, clean account switching, a Home button and right-click scanning from files.

New in 2.1.0: automatic Windows Explorer right-click integration (with the app icon and uninstall cleanup), smart repository detection across project manifests (`package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`, `composer.json`), `README.md`, and `.git/config` with inline search fallback, no startup sign-in screen flash, a dynamic state-aware system tray menu, scoped fast repository search across OAuth and PAT modes, SHA-1/SHA-256 `git2` remote support, hardened Windows Credential Manager token storage (with legacy `session.dat` removal), a smooth animated collapsible Activity Log rail, and Updates/Changelog & Lidprex links inside the Help & About dialog.

---

## How it fits together

```mermaid
flowchart LR
    UI[React + TypeScript UI] -->|Tauri IPC + local HTTP| AX[Axum server in the app]
    AX --> CORE[Rust core]
    CORE --> SCAN[Scan and clean temporary copy]
    CORE --> GIT[git2 commit and push]
    CORE --> API[Hosted LidPush API]
    API --> GH[(GitHub)]
    GIT --> GH
    API --> DB[("Postgres: sessions and push history")]
```

The hosted API is a private companion service. It owns the GitHub OAuth client
secret, the database and the push-history records. The desktop app asks it for a
short-lived push credential, then talks to `github.com` directly over HTTPS.
No OAuth client secret is shipped in this repository.

### Security model (desktop app)

- GitHub tokens are stored in **Windows Credential Manager** (keyring/DPAPI-backed storage on Windows). LidPush removes legacy `session.dat` token data when migrating older installs.
- GitHub communication is over **HTTPS**.
- The local API is bound to **127.0.0.1** on an OS-assigned free port and requires a per-launch secret header (`x-lidpush-secret`).
- The OAuth callback uses a dedicated local port (`52189`) on IPv4/IPv6 localhost so the hosted redirect can reach the running app.
- Sensitive token values are redacted from logs and zeroized in memory where applicable.

LidPush does not claim that every local artifact is encrypted; the model is intentionally specific: Windows Credential Manager for token storage, HTTPS in transit, and a protected loopback-only local API.

### Where things live

```text
src/
  App.tsx                 UI, state and push previews
  useRepos.ts             Repository loading and local search
  lib/api.ts              Typed client for the local Axum API
  i18n/index.ts           Translations (en, ar, ru, hi, zh)

src-tauri/src/
  main.rs                 Tauri startup, tray, ports, deep links
  paths.rs                Folder path normalisation
  context_menu.rs         Windows Explorer right-click entries
  server.rs               Local routes and shared AppState
  auth.rs                 Auth module facade
  auth/                   OAuth, PAT, status, logout, callback pages
  github.rs               GitHub module facade
  github/repos.rs         Repo, org and search handlers
  github/session.rs       Token storage/migration helpers
  github/detect.rs        README/Git metadata repo detection
  github/push/            Scan, local git2 push, upload and cancel
  cleaner.rs              Ignore rules and secret detection
  progress.rs             Push progress events
```

The split is deliberately small: `main.rs` starts the app, `server.rs` exposes
routes, and the feature modules own the work behind those routes.

---

## Signing in

### GitHub OAuth

1. The UI calls `/auth/url`.
2. The app asks the hosted API to start the desktop OAuth flow; the hosted
   endpoint requests `repo`, `user` and `read:org`.
3. GitHub redirects to the hosted callback page, which forwards the one-time
   code to the app callback on `localhost:52189`.
4. The listener binds both IPv4 and IPv6 localhost.
5. The app exchanges the code for a short-lived LidPush token, emits an auth
   event and brings the window back to the front.

### Personal access token

You can sign in with a fine-grained GitHub token instead. If you want to limit
the app to one repository, enter that repository in the PAT screen; otherwise
the token's own permissions decide what appears in the repo list.

The token is stored in Windows Credential Manager. Legacy local session-file token data from older builds is removed during migration. The OAuth client secret never leaves the hosted API.

---

## Pushing a project

1. Pick a local folder and a repository (or launch LidPush from Windows Explorer for a folder).
2. LidPush automatically attempts smart repository detection from `README.md`, `package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`, `composer.json`, and `.git/config`, then by folder name; otherwise choose a repository from the list.
3. The app requests a one-time push credential and branch facts from the hosted API.
4. Files are copied into a temporary directory and cleaned there.
5. A preview reports skipped folders, clean size, LOC and secret matches.
6. `Update` fetches the remote branch first; `Replace` starts from a fresh root.
7. git2 creates the commit and pushes to GitHub over HTTPS (SHA-1 and SHA-256 remotes are supported).
8. The hosted API records the push in your history.

### Repositories and search

The workspace selector loads every organization you belong to and keeps paginating
until a page is empty or repeated; **Show more accounts** reveals the rest.
Organization repositories are requested with `type=member`, so private member
repositories are included alongside public ones.

The app loads every page of the selected workspace once, shows the first page
right away, and searches that list in memory. Switching the account, workspace or
a filter cancels the previous request and starts from an empty list. The **Home**
button clears the selected repository and folder.

### Cleanup rules

Skipped by default:

- Dependencies: `node_modules`, `venv`, `.venv`, `Pods`, `.yarn`, `.pnpm-store`
- Build output: `dist`, `build`, `target`, `out`, `bin`, `.next`, `.nuxt`
- Caches and junk: `__pycache__`, `.pytest_cache`, `.gradle`, `.m2`, `.DS_Store`, `Thumbs.db`
- Lock files and generated archives: `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `.zip`, `.tar`, `.gz`
- Environment files such as `.env.local` and `.env.production`

Text is also scanned for GitHub tokens, AWS keys, private key blocks, Discord
and Stripe tokens, and generic `API_KEY`-style values. A match blocks the push
until you remove it or explicitly keep the file in the preview.

---

## Local API and boundaries

The React UI does not talk to GitHub directly. It calls an Axum server that is
bound to `127.0.0.1` on an OS-assigned free port chosen at launch. The port is returned to
the UI through Tauri IPC, and every request must carry a fresh per-launch
`x-lidpush-secret` header. The OAuth callback uses the separate fixed port
`52189` on IPv4/IPv6 localhost so the hosted redirect can find the running app.

Main route groups:

```text
/auth/*      OAuth URL, callback, status, PAT login, logout
/github/*    Repositories, organizations, single repo lookup
/push/*      Preview, scan, files, upload, cancel, history
/health      Local health check
```

Nothing on this API is reachable from outside the machine. The only hosted
service it calls for coordination is the LidPush API at
`https://api-lidpush.onrender.com`; commits go straight to `github.com`.

---

## Windows Explorer integration

On Windows, Explorer integration is enabled automatically with the LidPush app icon for folders, folder backgrounds and files:

- **LidPush — Scan this project**

Choosing a file opens the folder that contains it. LidPush then tries to match the folder to a repository. On Windows 11 the entry appears under **Show more options**. The registry entries are cleaned up on uninstall.

You can also view release **Updates / Changelog** and **Lidprex** links anytime inside the **Help & About** dialog.

---

## Run it from source

Requirements: Node.js 20+, a stable Rust toolchain, and the Windows WebView2 /
build tools when building on Windows. Tauri CLI comes from the npm dev dependencies.

```bash
npm install
npm run tauri dev      # hot reload for React and Rust
npm run tauri build    # release installer under src-tauri/target/release/bundle/
```

Useful project docs:
- `CHANGELOG.md` — full release history
- `README.md` — project overview and setup

Normal users do not need any configuration. For development, two environment
variables can override the defaults:

- `LIDPUSH_BACKEND_URL` — defaults to `https://api-lidpush.onrender.com`
- `LIDPUSH_SITE_URL` — defaults to `https://lidpush.onrender.com`

---

## Release notes

Older releases stay available as Git tags and GitHub releases. Nothing here is
rewritten, so you can always compare or check out an earlier build.

### v2.2.0

A reliability and speed update.

- **Added:** Home button and right-click scanning from files.
- **Fixed:** repositories from a previous account staying visible, the list stopping at 200 repositories, slow requests overwriting search results, the `\\?\` prefix in folder paths, and private emails missing on token sign-in (needs the `user:email` scope).
- **Performance:** instant repository search and fewer progress updates while scanning large folders.

### v2.1.0

A workflow, UX, and security update. Startup waits for session and workspace checks before rendering the sign-in screen to prevent flashing. Windows Explorer folder integration is enabled automatically with the app icon and top placement (and cleaned up on uninstall), and smart detection reads `README.md`, `package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`, `composer.json`, and `.git/config` with an inline center repository search fallback. Repository search is scoped and fast across both OAuth and PAT modes, the system tray menu dynamically switches between `Login`, `Cancel Login`, and `Logout`, and `git2` pushes support both SHA-1 and SHA-256 remotes. Token security is hardened with Windows Credential Manager storage, legacy `session.dat` removal, memory zeroization, log redaction, and CSP, while the UI adds an animated collapsible Activity Log rail plus Updates/Changelog and Lidprex links inside the Help & About dialog.

### v2.0.1

Published 2026-12-14 as [tag `2.0.1`](https://github.com/Lidprex/Lidpush/releases/tag/2.0.1).
A polish release around account discovery and reliability. OAuth now asks for
`read:org`, organization repositories are queried with `type=member`, and
organization lists come from the authenticated API instead of a public profile.
The search box now queries GitHub directly and filters results live, so newly
created repos show up without repeated "Load more" clicks. Pagination keeps
fetching until a page is empty or repeated. The callback listens on both
localhost address families, and the app window is focused after login. Rust
responsibilities were split into smaller modules.

### v2.0.0

Published 2026-08-30 as [tag `2.0.0`](https://github.com/Lidprex/Lidpush/releases/tag/2.0.0).
The push engine was rebuilt around git2, adding Update/Replace modes,
pre-push secret blocking and preview, hosted OAuth and push history, plus the
public website. It shipped a Windows x64 installer and five languages with full
RTL support for Arabic.

### v1.1.0

Published 2026-06-09 as [tag `1.1.0`](https://github.com/Lidprex/Lidpush/releases/tag/1.1.0).
This is the original 1.x desktop build: browse a folder, sign in with GitHub,
pick a repository, then use **Push Update**. It used LidPush's own Git engine,
so Git did not have to be installed separately, and shipped Windows 10/11
installers. The 1.0.0-era installer names are kept in that release's assets;
there is no separate `1.0.0` tag.

You can browse the [1.1.0 → 2.0.0 diff](https://github.com/Lidprex/Lidpush/compare/1.1.0...2.0.0)
or [all tags](https://github.com/Lidprex/Lidpush/tags).

---

## Repository scope

This repository contains the desktop application. The hosted API, database and
deployment configuration are private and are not published here. The public
site is at [lidpush.onrender.com](https://lidpush.onrender.com); the app points
to the official service by default.

Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) and
[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Security issues should follow
[SECURITY.md](SECURITY.md).

## License

Apache-2.0 © 2026 Lidprex. See [LICENSE.txt](LICENSE.txt).

If LidPush saves you time, you can support the hosting costs through
[Buy Me a Coffee](https://buymeacoffee.com/lidprex).