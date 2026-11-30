#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(all(feature = "microsoft-store", not(target_os = "windows")))]
compile_error!("The microsoft-store feature requires Windows.");

mod access;
mod backend;
mod client;
mod commands;
#[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
mod embedded;
mod entry;
mod events;
mod host_control;
mod host_runtime;
mod network;
mod platform;
mod process;
mod sharing;
mod store;
#[cfg(feature = "microsoft-store")]
mod store_updates;
mod validation;

use backend::{Backend, BackendStartup};
use std::sync::Arc;
use tauri::{Emitter, Manager};

fn main() {
    if let Some(code) = entry::run_subprocess() {
        std::process::exit(code);
    }
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::backend_call,
            commands::window::check_store_updates,
            commands::window::open_link,
            commands::window::open_external,
            commands::window::window_action
        ])
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    if let Err(error) = window.emit(events::WINDOW_CLOSE_REQUESTED, ()) {
                        eprintln!("无法发送窗口关闭请求：{error}");
                    }
                }
            }
        })
        .setup(|app| {
            let startup = Arc::new(BackendStartup::default());
            app.manage(Arc::clone(&startup));
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let result =
                    tauri::async_runtime::spawn_blocking(move || Backend::initialize(&handle))
                        .await
                        .map_err(|error| format!("后端初始化失败：{error}"))
                        .and_then(|result| result);
                startup.finish(result);
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build Tauri application");

    app.run(|app, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            if let Some(backend) = app
                .try_state::<Arc<BackendStartup>>()
                .and_then(|startup| startup.initialized())
            {
                backend.shutdown();
            }
        }
    });
}
