//! Sharing this device.

use super::Context;
use crate::{events, platform::firewall, sharing};
use serde_json::{json, Value};
use std::io::Write;

pub fn set_password(context: &Context) -> Result<Value, String> {
    let input = &context.input;
    let password = input
        .as_str()
        .or_else(|| input["password"].as_str())
        .ok_or_else(|| "访问密码格式无效。".to_string())?;
    sharing::set_password(&context.backend, password)?;
    Ok(Value::Null)
}

pub fn reveal_password(context: &Context) -> Result<Value, String> {
    let access = context.backend.access()?;
    let password = access
        .password()
        .ok_or_else(|| "旧密码无法找回，请停止协助并重新设置固定密码。".to_string())?;
    Ok(json!(password))
}

pub fn start(context: &Context) -> Result<Value, String> {
    let started = std::time::Instant::now();
    let progress = |stage: &str| {
        let elapsed = started.elapsed().as_millis();
        // A closed stderr must not abort startup while the host is locked.
        let _ = writeln!(std::io::stderr(), "Host startup: {stage} ({elapsed}ms)");
        context.backend.events.emit(
            events::ENGINE,
            json!({"hostStartup": stage, "elapsedMs": elapsed}),
        );
    };
    sharing::start(&context.backend, &progress)?;
    if let Err(error) = context
        .backend
        .store()
        .and_then(|mut store| store.resume_sharing(true))
    {
        return match sharing::stop(&context.backend) {
            Ok(()) => Err(format!("无法保存自动开启设置，共享已停止：{error}")),
            Err(stop_error) => Err(format!(
                "无法保存自动开启设置：{error}；停止共享失败：{stop_error}"
            )),
        };
    }
    Ok(Value::Null)
}

pub fn stop(context: &Context) -> Result<Value, String> {
    let preference = context
        .backend
        .store()
        .and_then(|mut store| store.resume_sharing(false));
    let stopped = sharing::stop(&context.backend);
    match (preference, stopped) {
        (Ok(()), Ok(())) => {}
        (Err(error), Ok(())) => return Err(format!("共享已停止，但无法保存关闭状态：{error}")),
        (Ok(()), Err(error)) => return Err(error),
        (Err(error), Err(stop_error)) => {
            return Err(format!(
                "无法保存关闭状态：{error}；停止共享失败：{stop_error}"
            ))
        }
    }
    Ok(Value::Null)
}

pub fn firewall_status(context: &Context) -> Result<Value, String> {
    Ok(json!(firewall::status(&context.backend.resources)?))
}
