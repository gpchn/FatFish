use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::db;
use crate::llm::Endpoint;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub chat_base_url: String,
    pub chat_api_key: String,
    pub chat_model: String,
    pub chat_temperature: String,
    pub reflect_base_url: String,
    pub reflect_api_key: String,
    pub reflect_model: String,
    pub embed_base_url: String,
    pub embed_api_key: String,
    pub embed_model: String,
    pub night_start: String,
    pub night_end: String,
    pub min_interval: String,
    pub toast_enabled: String,
    pub autonomy_enabled: String,
    pub daily_token_budget: String,
    pub interests: String,
    pub msg_toast_enabled: String,
    pub quiet_seconds: String,
    pub max_collect_seconds: String,
}

impl AppConfig {
    pub fn load(conn: &Connection) -> Self {
        let g = |k: &str| db::get_setting(conn, k).unwrap_or_default();
        let mut c = Self {
            chat_base_url: g("chat_base_url"),
            chat_api_key: g("chat_api_key"),
            chat_model: g("chat_model"),
            chat_temperature: g("chat_temperature"),
            reflect_base_url: g("reflect_base_url"),
            reflect_api_key: g("reflect_api_key"),
            reflect_model: g("reflect_model"),
            embed_base_url: g("embed_base_url"),
            embed_api_key: g("embed_api_key"),
            embed_model: g("embed_model"),
            night_start: g("night_start"),
            night_end: g("night_end"),
            min_interval: g("min_interval"),
            toast_enabled: g("toast_enabled"),
            autonomy_enabled: g("autonomy_enabled"),
            daily_token_budget: g("daily_token_budget"),
            interests: g("interests"),
            msg_toast_enabled: g("msg_toast_enabled"),
            quiet_seconds: g("quiet_seconds"),
            max_collect_seconds: g("max_collect_seconds"),
        };
        c.apply_defaults();
        c
    }

    fn apply_defaults(&mut self) {
        if self.chat_temperature.trim().is_empty() {
            self.chat_temperature = "0.9".into();
        }
        if self.night_start.trim().is_empty() {
            self.night_start = "00:00".into();
        }
        if self.night_end.trim().is_empty() {
            self.night_end = "08:00".into();
        }
        if self.min_interval.trim().is_empty() {
            self.min_interval = "90".into();
        }
        if self.toast_enabled.trim().is_empty() {
            self.toast_enabled = "1".into();
        }
        if self.autonomy_enabled.trim().is_empty() {
            self.autonomy_enabled = "1".into();
        }
        if self.daily_token_budget.trim().is_empty() {
            self.daily_token_budget = "200000".into();
        }
        if self.msg_toast_enabled.trim().is_empty() {
            self.msg_toast_enabled = "0".into();
        }
        if self.quiet_seconds.trim().is_empty() {
            self.quiet_seconds = "3".into();
        }
        if self.max_collect_seconds.trim().is_empty() {
            self.max_collect_seconds = "18".into();
        }
    }

    pub fn save(&self, conn: &Connection) {
        let pairs = [
            ("chat_base_url", &self.chat_base_url),
            ("chat_api_key", &self.chat_api_key),
            ("chat_model", &self.chat_model),
            ("chat_temperature", &self.chat_temperature),
            ("reflect_base_url", &self.reflect_base_url),
            ("reflect_api_key", &self.reflect_api_key),
            ("reflect_model", &self.reflect_model),
            ("embed_base_url", &self.embed_base_url),
            ("embed_api_key", &self.embed_api_key),
            ("embed_model", &self.embed_model),
            ("night_start", &self.night_start),
            ("night_end", &self.night_end),
            ("min_interval", &self.min_interval),
            ("toast_enabled", &self.toast_enabled),
            ("autonomy_enabled", &self.autonomy_enabled),
            ("daily_token_budget", &self.daily_token_budget),
            ("interests", &self.interests),
            ("msg_toast_enabled", &self.msg_toast_enabled),
            ("quiet_seconds", &self.quiet_seconds),
            ("max_collect_seconds", &self.max_collect_seconds),
        ];
        for (k, v) in pairs {
            db::embed_setting(conn, k, v);
        }
    }

    pub fn chat_ready(&self) -> bool {
        !self.chat_base_url.trim().is_empty()
            && !self.chat_api_key.trim().is_empty()
            && !self.chat_model.trim().is_empty()
    }

    pub fn embed_ready(&self) -> bool {
        !self.embed_base_url.trim().is_empty()
            && !self.embed_api_key.trim().is_empty()
            && !self.embed_model.trim().is_empty()
    }

    pub fn chat_endpoint(&self) -> Endpoint {
        Endpoint {
            base_url: self.chat_base_url.trim().to_string(),
            api_key: self.chat_api_key.trim().to_string(),
            model: self.chat_model.trim().to_string(),
        }
    }

    /// Self-reflection endpoint: cheap model slot if configured, else chat model.
    pub fn reflect_endpoint(&self) -> Endpoint {
        if self.reflect_model.trim().is_empty() {
            return self.chat_endpoint();
        }
        Endpoint {
            base_url: if self.reflect_base_url.trim().is_empty() {
                self.chat_base_url.trim().to_string()
            } else {
                self.reflect_base_url.trim().to_string()
            },
            api_key: if self.reflect_api_key.trim().is_empty() {
                self.chat_api_key.trim().to_string()
            } else {
                self.reflect_api_key.trim().to_string()
            },
            model: self.reflect_model.trim().to_string(),
        }
    }

    pub fn embed_endpoint(&self) -> Endpoint {
        Endpoint {
            base_url: self.embed_base_url.trim().to_string(),
            api_key: self.embed_api_key.trim().to_string(),
            model: self.embed_model.trim().to_string(),
        }
    }

    pub fn temperature_f(&self) -> f32 {
        self.chat_temperature.trim().parse::<f32>().unwrap_or(0.9)
    }

    pub fn min_interval_mins(&self) -> i64 {
        self.min_interval.trim().parse::<i64>().unwrap_or(90).max(10)
    }

    pub fn toasts_on(&self) -> bool {
        self.toast_enabled.trim() == "1"
    }

    pub fn msg_toast_on(&self) -> bool {
        self.msg_toast_enabled.trim() == "1"
    }

    pub fn quiet_ms(&self) -> i64 {
        let v = self.quiet_seconds.trim().parse::<f64>().unwrap_or(3.0);
        (v.clamp(1.0, 15.0) * 1000.0) as i64
    }

    pub fn max_collect_ms(&self) -> i64 {
        let v = self.max_collect_seconds.trim().parse::<f64>().unwrap_or(18.0);
        (v.clamp(5.0, 60.0) * 1000.0) as i64
    }

    pub fn autonomy_on(&self) -> bool {
        self.autonomy_enabled.trim() != "0"
    }

    pub fn daily_budget(&self) -> i64 {
        self.daily_token_budget.trim().parse::<i64>().unwrap_or(200_000).max(0)
    }

    pub fn interest_list(&self) -> Vec<String> {
        self.interests
            .split(|c: char| c == ',' || c == '、' || c == '\n' || c == '，')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn night_range(&self) -> (u32, u32) {
        let parse = |s: &str, fallback: u32| -> u32 {
            if let Some((h, m)) = s.trim().split_once(':') {
                if let (Ok(h), Ok(m)) = (h.trim().parse::<u32>(), m.trim().parse::<u32>()) {
                    if h < 24 && m < 60 {
                        return h * 60 + m;
                    }
                }
            }
            fallback
        };
        (parse(&self.night_start, 0), parse(&self.night_end, 480))
    }
}
