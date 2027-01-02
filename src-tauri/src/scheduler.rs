use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Timelike;
use rand::Rng;
use rusqlite::Connection;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use crate::{db, events, llm, persona, settings, state, tools};

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Run background model/tool work, aborting quickly when the user is waiting for a reply.
async fn cancelable<T, F: std::future::Future<Output = T>>(fut: F) -> Option<T> {
    tokio::pin!(fut);
    loop {
        if crate::turn_loop::is_user_pending() {
            return None;
        }
        tokio::select! {
            out = &mut fut => return Some(out),
            _ = tokio::time::sleep(Duration::from_millis(150)) => {}
        }
    }
}

fn est_tokens(chars: usize) -> i64 {
    (chars as i64 / 2).max(1)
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

fn budget_left(db: &Arc<Mutex<Connection>>, limit: i64) -> i64 {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let conn = db.lock().unwrap();
    let day = db::get_meta(&conn, "budget_day").unwrap_or_default();
    let used = if day == today {
        db::get_meta_i64(&conn, "budget_tokens").unwrap_or(0)
    } else {
        0
    };
    limit - used
}

fn add_budget_used(db: &Arc<Mutex<Connection>>, tokens: i64) {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let conn = db.lock().unwrap();
    let day = db::get_meta(&conn, "budget_day").unwrap_or_default();
    let prev = if day == today {
        db::get_meta_i64(&conn, "budget_tokens").unwrap_or(0)
    } else {
        0
    };
    db::set_meta(&conn, "budget_day", &today);
    db::set_meta(&conn, "budget_tokens", &(prev + tokens).to_string());
}

struct BusyGuard(Arc<AtomicBool>);
impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn schedule_next(db: &Arc<Mutex<Connection>>, mins: i64) {
    let jitter_min = (rand::thread_rng().gen_range(-15..=20)) as i64;
    let next = (mins + jitter_min).max(20) * 60_000 + now_ms();
    let conn = db.lock().unwrap();
    db::set_meta(&conn, "next_life_ts", &next.to_string());
}

/// Background heartbeat: ticks every 60s (process sleeps in between -> near-zero CPU).
pub async fn main_loop(app: AppHandle, db: Arc<Mutex<Connection>>, busy: Arc<AtomicBool>) {
    let initial_next = {
        let conn = db.lock().unwrap();
        let cfg = settings::AppConfig::load(&conn);
        db::get_meta_i64(&conn, "next_life_ts").unwrap_or(now_ms() + 5 * 60_000)
            .max(now_ms() + cfg.min_interval_mins().min(30) * 60_000 / 2)
    };
    {
        let conn = db.lock().unwrap();
        db::set_meta(&conn, "next_life_ts", &initial_next.to_string());
    }

    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;

        let data = state::data_dir();

        // 1. Deliver due reminders (explicit user requests override quiet hours).
        if !busy.load(Ordering::SeqCst) {
            let due = tools::due_reminders(&data);
            if !due.is_empty() {
                let toasts_on = {
                    let conn = db.lock().unwrap();
                    settings::AppConfig::load(&conn).toasts_on()
                };
                let mut i = 0usize;
                let tid = events::alloc_turn_id();
                events::emit_turn_start(&app, tid);
                for r in &due {
                    tools::mark_reminder_done(&data, r.id);
                    let msg = format!("到点提醒：{}", r.text);
                    {
                        let conn = db.lock().unwrap();
                        db::add_message(&conn, "assistant", "proactive", &msg, now_ms());
                    }
                    events::emit_bubble(&app, &msg, i, "proactive", true, tid);
                    crate::logs::write("info", "提醒", format!("交付到点提醒：{}", r.text), String::new());
                    i += 1;
                    if toasts_on {
                        let _ = app.notification().builder().title("提醒").body(&r.text).show();
                    }
                }
                events::emit_done(&app, tid);
                continue;
            }
        }

        if busy.load(Ordering::SeqCst) {
            continue;
        }

        // 2. Autonomous real-interest life tick.
        let (cfg, due_ts) = {
            let conn = db.lock().unwrap();
            (
                settings::AppConfig::load(&conn),
                db::get_meta_i64(&conn, "next_life_ts").unwrap_or(now_ms() + 30 * 60_000),
            )
        };
        if now_ms() < due_ts {
            continue;
        }
        schedule_next(&db, cfg.min_interval_mins());

        if !cfg.autonomy_on() || !cfg.chat_ready() || !cfg.embed_ready() || in_night(&cfg) {
            let why = if !cfg.autonomy_on() {
                "自主生活开关已关闭"
            } else if !cfg.chat_ready() || !cfg.embed_ready() {
                "模型或 embedding 尚未配置完整"
            } else {
                "夜间免打扰时段"
            };
            crate::logs::write("info", "自主生活", format!("本轮跳过自主探索：{why}"), format!("已到计划时间，但因「{why}」跳过。"));
            continue;
        }

        if budget_left(&db, cfg.daily_budget()) < 2000 {
            crate::logs::write("info", "自主生活", "本轮跳过自主探索：今日自主 token 预算已用完", format!("每日预算上限 {}", cfg.daily_budget()));
            continue;
        }
        if crate::turn_loop::is_user_pending() {
            continue;
        }

        // Everything below (including seed-topic selection) holds the generation lock.
        if busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            continue;
        }
        let _guard = BusyGuard(busy.clone());

        // Choose topic from real interest list, else from recent chat.
        let mut topics = cfg.interest_list();
        if topics.is_empty() {
            if let Some(seed) = pick_seed_topic(&db, &cfg).await {
                let conn = db.lock().unwrap();
                db::embed_setting(&conn, "interests", &seed);
                topics = vec![seed];
            } else {
                continue;
            }
        }
        let topic = {
            let idx = rand::thread_rng().gen_range(0..topics.len());
            topics[idx].clone()
        };

        crate::logs::write(
            "info",
            "自主生活",
            format!("开始一轮自主生活：话题「{topic}」（今日剩余预算约 {} token）", budget_left(&db, cfg.daily_budget())),
            format!("当前兴趣清单：{}\n本次选中：{topic}", topics.join("、")),
        );
        run_life_activity(&app, &db, &cfg, &topic).await;
    }
}

