use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use tauri::AppHandle;
use tokio::sync::{mpsc, oneshot};

use crate::{db, events, llm, memory, persona, settings, state, tools, turn_loop};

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

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF)
}

/// Deterministic fallback when the model still packs two sentences into one bubble
/// using spaces or sentence punctuation instead of `~`.
fn split_bubble(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut pieces: Vec<String> = Vec::new();

    // Split by sentence punctuation / newlines first.
    let mut cur = String::new();
    for c in trimmed.chars() {
        if c == '\n' {
            let t = cur.trim();
            if !t.is_empty() {
                pieces.push(t.to_string());
            }
            cur.clear();
            continue;
        }
        cur.push(c);
        if matches!(c, '。' | '！' | '？' | '!' | '?') {
            let t = cur.trim();
            if !t.is_empty() {
                pieces.push(t.to_string());
            }
            cur.clear();
        }
    }
    let rest = cur.trim();
    if !rest.is_empty() {
        pieces.push(rest.to_string());
    }

    // Then split CJK clauses separated by ASCII / full-width spaces.
    let mut expanded: Vec<String> = Vec::new();
    for piece in pieces {
        let chars: Vec<char> = piece.chars().collect();
        let mut start = 0usize;
        for i in 0..chars.len() {
            if (chars[i] == ' ' || chars[i] == '\u{3000}') && i > start && i + 1 < chars.len() {
                if is_cjk(chars[i - 1]) && is_cjk(chars[i + 1]) {
                    let part: String = chars[start..i].iter().collect();
                    let t = part.trim();
                    if !t.is_empty() {
                        expanded.push(t.to_string());
                    }
                    start = i + 1;
                }
            }
        }
        let tail: String = chars[start..].iter().collect();
        let t = tail.trim();
        if !t.is_empty() {
            expanded.push(t.to_string());
        }
    }

    // Keep it to at most 3 bubbles; fold the rest back into the last one without spaces.
    if expanded.len() > 3 {
        let tail: String = expanded.split_off(2).concat();
        expanded.push(tail);
    }
    expanded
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
    fn fallback_splits_spaces_and_sentences() {
        assert_eq!(split_bubble("没忙 瘫着呢 咋"), vec!["没忙", "瘫着呢", "咋"]);
        assert_eq!(split_bubble("你吃了吗？我刚下班"), vec!["你吃了吗？", "我刚下班"]);
        assert_eq!(split_bubble("iPhone 15 怎么样"), vec!["iPhone 15 怎么样"]);
        assert_eq!(split_bubble("哼，又来了~才不是担心你"), vec!["哼，又来了~才不是担心你"]);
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

fn turn_ok(epoch: u64, token: u64) -> bool {
    turn_loop::is_current(epoch) && turn_loop::is_reply_current(token)
}

/// One streaming round: emits bubbles as segments complete, returns the last
/// segment if it was a tool-action JSON. The bool is true when the turn was
/// invalidated (history cleared or a newer user message arrived) while streaming.
#[allow(clippy::too_many_arguments)]
async fn stream_round(
    app: &AppHandle,
    db: &Arc<Mutex<Connection>>,
    endpoint: &llm::Endpoint,
    messages: Vec<llm::ChatMsg>,
    temperature: f32,
    bubble_index_start: usize,
    turn_id: u64,
    epoch: u64,
    reply_token: u64,
    allow_action: bool,
) -> (String, Option<String>, usize, Vec<(i64, String)>, bool) {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let (done_tx, done_rx) = oneshot::channel::<String>();

    let ep = endpoint.clone();
    let task = tokio::spawn(async move {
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
    let mut bubbles: Vec<(i64, String)> = Vec::new();

    loop {
        let seg = tokio::select! {
            _ = turn_loop::wait_reply_cancel(reply_token) => {
                task.abort();
                return (String::new(), None, index, bubbles, true);
            }
            seg = rx.recv() => seg,
        };
        let Some(seg) = seg else { break };
        if !turn_ok(epoch, reply_token) {
            task.abort();
            return (String::new(), None, index, bubbles, true);
        }
        if let Some((action, _)) = tools::parse_action(&seg) {
            if allow_action || action == "send_sticker" {
                pending_action = Some(seg);
                continue;
            }
        }
        for part in split_bubble(&seg) {
            last_text = part.clone();
            events::emit_typing(app, true);
            let ts = chrono::Utc::now().timestamp_millis();
            let id = {
                let conn = db.lock().unwrap();
                if !turn_ok(epoch, reply_token) {
                    task.abort();
                    return (String::new(), None, index, bubbles, true);
                }
                db::add_message(&conn, "assistant", "user", &part, ts)
            };
            bubbles.push((id, part.clone()));
            events::emit_bubble(app, &part, index, "user", true, turn_id);
            index += 1;
            // Short pacing gap so bubbles feel human without adding noticeable lag.
            tokio::select! {
                _ = turn_loop::wait_reply_cancel(reply_token) => {
                    task.abort();
                    return (String::new(), None, index, bubbles, true);
                }
                _ = tokio::time::sleep(Duration::from_millis(250)) => {}
            }
        }
    }

    let full_raw = tokio::select! {
        _ = turn_loop::wait_reply_cancel(reply_token) => {
            task.abort();
            return (String::new(), None, index, bubbles, true);
        }
        r = done_rx => r.unwrap_or_default(),
    };
    if !turn_ok(epoch, reply_token) {
        return (String::new(), None, index, bubbles, true);
    }
    if let Some(err) = full_raw.strip_prefix("__ERROR__") {
        events::emit_error(app, err);
        return (String::new(), None, index, bubbles, false);
    }

    // If the model ignored `~`, split its paragraph deterministically.
    if index == bubble_index_start && pending_action.is_none() {
        for part in split_bubble(full_raw.trim()) {
            last_text = part.clone();
            events::emit_typing(app, true);
            let ts = chrono::Utc::now().timestamp_millis();
            let id = {
                let conn = db.lock().unwrap();
                if !turn_ok(epoch, reply_token) {
                    return (String::new(), None, index, bubbles, true);
                }
                db::add_message(&conn, "assistant", "user", &part, ts)
            };
            bubbles.push((id, part.clone()));
            events::emit_bubble(app, &part, index, "user", true, turn_id);
            index += 1;
        }
    }

    (last_text, pending_action, index, bubbles, false)
}

/// Main user-reply entry. Waits until any background model work releases `busy`.
pub async fn run_turn(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    busy: Arc<AtomicBool>,
    user_query: Option<String>,
    user_msgs: Vec<(i64, String)>,
    epoch: u64,
    reply_token: u64,
    motivation: Option<String>,
) {
    if !turn_ok(epoch, reply_token) {
        return;
    }
    let mut logged_wait = false;
    loop {
        if !turn_ok(epoch, reply_token) {
            return;
        }
        if busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            break;
        }
        if !logged_wait {
            logged_wait = true;
            crate::logs::write("info", "判断", "它正在后台忙自己的事 · 等手头事做完再回你", String::new());
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
    let _guard = BusyGuard(busy);

    let turn_id = events::alloc_turn_id();
    events::emit_turn_start(&app, turn_id);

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

    // Embed the query before taking the DB lock; time out so a slow embedding API
    // falls back to recency recall instead of delaying the reply.
    let query_vec = match user_query.as_deref() {
        // Only longer messages pay the embedding round-trip; daily short chat uses recency facts.
        Some(q) if q.trim().chars().count() >= 12 => {
            let embed_ep = cfg.embed_endpoint();
            let embed_texts = [q.to_string()];
            tokio::select! {
                _ = turn_loop::wait_reply_cancel(reply_token) => return,
                r = tokio::time::timeout(
                    Duration::from_millis(800),
                    llm::embed(&embed_ep, &embed_texts),
                ) => r.ok().and_then(|r| r.ok()).and_then(|mut v| v.pop()),
            }
        }
        _ => None,
    };
    if !turn_ok(epoch, reply_token) {
        return;
    }
    let (memory_block, history) = {
        let conn = db.lock().unwrap();
        memory::build_context(&conn, &cfg, query_vec.as_deref())
    };

    const CHAT_SCENE: &str = "\n\n【聊天场景】你正在微信上和很熟的朋友聊天，不是客服答疑，也不要解释自己是在角色扮演。像真人发微信那样：短、口语、少用空格；对方说得少你就回得少。";
    const NO_AI_RULES: &str = "\n\n【回复格式】只输出你直接在聊天框里打出来的字：不写括号动作/旁白/内心戏，不用列表/标题/Markdown，不复述对方的话，不说客套客服话。\n【少用空格·分条发】不要用空格断句或把两句话塞进同一条气泡；想表达两句就拆成两条，用单独一行 ~ 分隔。\n【表达多样】别固定套路：不要每轮都“接一句 + 补一句吐槽”，也别反复用同一个开头、句尾或口头禅。根据当下心情自然变换：有时只回一句短评，有时反问或接梗，有时先吐槽再回答，有时只发表情包，有时直接说事。";
    let user_chars = user_query.as_ref().map(|q| q.chars().count()).unwrap_or(0);
    let length_rule = match user_chars {
        0..=15 => "对方这条很短：总共不超过 20 字，1~2 条气泡均可，别主动展开新话题。",
        16..=60 => "对方这条中等：总共不超过 50 字，1~2 条气泡，按自然语气分句。",
        _ => "对方这条较长或问题较多：总共不超过 90 字，2~3 条气泡；除非对方明确要求详细解释。",
    };

    let mut system = persona::load_persona();
    system.push_str(CHAT_SCENE);
    system.push_str(NO_AI_RULES);
    system.push_str(&memory_block);
    system.push_str("\n\n");
    system.push_str(tools::tool_prompt());
    system.push_str(&tools::sticker_prompt(&state::data_dir()));
    if let Some(m) = motivation {
        system.push_str(&format!("\n\n【本轮回复提示】{m}（参考即可，别把这个提示本身照抄出来）"));
    }
    system.push_str(&format!("\n\n【本轮长度要求】{length_rule}\n"));

    let mut messages = vec![llm::ChatMsg::system(system)];
    messages.extend(history);

    let mut bubble_index = 0usize;
    let mut last_text = String::new();
    let mut spoken: Vec<String> = Vec::new();
    let mut assistant_msgs: Vec<(i64, String)> = Vec::new();

    // Up to 6 tool rounds plus one final answer round.
    for round in 0..7 {
        if !turn_ok(epoch, reply_token) {
            return;
        }
        let allow_action = round < 6;
        let (text, action_seg, next_index, mut bubbles, cancelled) = stream_round(
            &app,
            &db,
            &cfg.chat_endpoint(),
            messages.clone(),
            cfg.temperature_f(),
            bubble_index,
            turn_id,
            epoch,
            reply_token,
            allow_action,
        )
        .await;
        if cancelled {
            return;
        }
        bubble_index = next_index;
        assistant_msgs.append(&mut bubbles);
        if !text.is_empty() {
            spoken.push(text.clone());
            last_text = text.clone();
        }
        match action_seg {
            Some(seg) => {
                if let Some((action, params)) = tools::parse_action(&seg) {
                    if action == "send_sticker" {
                        let dir = state::data_dir();
                        let wanted = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                        if let Some(file) = tools::resolve_sticker(&dir, wanted) {
                            let content = format!("[[sticker:{file}]]");
                            let ts = chrono::Utc::now().timestamp_millis();
                            {
                                let conn = db.lock().unwrap();
                                if !turn_ok(epoch, reply_token) {
                                    return;
                                }
                                db::add_message(&conn, "assistant", "user", &content, ts);
                            }
                            events::emit_typing(&app, true);
                            events::emit_bubble(&app, &content, bubble_index, "user", true, turn_id);
                            spoken.push("发了一个表情包".to_string());
                            last_text = "[发了一个表情包]".to_string();
                            break;
                        }
                        let names = tools::list_stickers(&dir).join("、");
                        let hint = if names.is_empty() {
                            "当前没有可用表情包".to_string()
                        } else {
                            format!("可用表情包：{names}")
                        };
                        crate::logs::write("warn", "聊天", format!("表情包不存在：{wanted}"), hint.clone());
                        messages.push(llm::ChatMsg::assistant(seg.clone()));
                        messages.push(llm::ChatMsg::user(format!(
                            "【工具失败】表情包「{wanted}」不存在，{hint}。请从列表里重新选，或直接用文字回复。"
                        )));
                        continue;
                    }
                    let label = tools::label_for(&action, &params);
                    let ts = chrono::Utc::now().timestamp_millis();
                    {
                        let conn = db.lock().unwrap();
                        if !turn_ok(epoch, reply_token) {
                            return;
                        }
                        db::add_message(&conn, "tool", "user", &label, ts);
                    }
                    events::emit_action(&app, &label);
                    messages.push(llm::ChatMsg::assistant(seg.clone()));
                    let data_dir = state::data_dir();
                    let result = tokio::select! {
                        _ = turn_loop::wait_reply_cancel(reply_token) => return,
                        r = tools::execute(&action, &params, &data_dir, &db) => r,
                    };
                    if !turn_ok(epoch, reply_token) {
                        return;
                    }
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

    if !turn_ok(epoch, reply_token) {
        return;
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
        if !turn_ok(epoch, reply_token) {
            return;
        }
        db::set_meta(&conn, "last_interaction", &now);
        if !spoken.is_empty() {
            db::set_meta(&conn, "last_ai_spoke", &now);
        }
    }
    let db_c = db.clone();
    let cfg_c = cfg.clone();
    tauri::async_runtime::spawn(async move {
        memory::update_memory(db_c, cfg_c, user_msgs, assistant_msgs, user_for_memory, last_text).await;
    });
}
