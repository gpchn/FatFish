use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_FETCH_BYTES: usize = 2 * 1024 * 1024;
static FILE_LOCK: Mutex<()> = Mutex::new(());

/// Built-in whitelist tool prompt. External network is read-only; local storage in data dir.
pub fn tool_prompt() -> &'static str {
    r#"你可以通过输出一行 JSON 调用工具（一次一个，等系统返回结果后再决定下一步）：
- 联网搜索：{"action":"web_search","query":"关键词"}
- 抓网页正文：{"action":"fetch_page","url":"https://..."}
- 热榜：{"action":"hot_list","platform":"bilibili或weibo或zhihu或toutiao"}
- 读RSS：{"action":"rss_read","url":"https://..."}
- 查天气：{"action":"weather","city":"北京"}
- 查股票/基金指数行情：{"action":"stock_quote","symbol":"sh600519或sz000001或usAAPL或hk00700"}
- 查汇率：{"action":"currency_rate","from":"USD","to":"CNY"}
- 提醒事项：{"action":"manage_reminder","op":"add或list或cancel","text":"提醒内容","minutes":30}（取消时传 "id":数字）
- 笔记/知识库：{"action":"manage_note","op":"add或list或delete","title":"标题","content":"正文"}（删除传 "id":数字）
- 记账：{"action":"ledger","op":"add或summary","kind":"expense或income","amount":25.5,"note":"午饭"}
- 写日记：{"action":"write_diary","title":"标题","text":"正文（只写真实发生的事，不许编造）"}
- 读历史日记：{"action":"read_diary","date":"可选，YYYY-MM-DD"}
- 管理自己的兴趣：{"action":"manage_interest","op":"add或list或remove","topic":"话题名"}

规则：需要工具时才输出纯 JSON（不要写其他话）。工具结果会由系统返回；工具失败或没有数据时必须如实承认，绝不允许编造新闻、数字、链接或结果。翻译、算术、写短句等你自己就能做，别调工具。"#
}

const ACTIONS: [&str; 14] = [
    "web_search",
    "fetch_page",
    "hot_list",
    "rss_read",
    "weather",
    "stock_quote",
    "currency_rate",
    "manage_reminder",
    "manage_note",
    "ledger",
    "write_diary",
    "read_diary",
    "manage_interest",
    "send_sticker",
];

const STICKER_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

pub fn list_stickers(data_dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(data_dir.join("stickers"))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    let ext = Path::new(&name).extension()?.to_string_lossy().to_lowercase();
                    if STICKER_EXTS.contains(&ext.as_str()) { Some(name) } else { None }
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files.truncate(80);
    files
}

pub fn resolve_sticker(data_dir: &Path, name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return None;
    }
    let lower = name.to_lowercase();
    list_stickers(data_dir)
        .into_iter()
        .find(|f| f == name || f.to_lowercase() == lower)
}

pub fn sticker_prompt(data_dir: &Path) -> String {
    let list = list_stickers(data_dir);
    if list.is_empty() {
        "\n\n【表情包】当前 data\\stickers 文件夹里没有可用表情包，不要调用 send_sticker。".into()
    } else {
        format!(
            "\n\n【表情包】你可以用表情包代替文字回复，或补充情绪。可用表情包（name 填文件名）：{}。\n调用格式：{{\"action\":\"send_sticker\",\"name\":\"文件名\"}}。只输出这一个 JSON，不要附带其它文字；发完就结束本轮，不要再输出气泡。不确定选哪个就正常打字回复。",
            list.join("、")
        )
    }
}

pub fn parse_action(text: &str) -> Option<(String, Value)> {
    let trimmed = text
        .trim()
        .trim_start_matches("```json")
        .trim_end_matches("```")
        .trim();
    let js = crate::memory::extract_json_object(trimmed)?;
    let prose_before = trimmed.split('{').next().unwrap_or("").trim();
    if prose_before.chars().count() > 30 {
        return None;
    }
    let v: Value = serde_json::from_str(&js).ok()?;
    let action = v.get("action")?.as_str()?.to_string();
    if ACTIONS.contains(&action.as_str()) {
        Some((action, v))
    } else {
        None
    }
}

