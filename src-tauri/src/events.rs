//! Events published to the user interface.
//!
//! The backend only knows the [`EventSink`] abstraction, so its logic does not
//! depend on the Tauri runtime.

use serde_json::Value;
use std::sync::Arc;
use tauri::Emitter;

pub const STATE: &str = "lan:state";
pub const ENGINE: &str = "lan:engine";
pub const WINDOW_CLOSE_REQUESTED: &str = "lan:window-close-requested";

pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
}

pub type Events = Arc<dyn EventSink>;

pub struct TauriEvents(pub tauri::AppHandle);

impl EventSink for TauriEvents {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit(event, payload);
    }
}
