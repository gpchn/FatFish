use rusqlite::Connection;
use serde::Serialize;

use crate::db;
use crate::llm::{self, ChatMsg};
use crate::settings::AppConfig;

fn human_gap(ms: i64) -> String {
    let sec = (ms.max(0)) / 1000;
    if sec < 60 {
        "不到1分钟".into()
    } else if sec < 3600 {
        format!("{}分钟", sec / 60)
    } else if sec < 86400 {
        let h = sec / 3600;
        let m = (sec % 3600) / 60;
        if m == 0 { format!("{h}小时") } else { format!("{h}小时{m}分钟") }
    } else {
        let d = sec / 86400;
        let h = (sec % 86400) / 3600;
        if h == 0 { format!("{d}天") } else { format!("{d}天{h}小时") }
    }
}

fn display_content(content: &str) -> String {
    if let Some(rest) = content.strip_prefix("[[sticker:") {
        if let Some(name) = rest.strip_suffix("]]") {
            return format!("[发了一个表情包：{name}]");
        }
    }
    content.to_string()
}

fn relative_day_label(ts: i64) -> String {
    let Some(dt) = chrono::DateTime::from_timestamp_millis(ts) else {
        return "之前".into();
    };
    let dt = dt.with_timezone(&chrono::Local);
    let today = chrono::Local::now().date_naive();
    let days = (today - dt.date_naive()).num_days();
    match days {
        0 => "今天".into(),
        1 => "昨天".into(),
        d if d > 1 && d < 30 => format!("{d}天前"),
        _ => dt.format("%Y-%m-%d").to_string(),
    }
}

fn clock_label(ts: i64) -> String {
    let Some(dt) = chrono::DateTime::from_timestamp_millis(ts) else {
        return "时间未知".into();
    };
    let dt = dt.with_timezone(&chrono::Local);
    let today = chrono::Local::now().date_naive();
    let days = (today - dt.date_naive()).num_days();
    match days {
        0 => format!("今天 {}", dt.format("%H:%M")),
        1 => format!("昨天 {}", dt.format("%H:%M")),
        _ => dt.format("%m-%d %H:%M").to_string(),
    }
}

#[derive(Clone, Serialize)]
pub struct MessageView {
    pub id: i64,
    pub role: String,
    pub origin: String,
    pub content: String,
    pub ts: i64,
}

pub fn list_views(conn: &Connection, limit: i64) -> Vec<MessageView> {
    db::recent_messages(conn, limit)
        .into_iter()
        .map(|r| MessageView {
            id: r.id,
            role: r.role,
            origin: r.origin,
            content: r.content,
            ts: r.ts,
        })
        .collect()
}

fn vec_to_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

fn bytes_to_vec(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..a.len() {
        let x = a[i] as f64;
        let y = b[i] as f64;
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        (dot / (na.sqrt() * nb.sqrt())) as f32
    }
}

fn recency_score(ts: i64, now: i64) -> f32 {
    let age_hours = ((now - ts).max(0) as f32) / 3_600_000.0;
    (1.0 - age_hours / 168.0).clamp(0.05, 1.0)
}