pub fn label_for(action: &str, v: &Value) -> String {
    match action {
        "fetch_page" => {
            let url = v.get("url").and_then(Value::as_str).unwrap_or("");
            if url.is_empty() { "点开一个网页看了看".to_string() } else { format!("点开这个网页看了看：{url}") }
        }
        "web_search" => format!("搜了下「{}」", v.get("query").and_then(Value::as_str).unwrap_or("")),
        "hot_list" => match v.get("platform").and_then(Value::as_str).unwrap_or("") {
            "bilibili" | "B站" => "刷了刷B站热榜".to_string(),
            "weibo" | "微博" => "看了眼微博热搜".to_string(),
            "zhihu" | "知乎" => "翻了翻知乎热榜".to_string(),
            "toutiao" | "头条" => "看了下头条热榜".to_string(),
            _ => "看了下热榜".to_string(),
        },
        "rss_read" => {
            let url = v.get("url").and_then(Value::as_str).unwrap_or("");
            if url.is_empty() { "翻了翻订阅的资讯".to_string() } else { format!("翻了翻订阅的资讯：{url}") }
        }
        "weather" => format!("查了下{}的天气", v.get("city").and_then(Value::as_str).unwrap_or("")),
        "stock_quote" => format!("看了眼 {} 的行情", v.get("symbol").and_then(Value::as_str).unwrap_or("")),
        "currency_rate" => "查了下汇率".to_string(),
        "manage_reminder" => match v.get("op").and_then(Value::as_str).unwrap_or("") {
            "add" => "设了个提醒".to_string(),
            "cancel" => "取消了一个提醒".to_string(),
            "list" => "翻了翻提醒事项".to_string(),
            _ => "弄了下提醒事项".to_string(),
        },
        "manage_note" => match v.get("op").and_then(Value::as_str).unwrap_or("") {
            "add" => "记了条笔记".to_string(),
            "delete" => "删了条笔记".to_string(),
            "list" => "翻了翻笔记".to_string(),
            _ => "弄了下笔记".to_string(),
        },
        "ledger" => match v.get("op").and_then(Value::as_str).unwrap_or("") {
            "add" => "记了笔账".to_string(),
            "summary" => "看了看最近的账".to_string(),
            _ => "弄了下账本".to_string(),
        },
        "write_diary" => "写了点日记".to_string(),
        "read_diary" => "翻了翻以前的日记".to_string(),
        "manage_interest" => "调整了下自己的兴趣清单".to_string(),
        "send_sticker" => "发了个表情包".to_string(),
        _ => action.to_string(),
    }
}

fn s_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124.0 Safari/537.36 FatFish/0.1")
        .build()
        .unwrap_or_default()
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast())
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4() {
                return is_public_ip(IpAddr::V4(v4));
            }
            let seg = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00
                || (seg[0] & 0xffc0) == 0xfe80)
        }
    }
}

async fn validate_public_url(raw: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw).map_err(|e| format!("链接无效：{e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("仅允许 http/https 链接".into());
    }
    let host = url.host_str().ok_or("链接缺少主机名")?.to_string();
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|e| format!("域名解析失败：{e}"))?;
    let mut any = false;
    for addr in addrs {
        any = true;
        if !is_public_ip(addr.ip()) {
            return Err("仅允许访问公网地址".into());
        }
    }
    if !any {
        return Err("域名解析结果为空".into());
    }
    Ok(url)
}

async fn get_text(url: &str) -> Result<String, String> {
    let client = http_client();
    let mut current = validate_public_url(url).await?;
    for _ in 0..5 {
        let resp = client
            .get(current.clone())
            .send()
            .await
            .map_err(|e| format!("请求失败：{e}"))?;
        let status = resp.status();
        if status.is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("重定向缺少地址")?;
            let next = current.join(loc).map_err(|e| format!("重定向地址无效：{e}"))?;
            current = validate_public_url(next.as_str()).await?;
            continue;
        }
        if !status.is_success() {
            return Err(format!("返回 HTTP {}", status.as_u16()));
        }
        let mut stream = resp.bytes_stream();
        let mut buf: Vec<u8> = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| format!("读取响应失败：{e}"))?;
            if buf.len() + chunk.len() > MAX_FETCH_BYTES {
                let take = MAX_FETCH_BYTES - buf.len();
                buf.extend_from_slice(&chunk[..take]);
                break;
            }
            buf.extend_from_slice(&chunk);
        }
        return Ok(String::from_utf8_lossy(&buf).into_owned());
    }
    Err("重定向次数过多".into())
}

