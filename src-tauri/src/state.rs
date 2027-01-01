use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;

/// Portable data directory: `data` folder beside the executable, fallback CWD.
pub fn data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let dir = parent.join("data");
            if std::fs::create_dir_all(&dir).is_ok() {
                return dir;
            }
        }
    }
    let dir = PathBuf::from("data");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub struct AppState {
    pub db: Arc<Mutex<Connection>>,
    pub busy: Arc<AtomicBool>,
}

impl AppState {
    pub fn new() -> Self {
        let dir = data_dir();
        let db_path = dir.join("fatfish.db");
        let conn = Connection::open(&db_path).unwrap_or_else(|e| {
            eprintln!("FatFish: cannot open db {db_path:?}: {e}");
            Connection::open_in_memory().expect("open in-memory sqlite")
        });
        crate::db::init(&conn).expect("init sqlite schema");
        Self {
            db: Arc::new(Mutex::new(conn)),
            busy: Arc::new(AtomicBool::new(false)),
        }
    }
}