/// Returns (memory prompt block, recent history messages). Synchronous: no lock is held across await.
pub fn build_context(
    conn: &Connection,
    _cfg: &AppConfig,
    query_vec: Option<&[f32]>,
) -> (String, Vec<ChatMsg>) {
    let now = chrono::Utc::now().timestamp_millis();

    let recent = db::recent_messages(conn, 40);
    let non_tool: Vec<_> = recent.into_iter().filter(|r| r.role != "tool").collect();
    let start = non_tool.len().saturating_sub(16);
    let mut history = Vec::new();
    for r in &non_tool[start..] {
        let content = display_content(&r.content);
        match r.role.as_str() {
            "user" => history.push(ChatMsg::user(content)),
            "assistant" => history.push(ChatMsg::assistant(content)),
            _ => {}
        }
    }

    let mut fact_lines: Vec<String> = Vec::new();
    let mut memory_lines: Vec<String> = Vec::new();

    if let Some(qv) = query_vec {
        let mut scored_facts: Vec<(f32, String)> = Vec::new();
        for f in db::all_facts(conn) {
            if let Some(b) = f.embedding {
                let sim = cosine(qv, &bytes_to_vec(&b));
                if sim > 0.25 {
                    scored_facts.push((0.75 * sim + 0.25 * recency_score(f.updated_at, now), f.content));
                }
            }
        }
        scored_facts.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        fact_lines = scored_facts.into_iter().take(6).map(|(_, t)| t).collect();

        let mut scored_msgs: Vec<(f32, String, i64)> = Vec::new();
        for m in db::embedded_messages(conn, 200) {
            let sim = cosine(qv, &bytes_to_vec(&m.embedding));
            if sim > 0.3 {
                scored_msgs.push((0.75 * sim + 0.25 * recency_score(m.ts, now), m.content, m.ts));
            }
        }
        scored_msgs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        memory_lines = scored_msgs
            .into_iter()
            .take(5)
            .map(|(_, t, ts)| format!("[{}] {}", relative_day_label(ts), t))
            .collect();
    }

    if fact_lines.is_empty() {
        fact_lines = db::all_facts(conn).into_iter().take(5).map(|f| f.content).collect();
    } else if query_vec.is_some() {
        // Keep a few slots for facts that never got an embedding (e.g. embedding API failed).
        for f in db::all_facts(conn) {
            if fact_lines.len() >= 6 {
                break;
            }
            if f.embedding.is_none() && !fact_lines.contains(&f.content) {
                fact_lines.push(f.content);
            }
        }
    }

    let mut block = format!(
        "\n\n【当前时间】{}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M")
    );
    if let Some(last) = db::get_meta_i64(conn, "last_interaction") {
        if last > 0 && now > last {
            block.push_str(&format!("【上次互动】{}前\n", human_gap(now - last)));
        }
    }
    if let Some(first) = non_tool.get(start) {
        if first.ts > 0 {
            block.push_str(&format!("【这段对话开始于】{}\n", clock_label(first.ts)));
        }
    }

    // Compact timeline: lets the model feel gaps without polluting message roles.
    if !non_tool[start..].is_empty() {
        block.push_str("\n【最近聊天节奏（仅用于感知时间间隔，不要把时间标记写进回复）】\n");
        let mut prev_ts: Option<i64> = None;
        for r in &non_tool[start..] {
            if let Some(prev) = prev_ts {
                let gap = (r.ts - prev).max(0);
                if gap >= 10 * 60_000 {
                    block.push_str(&format!("（隔了{}）\n", human_gap(gap)));
                }
            }
            let who = if r.role == "user" { "对方" } else { "大肥鱼" };
            let snippet: String = display_content(&r.content).chars().take(50).collect();
            block.push_str(&format!("[{}] {}：{}\n", clock_label(r.ts), who, snippet));
            prev_ts = Some(r.ts);
        }
    }

    if !fact_lines.is_empty() {
        block.push_str("\n【你记住的关于对方的事】\n");
        for f in &fact_lines {
            block.push_str(&format!("- {f}\n"));
        }
    }
    if !memory_lines.is_empty() {
        block.push_str("\n【与现在话题相关的过往片段】\n");
        for m in &memory_lines {
            block.push_str(&format!("- {}\n", m.chars().take(130).collect::<String>()));
        }
    }
    (block, history)
}