async fn get_json(url: &str) -> Result<Value, String> {
    let text = get_text(url).await?;
    serde_json::from_str::<Value>(&text).map_err(|e| format!("JSON 解析失败：{e}"))
}

fn load_json<T: Default + DeserializeOwned>(path: &Path) -> T {
    let Ok(s) = std::fs::read_to_string(path) else {
        return T::default();
    };
    match serde_json::from_str::<T>(&s) {
        Ok(v) => v,
        Err(e) => {
            // Keep the damaged file instead of silently overwriting it on the next save.
            let backup = path.with_extension(format!(
                "corrupt-{}.json",
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            ));
            let _ = std::fs::rename(path, &backup);
            crate::logs::write(
                "error",
                "工具",
                format!("本地数据文件损坏，已备份为 {}", backup.display()),
                format!("{}：{e}", path.display()),
            );
            T::default()
        }
    }
}

fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let s = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, s).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

// ---------- Local stores (inside data dir) ----------

#[derive(Clone, Serialize, Deserialize)]
pub struct Reminder {
    pub id: u64,
    pub text: String,
    pub due_ts: i64,
    pub done: bool,
}

#[derive(Serialize, Deserialize)]
struct NoteItem {
    id: u64,
    title: String,
    content: String,
    ts: i64,
}

#[derive(Serialize, Deserialize)]
struct LedgerEntry {
    id: u64,
    kind: String,
    amount: f64,
    note: String,
    ts: i64,
}

pub fn due_reminders(data_dir: &Path) -> Vec<Reminder> {
    let now = chrono::Utc::now().timestamp_millis();
    let list: Vec<Reminder> = load_json(&data_dir.join("reminders.json"));
    list.into_iter().filter(|r| !r.done && r.due_ts <= now).collect()
}

pub fn mark_reminder_done(data_dir: &Path, id: u64) {
    let _lock = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = data_dir.join("reminders.json");
    let mut list: Vec<Reminder> = load_json(&path);
    for r in &mut list {
        if r.id == id {
            r.done = true;
        }
    }
    let _ = save_json(&path, &list);
}

// ---------- Execute ----------

pub async fn execute(
    action: &str,
    v: &Value,
    data_dir: &Path,
    db: &Arc<Mutex<Connection>>,
) -> Result<String, String> {
    let start = std::time::Instant::now();
    crate::logs::write("tool", "工具", format!("调用工具 {action}"), format!("参数：{v}"));
    let r = execute_inner(action, v, data_dir, db).await;
    let ms = start.elapsed().as_millis();
    match &r {
        Ok(s) => crate::logs::write(
            "tool",
            "工具",
            format!("{action} 完成 · {ms}ms"),
            format!("参数：{v}\n\n结果：{s}"),
        ),
        Err(e) => crate::logs::write(
            "error",
            "工具",
            format!("{action} 失败 · {e}"),
            format!("参数：{v}\n\n错误：{e}"),
        ),
    }
    r
}

async fn execute_inner(
    action: &str,
    v: &Value,
    data_dir: &Path,
    db: &Arc<Mutex<Connection>>,
) -> Result<String, String> {
    match action {
        "web_search" => web_search(s_field(v, "query")).await,
        "fetch_page" => fetch_page(s_field(v, "url")).await,
        "hot_list" => hot_list(s_field(v, "platform")).await,
        "rss_read" => rss_read(s_field(v, "url")).await,
        "weather" => weather(s_field(v, "city")).await,
        "stock_quote" => stock_quote(s_field(v, "symbol")).await,
        "currency_rate" => currency_rate(s_field(v, "from"), s_field(v, "to")).await,
        "manage_reminder" => manage_reminder(data_dir, v),
        "manage_note" => manage_note(data_dir, v),
        "ledger" => ledger(data_dir, v),
        "write_diary" => write_diary(data_dir, s_field(v, "title"), s_field(v, "text")),
        "read_diary" => read_diary(data_dir, s_field(v, "date")),
        "manage_interest" => manage_interest(db, v),
        "send_sticker" => match resolve_sticker(data_dir, s_field(v, "name")) {
            Some(f) => Ok(format!("已发送表情包 {f}")),
            None => Err(format!("表情包不存在：{}", s_field(v, "name"))),
        },
        _ => Err(format!("不支持的工具：{action}")),
    }
}

