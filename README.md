# LidPush

[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE.txt)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](CONTRIBUTING.md)
[![Donate](https://img.shields.io/badge/Donate-Buy%20Me%20a%20Coffee-orange?style=flat-square&logo=buy-me-a-coffee)](https://buymeacoffee.com/lidprex)

A small desktop app that cleans a local project before pushing it to GitHub.
You choose a folder and a repository; LidPush works on a temporary copy, strips
dependencies, build output and common secret patterns, then commits the clean
tree with git2. Your original folder is never rewritten.

**v2.0.1** · Apache-2.0 · built by [Lidprex](https://lidprex.onrender.com),
a [Lidprex](https://lidprex.onrender.com) project.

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

### Where things live

```text
src/
  App.tsx                 UI, state and push previews
  lib/api.ts              Typed client for the local Axum API
  i18n/index.ts           Translations (en, ar, ru, hi, zh)

src-tauri/src/
  main.rs                 Tauri startup, tray, ports, deep links
  server.rs               Local routes and shared AppState
  auth.rs                 Auth module facade
  auth/                   OAuth, PAT, status, logout, callback pages
  github.rs               GitHub module facade
  github/repos.rs         Repo, org and search handlers
  github/session.rs       Local session file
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

The token is kept locally in `%LOCALAPPDATA%\LidPush\session.dat` with light
obfuscation. It is not encrypted on disk, so treat it like any other credential
stored on your machine. The OAuth client secret never leaves the hosted API.

---

## Pushing a project

1. Pick a local folder and a repository.
2. The app requests a one-time push credential and branch facts from the hosted API.
3. Files are copied into a temporary directory and cleaned there.
4. A preview reports skipped folders, clean size, LOC and secret matches.
5. `Update` fetches the remote branch first; `Replace` starts from a fresh root.
6. git2 creates the commit and pushes to GitHub over HTTPS.
7. The hosted API records the push in your history.

### Repositories and search

The workspace selector loads every organization you belong to and keeps paginating
until a page is empty or repeated; **Show more accounts** reveals the rest.
Organization repositories are requested with `type=member`, so private member
repositories are included alongside public ones.

The search box sends its text as `q` to `/github/repos`, which queries GitHub's
repository search scoped to your account or the selected organization. Results
are filtered by repository name and full name and refresh as you type, so a repo
created a moment ago appears without repeated "Load more" clicks. If a backend
ignores `q`, the app detects the unchanged list and filters the full set locally.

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
bound to `127.0.0.1` on a random port chosen at launch. The port is returned to
the UI through Tauri IPC, and every request must carry a fresh per-launch
`x-lidpush-secret` header. The OAuth callback uses the separate fixed port
`52189` so the hosted redirect can find the running app.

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

## Run it from source

Requirements: Node.js 20+, a stable Rust toolchain, and the Windows WebView2 /
build tools when building on Windows. Tauri CLI comes from the npm dev dependencies.

```bash
npm install
npm run tauri dev      # hot reload for React and Rust
npm run tauri build    # release installer under src-tauri/target/release/bundle/
```

Normal users do not need any configuration. For development, two environment
variables can override the defaults:

- `LIDPUSH_BACKEND_URL` — defaults to `https://api-lidpush.onrender.com`
- `LIDPUSH_SITE_URL` — defaults to `https://lidpush.onrender.com`

---

## Release notes

Older releases stay available as Git tags and GitHub releases. Nothing here is
rewritten, so you can always compare or check out an earlier build.

### v2.0.1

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
