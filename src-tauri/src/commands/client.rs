//! Connecting to a sharing device.

use super::Context;
use crate::client;
use serde_json::{json, Value};

pub fn connect_password(context: &Context) -> Result<Value, String> {
    let display = context
        .app
        .primary_monitor()
        .map_err(|error| format!("无法获取本机主显示器：{error}"))
        .and_then(|monitor| {
            monitor
                .map(|monitor| (monitor.size().width, monitor.size().height))
                .ok_or_else(|| "无法识别本机主显示器，请手动选择分辨率。".to_string())
        });
    client::connect_password(&context.backend, &context.input, display)
}

pub fn cancel_connect(context: &Context) -> Result<Value, String> {
    context.backend.client()?.cancel(None)?;
    Ok(Value::Null)
}

pub fn cancel(context: &Context) -> Result<Value, String> {
    let id = context.text("操作 ID 格式无效。")?;
    context.backend.client()?.cancel(Some(id))?;
    Ok(Value::Null)
}

pub fn recent_password(context: &Context) -> Result<Value, String> {
    let id = context.device_id_field()?;
    let code = context.field("code", "设备码格式无效。")?;
    let password = context.backend.store()?.remembered_password(id, code)?;
    Ok(json!(password))
}