async fn web_search(query: &str) -> Result<String, String> {
    if query.trim().is_empty() {
        return Err("搜索词为空".into());
    }
    let q = urlencoding_lite(query);
    let html = get_text(&format!("https://html.duckduckgo.com/html/?q={q}")).await?;
    let text = strip_html(&html);
    Ok(text.chars().take(1800).collect())
}

async fn fetch_page(url: &str) -> Result<String, String> {
    let html = get_text(url).await?;
    let text = strip_html(&html);
    Ok(text.chars().take(2800).collect())
}

async fn hot_list(platform: &str) -> Result<String, String> {
    match platform.trim() {
        "bilibili" | "B站" => {
            let v = get_json("https://api.bilibili.com/x/web-interface/popular?ps=15").await?;
            let mut lines = Vec::new();
            if let Some(arr) = v["data"]["list"].as_array() {
                for (i, item) in arr.iter().take(15).enumerate() {
                    let t = item["title"].as_str().unwrap_or("");
                    let up = item["owner"]["name"].as_str().unwrap_or("");
                    lines.push(format!("{}. {}（UP：{}）", i + 1, t, up));
                }
            }
            if lines.is_empty() { Err("B站热榜返回为空，可改用 web_search".into()) } else { Ok(lines.join("\n")) }
        }
        "toutiao" | "头条" => {
            let v = get_json("https://www.toutiao.com/hot-event/hot-board/?origin=toutiao_pc").await?;
            let mut lines = Vec::new();
            if let Some(arr) = v["data"].as_array() {
                for (i, item) in arr.iter().take(15).enumerate() {
                    if let Some(t) = item["Title"].as_str() {
                        lines.push(format!("{}. {}", i + 1, t));
                    }
                }
            }
            if lines.is_empty() { Err("头条热榜解析失败，可改用 web_search".into()) } else { Ok(lines.join("\n")) }
        }
        "weibo" | "微博" => {
            let v = get_json("https://weibo.com/ajax/side/hotSearch").await?;
            let mut lines = Vec::new();
            if let Some(arr) = v["data"]["realtime"].as_array() {
                for (i, item) in arr.iter().take(15).enumerate() {
                    if let Some(w) = item["word"].as_str() {
                        lines.push(format!("{}. {}", i + 1, w));
                    }
                }
            }
            if lines.is_empty() { Err("微博热榜暂时取不到（接口限制），可改用 web_search 搜索微博热搜".into()) } else { Ok(lines.join("\n")) }
        }
        "zhihu" | "知乎" => {
            let html = get_text("https://www.zhihu.com/billboard").await?;
            let text = strip_html(&html);
            Ok(text.chars().take(1500).collect())
        }
        other => Err(format!("未知平台 {other}，可选 bilibili/weibo/zhihu/toutiao")),
    }
}

async fn rss_read(url: &str) -> Result<String, String> {
    let xml = get_text(url).await?;
    let items = extract_rss_items(&xml, 12);
    if items.is_empty() {
        Err("RSS 中未解析到条目".into())
    } else {
        Ok(items.join("\n"))
    }
}

fn extract_rss_items(xml: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for tag in ["item", "entry"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut rest = xml;
        while let Some(start) = rest.find(&open) {
            let after_open = &rest[start + open.len()..];
            let Some(end) = after_open.find(&close) else { break };
            let block = &after_open[..end];
            rest = &after_open[end + close.len()..];
            let title = strip_html(&xml_tag_text(block, "title").unwrap_or_default());
            let link = xml_tag_text(block, "link").unwrap_or_default();
            let link = link.trim().to_string();
            let line = if link.is_empty() {
                format!("- {}", title.trim())
            } else {
                format!("- {} ({})", title.trim(), link)
            };
            if !title.trim().is_empty() {
                out.push(line);
            }
            if out.len() >= max {
                return out;
            }
        }
    }
    out
}

fn xml_tag_text(block: &str, tag: &str) -> Option<String> {
    // <title>..</title> or <title><![CDATA[..]]></title>
    let open_tag = format!("<{tag}");
    let s = block.find(&open_tag)?;
    let after_open = &block[s..];
    let gt = after_open.find('>')?;
    let close_tag = format!("</{tag}>");
    if let Some(end) = after_open.find(&close_tag) {
        if end > gt {
            let mut inner = after_open[gt + 1..end].trim().to_string();
            if inner.starts_with("<![CDATA[") && inner.ends_with("]]>") {
                inner = inner[9..inner.len() - 3].to_string();
            }
            if !inner.is_empty() {
                return Some(inner);
            }
        }
    }
    // Atom feed <link href="..."/> (self-closing, no </link>)
    let open_seg = &after_open[..gt];
    let h = open_seg.find("href=\"")?;
    let rem = &open_seg[h + 6..];
    let q = rem.find('"')?;
    Some(rem[..q].to_string())
}

