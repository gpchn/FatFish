use serde_json::Value;
use std::path::Path;
use std::time::Duration;

/// Prompt describing allowed JSON tool actions.
pub fn tool_prompt() -> &'static str {
    "需要工具时只输出一行 JSON：\n\
     {\"action\":\"fetch_page\",\"url\":\"https://...\"} 抓网页正文\n\
     {\"action\":\"web_search\",\"query\":\"...\"} 联网搜索\n\
     {\"action\":\"write_diary\",\"title\":\"...\",\"text\":\"...\"} 写日记\n\
     普通聊天不要输出 JSON。"
}

/// Detect an action request: returns (action_name, params_json, short_label).
pub fn parse_action(text: &str) -> Option<(String, Value)> {
    let trimmed = text.trim().trim_start_matches("```json").trim_end_matches("```").trim();
    let js = crate::memory::extract_json_object(trimmed)?;
    // If there's substantial non-JSON prose around it, treat as normal speech.
    let prose_before = trimmed.split('{').next().unwrap_or("").trim();
    if prose_before.chars().count() > 30 {
        return None;
    }
    let v: Value = serde_json::from_str(&js).ok()?;
    let action = v.get("action")?.as_str()?.to_string();
    if matches!(action.as_str(), "fetch_page" | "web_search" | "write_diary") {
        Some((action, v))
    } else {
        None
    }
}

pub fn label_for(action: &str, v: &Value) -> String {
    match action {
        "fetch_page" => format!("抓取网页 {}", v.get("url").and_then(Value::as_str).unwrap_or("")),
        "web_search" => format!("搜索：{}", v.get("query").and_then(Value::as_str).unwrap_or("")),
        "write_diary" => format!("写日记：{}", v.get("title").and_then(Value::as_str).unwrap_or("")),
        _ => action.to_string(),
    }
}

/// Execute only read-only GET network requests and local diary writes in data_dir.
pub async fn execute(action: &str, v: &Value, data_dir: &Path) -> Result<String, String> {
    match action {
        "fetch_page" => fetch_page(v.get("url").and_then(Value::as_str).unwrap_or("")).await,
        "web_search" => web_search(v.get("query").and_then(Value::as_str).unwrap_or("")).await,
        "write_diary" => {
            let title = v.get("title").and_then(Value::as_str).unwrap_or("日记");
            let text = v.get("text").and_then(Value::as_str).unwrap_or("");
            write_diary(data_dir, title, text)
        }
        _ => Err(format!("未知工具：{action}")),
    }
}

async fn fetch_page(url: &str) -> Result<String, String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("URL 必须以 http/https 开头".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .user_agent("Mozilla/5.0 FatFish/0.1")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client.get(url).send().await.map_err(|e| format!("抓取失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("网页返回 HTTP {}", resp.status().as_u16()));
    }
    let html = resp.text().await.map_err(|e| e.to_string())?;
    let text = strip_html(&html);
    Ok(text.chars().take(2000).collect())
}

async fn web_search(query: &str) -> Result<String, String> {
    if query.trim().is_empty() {
        return Err("搜索词为空".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) FatFish/0.1")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get("https://lite.duckduckgo.com/lite/")
        .query(&[("q", query)])
        .send()
        .await
        .map_err(|e| format!("搜索失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("搜索返回 HTTP {}", resp.status().as_u16()));
    }
    let html = resp.text().await.map_err(|e| e.to_string())?;
    let text = strip_html(&html);
    Ok(text.chars().take(1500).collect())
}

fn write_diary(data_dir: &Path, title: &str, text: &str) -> Result<String, String> {
    use std::io::Write;
    let dir = data_dir.join("diary");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let fname = format!("{}.md", chrono::Local::now().format("%Y-%m-%d"));
    let path = dir.join(fname);
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let entry = format!(
        "\n## {} · {}\n\n{}\n",
        chrono::Local::now().format("%H:%M"),
        title,
        text
    );
    f.write_all(entry.as_bytes()).map_err(|e| e.to_string())?;
    Ok(format!("日记已写入 {}", path.display()))
}

fn strip_html(html: &str) -> String {
    // Remove script/style blocks first.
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
