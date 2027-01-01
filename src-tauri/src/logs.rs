use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::state;

const MAX_ENTRIES: usize = 600;

#[derive(Clone, Serialize)]
pub struct LogEntry {
    pub id: u64,
    pub ts: i64,
    pub level: String,    // info | tool | llm | warn | error
    pub category: String, // 工具 / 模型 / 自主生活 / 聊天 / 记忆 / 系统 / 提醒
    pub summary: String,
    pub detail: String,
}

struct LogStore {
    entries: VecDeque<LogEntry>,
    next_id: u64,
}

static STORE: OnceLock<Mutex<LogStore>> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();

fn store() -> &'static Mutex<LogStore> {
    STORE.get_or_init(|| {
        Mutex::new(LogStore {
            entries: VecDeque::new(),
            next_id: 1,
        })
    })
}

pub fn init(app: AppHandle) {
    let _ = APP.set(app);
    write(
        "info",
        "系统",
        "日志系统已启动（开始记录后台活动）".into(),
        format!("日志文件位于 {}", log_file_path().display()),
    );
}

fn log_file_path() -> PathBuf {
    state::data_dir().join("logs.jsonl")
}

fn short(s: &str, n: usize) -> String {
    let mut it = s.chars();
    let head: String = it.by_ref().take(n).collect();
    if it.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Synchronous, non-async-safe logger: can be called anywhere without holding guards across awaits.
pub fn write(level: &str, category: &str, summary: impl Into<String>, detail: impl Into<String>) {
    let summary = short(&summary.into(), 160);
    let detail = short(&detail.into(), 6000);
    let ts = chrono::Utc::now().timestamp_millis();

    let entry = {
        let mut s = match store().lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let id = s.next_id;
        s.next_id += 1;
        let entry = LogEntry {
            id,
            ts,
            level: level.to_string(),
            category: category.to_string(),
            summary,
            detail,
        };
        s.entries.push_back(entry.clone());
        while s.entries.len() > MAX_ENTRIES {
            s.entries.pop_front();
        }
        entry
    };

    // Persist to JSONL on disk (best-effort).
    if let Ok(line) = serde_json::to_string(&entry) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_file_path()) {
            let _ = writeln!(f, "{line}");
        }
    }

    if let Some(app) = APP.get() {
        let _ = app.emit("log:new", entry);
    }
}

#[tauri::command]
pub fn get_logs(limit: Option<usize>) -> Vec<LogEntry> {
    let s = match store().lock() {
        Ok(g) => g,
        Err(_) => return Vec::new(),
    };
    let n = limit.unwrap_or(300).min(MAX_ENTRIES);
    let start = s.entries.len().saturating_sub(n);
    s.entries.iter().skip(start).cloned().collect()
}

#[tauri::command]
pub fn clear_logs() {
    if let Ok(mut s) = store().lock() {
        s.entries.clear();
    }
}

#[tauri::command]
pub fn export_logs() -> Result<String, String> {
    let entries = {
        let s = store().lock().map_err(|e| e.to_string())?;
        s.entries.iter().cloned().collect::<Vec<_>>()
    };
    let fname = format!("logs-{}.txt", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let path = state::data_dir().join(fname);
    let mut text = String::new();
    for e in &entries {
        let dt = chrono::DateTime::from_timestamp_millis(e.ts)
            .map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
            .unwrap_or_default();
        text.push_str(&format!("[{dt}] [{}][{}] {}\n", e.level, e.category, e.summary));
        if !e.detail.is_empty() {
            text.push_str(&format!("  详情: {}\n", e.detail.replace('\n', "\n        ")));
        }
    }
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(format!("已导出到 {}", path.display()))
}
