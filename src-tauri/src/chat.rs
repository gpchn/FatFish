use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use tauri::AppHandle;
use tokio::sync::{mpsc, oneshot};

use crate::{db, events, llm, memory, persona, settings, state, tools};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Origin {
    User,
}

impl Origin {
    pub fn as_str(&self) -> &'static str {
        match self {
            Origin::User => "user",
        }
    }
}

struct BusyGuard(Arc<AtomicBool>);
impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Incremental splitter: `~` on its own line separates bubbles.
struct Segmenter {
    line_buf: String,
    segment: String,
}

impl Segmenter {
    fn new() -> Self {
        Self { line_buf: String::new(), segment: String::new() }
    }

    fn feed(&mut self, delta: &str, tx: &mpsc::UnboundedSender<String>) {
        self.line_buf.push_str(delta);
        while let Some(pos) = self.line_buf.find('\n') {
            let line = self.line_buf[..pos].to_string();
            self.line_buf.drain(..=pos);
            self.consume_line(&line, tx);
        }
    }

    fn consume_line(&mut self, line: &str, tx: &mpsc::UnboundedSender<String>) {
        if is_separator(line) {
            self.flush(tx);
        } else {
            self.segment.push_str(line);
            self.segment.push('\n');
        }
    }

    fn flush(&mut self, tx: &mpsc::UnboundedSender<String>) {
        let s = self.segment.trim().to_string();
        self.segment.clear();
        if !s.is_empty() {
            let _ = tx.send(s);
        }
    }

    fn finish(&mut self, tx: &mpsc::UnboundedSender<String>) {
        let tail = self.line_buf.trim_end().to_string();
        self.line_buf.clear();
        if !tail.is_empty() {
            self.consume_line(&tail, tx);
        }
        self.flush(tx);
    }
}

fn is_separator(line: &str) -> bool {
    let t = line.trim();
    t == "~" || t == "～"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_split_on_tilde_lines() {
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let mut seg = Segmenter::new();
        // First feed has no newline yet, second completes the `~` separator line.
        seg.feed("哼，又来了\n~", &tx);
        seg.feed("\n才不是担心你", &tx);
        seg.finish(&tx);
        drop(tx);
        let mut got = Vec::new();
        while let Ok(s) = rx.try_recv() {
            got.push(s);
        }
        assert_eq!(got.len(), 2, "expected 2 bubbles, got {:?}", got);
        assert_eq!(got[0], "哼，又来了");
        assert_eq!(got[1], "才不是担心你");
    }

    #[test]
    fn tool_json_only_in_strict_form() {
        let j = r#"{"action":"web_search","query":"天气"}"#;
        assert!(tools::parse_action(j).is_some());
        assert!(tools::parse_action("哼，让我看看\nweb_search").is_none());
    }

    #[test]
    fn json_extractor_handles_fences() {
        let raw = "```json\n{\"say\": true, \"reason\": \"想他\"}\n```";
        let js = memory::extract_json_object(raw).unwrap();
        assert!(js.contains("\"say\""));
    }
}

/// One streaming round: emits bubbles as segments complete, returns the last
/// segment if it was a tool-action JSON.
async fn stream_round(
    app: &AppHandle,
    db: &Arc<Mutex<Connection>>,
    origin: Origin,
    endpoint: &llm::Endpoint,
    messages: Vec<llm::ChatMsg>,
    temperature: f32,
    bubble_index_start: usize,
    turn_id: u64,
) -> (String, Option<String>, usize) {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let (done_tx, done_rx) = oneshot::channel::<String>();

    let ep = endpoint.clone();
    tokio::spawn(async move {
        let mut seg = Segmenter::new();
        let full = llm::chat_stream(&ep, &messages, temperature, |d| seg.feed(d, &tx)).await;
        seg.finish(&tx);
        drop(tx);
        let text = match full {
            Ok(t) => t,
            Err(e) => format!("__ERROR__{e}"),
        };
        let _ = done_tx.send(text);
    });

    let mut last_text = String::new();
    let mut pending_action: Option<String> = None;
    let mut index = bubble_index_start;

    while let Some(seg) = rx.recv().await {
        if tools::parse_action(&seg).is_some() {
            pending_action = Some(seg);
            continue;
        }
        last_text = seg.clone();
        events::emit_bubble(app, &seg, index, origin.as_str(), true, turn_id);
        events::emit_typing(app, true);
        index += 1;
        let ts = chrono::Utc::now().timestamp_millis();
        {
            let conn = db.lock().unwrap();
            db::add_message(&conn, "assistant", origin.as_str(), &seg, ts);
        }
        // Minimum pacing gap so bubbles feel human rather than dumped at once.
        tokio::time::sleep(Duration::from_millis(650)).await;
    }

    let full_raw = done_rx.await.unwrap_or_default();
    if let Some(err) = full_raw.strip_prefix("__ERROR__") {
        events::emit_error(app, err);
        return (String::new(), None, index);
    }

    // If the model ignored `~` and produced one long paragraph, emit it as a single bubble.
    if index == bubble_index_start && pending_action.is_none() {
        let tail = full_raw.trim().to_string();
        if !tail.is_empty() {
            last_text = tail.clone();
            events::emit_bubble(app, &tail, index, origin.as_str(), true, turn_id);
            index += 1;
            let ts = chrono::Utc::now().timestamp_millis();
            let conn = db.lock().unwrap();
            db::add_message(&conn, "assistant", origin.as_str(), &tail, ts);
        }
    }

    (last_text, pending_action, index)
}