/// Background task after a turn: extract facts + store embeddings.
#[allow(clippy::too_many_arguments)]
pub async fn update_memory(
    db_arc: std::sync::Arc<std::sync::Mutex<Connection>>,
    cfg: AppConfig,
    user_msgs: Vec<(i64, String)>,
    assistant_msgs: Vec<(i64, String)>,
    user_text: String,
    assistant_text: String,
) {
    // Fact extraction via reflect (or chat) endpoint.
    let prompt = format!(
        "从对话里提取值得长期记住的事实（用户的身份、喜好、习惯、计划、重要事件等）。\
         只输出 JSON：{{\"facts\":[\"...\"]}}，没有就 {{\"facts\":[]}}，最多 4 条。\n\n用户：{user_text}\n大肥鱼：{assistant_text}"
    );
    if let Ok(raw) = llm::chat_complete(
        &cfg.reflect_endpoint(),
        &[
            ChatMsg::system("你是记忆提取器，只输出合法 JSON。"),
            ChatMsg::user(&prompt),
        ],
        0.2,
        None,
    )
    .await
    {
        if let Some(js) = extract_json_object(&raw) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&js) {
                let mut facts: Vec<String> = Vec::new();
                if let Some(arr) = v.get("facts").and_then(|x| x.as_array()) {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
                            if s.chars().count() > 2 && s.chars().count() < 200 {
                                facts.push(s);
                            }
                        }
                    }
                }
                facts.truncate(4);
                facts.dedup();
                crate::logs::write(
                    "info",
                    "记忆",
                    format!("本轮记忆提取到 {} 条候选事实", facts.len()),
                    format!("候选事实：\n{}", facts.join("\n")),
                );
                if !facts.is_empty() {
                    if let Ok(embs) = llm::embed(&cfg.embed_endpoint(), &facts).await {
                        let conn = db_arc.lock().unwrap();
                        for (text, emb) in facts.iter().zip(embs.iter()) {
                            if !db::fact_exists(&conn, text) {
                                db::insert_fact(&conn, text, Some(&vec_to_bytes(emb)));
                            }
                        }
                    }
                }
            }
        }
    }

    // Message embeddings for the exact rows written this turn.
    let mut pairs: Vec<(i64, String)> = Vec::new();
    pairs.extend(user_msgs);
    pairs.extend(assistant_msgs);
    pairs.retain(|(_, t)| !t.trim().is_empty());
    if !pairs.is_empty() {
        let texts: Vec<String> = pairs.iter().map(|(_, t)| t.clone()).collect();
        if let Ok(embs) = llm::embed(&cfg.embed_endpoint(), &texts).await {
            let conn = db_arc.lock().unwrap();
            for ((id, _), emb) in pairs.iter().zip(embs.iter()) {
                db::store_message_embedding(&conn, *id, &vec_to_bytes(emb));
            }
        }
    }
}

pub fn extract_json_object(text: &str) -> Option<String> {
    let start = text.find('{')?;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let chars: Vec<char> = text[start..].chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(chars[..=i].iter().collect());
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        conn
    }

    #[test]
    fn build_context_prefers_similar_fact_and_keeps_unembedded() {
        let conn = test_conn();
        db::insert_fact(&conn, "用户喜欢猫", Some(&vec_to_bytes(&[1.0, 0.0])));
        db::insert_fact(&conn, "用户住在上海", None);
        let cfg = AppConfig::default();
        let (block, _) = build_context(&conn, &cfg, Some(&[1.0, 0.0]));
        assert!(block.contains("用户喜欢猫"));
        assert!(block.contains("用户住在上海"));
    }

    #[test]
    fn human_gap_formats_units() {
        assert_eq!(human_gap(30_000), "不到1分钟");
        assert_eq!(human_gap(120_000), "2分钟");
        assert_eq!(human_gap(5_400_000), "1小时30分钟");
        assert_eq!(human_gap(90_000_000), "1天1小时");
    }

    #[test]
    fn extract_json_object_ignores_braces_in_strings() {
        let raw = r#"前缀 {"a":"}","b":1} 后缀"#;
        assert_eq!(extract_json_object(raw).as_deref(), Some(r#"{"a":"}","b":1}"#));
    }
}
