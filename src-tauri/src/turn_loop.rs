use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use rusqlite::Connection;
use tauri::AppHandle;

use crate::{chat, events, settings};

pub enum TurnCmd {
    UserMsg { text: String, ts: i64, id: i64 },
    Typing,
    StopTyping,
    Clear,
}

static TX: OnceLock<tokio::sync::mpsc::UnboundedSender<TurnCmd>> = OnceLock::new();
static EPOCH: AtomicU64 = AtomicU64::new(0);
static CANCEL_REPLY: AtomicU64 = AtomicU64::new(0);
static USER_PENDING: AtomicBool = AtomicBool::new(false);

pub fn init_sender(tx: tokio::sync::mpsc::UnboundedSender<TurnCmd>) {
    let _ = TX.set(tx);
}

pub fn push_user(text: String, ts: i64, id: i64) {
    USER_PENDING.store(true, Ordering::SeqCst);
    // A new user message cancels whatever reply is currently being generated.
    CANCEL_REPLY.fetch_add(1, Ordering::SeqCst);
    if let Some(tx) = TX.get() {
        let _ = tx.send(TurnCmd::UserMsg { text, ts, id });
    }
}

pub fn is_user_pending() -> bool {
    USER_PENDING.load(Ordering::SeqCst)
}

pub fn push_typing(active: bool) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(if active { TurnCmd::Typing } else { TurnCmd::StopTyping });
    }
}

/// Invalidate in-flight turns and drop queued input (used when chat history is cleared).
pub fn clear() {
    EPOCH.fetch_add(1, Ordering::SeqCst);
    CANCEL_REPLY.fetch_add(1, Ordering::SeqCst);
    USER_PENDING.store(false, Ordering::SeqCst);
    if let Some(tx) = TX.get() {
        let _ = tx.send(TurnCmd::Clear);
    }
}

pub fn is_current(epoch: u64) -> bool {
    EPOCH.load(Ordering::SeqCst) == epoch
}

pub fn cancel_token() -> u64 {
    CANCEL_REPLY.load(Ordering::SeqCst)
}

pub fn is_reply_current(token: u64) -> bool {
    CANCEL_REPLY.load(Ordering::SeqCst) == token
}

/// Resolves as soon as a newer user message (or clear) invalidates `token`.
pub async fn wait_reply_cancel(token: u64) {
    while is_reply_current(token) {
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn load_cfg(db: &Arc<Mutex<Connection>>) -> settings::AppConfig {
    let conn = db.lock().unwrap();
    settings::AppConfig::load(&conn)
}

fn quiet_ms_for(cfg: &settings::AppConfig, last_text: &str) -> i64 {
    let mut q = cfg.quiet_ms();
    let t = last_text.trim_end();
    let unfinished_tail = t.ends_with(' ') || t.ends_with("...") || t.ends_with('…')
        || t.ends_with(',') || t.ends_with('、')
        || t.ends_with("还有") || t.ends_with("然后") || t.ends_with("就是")
        || t.ends_with("对了") || t.ends_with("以及") || t.ends_with("而且") || t.ends_with("但是");
    if unfinished_tail {
        q += 1200;
    }
    q
}

/// Very short closing acknowledgements that do not need a reply.
/// Anything else (questions, tasks, longer texts, emoji, bursts) gets a reply.
fn is_silent_filler(text: &str) -> bool {
    const FILLERS: [&str; 12] = [
        "嗯", "嗯嗯", "哦", "哦哦", "好", "好的", "行", "ok", "OK", "收到", "知道了", "谢谢",
    ];
    let mut any = false;
    for line in text.lines() {
        for part in line.split('；') {
            let t = part.trim().trim_matches(|c: char| matches!(c, '。' | '!' | '！' | '~' | '～'));
            if t.is_empty() {
                continue;
            }
            any = true;
            if !FILLERS.contains(&t) {
                return false;
            }
        }
    }
    any
}

/// Drain any commands currently buffered in the channel into burst / typing state.
/// Returns true if a Clear command was processed.
fn drain_rx(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<TurnCmd>,
    burst: &mut Vec<(String, i64, i64)>,
    last_typing_ts: &mut i64,
) -> bool {
    let mut cleared = false;
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            TurnCmd::Typing => *last_typing_ts = now_ms(),
            TurnCmd::StopTyping => *last_typing_ts = 0,
            TurnCmd::UserMsg { text, ts, id } => burst.push((text, ts, id)),
            TurnCmd::Clear => {
                burst.clear();
                cleared = true;
            }
        }
    }
    cleared
}

fn handle_typing_cmd(cmd: Option<TurnCmd>, last_typing_ts: &mut i64) -> Option<TurnCmd> {
    match cmd {
        None => None,
        Some(TurnCmd::Typing) => {
            *last_typing_ts = now_ms();
            Some(TurnCmd::Typing)
        }
        Some(TurnCmd::StopTyping) => {
            *last_typing_ts = 0;
            Some(TurnCmd::StopTyping)
        }
        Some(other) => Some(other),
    }
}

