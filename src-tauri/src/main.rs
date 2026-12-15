// LidPush — Smart GitHub Sync
// Copyright (C) 2026 Lidprex Labs
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod cleaner;
mod context_menu;
mod github;
mod progress;
mod server;

use once_cell::sync::OnceCell;
use std::net::TcpListener;
use tauri::menu::{Menu, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{Emitter, Manager};

pub static SERVER_PORT: OnceCell<u16> = OnceCell::new();
pub static CALLBACK_PORT: OnceCell<u16> = OnceCell::new();
pub static APP_SECRET: OnceCell<String> = OnceCell::new();
pub static SITE_URL: OnceCell<String> = OnceCell::new();

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrayAuthState {
    SignedOut,
    SigningIn,
    SignedIn,
}

struct TrayState {
    auth: std::sync::Mutex<TrayAuthState>,
}

struct PendingScanPath(std::sync::Mutex<Option<String>>);

fn build_tray_menu(app: &tauri::AppHandle, auth: TrayAuthState) -> Result<Menu<tauri::Wry>, String> {
    let show_item = MenuItemBuilder::with_id("show", "Show LidPush").build(app).map_err(|e| e.to_string())?;
    let auth_item = match auth {
        TrayAuthState::SignedOut => {
            MenuItemBuilder::with_id("login", "Login").build(app).map_err(|e| e.to_string())?
        }
        TrayAuthState::SigningIn => {
            MenuItemBuilder::with_id("cancel-login", "Cancel Login").build(app).map_err(|e| e.to_string())?
        }
        TrayAuthState::SignedIn => {
            MenuItemBuilder::with_id("logout", "Logout").build(app).map_err(|e| e.to_string())?
        }
    };
    let exit_item = MenuItemBuilder::with_id("exit", "Exit").build(app).map_err(|e| e.to_string())?;
    Menu::with_items(app, &[&show_item, &auth_item, &exit_item]).map_err(|e| e.to_string())
}

pub(crate) fn update_tray_auth_state(app: &tauri::AppHandle, auth: TrayAuthState) -> Result<(), String> {
    if let Some(state) = app.try_state::<TrayState>() {
        let mut guard = state.auth.lock().map_err(|_| "Tray state lock failed".to_string())?;
        if *guard == auth {
            return Ok(());
        }
        *guard = auth;
    }
    if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
        tray.set_menu(Some(build_tray_menu(app, auth)?))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn set_tray_auth_state(app: tauri::AppHandle, auth_state: String) -> Result<(), String> {
    let auth = match auth_state.as_str() {
        "signing-in" => TrayAuthState::SigningIn,
        "signed-in" => TrayAuthState::SignedIn,
        _ => TrayAuthState::SignedOut,
    };
    update_tray_auth_state(&app, auth)
}

fn find_available_port(excluded: &[u16]) -> u16 {
    for _ in 0..50 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("failed to reserve a local port");
        let port = listener
            .local_addr()
            .expect("failed to read reserved local port")
            .port();
        if !excluded.contains(&port) {
            return port;
        }
    }
    panic!("failed to find an available local port");
}

fn resolve_site_url() -> String {
    let default = if cfg!(debug_assertions) {
        "http://localhost:5500"
    } else {
        "https://lidpush.onrender.com"
    };
    std::env::var("LIDPUSH_SITE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn main() {
    env_logger::init();
    let port = find_available_port(&[]);
    SERVER_PORT.set(port).unwrap();
    CALLBACK_PORT.set(52189).unwrap();
    let secret = uuid::Uuid::new_v4().to_string().replace("-", "");
    APP_SECRET.set(secret.clone()).unwrap();
    SITE_URL.set(resolve_site_url()).unwrap();

    tauri::Builder::default()
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(path) = scan_path_from_args(&args) {
                store_and_emit_scan_path(app, path);
            }
            show_main_window(app);
        }))
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            github::remove_legacy_session_file();
            context_menu::register_context_menu_at_startup();
            app.manage(PendingScanPath(std::sync::Mutex::new(None)));
            if let Some(path) = scan_path_from_args(&std::env::args().collect::<Vec<_>>()) {
                store_and_emit_scan_path(app.handle(), path);
            }
            let port = *SERVER_PORT.get().unwrap();
            let callback_port = *CALLBACK_PORT.get().unwrap();
            let secret = APP_SECRET.get().unwrap().clone();
            let handle = app.handle().clone();

            tauri::async_runtime::spawn(async move {
                server::start(port, callback_port, secret, handle).await;
            });

            use tauri_plugin_deep_link::DeepLinkExt;
            let backend_url = server::resolve_backend_url();
            let app_handle = app.handle().clone();

            let _ = app_handle.deep_link().register_all();

            let initial_auth = if github::get_stored_token().is_some() {
                TrayAuthState::SignedIn
            } else {
                TrayAuthState::SignedOut
            };
            let tray_menu = build_tray_menu(app.handle(), initial_auth)?;
            app.manage(TrayState { auth: std::sync::Mutex::new(initial_auth) });

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("LidPush")
                        .on_menu_event(|app, event| {
                    if event.id() == "show" {
                        show_main_window(app);
                    } else if event.id() == "cancel-login" {
                        let _ = app.emit("lidpush-auth-cancel", true);
                    } else if event.id() == "login" {
                        show_main_window(app);
                        let _ = app.emit("lidpush-tray-login", true);
                    } else if event.id() == "logout" {
                        let _ = app.emit("lidpush-auth-logout", true);
                    } else if event.id() == "exit" {
                        app.exit(0);
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }

            let tray = tray_builder.build(app)?;
            app.manage(tray);

            if let Ok(urls) = app.handle().deep_link().get_current() {
                for url in urls.unwrap_or_default() {
                    process_deep_link(&app_handle, &backend_url, &url);
                }
            }

            app.deep_link().on_open_url(move |event| {
                let app = app_handle.clone();
                let backend = backend_url.clone();
                for url in event.urls() {
                    process_deep_link(&app, &backend, &url);
                }
            });

            log::info!("LidPush started — internal server on :{}", port);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_server_port,
            get_app_secret,
            hide_main_window_command,
            show_main_window_command,
            set_tray_auth_state,
            take_pending_scan_path,
            github::detect::detect_repo_for_path,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LidPush");
}

pub(crate) fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn store_and_emit_scan_path(app: &tauri::AppHandle, path: String) {
    if let Some(pending) = app.try_state::<PendingScanPath>() {
        if let Ok(mut guard) = pending.0.lock() {
            *guard = Some(path.clone());
        }
    }
    let _ = app.emit("lidpush-scan-path", path);
}

#[tauri::command]
fn take_pending_scan_path(state: tauri::State<'_, PendingScanPath>) -> Option<String> {
    state.0.lock().ok().and_then(|mut guard| guard.take())
}

fn scan_path_from_args(args: &[String]) -> Option<String> {
    let index = args.iter().position(|arg| arg == "--scan-path")?;
    let path = args.get(index + 1)?.trim().trim_matches('"');
    std::fs::canonicalize(path).ok()?.to_str().map(|value| value.to_string())
}

#[tauri::command]
fn hide_main_window_command(app: tauri::AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    window.hide().map_err(|e| e.to_string())
}

#[tauri::command]
fn show_main_window_command(app: tauri::AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    window.show().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())
}

