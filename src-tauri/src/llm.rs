use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Endpoint {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

impl Endpoint {
    fn chat_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }
    fn embed_url(&self) -> String {
        format!("{}/embeddings", self.base_url.trim_end_matches('/'))
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ChatMsg {
    pub role: String,
    pub content: String,
}

impl ChatMsg {
    pub fn system(c: impl Into<String>) -> Self {
        Self { role: "system".into(), content: c.into() }
    }
    pub fn user(c: impl Into<String>) -> Self {
        Self { role: "user".into(), content: c.into() }
    }
    pub fn assistant(c: impl Into<String>) -> Self {
        Self { role: "assistant".into(), content: c.into() }
    }
}

fn http_error(status: reqwest::StatusCode, body: &str) -> String {
    let snippet: String = body.chars().take(300).collect();
    match status.as_u16() {
        401 | 403 => format!("认证失败({})：请检查 API Key", status.as_u16()),
        404 => format!("404：请确认 Base URL 完整（通常以 /v1 结尾）。{snippet}"),
        _ => format!("HTTP {}：{snippet}", status.as_u16()),
    }
}

/// Strips reasoning blocks that some models emit inside `content`, e.g.
/// `<think:opensource>reasoning</think:opensource>answer`, or an orphan
/// `reasoning</think:opensource>answer` without the opening tag.
struct ThinkFilter {
    buf: String,
    in_think: bool,
}

impl ThinkFilter {
    fn new() -> Self {
        Self { buf: String::new(), in_think: false }
    }

    fn push(&mut self, chunk: &str) -> String {
        self.buf.push_str(chunk);
        self.drain(false)
    }

    fn finish(&mut self) -> String {
        self.drain(true)
    }

    fn drain(&mut self, end: bool) -> String {
        let mut out = String::new();
        loop {
            let lower = self.buf.to_ascii_lowercase();
            if self.in_think {
                if let Some(pos) = lower.find("</think") {
                    if let Some(rel) = lower[pos..].find('>') {
                        let gt = pos + rel;
                        self.buf.drain(..=gt);
                        self.in_think = false;
                        continue;
                    }
                }
                if end {
                    self.buf.clear();
                    break;
                }
                // Keep a tail long enough for a closing tag split across chunks.
                let keep_from = self
                    .buf
                    .char_indices()
                    .rev()
                    .nth(31)
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                if keep_from > 0 {
                    self.buf.drain(..keep_from);
                }
                break;
            }

            let open = lower.find("<think");
            let close = lower.find("</think");
            let next = match (open, close) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            let Some(pos) = next else {
                if end {
                    out.push_str(&self.buf);
                    self.buf.clear();
                    break;
                }
                let keep = lower.rfind('<').filter(|&lt| {
                    let tail = &lower[lt..];
                    "<think".starts_with(tail) || "</think".starts_with(tail)
                });
                if let Some(lt) = keep {
                    out.push_str(&self.buf[..lt]);
                    self.buf.drain(..lt);
                } else {
                    out.push_str(&self.buf);
                    self.buf.clear();
                }
                break;
            };

            let Some(rel) = lower[pos..].find('>') else {
                out.push_str(&self.buf[..pos]);
                self.buf.drain(..pos);
                break;
            };
            let gt = pos + rel;
            if lower[pos..].starts_with("</think") {
                // Orphan closing tag: everything before it was hidden reasoning.
                self.buf.drain(..=gt);
            } else {
                out.push_str(&self.buf[..pos]);
                self.buf.drain(..=gt);
                self.in_think = true;
            }
        }
        out
    }
}

fn strip_think(text: &str) -> String {
    let mut f = ThinkFilter::new();
    let mut out = f.push(text);
    out.push_str(&f.finish());
    out.trim().to_string()
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_default()
}

/// Add the provider's "disable thinking" field. Returns the field name so a
/// 400/422 from a provider that rejects it can be retried once without it.
fn apply_no_think(payload: &mut Value, base_url: &str) -> &'static str {
    let lower = base_url.to_lowercase();
    let (key, val): (&'static str, Value) = if lower.contains("tokenhub") || lower.contains("tencentmaas") {
        ("thinking", json!({ "type": "disabled" }))
    } else if lower.contains("openrouter") {
        ("reasoning", json!({ "enabled": false }))
    } else if lower.contains("deepseek") {
        ("thinking", json!({ "type": "disabled" }))
    } else {
        // SiliconFlow, DashScope, vLLM gateways and most OpenAI-compatible services.
        ("enable_thinking", json!(false))
    };
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(key.to_string(), val);
    }
    key
}