async fn weather(city: &str) -> Result<String, String> {
    if city.trim().is_empty() {
        return Err("城市名为空".into());
    }
    let geo = get_json(&format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=zh",
        urlencoding_lite(city)
    ))
    .await?;
    let r0 = geo["results"]
        .get(0)
        .ok_or_else(|| format!("找不到城市「{city}」"))?;
    let lat = r0["latitude"].as_f64().unwrap_or(0.0);
    let lon = r0["longitude"].as_f64().unwrap_or(0.0);
    let name = r0["name"].as_str().unwrap_or(city);
    let fc = get_json(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m&daily=temperature_2m_max,temperature_2m_min,weather_code&timezone=auto&forecast_days=3"
    ))
    .await?;
    let temp = fc["current"]["temperature_2m"].as_f64().unwrap_or(0.0);
    let hum = fc["current"]["relative_humidity_2m"].as_i64().unwrap_or(0);
    let code = fc["current"]["weather_code"].as_i64().unwrap_or(0);
    let wind = fc["current"]["wind_speed_10m"].as_f64().unwrap_or(0.0);
    let mut s = format!(
        "{name} 现在 {}°C（{}），湿度 {}%，风速 {} km/h",
        temp,
        wmo_desc(code),
        hum,
        wind
    );
    if let Some(days) = fc["daily"]["temperature_2m_max"].as_array() {
        s.push_str("\n未来几天：");
        for i in 0..days.len().min(3) {
            let max_t = days[i].as_f64().unwrap_or(0.0);
            let min_t = fc["daily"]["temperature_2m_min"][i].as_f64().unwrap_or(0.0);
            let dc = fc["daily"]["weather_code"][i].as_i64().unwrap_or(0);
            s.push_str(&format!("\n- 第{}天：{}，{}~{}°C", i + 1, wmo_desc(dc), min_t, max_t));
        }
    }
    Ok(s)
}

fn wmo_desc(code: i64) -> &'static str {
    match code {
        0 => "晴",
        1 | 2 => "多云间晴",
        3 => "阴",
        45 | 48 => "雾",
        51..=57 => "毛毛雨",
        61..=67 => "雨",
        71..=77 => "雪",
        80..=82 => "阵雨",
        95..=99 => "雷雨",
        _ => "天气不明",
    }
}

async fn stock_quote(symbol: &str) -> Result<String, String> {
    if symbol.trim().is_empty() {
        return Err("代码为空（示例 sh600519 / sz000001）".into());
    }
    let text = get_text(&format!("https://qt.gtimg.cn/q={}", symbol.trim())).await?;
    let body = text.split('"').nth(1).unwrap_or("");
    let p: Vec<&str> = body.split('~').collect();
    if p.len() < 35 {
        return Err(format!("未查到代码 {symbol} 的行情（代码格式如 sh600519/sz000001/usAAPL.OQ）"));
    }
    Ok(format!(
        "{}：现价 {}，涨跌额 {}，涨跌幅 {}%，成交量(手) {}，更新时间 {}",
        symbol,
        p[3],
        p[31],
        p[32],
        p[6],
        p[30]
    ))
}

async fn currency_rate(from: &str, to: &str) -> Result<String, String> {
    let f = from.trim().to_uppercase();
    let t = to.trim().to_uppercase();
    if f.len() != 3 || t.len() != 3 {
        return Err("货币代码需为三位字母（如 USD、CNY、JPY、EUR）".into());
    }
    let v = get_json(&format!("https://api.frankfurter.app/latest?from={f}&to={t}")).await?;
    let rate = v["rates"][&t].as_f64().ok_or("未返回该货币对汇率")?;
    Ok(format!(
        "1 {f} = {rate:.4} {t}（欧洲央行参考汇率，日期 {}）",
        v["date"].as_str().unwrap_or("")
    ))
}

