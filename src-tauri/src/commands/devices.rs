//! Saved devices, their shortcuts, and the stream settings.

use super::Context;
use crate::{network, validation};
use serde_json::{json, Value};
use std::time::Duration;

pub fn state(context: &Context) -> Result<Value, String> {
    context.backend.snapshot()
}

pub fn add(context: &Context) -> Result<Value, String> {
    let input: validation::DeviceInput = serde_json::from_value(context.input.clone())
        .map_err(|error| format!("设备格式无效：{error}"))?;
    let device = context.backend.store()?.add(input)?;
    let status = network::probe(&device.address);
    context
        .backend
        .statuses()?
        .insert(device.id.clone(), status);
    Ok(json!(device.id))
}

pub fn remove(context: &Context) -> Result<Value, String> {
    let id = context.device_id()?;
    {
        let mut store = context.backend.store()?;
        let client = context.backend.client()?;
        if client.device_id() == Some(id) {
            return Err("请先结束该设备的原生串流，再移除设备。".into());
        }
        store.remove(id)?;
    }
    context.backend.statuses()?.remove(id);
    Ok(Value::Null)
}

pub fn favorite(context: &Context) -> Result<Value, String> {
    context.backend.store()?.favorite(context.device_id()?)?;
    Ok(Value::Null)
}

pub fn save_settings(context: &Context) -> Result<Value, String> {
    let settings: validation::Settings = serde_json::from_value(context.input.clone())
        .map_err(|error| format!("设置格式无效：{error}"))?;
    context.backend.store()?.settings(settings)?;
    Ok(Value::Null)
}

pub fn shortcut(context: &Context) -> Result<Value, String> {
    let device_id = context.device_id_field()?;
    let name = context.field("name", "快捷方式名称无效。")?;
    let app_name = context.field("app", "Sunshine 应用名称无效。")?;
    context
        .backend
        .store()?
        .shortcut(device_id, name.to_owned(), app_name.to_owned())?;
    Ok(Value::Null)
}

pub fn remove_shortcut(context: &Context) -> Result<Value, String> {
    let device_id = context.device_id_field()?;
    let shortcut_id = context.field("shortcutId", "快捷方式 ID 格式无效。")?;
    context
        .backend
        .store()?
        .remove_shortcut(device_id, shortcut_id)?;
    Ok(Value::Null)
}

/// Probes one device, or every saved device when no id is given.
pub fn refresh(context: &Context) -> Result<Value, String> {
    let devices = {
        let store = context.backend.store()?;
        let snapshot = store.snapshot()?;
        if let Some(id) = context.input.as_str() {
            vec![store.device(id)?]
        } else {
            snapshot.devices
        }
    };
    for device in devices {
        let status = network::probe(&device.address);
        context.backend.statuses()?.insert(device.id, status);
    }
    context.backend.snapshot()
}

pub fn discover(_context: &Context) -> Result<Value, String> {
    serde_json::to_value(network::discover(Duration::from_millis(4500))?)
        .map_err(|error| format!("无法返回发现结果：{error}"))
}

/// The Sunshine web interface of a saved device, or of this device by default.
pub fn sunshine_url(context: &Context) -> Result<Value, String> {
    let input = &context.input;
    let target = if input.is_null() || input.as_str() == Some("") {
        "127.0.0.1:47990".to_owned()
    } else {
        let device = context.backend.store()?.device(context.device_id()?)?;
        let parsed = network::resolve_lan(&device.address)?;
        format!("{}:{}", parsed.ip, parsed.port + 1)
    };
    Ok(json!(format!("https://{target}/")))
}