fn process_deep_link(app: &tauri::AppHandle, backend_url: &str, url: &url::Url) {
    if url.scheme() != "lidpush" {
        return;
    }
    if url.host_str() == Some("scan") || url.path().trim_start_matches('/') == "scan" {
        if let Some(path) = url
            .query_pairs()
            .find(|(key, _)| key == "path")
            .map(|(_, value)| value.into_owned())
        {
            let trimmed = path.trim_matches('"').trim();
            if !trimmed.is_empty() {
                let normalized = std::fs::canonicalize(trimmed)
                    .ok()
                    .and_then(|canonical| canonical.to_str().map(str::to_string))
                    .unwrap_or_else(|| trimmed.to_string());
                store_and_emit_scan_path(app, normalized);
            }
        }
        show_main_window(app);
        return;
    }
    let code = url
        .query_pairs()
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.into_owned())
        .filter(|c| !c.trim().is_empty());
    let Some(code) = code else {
        // No login code — just focus the existing window.
        log::info!(
            "Deep link received (no code): {} → focus window",
            github::redact(url.as_str())
        );
        show_main_window(app);
        return;
    };
    let app2 = app.clone();
    let backend2 = backend_url.to_string();
    tauri::async_runtime::spawn(async move {
        match exchange_deep_link(&backend2, &code).await {
            Ok(username) => {
                log::info!("Deep link login OK as {}", username);
                let _ = update_tray_auth_state(&app2, TrayAuthState::SignedIn);
                let _ = app2.emit("lidpush-auth-complete", username);
                show_main_window(&app2);
            }
            Err(e) => {
                let redacted = github::redact(&e);
                log::error!("Deep link exchange failed: {}", redacted);
                let fallback = if github::get_stored_token().is_some() {
                    TrayAuthState::SignedIn
                } else {
                    TrayAuthState::SignedOut
                };
                let _ = update_tray_auth_state(&app2, fallback);
                let _ = app2.emit("lidpush-auth-error", redacted);
            }
        }
    });
}

async fn exchange_deep_link(backend_url: &str, code: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let resp = client
        .post(format!("{}/api/auth/app_token", backend_url))
        .json(&serde_json::json!({ "code": code }))
        .send()
        .await
        .map_err(|e| github::redact(&format!("cannot reach backend: {}", e)))?;
    if !resp.status().is_success() {
        return Err(format!("backend returned HTTP {}", resp.status().as_u16()));
    }
    let payload: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| github::redact(&format!("bad backend response: {}", e)))?;
    let token = payload["appToken"]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "missing appToken".to_string())?;
    github::store_token(token);
    Ok(payload["user"]["username"]
        .as_str()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .unwrap_or("Developer")
        .to_string())
}

#[tauri::command]
fn get_server_port() -> u16 {
    *SERVER_PORT.get().unwrap_or(&0)
}

#[tauri::command]
fn get_app_secret() -> String {
    APP_SECRET.get().cloned().unwrap_or_default()
}