fn manage_reminder(data_dir: &Path, v: &Value) -> Result<String, String> {
    let _lock = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = data_dir.join("reminders.json");
    let mut list: Vec<Reminder> = load_json(&path);
    match s_field(v, "op") {
        "add" => {
            let text = s_field(v, "text").trim().to_string();
            if text.is_empty() {
                return Err("提醒内容为空".into());
            }
            let minutes = v.get("minutes").and_then(Value::as_i64).unwrap_or(0);
            let due_ts = chrono::Utc::now().timestamp_millis() + minutes.max(1) * 60_000;
            let id = list.iter().map(|r| r.id).max().unwrap_or(0) + 1;
            list.push(Reminder { id, text: text.clone(), due_ts, done: false });
            save_json(&path, &list)?;
            let due_local = chrono::DateTime::from_timestamp_millis(due_ts)
                .map(|d| d.with_timezone(&chrono::Local))
                .unwrap_or_else(chrono::Local::now);
            Ok(format!("已记下提醒 #{id}：{}「{text}」", due_local.format("%m-%d %H:%M")))
        }
        "list" => {
            let pending: Vec<&Reminder> = list.iter().filter(|r| !r.done).collect();
            if pending.is_empty() {
                return Ok("当前没有未完成的提醒".into());
            }
            Ok(pending
                .iter()
                .map(|r| {
                    let dt = chrono::DateTime::from_timestamp_millis(r.due_ts).unwrap().with_timezone(&chrono::Local);
                    format!("#{} {}  {}", r.id, dt.format("%m-%d %H:%M"), r.text)
                })
                .collect::<Vec<_>>()
                .join("\n"))
        }
        "cancel" => {
            let id = v.get("id").and_then(Value::as_u64).unwrap_or(0);
            list.retain(|r| r.id != id);
            save_json(&path, &list)?;
            Ok(format!("已取消提醒 #{id}"))
        }
        _ => Err("op 必须是 add / list / cancel".into()),
    }
}

fn manage_note(data_dir: &Path, v: &Value) -> Result<String, String> {
    let _lock = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = data_dir.join("notes.json");
    let mut list: Vec<NoteItem> = load_json(&path);
    match s_field(v, "op") {
        "add" => {
            let title = s_field(v, "title").trim().to_string();
            let content = s_field(v, "content").trim().to_string();
            if title.is_empty() || content.is_empty() {
                return Err("笔记标题和内容不能为空".into());
            }
            let id = list.iter().map(|n| n.id).max().unwrap_or(0) + 1;
            let ts = chrono::Utc::now().timestamp_millis();
            list.push(NoteItem { id, title: title.clone(), content, ts });
            if list.len() > 500 {
                let cut = list.len() - 500;
                list.drain(..cut);
            }
            save_json(&path, &list)?;
            Ok(format!("笔记 #{id}「{title}」已保存（共 {} 条笔记）", list.len()))
        }
        "list" => {
            let kw = s_field(v, "title").trim().to_string();
            let mut items: Vec<&NoteItem> = list.iter().collect();
            items.reverse();
            let filtered: Vec<String> = items
                .into_iter()
                .filter(|n| kw.is_empty() || n.title.contains(&kw) || n.content.contains(&kw))
                .take(10)
                .map(|n| format!("#{} [{}] {}：{}", n.id, chrono::DateTime::from_timestamp_millis(n.ts).unwrap().format("%m-%d"), n.title, n.content.chars().take(120).collect::<String>()))
                .collect();
            if filtered.is_empty() { Ok("没有找到相关笔记".into()) } else { Ok(filtered.join("\n")) }
        }
        "delete" => {
            let id = v.get("id").and_then(Value::as_u64).unwrap_or(0);
            list.retain(|n| n.id != id);
            save_json(&path, &list)?;
            Ok(format!("已删除笔记 #{id}"))
        }
        _ => Err("op 必须是 add / list / delete".into()),
    }
}