async fn post_chat(
    client: &reqwest::Client,
    url: &str,
    api_key: &str,
    mut payload: Value,
    no_think_field: &'static str,
    timeout: Duration,
) -> Result<reqwest::Response, String> {
    let send = |payload: Value| {
        client
            .post(url)
            .header("Authorization", format!("Bearer {api_key}"))
            .json(&payload)
            .timeout(timeout)
            .send()
    };
    let resp = send(payload.clone()).await.map_err(|e| format!("网络错误：{e}"))?;
    if matches!(resp.status().as_u16(), 400 | 422) {
        if let Some(obj) = payload.as_object_mut() {
            obj.remove(no_think_field);
        }
        return send(payload).await.map_err(|e| format!("网络错误：{e}"));
    }
    Ok(resp)
}

/// Streaming chat completion (SSE). Returns complete text.
pub async fn chat_stream(
    endpoint: &Endpoint,
    messages: &[ChatMsg],
    temperature: f32,
    mut on_delta: impl FnMut(&str),
) -> Result<String, String> {
    let start = std::time::Instant::now();
    let model = endpoint.model.clone();
    let n = messages.len();
    let r = chat_stream_inner(endpoint, messages, temperature, |s: &str| on_delta(s)).await;
    let ms = start.elapsed().as_millis();
    match &r {
        Ok(t) => crate::logs::write(
            "llm",
            "模型",
            format!("流式对话 {model} 完成 · {ms}ms · 输出 {} 字", t.chars().count()),
            format!("模型：{model}\n上下文条数：{n} · 温度：{temperature}\n\n回复内容：\n{}", t.chars().take(1500).collect::<String>()),
        ),
        Err(e) => crate::logs::write(
            "error",
            "模型",
            format!("流式对话 {model} 失败（{ms}ms）：{e}"),
            format!("模型：{model}\n错误：{e}"),
        ),
    }
    r
}

async fn chat_stream_inner(
    endpoint: &Endpoint,
    messages: &[ChatMsg],
    temperature: f32,
    mut on_delta: impl FnMut(&str),
) -> Result<String, String> {
    let mut payload = json!({
        "model": endpoint.model,
        "messages": messages,
        "temperature": temperature,
        "stream": true,
    });
    let no_think_field = apply_no_think(&mut payload, &endpoint.base_url);
    let http = client();
    let url = endpoint.chat_url();
    let resp = post_chat(
        &http,
        &url,
        &endpoint.api_key,
        payload,
        no_think_field,
        Duration::from_secs(300),
    )
    .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(http_error(status, &body));
    }

    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut full = String::new();
    let mut finish_reason = String::new();
    let mut filter = ThinkFilter::new();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("流读取错误：{e}"))?;
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            let line = line.trim_end_matches(['\r', '\n']);
            if let Some(payload) = line.strip_prefix("data:") {
                let payload = payload.trim();
                if payload == "[DONE]" {
                    let tail = filter.finish();
                    if !tail.is_empty() {
                        on_delta(&tail);
                        full.push_str(&tail);
                    }
                    if full.trim().is_empty() && finish_reason == "length" {
                        return Err("模型输出被截断（finish_reason=length），请检查 max_tokens 或换用非思考模型".into());
                    }
                    return Ok(full);
                }
                if let Ok(v) = serde_json::from_str::<Value>(payload) {
                    if let Some(err) = v.get("error") {
                        return Err(format!("API 错误：{err}"));
                    }
                    if let Some(fr) = v["choices"][0]["finish_reason"].as_str() {
                        finish_reason = fr.to_string();
                    }
                    if let Some(c) = v["choices"][0]["delta"]["content"].as_str() {
                        let clean = filter.push(c);
                        if !clean.is_empty() {
                            on_delta(&clean);
                            full.push_str(&clean);
                        }
                    }
                }
            }
        }
    }
    let tail = filter.finish();
    if !tail.is_empty() {
        on_delta(&tail);
        full.push_str(&tail);
    }
    if full.trim().is_empty() && finish_reason == "length" {
        return Err("模型输出被截断（finish_reason=length），请检查 max_tokens 或换用非思考模型".into());
    }
    Ok(full)
}

pub async fn chat_complete(
    endpoint: &Endpoint,
    messages: &[ChatMsg],
    temperature: f32,
    max_tokens: Option<u32>,
) -> Result<String, String> {
    let start = std::time::Instant::now();
    let model = endpoint.model.clone();
    let n = messages.len();
    let last = messages.last().map(|m| m.content.as_str()).unwrap_or("");
    let last_short: String = last.chars().take(160).collect();
    let r = chat_complete_inner(endpoint, messages, temperature, max_tokens).await;
    let ms = start.elapsed().as_millis();
    match &r {
        Ok(t) => crate::logs::write(
            "llm",
            "模型",
            format!("后台调用 {model} 完成 · {ms}ms · 输出 {} 字", t.chars().count()),
            format!("模型：{model}\n上下文条数：{n} · 温度：{temperature}\n\n最近输入：\n{last_short}\n\n回复：\n{}", t.chars().take(1500).collect::<String>()),
        ),
        Err(e) => crate::logs::write(
            "error",
            "模型",
            format!("后台调用 {model} 失败（{ms}ms）：{e}"),
            format!("模型：{model}\n最近输入：{last_short}\n错误：{e}"),
        ),
    }
    r
}

