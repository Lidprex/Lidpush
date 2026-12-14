use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Serialize, Clone, Debug)]
pub struct PushProgressPayload {
    pub phase: String,
    pub current: u64,
    pub total: u64,
    pub percent: u8,
    pub message: String,
    pub file: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct PushLogPayload {
    pub phase: String,
    pub message: String,
}

pub fn emit_progress(handle: &Option<AppHandle>, payload: PushProgressPayload) {
    if let Some(h) = handle {
        let _ = h.emit("push-progress", payload);
    }
}

pub fn emit_log(handle: &Option<AppHandle>, phase: &str, message: &str) {
    if let Some(h) = handle {
        let _ = h.emit(
            "push-log",
            PushLogPayload {
                phase: phase.to_string(),
                message: message.to_string(),
            },
        );
    }
}

pub fn emit_alert(handle: &Option<AppHandle>, alert_type: &str, title: &str, body: &str) {
    if let Some(h) = handle {
        let _ = h.emit(
            "push-alert",
            serde_json::json!({
                "type": alert_type,
                "title": title,
                "body": body,
            }),
        );
    }
}

pub fn phase_percent(current: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let pct = ((current * 100) / total) as u8;
    if pct >= 100 {
        99
    } else {
        pct
    }
}