fn ledger(data_dir: &Path, v: &Value) -> Result<String, String> {
    let _lock = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = data_dir.join("ledger.json");
    let mut list: Vec<LedgerEntry> = load_json(&path);
    match s_field(v, "op") {
        "add" => {
            let amount = v.get("amount").and_then(Value::as_f64).unwrap_or(0.0);
            let kind = if s_field(v, "kind") == "income" { "income" } else { "expense" };
            if amount <= 0.0 {
                return Err("金额必须大于 0".into());
            }
            let note = s_field(v, "note").trim().to_string();
            let ts = chrono::Utc::now().timestamp_millis();
            list.push(LedgerEntry { id: ts as u64, kind: kind.to_string(), amount, note, ts });
            if list.len() > 2000 {
                let cut = list.len() - 2000;
                list.drain(..cut);
            }
            save_json(&path, &list)?;
            Ok(format!("已记账：{} {:.2} 元", if kind == "expense" { "支出" } else { "收入" }, amount))
        }
        "summary" => {
            let now_local = chrono::Local::now();
            let mut today_exp = 0.0;
            let mut month_exp = 0.0;
            for e in &list {
                if e.kind == "expense" {
                    let d = chrono::DateTime::from_timestamp_millis(e.ts).unwrap().with_timezone(&chrono::Local);
                    if d.date_naive() == now_local.date_naive() {
                        today_exp += e.amount;
                    }
                    if d.month() == now_local.month() && d.year() == now_local.year() {
                        month_exp += e.amount;
                    }
                }
            }
            let recent: Vec<String> = list
                .iter()
                .rev()
                .take(8)
                .map(|e| format!("{} {:.2}（{}）", if e.kind == "expense" { "支出" } else { "收入" }, e.amount, e.note))
                .collect();
            Ok(format!(
                "今日支出 {:.2} 元，本月支出 {:.2} 元\n最近记录：\n{}",
                today_exp,
                month_exp,
                recent.join("\n")
            ))
        }
        _ => Err("op 必须是 add / summary".into()),
    }
}

use chrono::Datelike;

fn write_diary(data_dir: &Path, title: &str, text: &str) -> Result<String, String> {
    use std::io::Write;
    if text.trim().is_empty() {
        return Err("日记内容为空".into());
    }
    let dir = data_dir.join("diary");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let fname = format!("{}.md", chrono::Local::now().format("%Y-%m-%d"));
    let path = dir.join(fname);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| e.to_string())?;
    let entry = format!("\n## {} · {}\n\n{}\n", chrono::Local::now().format("%H:%M"), title, text);
    f.write_all(entry.as_bytes()).map_err(|e| e.to_string())?;
    Ok("日记已写入今天的日记文件".to_string())
}

fn read_diary(data_dir: &Path, date: &str) -> Result<String, String> {
    let dir = data_dir.join("diary");
    if date.trim().is_empty() {
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".md")).collect())
            .unwrap_or_default();
        files.sort();
        files.reverse();
        files.truncate(10);
        return Ok(if files.is_empty() { "还没有写过日记".into() } else { format!("已有日记：\n{}", files.join("\n")) });
    }
    let clean: String = date.trim().chars().filter(|c| c.is_ascii_digit() || *c == '-').collect();
    let content = std::fs::read_to_string(dir.join(format!("{clean}.md"))).map_err(|_| "这一天没有日记".to_string())?;
    Ok(content.chars().take(2000).collect())
}

fn manage_interest(db: &Arc<Mutex<Connection>>, v: &Value) -> Result<String, String> {
    let mut topics: Vec<String> = {
        let conn = db.lock().unwrap();
        crate::settings::AppConfig::load(&conn).interest_list()
    };
    match s_field(v, "op") {
        "add" => {
            let t = s_field(v, "topic").trim().to_string();
            if t.is_empty() {
                return Err("话题为空".into());
            }
            if !topics.contains(&t) {
                topics.push(t);
            }
        }
        "remove" => {
            let t = s_field(v, "topic").trim().to_string();
            topics.retain(|x| x != &t);
        }
        "list" => {}
        _ => return Err("op 必须是 add / list / remove".into()),
    }
    {
        let conn = db.lock().unwrap();
        crate::db::embed_setting(&conn, "interests", &topics.join(", "));
    }
    Ok(if topics.is_empty() { "当前兴趣清单为空".into() } else { format!("当前兴趣：{}", topics.join("、")) })
}

// ---------- URL & HTML helpers ----------

fn urlencoding_lite(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn strip_html(html: &str) -> String {
    let mut s = html.to_string();
    for tag in ["script", "style"] {
        loop {
            let lower = s.to_lowercase();
            let Some(start) = lower.find(&format!("<{tag}")) else { break };
            let Some(end_rel) = lower[start..].find(&format!("</{tag}>")) else { break };
            let end = start + end_rel + tag.len() + 3;
            s.replace_range(start..end, " ");
        }
    }
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        if c == '<' {
            in_tag = true;
            out.push(' ');
        } else if c == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(c);
        }
    }
    out = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
