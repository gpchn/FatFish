use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use rusqlite::Connection;
use serde_json::Value;
use tauri::AppHandle;

use crate::{chat, db, llm, memory, settings};

enum TurnCmd {
    UserMsg { text: String, ts: i64 },
    Typing,
}

static TX: OnceLock<tokio::sync::mpsc::UnboundedSender<TurnCmd>> = OnceLock::new();

pub fn init_sender(tx: tokio::sync::mpsc::UnboundedSender<TurnCmd>) {
    let _ = TX.set(tx);
}

pub fn push_user(text: String, ts: i64) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(TurnCmd::UserMsg { text, ts });
    }
}

pub fn push_typing() {
    if let Some(tx) = TX.get() {
        let _ = tx.send(TurnCmd::Typing);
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
        q += 2000;
    }
    q
}

enum Decision {
    Reply(String),
    Wait(i64, String),
    Silent(String),
}

fn parse_decision(raw: &str) -> Option<Decision> {
    let js = memory::extract_json_object(raw)?;
    let v: Value = serde_json::from_str(&js).ok()?;
    let action = v.get("action")?.as_str()?.to_string();
    let reason = v.get("reason").and_then(Value::as_str).unwrap_or("").to_string();
    let focus = v.get("focus").and_then(Value::as_str).unwrap_or("").to_string();
    match action.as_str() {
        "reply" => Some(Decision::Reply(focus)),
        "wait" => {
            let sec = v.get("wait_sec").and_then(Value::as_i64).unwrap_or(8);
            Some(Decision::Wait(sec, reason))
        }
        "silent" => Some(Decision::Silent(reason)),
        _ => None,
    }
}

fn is_explicit_task_request(text: &str) -> bool {
    ["提醒我", "帮我查", "查一下天气", "记账", "记一笔", "帮我记", "记下来", "搜一下"]
        .iter()
        .any(|k| text.contains(k))
}

fn is_user_complaining_ignored(text: &str) -> bool {
    ["不理我", "怎么不回", "为什么不回", "说话啊", "你在吗你", "人呢", "回我"]
        .iter()
        .any(|k| text.contains(k))
}

fn is_hard_request(text: &str) -> bool {
    is_explicit_task_request(text) || is_user_complaining_ignored(text)
}

