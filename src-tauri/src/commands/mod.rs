//! Backend requests from the user interface.
//!
//! Every request is a named [`Command`] in the [`COMMANDS`] registry. Adding a
//! request means adding one handler function and one registry entry.

mod client;
mod devices;
mod host;
mod system;
pub mod window;

use crate::backend::{Backend, BackendStartup};
use serde_json::Value;
use std::sync::Arc;
use tauri::State;

/// What a handler may use: the application, the backend, and the request input.
pub struct Context {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub app: tauri::AppHandle,
    pub backend: Arc<Backend>,
    pub input: Value,
}

impl Context {
    /// The whole input as a string.
    fn text(&self, invalid: &str) -> Result<&str, String> {
        self.input.as_str().ok_or_else(|| invalid.to_string())
    }

    /// A string field of an object input.
    fn field(&self, name: &str, invalid: &str) -> Result<&str, String> {
        self.input[name].as_str().ok_or_else(|| invalid.to_string())
    }

    fn device_id(&self) -> Result<&str, String> {
        self.text("设备 ID 格式无效。")
    }

    fn device_id_field(&self) -> Result<&str, String> {
        self.field("deviceId", "设备 ID 格式无效。")
    }
}

type Handler = fn(&Context) -> Result<Value, String>;

struct Command {
    name: &'static str,
    handler: Handler,
    /// Whether the refreshed application state is published after success.
    publishes_state: bool,
}

impl Command {
    const fn new(name: &'static str, handler: Handler) -> Self {
        Self {
            name,
            handler,
            publishes_state: true,
        }
    }

    const fn quiet(name: &'static str, handler: Handler) -> Self {
        Self {
            name,
            handler,
            publishes_state: false,
        }
    }
}

const COMMANDS: &[Command] = &[
    Command::new("state", devices::state),
    Command::new("add", devices::add),
    Command::new("remove", devices::remove),
    Command::new("favorite", devices::favorite),
    Command::new("refresh", devices::refresh),
    Command::new("discover", devices::discover),
    Command::new("saveSettings", devices::save_settings),
    Command::new("shortcut", devices::shortcut),
    Command::new("removeShortcut", devices::remove_shortcut),
    Command::new("sunshineUrl", devices::sunshine_url),
    Command::new("hostPassword", host::set_password),
    Command::new("hostRevealPassword", host::reveal_password),
    Command::new("hostStart", host::start),
    Command::new("hostStop", host::stop),
    Command::new("hostFirewallStatus", host::firewall_status),
    Command::new("connectPassword", client::connect_password),
    Command::new("cancelConnect", client::cancel_connect),
    Command::new("cancel", client::cancel),
    Command::quiet("recentPassword", client::recent_password),
    Command::new("openHostSettings", system::open_host_settings),
    Command::new(
        "openHostAccessibilitySettings",
        system::open_host_accessibility_settings,
    ),
    Command::new(
        "openLocalNetworkSettings",
        system::open_local_network_settings,
    ),
    Command::new("hostAccessibilityStatus", system::host_accessibility_status),
    Command::new("openFirewallSettings", system::open_firewall_settings),
    Command::new("revealSolunaApp", system::reveal_soluna_app),
];

fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|command| command.name == name)
}

#[tauri::command]
pub async fn backend_call(
    app: tauri::AppHandle,
    startup: State<'_, Arc<BackendStartup>>,
    method: String,
    input: Value,
) -> Result<Value, String> {
    let command = find(&method).ok_or_else(|| "不允许的后端请求。".to_string())?;
    let startup = Arc::clone(startup.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let context = Context {
            app,
            backend: startup.wait()?,
            input,
        };
        let result = (command.handler)(&context)?;
        if command.publishes_state {
            context.backend.publish_state()?;
        }
        Ok(result)
    })
    .await
    .map_err(|error| format!("后端请求执行失败：{error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_names_are_unique_and_unknown_requests_are_rejected() {
        for (index, command) in COMMANDS.iter().enumerate() {
            assert!(
                COMMANDS[index + 1..]
                    .iter()
                    .all(|other| other.name != command.name),
                "duplicate command {}",
                command.name
            );
        }
        assert!(find("recentPassword").is_some_and(|command| !command.publishes_state));
        assert!(find("hostStart").is_some_and(|command| command.publishes_state));
        assert!(find("unsupportedAction").is_none());
    }
}
