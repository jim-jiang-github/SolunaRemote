//! The single pairing or streaming operation the client may run at a time.

use serde_json::{json, Value};
use std::{
    io::Write,
    process::ChildStdin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

pub struct ClientRuntime {
    session: Option<Value>,
    operation_id: Option<String>,
    cancelled: Option<Arc<AtomicBool>>,
    stdin: Option<Arc<Mutex<ChildStdin>>>,
}

/// The session document reported to the user interface.
pub fn stream_session(operation_id: &str, device_id: &str, app: &str, phase: &str) -> Value {
    json!({
        "id": operation_id,
        "deviceId": device_id,
        "kind": "stream",
        "app": app,
        "startedAt": unix_time_seconds(),
        "phase": phase,
    })
}

fn unix_time_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

impl ClientRuntime {
    pub fn new() -> Self {
        Self {
            session: None,
            operation_id: None,
            cancelled: None,
            stdin: None,
        }
    }

    pub fn session(&self) -> Option<&Value> {
        self.session.as_ref()
    }

    pub fn is_active(&self) -> bool {
        self.operation_id.is_some()
    }

    pub fn is_current(&self, operation_id: &str) -> bool {
        self.operation_id.as_deref() == Some(operation_id)
    }

    /// The device of the running session, if any.
    pub fn device_id(&self) -> Option<&str> {
        self.session
            .as_ref()
            .and_then(|session| session["deviceId"].as_str())
    }

    pub fn begin(
        &mut self,
        operation_id: &str,
        cancelled: Arc<AtomicBool>,
        session: Value,
    ) -> Result<(), String> {
        if self.is_active() {
            return Err("已有配对或串流正在运行，请先结束当前操作。".into());
        }
        self.operation_id = Some(operation_id.to_owned());
        self.cancelled = Some(cancelled);
        self.session = Some(session);
        Ok(())
    }

    /// Changes the session document, unless another operation has taken over.
    pub fn update_session(&mut self, operation_id: &str, update: impl FnOnce(&mut Value)) {
        if self.is_current(operation_id) {
            if let Some(session) = self.session.as_mut() {
                update(session);
            }
        }
    }

    pub fn attach_stream(&mut self, session: Value, stdin: Arc<Mutex<ChildStdin>>) {
        self.session = Some(session);
        self.stdin = Some(stdin);
    }

    pub fn clear(&mut self, operation_id: &str) {
        if self.is_current(operation_id) {
            self.session = None;
            self.operation_id = None;
            self.cancelled = None;
            self.stdin = None;
        }
    }

    /// Requests the running operation to stop; `None` cancels whichever is active.
    pub fn cancel(&mut self, operation_id: Option<&str>) -> Result<(), String> {
        if self.operation_id.is_none() && operation_id.is_none() {
            return Ok(());
        }
        let active_id = self
            .operation_id
            .as_deref()
            .ok_or_else(|| "操作已经结束。".to_string())?;
        if operation_id.is_some_and(|id| id != active_id) {
            return Err("操作已经结束。".into());
        }
        if let Some(cancelled) = &self.cancelled {
            cancelled.store(true, Ordering::Release);
        }
        if let Some(session) = self.session.as_mut() {
            session["phase"] = json!("stopping");
        }
        if let Some(stdin) = &self.stdin {
            stdin
                .lock()
                .map_err(|_| "原生串流输入不可用。".to_string())?
                .write_all(b"stop\n")
                .map_err(|error| format!("无法停止原生串流：{error}"))?;
        }
        Ok(())
    }
}
