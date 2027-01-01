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

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_default()
}

/// Streaming chat completion (SSE). Returns complete text.
pub async fn chat_stream(
    endpoint: &Endpoint,
    messages: &[ChatMsg],
    temperature: f32,
    mut on_delta: impl FnMut(&str),
) -> Result<String, String> {
    let resp = client()
        .post(endpoint.chat_url())
        .header("Authorization", format!("Bearer {}", endpoint.api_key))
        .json(&json!({
            "model": endpoint.model,
            "messages": messages,
            "temperature": temperature,
            "stream": true,
        }))
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .map_err(|e| format!("网络错误：{e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(http_error(status, &body));
    }

    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut full = String::new();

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
                    return Ok(full);
                }
                if let Ok(v) = serde_json::from_str::<Value>(payload) {
                    if let Some(err) = v.get("error") {
                        return Err(format!("API 错误：{err}"));
                    }
                    if let Some(c) = v["choices"][0]["delta"]["content"].as_str() {
                        if !c.is_empty() {
                            on_delta(c);
                            full.push_str(c);
                        }
                    }
                }
            }
        }
    }
    Ok(full)
}

pub async fn chat_complete(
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
    let resp = client()
        .post(endpoint.chat_url())
        .header("Authorization", format!("Bearer {}", endpoint.api_key))
        .json(&payload)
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
    if let Some(err) = v.get("error") {
        return Err(format!("API 错误：{err}"));
    }
    Ok(v["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string())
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
