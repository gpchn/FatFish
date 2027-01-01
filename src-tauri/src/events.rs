// Event emission helpers bridging Rust engine -> React UI.

use serde::Serialize;
use tauri::{AppHandle, Emitter};

pub const EV_BUBBLE: &str = "chat:bubble";
pub const EV_TYPING: &str = "chat:typing";
pub const EV_ACTION: &str = "chat:action";
pub const EV_ERROR: &str = "chat:error";
pub const EV_DONE: &str = "chat:done";

#[derive(Clone, Serialize)]
pub struct BubblePayload {
    pub text: String,
    pub bubble_index: usize,
    pub origin: String,
    pub has_more: bool,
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

pub fn emit_bubble(app: &AppHandle, text: &str, index: usize, origin: &str, has_more: bool) {
    let _ = app.emit(
        EV_BUBBLE,
        BubblePayload {
            text: text.to_string(),
            bubble_index: index,
            origin: origin.to_string(),
            has_more,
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

pub fn emit_done(app: &AppHandle) {
    let _ = app.emit(EV_DONE, ());
}
