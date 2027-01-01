use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

pub const EV_BUBBLE: &str = "chat:bubble";
pub const EV_TYPING: &str = "chat:typing";
pub const EV_ACTION: &str = "chat:action";
pub const EV_ERROR: &str = "chat:error";
pub const EV_DONE: &str = "chat:done";
pub const EV_TURN_START: &str = "chat:turn_start";

static NEXT_TURN_ID: AtomicU64 = AtomicU64::new(1);

pub fn alloc_turn_id() -> u64 {
    NEXT_TURN_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Serialize)]
pub struct BubblePayload {
    pub text: String,
    pub bubble_index: usize,
    pub origin: String,
    pub has_more: bool,
    pub turn_id: u64,
}

#[derive(Clone, Serialize)]
pub struct TurnStartPayload {
    pub turn_id: u64,
}

#[derive(Clone, Serialize)]
pub struct DonePayload {
    pub turn_id: u64,
}

#[derive(Clone, Serialize)]
pub struct TypingPayload {
    pub typing: bool,
}

#[derive(Clone, Serialize)]
pub struct ActionPayload {
    pub text: String,
}

#[derive(Clone, Serialize)]
pub struct ErrorPayload {
    pub message: String,
}

pub fn emit_turn_start(app: &AppHandle, turn_id: u64) {
    let _ = app.emit(EV_TURN_START, TurnStartPayload { turn_id });
}

pub fn emit_bubble(app: &AppHandle, text: &str, index: usize, origin: &str, has_more: bool, turn_id: u64) {
    let _ = app.emit(
        EV_BUBBLE,
        BubblePayload {
            text: text.to_string(),
            bubble_index: index,
            origin: origin.to_string(),
            has_more,
            turn_id,
        },
    );
}

pub fn emit_typing(app: &AppHandle, on: bool) {
    let _ = app.emit(EV_TYPING, TypingPayload { typing: on });
}

pub fn emit_action(app: &AppHandle, text: &str) {
    let _ = app.emit(EV_ACTION, ActionPayload { text: text.to_string() });
}

pub fn emit_error(app: &AppHandle, msg: &str) {
    let _ = app.emit(EV_ERROR, ErrorPayload { message: msg.to_string() });
}

pub fn emit_done(app: &AppHandle, turn_id: u64) {
    let _ = app.emit(EV_DONE, DonePayload { turn_id });
}