/// Main turn entry. Caller is responsible for inserting the user message first (if any).
pub async fn run_turn(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    busy: Arc<AtomicBool>,
    user_query: Option<String>,
    origin: Origin,
    motivation: Option<String>,
) {
    let turn_id = events::alloc_turn_id();
    events::emit_turn_start(&app, turn_id);
    if busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        events::emit_done(&app, turn_id);
        return;
    }
    let _guard = BusyGuard(busy);

    let cfg = {
        let conn = db.lock().unwrap();
        settings::AppConfig::load(&conn)
    };
    if !cfg.chat_ready() || !cfg.embed_ready() {
        let missing = if !cfg.chat_ready() && !cfg.embed_ready() {
            "聊天模型和记忆 embedding 都还没配置"
        } else if !cfg.chat_ready() {
            "聊天模型还没配置"
        } else {
            "记忆 embedding（必填）还没配置"
        };
        events::emit_error(&app, &format!("{missing}，请到右上角设置里填写。"));
        events::emit_done(&app, turn_id);
        return;
    }

    crate::logs::write(
        "info",
        "聊天",
        format!("收到用户消息（{} 字）", user_query.as_ref().map(|s| s.chars().count()).unwrap_or(0)),
        user_query.clone().unwrap_or_default(),
    );
    events::emit_typing(&app, true);

    // Embed the query before taking the DB lock (no await while holding MutexGuard).
    let query_vec = match user_query.as_deref() {
        Some(q) if !q.trim().is_empty() => llm::embed(&cfg.embed_endpoint(), &[q.to_string()])
            .await
            .ok()
            .and_then(|mut v| v.pop()),
        _ => None,
    };
    let (memory_block, history) = {
        let conn = db.lock().unwrap();
        memory::build_context(&conn, &cfg, query_vec.as_deref())
    };

    const NO_AI_RULES: &str = "\n\n【硬性底线】只输出你直接在聊天框里打出来的字：不写括号动作/旁白/内心戏，不用列表/标题/Markdown，不复述对方的话，不说客套客服话。一条能说清就只发一条，不用凑条数；多条用单独一行 ~ 分隔。";

    let mut system = persona::load_persona();
    system.push_str(NO_AI_RULES);
    system.push_str(&memory_block);
    system.push_str("\n\n");
    system.push_str(tools::tool_prompt());
    if let Some(m) = motivation {
        let label = if origin == Origin::User { "本轮回复提示" } else { "这次主动开口的念头" };
        system.push_str(&format!("\n\n【{label}】{m}（参考即可，别把这个提示本身照抄出来）\n"));
    }

    let mut messages = vec![llm::ChatMsg::system(system)];
    messages.extend(history);

    let mut bubble_index = 0usize;
    let mut last_text = String::new();
    let mut spoken: Vec<String> = Vec::new();

    for _round in 0..6 {
        let (text, action_seg, next_index) = stream_round(
            &app,
            &db,
            origin,
            &cfg.chat_endpoint(),
            messages.clone(),
            cfg.temperature_f(),
            bubble_index,
            turn_id,
        )
        .await;
        bubble_index = next_index;
        if !text.is_empty() {
            spoken.push(text.clone());
            last_text = text.clone();
        }
        match action_seg {
            Some(seg) => {
                if let Some((action, params)) = tools::parse_action(&seg) {
                    let label = tools::label_for(&action, &params);
                    events::emit_action(&app, &label);
                    let ts = chrono::Utc::now().timestamp_millis();
                    {
                        let conn = db.lock().unwrap();
                        db::add_message(&conn, "tool", origin.as_str(), &label, ts);
                    }
                    messages.push(llm::ChatMsg::assistant(seg.clone()));
                    let result = tools::execute(&action, &params, &state::data_dir(), &db).await;
                    match result {
                        Ok(r) => {
                            let short: String = r.chars().take(1500).collect();
                            messages.push(llm::ChatMsg::user(format!("【工具结果】{short}\n（请用日常自然口语回应，可以带你的看法，一般一两条气泡）")));
                            continue;
                        }
                        Err(e) => {
                            events::emit_error(&app, &format!("工具执行失败：{e}"));
                            messages.push(llm::ChatMsg::user(format!("【工具失败】{e}\n请直接用自己的话回复。")));
                            continue;
                        }
                    }
                }
                break;
            }
            None => break,
        }
    }

    if cfg.msg_toast_on() && !spoken.is_empty() {
        use tauri_plugin_notification::NotificationExt;
        let joined = spoken.join(" ");
        let body: String = joined.chars().take(140).collect();
        let _ = app.notification().builder().title("大肥鱼").body(&body).show();
    }

    events::emit_typing(&app, false);
    events::emit_done(&app, turn_id);

    // Background memory update (facts + embeddings).
    let user_for_memory = user_query.unwrap_or_default();
    {
        let now = chrono::Utc::now().timestamp_millis().to_string();
        let conn = db.lock().unwrap();
        db::set_meta(&conn, "last_interaction", &now);
        db::set_meta(&conn, "last_ai_spoke", &now);
    }
    let db_c = db.clone();
    let cfg_c = cfg.clone();
    tauri::async_runtime::spawn(async move {
        memory::update_memory(db_c, cfg_c, user_for_memory, last_text).await;
    });
}
