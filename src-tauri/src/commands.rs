use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager, State};

use crate::chat::Origin;
use crate::{chat, llm, memory, settings::AppConfig, AppState};

#[tauri::command]
pub fn send_message(app: AppHandle, state: State<'_, AppState>, text: String) -> Result<(), String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("消息为空".into());
    }
    let cfg = {
        let conn = state.db.lock().unwrap();
        AppConfig::load(&conn)
    };
    if !cfg.chat_ready() || !cfg.embed_ready() {
        return Err("请先在右上角设置里填好聊天模型和记忆 embedding（必填）。".into());
    }
    if state.busy.load(Ordering::SeqCst) {
        return Err("大肥鱼还在回复上一条，稍等一下～".into());
    }

    let ts = chrono::Utc::now().timestamp_millis();
    {
        let conn = state.db.lock().unwrap();
        db_add(&conn, &text, ts);
    }

    let db = state.db.clone();
    let busy = state.busy.clone();
    tauri::async_runtime::spawn(async move {
        chat::run_turn(app, db, busy, Some(text), Origin::User, None).await;
    });
    Ok(())
}

fn db_add(conn: &rusqlite::Connection, text: &str, ts: i64) {
    crate::db::add_message(conn, "user", "user", text, ts);
}

#[tauri::command]
pub fn list_messages(state: State<'_, AppState>, limit: Option<i64>) -> Vec<memory::MessageView> {
    let conn = state.db.lock().unwrap();
    memory::list_views(&conn, limit.unwrap_or(500))
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppConfig {
    let conn = state.db.lock().unwrap();
    AppConfig::load(&conn)
}

#[tauri::command]
pub fn save_config(state: State<'_, AppState>, cfg: AppConfig) -> Result<(), String> {
    let mut cfg = cfg;
    if cfg.chat_temperature.trim().is_empty() {
        cfg.chat_temperature = "0.9".into();
    }
    let conn = state.db.lock().unwrap();
    cfg.save(&conn);
    Ok(())
}

#[tauri::command]
pub async fn test_connection(kind: String, cfg: AppConfig) -> Result<String, String> {
    match kind.as_str() {
        "embed" => {
            if !cfg.embed_ready() {
                return Err("请先填好 embedding 的 Base URL / API Key / 模型名".into());
            }
            let r = llm::embed(&cfg.embed_endpoint(), &["测试一下".to_string()]).await?;
            Ok(format!("记忆 embedding 连接成功（向量维度 {}）", r[0].len()))
        }
        _ => {
            if !cfg.chat_ready() {
                return Err("请先填好聊天模型的 Base URL / API Key / 模型名".into());
            }
            llm::chat_complete(
                &cfg.chat_endpoint(),
                &[llm::ChatMsg::user("只回复两个字：收到")],
                0.3,
                Some(20),
            )
            .await?;
            Ok("聊天模型连接成功".into())
        }
    }
}

#[tauri::command]
pub fn on_window_focused(app: AppHandle, state: State<'_, AppState>) {
    let db = state.db.clone();
    let busy = state.busy.clone();
    tauri::async_runtime::spawn(async move {
        // Only greet on focus after >2 hours of silence (handled by scheduler checks).
        crate::scheduler::autonomous_turn(&app, &db, &busy, true).await;
    });
}

#[tauri::command]
pub fn clear_chat_history(state: State<'_, AppState>) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    conn.execute("DELETE FROM messages", [])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM message_embeddings", [])
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn open_settings(app: AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.center();
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

// Keep AtomicBool import used.
#[allow(dead_code)]
fn _unused(_b: &AtomicBool) {}
