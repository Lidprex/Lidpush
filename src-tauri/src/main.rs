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

fn resolve_backend_url() -> String {
    let default = "https://api-lidpush.onrender.com";
    std::env::var("LIDPUSH_BACKEND_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.to_string())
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
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            let port = *SERVER_PORT.get().unwrap();
            let callback_port = *CALLBACK_PORT.get().unwrap();
            let secret = APP_SECRET.get().unwrap().clone();
            let handle = app.handle().clone();

            tauri::async_runtime::spawn(async move {
                server::start(port, callback_port, secret, handle).await;
            });

            use tauri_plugin_deep_link::DeepLinkExt;
            let backend_url = resolve_backend_url();
            let app_handle = app.handle().clone();

            let _ = app_handle.deep_link().register_all();

            let show_item = MenuItemBuilder::with_id("show", "Show LidPush").build(app)?;
            let cancel_login_item =
                MenuItemBuilder::with_id("cancel-login", "Cancel Login").build(app)?;
            let exit_item = MenuItemBuilder::with_id("exit", "Exit").build(app)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &cancel_login_item, &exit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("LidPush")
                .on_menu_event(|app, event| {
                    if event.id() == "show" {
                        show_main_window(app);
                    } else if event.id() == "cancel-login" {
                        let _ = app.emit("lidpush-auth-cancel", true);
                    } else if event.id() == "exit" {
                        app.exit(0);
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }

            app.manage(tray_builder.build(app)?);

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
        ])
        .run(tauri::generate_context!())
        .expect("error while running LidPush");
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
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
    let mut params = url.query_pairs();
    let has_code = params.any(|(k, _)| k == "code");
    if !has_code {
        // No login code — just focus the existing window.
        log::info!("Deep link received (no code): {} → focus window", url);
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.show();
            let _ = win.set_focus();
        }
        return;
    }
    let code = url
        .query_pairs()
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.into_owned());
    let Some(code) = code else { return };
    let app2 = app.clone();
    let backend2 = backend_url.to_string();
    tauri::async_runtime::spawn(async move {
        match exchange_deep_link(&backend2, &code).await {
            Ok(username) => {
                log::info!("Deep link login OK as {}", username);
                let _ = app2.emit("lidpush-auth-complete", username);
                show_main_window(&app2);
            }
            Err(e) => {
                log::error!("Deep link exchange failed: {}", e);
                let _ = app2.emit("lidpush-auth-placeholder", true);
            }
        }
    });
}

async fn exchange_deep_link(backend_url: &str, code: &str) -> Result<String, String> {
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/api/auth/app_token", backend_url))
        .json(&serde_json::json!({ "code": code }))
        .send()
        .await
        .map_err(|e| format!("cannot reach backend: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("backend returned HTTP {}", resp.status().as_u16()));
    }
    let payload: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("bad backend response: {}", e))?;
    let token = payload["appToken"]
        .as_str()
        .ok_or_else(|| "missing appToken".to_string())?;
    crate::github::store_token(token);
    Ok(payload["user"]["username"]
        .as_str()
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
