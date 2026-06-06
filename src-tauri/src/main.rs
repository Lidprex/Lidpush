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

mod server;
mod github;
mod cleaner;
mod db;
mod auth;
mod progress;

use tauri::Manager;
use once_cell::sync::OnceCell;
use rand::Rng;

pub static SERVER_PORT: OnceCell<u16> = OnceCell::new();
pub static APP_SECRET:  OnceCell<String> = OnceCell::new();

fn main() {
    env_logger::init();
    #[cfg(debug_assertions)]
    let port: u16 = 52189;
    #[cfg(not(debug_assertions))]
    let port: u16 = rand::thread_rng().gen_range(49152..65535);
    SERVER_PORT.set(port).unwrap();
    let secret = uuid::Uuid::new_v4().to_string().replace("-", "");
    APP_SECRET.set(secret.clone()).unwrap();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            let port = *SERVER_PORT.get().unwrap();
            let secret = APP_SECRET.get().unwrap().clone();
            let handle = app.handle().clone();

            tauri::async_runtime::spawn(async move {
                server::start(port, secret, handle).await;
            });

            log::info!("LidPush started — internal server on :{}", port);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_server_port,
            get_app_secret,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LidPush");
}

#[tauri::command]
fn get_server_port() -> u16 {
    *SERVER_PORT.get().unwrap_or(&0)
}

#[tauri::command]
fn get_app_secret() -> String {
    APP_SECRET.get().cloned().unwrap_or_default()
}
