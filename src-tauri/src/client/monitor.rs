//! Follows a running native stream and reports its progress and outcome.

use super::ClientRuntime;
use crate::events::{self, Events};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, ChildStderr, ChildStdout},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::JoinHandle,
};

const MAX_EVENT_LINE: usize = 65_536;
const MAX_STDERR_TAIL: usize = 4000;

pub struct StreamMonitor {
    pub events: Events,
    pub client: Arc<Mutex<ClientRuntime>>,
    pub operation_id: String,
    pub device_id: String,
    pub app_name: String,
    pub cancelled: Arc<AtomicBool>,
}

impl StreamMonitor {
    /// Blocks until the engine exits, then clears the session and reports the result.
    pub fn run(self, mut child: Child, stdout: ChildStdout, stderr: ChildStderr) {
        let stderr_thread = collect_stderr_tail(stderr);
        let (saw_frame, protocol_error) = self.follow_events(&mut child, stdout);
        let status = child.wait().ok();
        let stderr = stderr_thread.join().unwrap_or_default();
        let cancelled = self.cancelled.load(Ordering::Acquire);
        let error = protocol_error.or_else(|| {
            if !cancelled && !saw_frame {
                Some(if stderr.trim().is_empty() {
                    "串流已结束，但没有收到渲染首帧。".to_string()
                } else {
                    format!("soluna-stream 已退出：{}", stderr.trim())
                })
            } else if !cancelled && !status.is_some_and(|status| status.success()) {
                Some(format!(
                    "soluna-stream 已退出：{}",
                    stderr.trim().chars().take(1000).collect::<String>()
                ))
            } else {
                None
            }
        });
        if let Ok(mut client) = self.client.lock() {
            client.clear(&self.operation_id);
        }
        let mut event = json!({
            "id": self.operation_id,
            "deviceId": self.device_id,
            "kind": "stream",
            "app": self.app_name,
            "cancelled": cancelled,
            "success": !cancelled && error.is_none(),
        });
        if let Some(error) = error {
            event["error"] = json!(error);
        }
        self.events.emit(events::ENGINE, event);
    }

    /// Relays engine events until its output ends; returns whether a frame was
    /// rendered and the protocol error, if any.
    fn follow_events(&self, child: &mut Child, stdout: ChildStdout) -> (bool, Option<String>) {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        let mut saw_frame = false;
        let mut protocol_error = None;
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) => break,
                Ok(_) if line.len() > MAX_EVENT_LINE => {
                    protocol_error = Some("原生引擎输出超过限制，已终止。".to_string());
                    let _ = child.kill();
                    break;
                }
                Ok(_) => {}
                Err(error) => {
                    protocol_error = Some(format!("无法读取原生引擎状态：{error}"));
                    let _ = child.kill();
                    break;
                }
            }
            let Ok(event) = serde_json::from_slice::<Value>(&line) else {
                protocol_error = Some("原生引擎协议错误：事件不是有效 JSON。".into());
                let _ = child.kill();
                break;
            };
            let mut payload = json!({
                "id": self.operation_id,
                "deviceId": self.device_id,
                "kind": "stream",
                "app": self.app_name,
                "engine": "native",
                "progress": true,
            });
            match event["event"].as_str().unwrap_or_default() {
                "first-frame" => {
                    saw_frame = true;
                    payload["progress"] = Value::Bool(false);
                    payload["firstFrame"] = Value::Bool(true);
                    payload["width"] = event["width"].clone();
                    payload["height"] = event["height"].clone();
                    self.update_session(|session| update_stream_phase(session, &event, saw_frame));
                }
                "connected" | "stage" => {
                    self.update_session(|session| update_stream_phase(session, &event, saw_frame));
                }
                "stats" => self.update_session(|session| {
                    session["stats"] = json!({
                        "decoded": event["decoded"],
                        "rendered": event["rendered"],
                        "audioPackets": event["audioPackets"],
                        "keyboardEvents": event["keyboardEvents"],
                    });
                }),
                "error" => {
                    payload["warning"] = event["message"].clone();
                    protocol_error = event["message"].as_str().map(str::to_owned);
                }
                "warning" => payload["warning"] = event["message"].clone(),
                _ => continue,
            }
            self.events.emit(events::ENGINE, payload);
            if self.cancelled.load(Ordering::Acquire) {
                let _ = child.kill();
                break;
            }
        }
        (saw_frame, protocol_error)
    }

    fn update_session(&self, update: impl FnOnce(&mut Value)) {
        if let Ok(mut client) = self.client.lock() {
            client.update_session(&self.operation_id, update);
        }
    }
}

fn collect_stderr_tail(stderr: ChildStderr) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = String::new();
        let mut reader = BufReader::new(stderr);
        let mut buffer = [0_u8; 1024];
        while let Ok(count) = reader.read(&mut buffer) {
            if count == 0 {
                break;
            }
            text.push_str(&String::from_utf8_lossy(&buffer[..count]));
            if text.len() > MAX_STDERR_TAIL {
                text.drain(..text.len() - MAX_STDERR_TAIL);
            }
        }
        text
    })
}

fn update_stream_phase(session: &mut Value, event: &Value, saw_frame: bool) {
    if saw_frame {
        session["phase"] = json!("streaming");
    } else if event["event"] == "connected" {
        session["phase"] = json!("waiting-frame");
    } else if event["event"] == "stage" {
        session["phase"] = event["name"].clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_connection_events_do_not_revert_streaming_phase() {
        let mut session = json!({"phase": "starting"});
        update_stream_phase(
            &mut session,
            &json!({"event": "stage", "name": "RTSP"}),
            false,
        );
        assert_eq!(session["phase"], "RTSP");
        update_stream_phase(&mut session, &json!({"event": "connected"}), false);
        assert_eq!(session["phase"], "waiting-frame");
        update_stream_phase(&mut session, &json!({"event": "first-frame"}), true);
        assert_eq!(session["phase"], "streaming");
        update_stream_phase(&mut session, &json!({"event": "connected"}), true);
        update_stream_phase(
            &mut session,
            &json!({"event": "stage", "name": "late"}),
            true,
        );
        assert_eq!(session["phase"], "streaming");
    }
}
