//! Без синхронізації: база `data/myas.db` поруч із програмою.

use super::{config::app_dir, Config, SyncProvider};
use std::path::PathBuf;

pub struct Local;
impl Local {
    pub fn new(_: &Config) -> Local {
        Local
    }
}
impl SyncProvider for Local {
    fn title(&self) -> &'static str {
        "Без синхронізації"
    }
    fn describe(&self) -> String {
        format!("База лежить на цьому ПК: {}", self.db_path().display())
    }
    fn db_path(&self) -> PathBuf {
        app_dir().join("data").join("myas.db")
    }
}
