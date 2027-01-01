use rusqlite::{params, Connection};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    role TEXT NOT NULL,              -- user | assistant | tool
    origin TEXT NOT NULL,            -- user | proactive | focused
    content TEXT NOT NULL,
    ts INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS facts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    content TEXT UNIQUE NOT NULL,
    embedding BLOB,
    hits INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS message_embeddings (
    message_id INTEGER PRIMARY KEY,
    embedding BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)
}

pub fn set_meta(conn: &Connection, key: &str, value: &str) {
    let _ = conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = ?2",
        params![key, value],
    );
}

pub fn get_meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
        r.get::<_, String>(0)
    })
    .ok()
}

pub fn get_meta_i64(conn: &Connection, key: &str) -> Option<i64> {
    get_meta(conn, key).and_then(|v| v.parse::<i64>().ok())
}

/// Returns the inserted row id.
pub fn add_message(conn: &Connection, role: &str, origin: &str, content: &str, ts: i64) -> i64 {
    let _ = conn.execute(
        "INSERT INTO messages (role, origin, content, ts) VALUES (?1, ?2, ?3, ?4)",
        params![role, origin, content, ts],
    );
    conn.last_insert_rowid()
}

pub struct Row {
    pub id: i64,
    pub role: String,
    pub origin: String,
    pub content: String,
    pub ts: i64,
}

/// Chronological order (oldest first) of the most recent `limit` rows.
pub fn recent_messages(conn: &Connection, limit: i64) -> Vec<Row> {
    let mut stmt = match conn.prepare(
        "SELECT id, role, origin, content, ts FROM messages
         ORDER BY ts DESC, id DESC LIMIT ?1",
    ) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let mut rows: Vec<Row> = Vec::new();
    let iter = stmt.query_map(params![limit], |r| {
        Ok(Row {
            id: r.get(0)?,
            role: r.get(1)?,
            origin: r.get(2)?,
            content: r.get(3)?,
            ts: r.get(4)?,
        })
    });
    if let Ok(iter) = iter {
        for item in iter.flatten() {
            rows.push(item);
        }
    }
    rows.reverse();
    rows
}

pub fn last_user_message_ts(conn: &Connection) -> Option<i64> {
    conn.query_row(
        "SELECT MAX(ts) FROM messages WHERE role = 'user'",
        [],
        |r| r.get::<_, Option<i64>>(0),
    )
    .ok()
    .flatten()
}

pub fn last_proactive_message_ts(conn: &Connection) -> Option<i64> {
    conn.query_row(
        "SELECT MAX(ts) FROM messages WHERE role = 'assistant'
         AND origin IN ('proactive', 'focused')",
        [],
        |r| r.get::<_, Option<i64>>(0),
    )
    .ok()
    .flatten()
}

pub struct FactRow {
    pub content: String,
    pub embedding: Option<Vec<u8>>,
    pub updated_at: i64,
}

pub fn all_facts(conn: &Connection) -> Vec<FactRow> {
    let mut stmt = match conn.prepare(
        "SELECT content, embedding, updated_at FROM facts ORDER BY updated_at DESC",
    ) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let mut rows = Vec::new();
    let iter = stmt.query_map([], |r| {
        Ok(FactRow {
            content: r.get(0)?,
            embedding: r.get(1)?,
            updated_at: r.get(2)?,
        })
    });
    if let Ok(iter) = iter {
        for item in iter.flatten() {
            rows.push(item);
        }
    }
    rows
}

pub fn fact_exists(conn: &Connection, content: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM facts WHERE content = ?1 LIMIT 1",
        params![content],
        |_| Ok(()),
    )
    .is_ok()
}

pub fn insert_fact(conn: &Connection, content: &str, embedding: Option<&[u8]>) {
    let now = chrono::Utc::now().timestamp_millis();
    let _ = conn.execute(
        "INSERT OR IGNORE INTO facts (content, embedding, hits, updated_at)
         VALUES (?1, ?2, 0, ?3)",
        params![content, embedding, now],
    );
}

pub struct EmbMessage {
    pub content: String,
    pub ts: i64,
    pub embedding: Vec<u8>,
}

/// Most recent `limit` messages that have stored embeddings.
pub fn embedded_messages(conn: &Connection, limit: i64) -> Vec<EmbMessage> {
    let mut stmt = match conn.prepare(
        "SELECT m.content, m.ts, e.embedding
         FROM messages m
         JOIN message_embeddings e ON e.message_id = m.id
         WHERE m.role IN ('user', 'assistant')
         ORDER BY m.ts DESC, m.id DESC LIMIT ?1",
    ) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let mut rows = Vec::new();
    let iter = stmt.query_map(params![limit], |r| {
        Ok(EmbMessage {
            content: r.get(0)?,
            ts: r.get(1)?,
            embedding: r.get(2)?,
        })
    });
    if let Ok(iter) = iter {
        for item in iter.flatten() {
            rows.push(item);
        }
    }
    rows
}

pub fn store_message_embedding(conn: &Connection, message_id: i64, bytes: &[u8]) {
    let _ = conn.execute(
        "INSERT OR REPLACE INTO message_embeddings (message_id, embedding) VALUES (?1, ?2)",
        params![message_id, bytes],
    );
}

pub fn embed_setting(conn: &Connection, key: &str, value: &str) {
    let _ = conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = ?2",
        params![key, value],
    );
}

pub fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", params![key], |r| {
        r.get::<_, String>(0)
    })
    .ok()
}
