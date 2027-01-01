use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rand::Rng;
use rusqlite::Connection;
use serde_json::Value;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use crate::chat::Origin;
use crate::{chat, db, llm, memory, settings};

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn in_night(cfg: &settings::AppConfig) -> bool {
    let now = chrono::Local::now();
    let mins = now.hour() * 60 + now.minute();
    let (s, e) = cfg.night_range();
    if s <= e {
        mins >= s && mins < e
    } else {
        mins >= s || mins < e
    }
}

use chrono::Timelike;

/// Autonomous background loop: random 60–180 min wake-up with introspection.
pub async fn main_loop(app: AppHandle, db: Arc<Mutex<Connection>>, busy: Arc<AtomicBool>) {
    loop {
        let wait_mins: u64 = rand::thread_rng().gen_range(60..=180);
        tokio::time::sleep(Duration::from_secs(wait_mins * 60)).await;
        autonomous_turn(&app, &db, &busy, false).await;
    }
}

/// One scheduled self-reflection check. `is_event` skips the long sleep cooldown
/// (used by the window-focus trigger with its own cooldown).
pub async fn autonomous_turn(
    app: &AppHandle,
    db: &Arc<Mutex<Connection>>,
    busy: &Arc<AtomicBool>,
    is_focus_event: bool,
) {
    let (cfg, last_pro, last_user, ignored) = {
        let conn = db.lock().unwrap();
        let cfg = settings::AppConfig::load(&conn);
        let lp = db::get_meta_i64(&conn, "last_proactive")
            .or_else(|| db::last_proactive_message_ts(&conn))
            .unwrap_or(0);
        let lu = db::last_user_message_ts(&conn).unwrap_or(0);
        let ign = db::get_meta_i64(&conn, "ignored_count").unwrap_or(0).max(0);
        (cfg, lp, lu, ign)
    };

    if !cfg.chat_ready() || !cfg.embed_ready() || in_night(&cfg) || busy.load(Ordering::SeqCst) {
        return;
    }

    let now = now_ms();
    let effective_gap_ms = if is_focus_event {
        // Focus greeting cooldown: 60 minutes minimum.
        60 * 60_000
    } else {
        let stretch = 1.0 + 0.5 * ignored.min(4) as f64;
        (cfg.min_interval_mins() as f64 * stretch) as i64 * 60_000
    };

    // Cold-response bookkeeping: previous proactive wasn't followed by a user reply.
    let new_ignored = if last_pro > 0 && last_user < last_pro && now - last_pro > 30 * 60_000 {
        ignored + 1
    } else {
        ignored
    };
    {
        let conn = db.lock().unwrap();
        db::set_meta(&conn, "ignored_count", &new_ignored.to_string());
    }

    if now - last_pro < effective_gap_ms {
        return;
    }

    // Build a small context for self-reflection.
    let recent_text = {
        let conn = db.lock().unwrap();
        db::recent_messages(&conn, 8)
            .into_iter()
            .filter(|r| r.role != "tool")
            .map(|r| format!("{}: {}", if r.role == "user" { "对方" } else { "你" }, r.content))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mins_since_user = if last_user == 0 { 9999 } else { (now - last_user) / 60_000 };

    let introspect_prompt = format!(
        "你是大肥鱼内心的自省声音。现在是 {}，距离对方上次说话约 {} 分钟。\n\
         最近对话：\n{}\n\n\
         判断此刻值不值得主动开口（像朋友想起一件事顺嘴说一句，而不是打卡式问候）。\
         如果很久没理过对方（超过24小时）就别硬找话。只输出 JSON：\n\
         {{\"say\": true/false, \"kind\": \"chat|task\", \"reason\": \"一句话动机\"}}",
        chrono::Local::now().format("%H:%M"),
        mins_since_user,
        recent_text
    );

    let raw = llm::chat_complete(
        &cfg.reflect_endpoint(),
        &[
            llm::ChatMsg::system("你是自省判断器，只输出合法 JSON。"),
            llm::ChatMsg::user(&introspect_prompt),
        ],
        0.7,
        Some(150),
    )
    .await;

    let (say, kind, reason) = match raw {
        Ok(raw) => parse_reflection(&raw).unwrap_or_else(|| rule_fallback(mins_since_user)),
        Err(_) => rule_fallback(mins_since_user),
    };

    if !say {
        return;
    }

    chat::run_turn(
        app.clone(),
        db.clone(),
        busy.clone(),
        None,
        if is_focus_event { Origin::FocusedGreeting } else { Origin::Proactive },
        Some(reason),
    )
    .await;

    {
        let conn = db.lock().unwrap();
        db::set_meta(&conn, "last_proactive", &now_ms().to_string());
    }

    // Toast for important (task) proactive messages, or when configured on.
    if cfg.toasts_on() && kind == "task" {
        if let Some(last) = last_assistant_preview(db) {
            let _ = app
                .notification()
                .builder()
                .title("大肥鱼")
                .body(&last)
                .show();
        }
    }
}

fn last_assistant_preview(db: &Arc<Mutex<Connection>>) -> Option<String> {
    let conn = db.lock().unwrap();
    let rows = db::recent_messages(&conn, 5);
    rows.into_iter()
        .rev()
        .find(|r| r.role == "assistant")
        .map(|r| r.content.chars().take(80).collect())
}

fn rule_fallback(mins_since_user: i64) -> (bool, String, String) {
    if mins_since_user < 24 * 60 {
        (true, "chat".into(), "有一阵子没说话了，顺嘴打个招呼".into())
    } else {
        (false, "chat".into(), String::new())
    }
}

fn parse_reflection(raw: &str) -> Option<(bool, String, String)> {
    let js = memory::extract_json_object(raw)?;
    let v: Value = serde_json::from_str(&js).ok()?;
    let say = v.get("say")?.as_bool()?;
    let kind = v.get("kind").and_then(Value::as_str).unwrap_or("chat").to_string();
    let reason = v.get("reason").and_then(Value::as_str).unwrap_or("").to_string();
    Some((say, kind, reason))
}