async fn pick_seed_topic(db: &Arc<Mutex<Connection>>, cfg: &settings::AppConfig) -> Option<String> {
    let recent = {
        let conn = db.lock().unwrap();
        db::recent_messages(&conn, 12)
            .into_iter()
            .filter(|r| r.role != "tool")
            .map(|r| r.content)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let prompt = format!(
        "从下面的真实聊天记录里，挑出 1~3 个真实存在、适合持续了解资讯的兴趣话题（如“数码科技”“新能源汽车”这种宽泛真实领域），只输出逗号分隔的话题词，不要其他字。如果没有合适话题就只输出：科技数码\n\n{recent}"
    );
    let prompt_chars = prompt.chars().count();
    let r = cancelable(llm::chat_complete(
        &cfg.reflect_endpoint(),
        &[llm::ChatMsg::user(prompt)],
        0.5,
        None,
    ))
    .await?
    .ok()?;
    add_budget_used(db, est_tokens(prompt_chars + r.chars().count()));
    let clean: String = r.lines().next().unwrap_or("").trim().to_string();
    if clean.is_empty() { None } else { Some(clean) }
}

/// One grounded autonomous life session: explores a real interest via read-only tools,
/// takes real notes/diary, shares only if something worthwhile was found.
async fn run_life_activity(
    app: &AppHandle,
    db: &Arc<Mutex<Connection>>,
    cfg: &settings::AppConfig,
    topic: &str,
) {
    let system = format!(
        "你现在有一段属于自己的空闲时间，像一个人休息时会干的事：去了解自己感兴趣的真实世界话题。\n\
         这次你选的话题是：「{topic}」。\n\
         铁律：\n\
         1. 一切外部信息必须来自工具返回的真实结果，**绝不编造新闻、数据、链接或他人言论**。工具查不到就如实说没查到。\n\
         2. 先用 web_search / hot_list / rss_read / weather 等工具找 1~3 条新鲜的、真实的信息，必要时用 fetch_page 读正文。\n\
         3. 查到值得留档的真实信息后，调用 manage_note 把要点记成一条真实笔记（标题+要点内容）。也可以调用 manage_interest 把你新产生兴趣的真实话题加进清单。\n\
         4. 如果想记今天的真实生活（只写你真实查到了什么、看了什么，不许编故事），可调用 write_diary。\n\
         5. 全部做完后决定要不要打扰主人：**只有当你真查到了具体、新鲜、对方可能感兴趣的真实内容时**，才用极短的口语（20~40字内，像朋友顺手分享链接消息）说出来；可以只发 1 条，最多 2 条（中间用单独一行 ~ 分隔）。若没找到值得说的、或感觉对方会嫌烦，只回复两个字母大写之外的严格单词：SILENT。\n\n{}",
        tools::tool_prompt()
    );

    let mut messages = vec![
        llm::ChatMsg::system(system),
        llm::ChatMsg::user(format!(
            "现在是 {}，开始你这次关于「{topic}」的自由探索吧。",
            chrono::Local::now().format("%H:%M")
        )),
    ];

    let mut action_labels: Vec<String> = Vec::new();
    let mut used_chars: usize = 0;
    let mut final_text = String::new();
    let mut cancelled = false;

    for _round in 0..5 {
        if crate::turn_loop::is_user_pending() {
            cancelled = true;
            break;
        }
        let r = cancelable(llm::chat_complete(&cfg.chat_endpoint(), &messages, 0.7, None)).await;
        let reply = match r {
            Some(Ok(t)) => t,
            Some(Err(_)) => break,
            None => {
                cancelled = true;
                break;
            }
        };
        used_chars += messages.iter().map(|m| m.content.chars().count()).sum::<usize>() + reply.chars().count();

        if let Some((action, params)) = tools::parse_action(&reply) {
            let label = tools::label_for(&action, &params);
            let data_dir = state::data_dir();
            let result = match cancelable(tools::execute(&action, &params, &data_dir, db)).await {
                Some(r) => r,
                None => {
                    cancelled = true;
                    break;
                }
            };
            action_labels.push(label);
            messages.push(llm::ChatMsg::assistant(&reply));
            let body = match result {
                Ok(t) => t.chars().take(1800).collect::<String>(),
                Err(e) => format!("工具报错：{e}（请如实接受失败，不要编造数据）"),
            };
            messages.push(llm::ChatMsg::user(format!("【工具结果】{body}\n（若还想查别的或记笔记，继续只输出工具 JSON；若已完成，按规则回复分享内容或 SILENT）")));
            continue;
        }

        final_text = reply.trim().to_string();
        break;
    }

    let tokens_used = est_tokens(used_chars);
    add_budget_used(db, tokens_used);
    if cancelled {
        crate::logs::write(
            "info",
            "自主生活",
            format!("自主探索被用户消息打断（已用 ~{tokens_used}tok）"),
            String::new(),
        );
        return;
    }

    let header = if action_labels.is_empty() {
        format!("刚才闲着琢磨了下「{topic}」，没查到啥新东西")
    } else {
        format!("刚才闲着翻了翻「{topic}」")
    };

    {
        let conn = db.lock().unwrap();
        db::add_message(&conn, "tool", "proactive", &header, now_ms());
        if !action_labels.is_empty() {
            for label in &action_labels {
                db::add_message(&conn, "tool", "proactive", label, now_ms());
            }
        }
    }
    events::emit_action(app, &header);
    for label in &action_labels {
        events::emit_action(app, label);
    }
    let is_silent = final_text.to_uppercase().starts_with("SILENT") || final_text.is_empty();
    crate::logs::write(
        "info",
        "自主生活",
        format!("探索结束 · {} · ~{}tok", if is_silent { "安静" } else { "已分享" }, tokens_used),
        format!("动作：{}\n\n输出：\n{final_text}", if action_labels.is_empty() { "无".to_string() } else { action_labels.join(" → ") }),
    );

    let upper = final_text.to_uppercase();
    if !final_text.is_empty() && !upper.starts_with("SILENT") {
        // Split on `~` separators (own line or inline tilde runs), keep short bubbles.
        let mut bubbles: Vec<String> = Vec::new();
        for part in final_text.split('~') {
            let t = part.trim().to_string();
            if !t.is_empty() {
                bubbles.push(t);
            }
        }
        let tid = events::alloc_turn_id();
        events::emit_turn_start(app, tid);
        for (i, b) in bubbles.iter().enumerate() {
            {
                let conn = db.lock().unwrap();
                db::add_message(&conn, "assistant", "proactive", b, now_ms());
            }
            events::emit_bubble(app, b, i, "proactive", true, tid);
        }
        {
            let conn = db.lock().unwrap();
            let now = now_ms().to_string();
            db::set_meta(&conn, "last_proactive", &now);
            db::set_meta(&conn, "last_ai_spoke", &now);
        }
        if cfg.msg_toast_on() {
            let body: String = bubbles.join(" ").chars().take(140).collect();
            let _ = app.notification().builder().title("大肥鱼").body(&body).show();
        }
        events::emit_done(app, tid);
    }
}

/// Focus-event greeting (called from on_window_focused). Quiet, brief, budgeted.
pub async fn autonomous_turn(
    app: &AppHandle,
    db: &Arc<Mutex<Connection>>,
    busy: &Arc<AtomicBool>,
    is_focus_event: bool,
) {
    if !is_focus_event || busy.load(Ordering::SeqCst) {
        return;
    }
    let (cfg, last_pro, last_user, last_greet) = {
        let conn = db.lock().unwrap();
        (
            settings::AppConfig::load(&conn),
            db::get_meta_i64(&conn, "last_proactive").unwrap_or(0),
            db::last_user_message_ts(&conn).unwrap_or(0),
            db::get_meta_i64(&conn, "last_focus_greet").unwrap_or(0),
        )
    };
    let now = now_ms();
    if !cfg.chat_ready() || in_night(&cfg) || !cfg.autonomy_on() {
        return;
    }
    if budget_left(db, cfg.daily_budget()) < 1000 {
        return;
    }
    if last_user == 0 || now - last_user < 120 * 60_000 {
        return;
    }
    if now - last_pro < 90 * 60_000 || now - last_greet < 90 * 60_000 {
        return;
    }

    if busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return;
    }
    let _guard = BusyGuard(busy.clone());

    let prompt = format!(
        "你现在主动给对方发一句很短的话（10~25字，像真人微信随口一句，别用“在吗”“最近怎么样”这种客套开场）。只写这句话本身，不加引号和括号。\n{}",
        persona::load_persona()
    );
    let r = cancelable(llm::chat_complete(
        &cfg.reflect_endpoint(),
        &[llm::ChatMsg::user(prompt)],
        0.9,
        None,
    ))
    .await;
    let Some(r) = r else { return; };

    add_budget_used(db, est_tokens(400));
    if let Ok(text) = r {
        let clean = text.trim().trim_matches('"').to_string();
        if !clean.is_empty() {
            {
                let conn = db.lock().unwrap();
                let now = now_ms().to_string();
                db::add_message(&conn, "assistant", "focused", &clean, now_ms());
                db::set_meta(&conn, "last_proactive", &now);
                db::set_meta(&conn, "last_ai_spoke", &now);
                db::set_meta(&conn, "last_focus_greet", &now);
            }
            let tid = events::alloc_turn_id();
            events::emit_turn_start(app, tid);
            events::emit_bubble(app, &clean, 0, "focused", false, tid);
            events::emit_done(app, tid);
        }
    }
}