pub async fn run_loop(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    busy: Arc<AtomicBool>,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<TurnCmd>,
) {
    let mut last_typing_ts: i64 = 0;
    let mut skipped_prev: Vec<String> = Vec::new();
    let mut carry_burst: Vec<(String, i64, i64)> = Vec::new();

    'outer: loop {
        let epoch = EPOCH.load(Ordering::SeqCst);
        // 1. Wait for the next user message (or reuse messages that arrived during the last reply).
        let mut burst: Vec<(String, i64, i64)> = if !carry_burst.is_empty() {
            std::mem::take(&mut carry_burst)
        } else {
            USER_PENDING.store(false, Ordering::SeqCst);
            loop {
                match handle_typing_cmd(rx.recv().await, &mut last_typing_ts) {
                    None => return,
                    Some(TurnCmd::Typing) | Some(TurnCmd::StopTyping) => {}
                    Some(TurnCmd::Clear) => {
                        skipped_prev.clear();
                        continue 'outer;
                    }
                    Some(TurnCmd::UserMsg { text, ts, id }) => break vec![(text, ts, id)],
                }
            }
        };

        crate::logs::write(
            "info",
            "判断",
            format!(
                "进入攒话（{} 条），静默窗口 {} 秒",
                burst.len(),
                load_cfg(&db).quiet_ms() as f64 / 1000.0
            ),
            String::new(),
        );

        // 2. Collect a burst: wait until the quiet window passes, user stops typing,
        // or the hard cap is reached. No LLM call happens here.
        loop {
            let cfg = load_cfg(&db);
            let last_ts = burst.last().map(|b| b.1).unwrap_or_else(now_ms);
            let last_text = burst.last().map(|b| b.0.as_str()).unwrap_or("");
            let q_ms = quiet_ms_for(&cfg, last_text);
            let burst_start = burst.first().map(|b| b.1).unwrap_or_else(now_ms);
            let now = now_ms();

            let mut deadline = last_ts + q_ms;
            if last_typing_ts > 0 && now - last_typing_ts < 3000 {
                deadline = deadline.max(last_typing_ts + 1500);
            }
            let hard = burst_start + cfg.max_collect_ms();
            deadline = if hard <= now { now + 30 } else { deadline.min(hard) }.max(now + 30);

            let sleep_ms = (deadline - now_ms()).max(20) as u64;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(sleep_ms)) => break,
                cmd = rx.recv() => {
                    match handle_typing_cmd(cmd, &mut last_typing_ts) {
                        None => return,
                        Some(TurnCmd::Typing) | Some(TurnCmd::StopTyping) => {}
                        Some(TurnCmd::UserMsg { text, ts, id }) => burst.push((text, ts, id)),
                        Some(TurnCmd::Clear) => { skipped_prev.clear(); continue 'outer; }
                    }
                }
            }
        }

        // Grab any message that arrived right at the deadline so it joins this turn.
        let mut cleared = drain_rx(&mut rx, &mut burst, &mut last_typing_ts);
        if cleared || !is_current(epoch) {
            skipped_prev.clear();
            continue 'outer;
        }

        // 3. Deterministic decision: short closing acks are skipped, everything else replies at once.
        let all_text = burst.iter().map(|b| b.0.as_str()).collect::<Vec<_>>().join("\n");
        if is_silent_filler(&all_text) {
            crate::logs::write(
                "info",
                "判断",
                "已读不回 · 简短收尾",
                format!("未回复的消息：{}", all_text.chars().take(200).collect::<String>()),
            );
            for (t, _, _) in burst.drain(..) {
                skipped_prev.push(t);
            }
            if skipped_prev.len() > 8 {
                let cut = skipped_prev.len() - 8;
                skipped_prev.drain(..cut);
            }
            let tid = events::alloc_turn_id();
            events::emit_turn_start(&app, tid);
            events::emit_done(&app, tid);
            continue 'outer;
        }

        // 4. Reply immediately. A newer user message cancels this turn and starts a fresh burst.
        let token = cancel_token();
        crate::logs::write(
            "info",
            "判断",
            format!("决定回复（攒话 {} 条，共 {} 字）", burst.len(), all_text.chars().count()),
            String::new(),
        );
        run_reply_turn(&app, &db, &busy, &burst, skipped_prev.clone(), epoch, token).await;
        skipped_prev.clear();

        let mut next_carry = Vec::new();
        cleared = drain_rx(&mut rx, &mut next_carry, &mut last_typing_ts);
        if cleared {
            skipped_prev.clear();
        }
        carry_burst = next_carry;
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_reply_turn(
    app: &AppHandle,
    db: &Arc<Mutex<Connection>>,
    busy: &Arc<AtomicBool>,
    burst: &[(String, i64, i64)],
    skipped: Vec<String>,
    epoch: u64,
    token: u64,
) {
    let mut note = String::new();
    if !skipped.is_empty() {
        note.push_str(&format!("（注：对方之前发的几句你还没回：{}。不用逐条补回，合适就自然带一句，不合适只回本轮重点）", skipped.join(" / ")));
    }
    let combined: String = burst.iter().map(|b| b.0.as_str()).collect::<Vec<_>>().join("；");
    let user_msgs: Vec<(i64, String)> = burst.iter().map(|b| (b.2, b.0.clone())).collect();
    chat::run_turn(
        app.clone(),
        db.clone(),
        busy.clone(),
        Some(combined),
        user_msgs,
        epoch,
        token,
        if note.is_empty() { None } else { Some(note) },
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_tail_extends_quiet_window() {
        let mut cfg = settings::AppConfig::default();
        cfg.quiet_seconds = "1".into();
        assert_eq!(quiet_ms_for(&cfg, "普通一句话"), 1000);
        assert_eq!(quiet_ms_for(&cfg, "还有"), 2200);
        assert_eq!(quiet_ms_for(&cfg, "等等..."), 2200);
    }

    #[test]
    fn silent_filler_is_conservative() {
        assert!(is_silent_filler("嗯"));
        assert!(is_silent_filler("好的。"));
        assert!(is_silent_filler("嗯\n好的"));
        assert!(!is_silent_filler("哈哈"));
        assert!(!is_silent_filler("嗯 然后呢"));
        assert!(!is_silent_filler("在干嘛"));
    }
}
