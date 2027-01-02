use tauri::{AppHandle, Emitter, Manager, State};

use crate::{llm, memory, settings::AppConfig, AppState};

#[tauri::command]
pub fn send_message(state: State<'_, AppState>, text: String) -> Result<(), String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("消息为空".into());
    }
    let cfg = {
        let conn = state.db.lock().unwrap();
        AppConfig::load(&conn)
    };
    if !cfg.chat_ready() || !cfg.embed_ready() {
        return Err("请先在设置里填好聊天模型和记忆 embedding（必填）。".into());
    }

    let ts = chrono::Utc::now().timestamp_millis();
    let id = {
        let conn = state.db.lock().unwrap();
        db_add(&conn, &text, ts)
    };
    // Hand over to turn-taking loop (collect burst -> judge reply/wait/silent).
    crate::turn_loop::push_user(text, ts, id);
    Ok(())
}

#[tauri::command]
pub fn notify_user_typing(typing: bool) {
    crate::turn_loop::push_typing(typing);
}

fn db_add(conn: &rusqlite::Connection, text: &str, ts: i64) -> i64 {
    crate::db::add_message(conn, "user", "user", text, ts)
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
pub fn save_config(state: State<'_, AppState>, app: AppHandle, cfg: AppConfig) -> Result<(), String> {
    let mut cfg = cfg;
    if cfg.chat_temperature.trim().is_empty() {
        cfg.chat_temperature = "0.9".into();
    }
    let conn = state.db.lock().unwrap();
    cfg.save(&conn);
    drop(conn);
    let _ = app.emit("config:changed", ());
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
                None,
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
    crate::turn_loop::clear();
    let conn = state.db.lock().unwrap();
    conn.execute("DELETE FROM messages", [])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM message_embeddings", [])
        .map_err(|e| e.to_string())?;
    Ok(())
}

const AVATAR_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

#[derive(serde::Serialize)]
pub struct UserAvatar {
    pub bytes: Vec<u8>,
    pub ext: String,
}

#[tauri::command]
pub fn get_user_avatar() -> Option<UserAvatar> {
    let dir = crate::state::data_dir();
    for ext in AVATAR_EXTS {
        let path = dir.join(format!("avatar.{ext}"));
        if path.exists() {
            if let Ok(bytes) = std::fs::read(&path) {
                return Some(UserAvatar { bytes, ext: ext.to_string() });
            }
        }
    }
    None
}

#[tauri::command]
pub fn clear_user_avatar() {
    let dir = crate::state::data_dir();
    for ext in AVATAR_EXTS {
        let _ = std::fs::remove_file(dir.join(format!("avatar.{ext}")));
    }
}

#[tauri::command]
pub fn save_user_avatar(bytes: Vec<u8>, ext: String) -> Result<(), String> {
    let ext = ext.trim().trim_start_matches('.').to_lowercase();
    if !AVATAR_EXTS.contains(&ext.as_str()) {
        return Err("仅支持 png / jpg / jpeg / gif / webp 图片".into());
    }
    if bytes.is_empty() || bytes.len() > 5 * 1024 * 1024 {
        return Err("图片为空或过大（上限 5MB）".into());
    }
    let dir = crate::state::data_dir();
    for old in AVATAR_EXTS {
        if old != ext {
            let _ = std::fs::remove_file(dir.join(format!("avatar.{old}")));
        }
    }
    let tmp = dir.join(format!("avatar.{ext}.tmp"));
    let target = dir.join(format!("avatar.{ext}"));
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn read_sticker(name: String) -> Result<Vec<u8>, String> {
    let dir = crate::state::data_dir();
    let file = crate::tools::resolve_sticker(&dir, &name).ok_or_else(|| "表情包不存在".to_string())?;
    std::fs::read(dir.join("stickers").join(file)).map_err(|e| e.to_string())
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