/// Decide reply / wait / silent for a burst, considering timing features.
async fn decide(
    db: &Arc<Mutex<Connection>>,
    cfg: &settings::AppConfig,
    burst: &[(String, i64)],
    last_typing_ts: i64,
    skipped_prev: &[String],
    force_no_wait: bool,
) -> Decision {
    let now = now_ms();
    let last_ts = burst.last().map(|b| b.1).unwrap_or(now);
    let silence_ms = (now - last_ts).max(0);
    let burst_age_ms = (now - burst.first().map(|b| b.1).unwrap_or(now)).max(0);
    let is_typing_now = now - last_typing_ts < 3000;

    // Fast-path 1: actively typing & within max collect cap -> keep waiting, no LLM judge needed.
    if is_typing_now && !force_no_wait {
        crate::logs::write("info", "判断", "对方正在输入 · 顺延 4 秒", format!("最近3秒有打字输入，继续等待（本轮已持续 {} 秒）", burst_age_ms / 1000));
        return Decision::Wait(4, "对方正在打字".into());
    }

    let joined_all = burst.iter().map(|b| b.0.as_str()).collect::<Vec<_>>().join("\n");

    // Fast-path 2: explicit concrete task request -> reply without judge LLM call.
    if is_explicit_task_request(&joined_all) {
        crate::logs::write("info", "判断", "明确工具请求 · 直接回复", joined_all.chars().take(150).collect::<String>());
        return Decision::Reply("对方明确让你执行事务，先调工具办好再用短口语回应结果".into());
    }

    // LLM judge (budget guard: skip LLM judge if daily budget exhausted, use heuristic).
    if cfg.daily_budget() <= 0 {
        let d = if is_question_like(&joined_all) {
            Decision::Reply("简单接话回应".into())
        } else {
            Decision::Silent("低信息量闲聊，可接可不接，选择安静".into())
        };
        return d;
    }

    let context_recent = {
        let conn = db.lock().unwrap();
        db::recent_messages(&conn, 10)
            .into_iter()
            .filter(|r| r.role != "tool")
            .map(|r| format!("{}: {}", if r.role == "user" { "对方" } else { "大肥鱼" }, r.content.chars().take(60).collect::<String>()))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let burst_lines = burst
        .iter()
        .map(|(t, ts)| {
            let sec_ago = ((now - ts).max(0) as f32) / 1000.0;
            format!("[{sec_ago:.1}秒前] {t}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let skipped_block = if skipped_prev.is_empty() {
        "无".to_string()
    } else {
        skipped_prev.join(" / ")
    };
    let last_ai_ts = {
        let conn = db.lock().unwrap();
        db::get_meta_i64(&conn, "last_ai_spoke").unwrap_or(0)
    };
    let mins_since_ai = if last_ai_ts == 0 { 999 } else { (now - last_ai_ts).max(0) / 60_000 };

    let prompt = format!(
        "你是聊天节奏判断器，模拟真人微信里“要不要现在回这条/这串消息”。只输出 JSON，不要多余文字。\n\
         【时间状态】\n\
         - 对方已停顿沉默：{:.1} 秒（刚停 1~3 秒可能还要接着说，停 8 秒以上基本说完了）\n\
         - 本串第一条消息距今：{:.1} 秒，共发了 {} 条\n\
         - 对方此刻是否正在打字：{}\n\
         - 大肥鱼上次开口距今：{} 分钟\n\
         【对方这轮发来的新消息（按时间顺序）】\n{}\n\
         【之前已读没回的消息】{}\n\
         【近期聊天上下文】\n{}\n\
         判断规则：\n\
         - action=reply：对方明确向你提问/有正事/刚回答了你问的问题/话里有明显想让你接的话题。\n\
         - action=wait：停顿很短或对方仍在打字、话明显说了一半（只输出 wait_sec 3~20 秒）。\n\
         - action=silent：现实中朋友“看了不回”很常见——对方只发“哈哈”“嗯嗯”、纯吐槽发泄并不想听建议、话题已自然收尾、或者连续自言自语，都可以选择不回（不要解释客气）。\n\
         输出格式：{{\"action\":\"reply或wait或silent\",\"wait_sec\":8,\"reason\":\"10字内理由\",\"focus\":\"若reply，一句话说重点接哪句、怎么接\"}}",
        silence_ms as f32 / 1000.0,
        burst_age_ms as f32 / 1000.0,
        burst.len(),
        if is_typing_now { "是（近3秒有输入）" } else { "否" },
        mins_since_ai,
        burst_lines,
        skipped_block,
        context_recent,
    );

    let judge_ep = cfg.reflect_endpoint();
    let judge_msgs = [
        llm::ChatMsg::system("你是只输出合法 JSON 的聊天节奏判断器。"),
        llm::ChatMsg::user(&prompt),
    ];
    let r = tokio::time::timeout(
        Duration::from_secs(15),
        llm::chat_complete(&judge_ep, &judge_msgs, 0.4, Some(120)),
    )
    .await;
    let parsed = match r {
        Ok(Ok(raw)) => parse_decision(&raw),
        _ => None,
    };

    match parsed {
        Some(d @ Decision::Reply(_)) => {
            let focus = match &d { Decision::Reply(f) => f.clone(), _ => String::new() };
            crate::logs::write("info", "判断", format!("决定回复 · {focus}"), format!("停顿 {:.1}s，输入中 {}", silence_ms as f32 / 1000.0, is_typing_now));
            d
        }
        Some(Decision::Wait(sec, reason)) => {
            let s = sec.clamp(3, 20);
            if force_no_wait {
                crate::logs::write("info", "判断", format!("已达等待上限 · 强制回复（原计划等 {}s）", s), reason);
                Decision::Reply(String::new())
            } else {
                crate::logs::write("info", "判断", format!("再等等 {} 秒 · {}", s, reason), format!("已停顿 {:.1}s", silence_ms as f32 / 1000.0));
                Decision::Wait(s, reason)
            }
        }
        Some(d @ Decision::Silent(_)) => d,
        None => {
            // Judge call failed or timed out -> safe heuristic.
            let d = if is_question_like(&joined_all) {
                Decision::Reply("判断超时，按提问正常回应".into())
            } else {
                Decision::Silent("判断超时且无明确提问，安静跳过".into())
            };
            crate::logs::write("warn", "判断", "判断器超时/异常 · 使用规则兜底", format!("结果 {:?}", match &d { Decision::Reply(_) => "reply", Decision::Silent(_) => "silent", _ => "other" }));
            d
        }
    }
}

fn is_question_like(text: &str) -> bool {
    text.contains('？') || text.contains('?') || ["为什么", "怎么", "啥", "哪", "吗", "帮我"].iter().any(|k| text.contains(k))
}

/// Drain any commands currently buffered in the channel into burst / typing state.
fn drain_rx(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<TurnCmd>,
    burst: &mut Vec<(String, i64)>,
    last_typing_ts: &mut i64,
) {
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            TurnCmd::Typing => *last_typing_ts = now_ms(),
            TurnCmd::UserMsg { text, ts } => burst.push((text, ts)),
        }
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
    let mut carry_burst: Vec<(String, i64)> = Vec::new();

    loop {
        // 1. Acquire initial burst (from carried-over buffered msgs, or wait on channel).
        let mut burst: Vec<(String, i64)> = if !carry_burst.is_empty() {
            std::mem::take(&mut carry_burst)
        } else {
            loop {
                match rx.recv().await {
                    None => return,
                    Some(TurnCmd::Typing) => { last_typing_ts = now_ms(); }
                    Some(TurnCmd::UserMsg { text, ts }) => break vec![(text, ts)],
                }
            }
        };

        // 2. Collect burst until quiet window satisfied (with max collect cap).
        loop {
            let cfg = load_cfg(&db);
            let last_ts = burst.last().map(|b| b.1).unwrap_or(now_ms());
            let last_text = burst.last().map(|b| b.0.as_str()).unwrap_or("");
            let q_ms = quiet_ms_for(&cfg, last_text);
            let burst_start = burst.first().map(|b| b.1).unwrap_or(now_ms());

            let mut deadline = last_ts + q_ms;
            if now_ms() - last_typing_ts < 3000 {
                deadline = deadline.max(last_typing_ts + 2500);
            }
            let hard = burst_start + cfg.max_collect_ms();
            let now = now_ms();
            deadline = if hard <= now { now + 30 } else { deadline.min(hard) }.max(now + 30);

            crate::logs::write(
                "info",
                "判断",
                format!("攒话中（{} 条）· 窗口 {} 秒", burst.len(), (q_ms / 1000).to_string()),
                String::new(),
            );

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis((deadline - now_ms()).max(20) as u64)) => {
                    break;
                }
                cmd = rx.recv() => {
                    match cmd {
                        None => return,
                        Some(TurnCmd::Typing) => { last_typing_ts = now_ms(); }
                        Some(TurnCmd::UserMsg { text, ts }) => { burst.push((text, ts)); }
                    }
                }
            }
        }

        // 3. Judge loop (supports bounded `wait` re-checks).
        let mut wait_loops = 0u32;
        loop {
            let cfg = load_cfg(&db);
            let force_no_wait = wait_loops >= 2;
            let decision = decide(&db, &cfg, &burst, last_typing_ts, &skipped_prev, force_no_wait).await;

            match decision {
                Decision::Wait(sec, _reason) => {
                    wait_loops += 1;
                    let dur_ms = (sec.clamp(3, 20) * 1000) as u64;
                    let deadline = now_ms() + dur_ms as i64;
                    loop {
                        let rem = (deadline - now_ms()).max(20) as u64;
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_millis(rem)) => break,
                            cmd = rx.recv() => {
                                match cmd {
                                    None => return,
                                    Some(TurnCmd::Typing) => { last_typing_ts = now_ms(); }
                                    Some(TurnCmd::UserMsg { text, ts }) => { burst.push((text, ts)); }
                                }
                            }
                        }
                    }
                    continue;
                }
                Decision::Silent(reason) => {
                    // Minimal hard override: explicit concrete request or complaint about being ignored.
                    let all_text = burst.iter().map(|b| b.0.as_str()).collect::<Vec<_>>().join("\n");
                    if is_hard_request(&all_text) {
                        crate::logs::write("warn", "判断", "触发防漏回兜底 · 改判回复", format!("模型想 silent（{reason}），但含明确事务请求/被质问不理人"));
                        let focus = "对方有明确请求或质问你为何不回，必须正面回应并处理好".to_string();
                        run_reply_turn(&app, &db, &busy, &burst, skipped_prev.clone(), focus).await;
                        skipped_prev.clear();
                    } else {
                        crate::logs::write("info", "判断", format!("已读不回 · {}", reason), format!("未回复的消息：{}", all_text.chars().take(200).collect::<String>()));
                        for (t, _) in burst.drain(..) {
                            skipped_prev.push(t);
                        }
                        if skipped_prev.len() > 8 {
                            let cut = skipped_prev.len() - 8;
                            skipped_prev.drain(..cut);
                        }
                    }
                    drain_rx(&mut rx, &mut carry_burst, &mut last_typing_ts);
                    break;
                }
                Decision::Reply(focus) => {
                    run_reply_turn(&app, &db, &busy, &burst, skipped_prev.clone(), focus).await;
                    skipped_prev.clear();
                    let mut next_carry = Vec::new();
                    drain_rx(&mut rx, &mut next_carry, &mut last_typing_ts);
                    carry_burst = next_carry;
                    break; // back to outer loop
                }
            }
        }
    }
}

async fn run_reply_turn(
    app: &AppHandle,
    db: &Arc<Mutex<Connection>>,
    busy: &Arc<AtomicBool>,
    burst: &[(String, i64)],
    skipped: Vec<String>,
    focus: String,
) {
    let mut note = String::new();
    if !focus.trim().is_empty() {
        note.push_str(&focus);
    }
    if !skipped.is_empty() {
        note.push_str(&format!("（注：对方之前发的几句你还没回：{}。不用逐条补回，合适就自然带一句，不合适只回本轮重点）", skipped.join(" / ")));
    }
    // Wait if a background autonomous life task currently holds the generation lock.
    for _ in 0..60 {
        if !busy.load(Ordering::SeqCst) {
            break;
        }
        crate::logs::write("info", "判断", "它正在后台忙自己的事 · 等手头事做完再回你", String::new());
        tokio::time::sleep(Duration::from_millis(1000)).await;
    }
    let combined: String = burst.iter().map(|b| b.0.as_str()).collect::<Vec<_>>().join("；");
    chat::run_turn(
        app.clone(),
        db.clone(),
        busy.clone(),
        Some(combined),
        chat::Origin::User,
        if note.is_empty() { None } else { Some(note) },
    )
    .await;
}