async fn chat_complete_inner(
    endpoint: &Endpoint,
    messages: &[ChatMsg],
    temperature: f32,
    max_tokens: Option<u32>,
) -> Result<String, String> {
    let mut payload = json!({
        "model": endpoint.model,
        "messages": messages,
        "temperature": temperature,
    });
    if let Some(mt) = max_tokens {
        payload["max_tokens"] = json!(mt);
    }
    let no_think_field = apply_no_think(&mut payload, &endpoint.base_url);
    let http = client();
    let url = endpoint.chat_url();
    let resp = post_chat(
        &http,
        &url,
        &endpoint.api_key,
        payload,
        no_think_field,
        Duration::from_secs(120),
    )
    .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(http_error(status, &body));
    }
    let v: Value = resp.json().await.map_err(|e| format!("响应解析失败：{e}"))?;
    if let Some(err) = v.get("error") {
        return Err(format!("API 错误：{err}"));
    }
    let msg = &v["choices"][0]["message"];
    let raw_content = match &msg["content"] {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(|x| x.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    };
    let content = strip_think(&raw_content);
    if content.trim().is_empty() {
        crate::logs::write(
            "warn",
            "模型",
            format!("模型 {} 返回空文本 · finish_reason={}", endpoint.model, v["choices"][0]["finish_reason"].as_str().unwrap_or("?")),
            format!("原始 message：{}", msg.to_string().chars().take(600).collect::<String>()),
        );
    }
    Ok(content)
}

pub async fn embed(endpoint: &Endpoint, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let resp = client()
        .post(endpoint.embed_url())
        .header("Authorization", format!("Bearer {}", endpoint.api_key))
        .json(&json!({ "model": endpoint.model, "input": texts }))
        .timeout(Duration::from_secs(120))
        .send()
        .await
        .map_err(|e| format!("网络错误：{e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(http_error(status, &body));
    }
    let v: Value = resp.json().await.map_err(|e| format!("响应解析失败：{e}"))?;
    let mut out = Vec::new();
    if let Some(arr) = v.get("data").and_then(Value::as_array) {
        for item in arr {
            if let Some(emb) = item.get("embedding").and_then(Value::as_array) {
                out.push(emb.iter().filter_map(|f| f.as_f64().map(|x| x as f32)).collect());
            }
        }
    }
    if out.len() != texts.len() {
        return Err("embedding 返回数量与输入不符".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_complete_and_orphan_think_blocks() {
        assert_eq!(
            strip_think("<think>先想想</think>你好"),
            "你好"
        );
        assert_eq!(
            strip_think("我先想想</think:opensource>别把我写成客服味儿啊"),
            "别把我写成客服味儿啊"
        );
        assert_eq!(
            strip_think("<think:opensource>思考中...</think:opensource>\n第一句"),
            "第一句"
        );
    }

    #[test]
    fn think_filter_handles_split_chunks() {
        let mut f = ThinkFilter::new();
        let mut out = String::new();
        for chunk in ["<thi", "nk:opensource>推理", "过程</thi", "nk:opensource>正文"] {
            out.push_str(&f.push(chunk));
        }
        out.push_str(&f.finish());
        assert_eq!(out, "正文");
    }

    #[test]
    fn keeps_normal_angle_brackets() {
        assert_eq!(strip_think("1 < 2 且 3 > 2"), "1 < 2 且 3 > 2");
    }

    #[test]
    fn disables_thinking_per_provider() {
        let mut p = json!({});
        assert_eq!(apply_no_think(&mut p, "https://api.siliconflow.cn/v1"), "enable_thinking");
        assert_eq!(p["enable_thinking"], json!(false));

        let mut p = json!({});
        assert_eq!(apply_no_think(&mut p, "https://tokenhub.tencentmaas.com/v1"), "thinking");
        assert_eq!(p["thinking"], json!({ "type": "disabled" }));

        let mut p = json!({});
        assert_eq!(apply_no_think(&mut p, "https://openrouter.ai/api/v1"), "reasoning");
        assert_eq!(p["reasoning"], json!({ "enabled": false }));
    }
}
