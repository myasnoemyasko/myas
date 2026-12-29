//! Сховище SQLite. Уся програма читає/пише дані лише через цей модуль.

use crate::model::*;
use crate::util;
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: i64 = 1;

pub struct Db {
    pub conn: Connection,
    pub path: PathBuf,
}

/// Знімок усіх даних у пам'яті (даних мало — сотні рядків, тож інтерфейс працює зі знімком)
#[derive(Clone, Default)]
pub struct Snapshot {
    pub items: Vec<Item>,
    pub reserves: Vec<Reserve>,
    pub projects: Vec<Project>,
    pub categories: Vec<Category>,
}
impl Snapshot {
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }
    pub fn holding_reserves<'a>(&'a self, item_id: &'a str) -> impl Iterator<Item = &'a Reserve> + 'a {
        self.reserves.iter().filter(move |r| r.item_id == item_id && r.holds())
    }
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        let conn = Connection::open(path).with_context(|| format!("Не вдалося відкрити базу {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "DELETE")?; // один файл — зручно для синхронізованих папок
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let db = Db { conn, path: path.to_path_buf() };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS items(
                id TEXT PRIMARY KEY, name TEXT NOT NULL, qty REAL NOT NULL DEFAULT 0, price REAL NOT NULL DEFAULT 0,
                category TEXT NOT NULL DEFAULT '', unit TEXT NOT NULL DEFAULT '', sku TEXT NOT NULL DEFAULT '',
                note TEXT NOT NULL DEFAULT '', updated TEXT NOT NULL DEFAULT '');
             CREATE TABLE IF NOT EXISTS reserves(
                rid TEXT PRIMARY KEY, item_id TEXT NOT NULL, qty REAL NOT NULL, project TEXT NOT NULL DEFAULT '',
                doc TEXT NOT NULL DEFAULT '', date TEXT NOT NULL DEFAULT '', until TEXT NOT NULL DEFAULT '',
                who TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'Активний', closed TEXT NOT NULL DEFAULT '',
                note TEXT NOT NULL DEFAULT '');
             CREATE INDEX IF NOT EXISTS ix_res_item ON reserves(item_id);
             CREATE TABLE IF NOT EXISTS projects(name TEXT PRIMARY KEY, doc TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '');
             CREATE TABLE IF NOT EXISTS categories(name TEXT PRIMARY KEY, keywords TEXT NOT NULL DEFAULT '', ord INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS journal(
                id INTEGER PRIMARY KEY AUTOINCREMENT, ts TEXT NOT NULL, user TEXT NOT NULL, action TEXT NOT NULL,
                ref TEXT NOT NULL DEFAULT '', details TEXT NOT NULL DEFAULT '', item_id TEXT NOT NULL DEFAULT '');
             CREATE INDEX IF NOT EXISTS ix_journal_item ON journal(item_id);
             CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS docs(
                id INTEGER PRIMARY KEY AUTOINCREMENT, ts TEXT NOT NULL, user TEXT NOT NULL DEFAULT '',
                file TEXT NOT NULL, path TEXT NOT NULL DEFAULT '', project TEXT NOT NULL DEFAULT '',
                total REAL NOT NULL DEFAULT 0, shipped INTEGER NOT NULL DEFAULT 0,
                undo TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'active', cancelled TEXT NOT NULL DEFAULT '');",
        )?;
        self.set_setting("schema_version", &SCHEMA_VERSION.to_string())?;
        if self.categories()?.is_empty() {
            self.seed_categories()?;
        }
        Ok(())
    }

    // ───────────── налаштування ─────────────
    pub fn setting(&self, key: &str) -> Option<String> {
        self.conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn setting_f(&self, key: &str, def: f64) -> f64 {
        self.setting(key).and_then(|v| util::parse_num(&v)).unwrap_or(def)
    }
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![key, value])?;
        Ok(())
    }

    // ───────────── читання ─────────────
    pub fn snapshot(&self) -> Result<Snapshot> {
        let mut s = Snapshot { items: self.items()?, reserves: self.reserves()?, projects: self.projects()?, categories: self.categories()? };
        let mut held: HashMap<String, f64> = HashMap::new();
        for r in s.reserves.iter().filter(|r| r.holds()) {
            *held.entry(r.item_id.clone()).or_default() += r.qty;
        }
        for it in s.items.iter_mut() {
            it.reserved = held.get(&it.id).copied().unwrap_or(0.0);
        }
        Ok(s)
    }
    pub fn items(&self) -> Result<Vec<Item>> {
        let mut st = self.conn.prepare("SELECT id,name,qty,price,category,unit,sku,note,updated FROM items ORDER BY id")?;
        let rows = st.query_map([], |r| {
            Ok(Item { id: r.get(0)?, name: r.get(1)?, qty: r.get(2)?, price: r.get(3)?, category: r.get(4)?, unit: r.get(5)?, sku: r.get(6)?, note: r.get(7)?, updated: r.get(8)?, reserved: 0.0 })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
    pub fn reserves(&self) -> Result<Vec<Reserve>> {
        let mut st = self.conn.prepare("SELECT rid,item_id,qty,project,doc,date,until,who,status,closed,note FROM reserves ORDER BY rid")?;
        let rows = st.query_map([], |r| {
            Ok(Reserve { rid: r.get(0)?, item_id: r.get(1)?, qty: r.get(2)?, project: r.get(3)?, doc: r.get(4)?, date: r.get(5)?, until: r.get(6)?, who: r.get(7)?, status: r.get(8)?, closed: r.get(9)?, note: r.get(10)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut st = self.conn.prepare("SELECT name,doc,note FROM projects ORDER BY name")?;
        let rows = st.query_map([], |r| Ok(Project { name: r.get(0)?, doc: r.get(1)?, note: r.get(2)? }))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
    pub fn categories(&self) -> Result<Vec<Category>> {
        let mut st = self.conn.prepare("SELECT name,keywords,ord FROM categories ORDER BY ord,name")?;
        let rows = st.query_map([], |r| Ok(Category { name: r.get(0)?, keywords: r.get(1)?, ord: r.get(2)? }))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
    pub fn journal(&self, item_id: Option<&str>, limit: usize) -> Result<Vec<LogEntry>> {
        let map = |r: &rusqlite::Row| Ok(LogEntry { ts: r.get(0)?, user: r.get(1)?, action: r.get(2)?, reference: r.get(3)?, details: r.get(4)?, item_id: r.get(5)? });
        let sql = "SELECT ts,user,action,ref,details,item_id FROM journal";
        let out: Vec<LogEntry> = match item_id {
            Some(id) => {
                let mut st = self.conn.prepare(&format!("{sql} WHERE item_id=?1 OR ref=?1 OR ref IN (SELECT rid FROM reserves WHERE item_id=?1) ORDER BY id DESC LIMIT ?2"))?;
                let v = st.query_map(params![id, limit as i64], map)?.collect::<Result<_, _>>()?;
                v
            }
            None => {
                let mut st = self.conn.prepare(&format!("{sql} ORDER BY id DESC LIMIT ?1"))?;
                let v = st.query_map(params![limit as i64], map)?.collect::<Result<_, _>>()?;
                v
            }
        };
        Ok(out)
    }

    /// Створені списки, найновіші зверху
    pub fn docs(&self) -> Result<Vec<Doc>> {
        let mut st = self.conn.prepare("SELECT id,ts,user,file,path,project,total,shipped,undo,status,cancelled FROM docs ORDER BY id DESC")?;
        let rows = st.query_map([], |r| {
            Ok(Doc { id: r.get(0)?, ts: r.get(1)?, user: r.get(2)?, file: r.get(3)?, path: r.get(4)?, project: r.get(5)?, total: r.get(6)?, shipped: r.get(7)?, undo: r.get(8)?, status: r.get(9)?, cancelled: r.get(10)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ───────────── запис ─────────────
    pub fn add_doc(&self, file: &str, path: &str, project: &str, total: f64, shipped: bool, undo: &Undo) -> Result<()> {
        self.conn.execute(
            "INSERT INTO docs(ts,user,file,path,project,total,shipped,undo) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![util::now(), util::user_name(), file, path, project, total, shipped, serde_json::to_string(undo)?],
        )?;
        Ok(())
    }
    pub fn log(&self, action: &str, reference: &str, details: &str, item_id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO journal(ts,user,action,ref,details,item_id) VALUES(?1,?2,?3,?4,?5,?6)",
            params![util::now(), util::user_name(), action, reference, details, item_id],
        )?;
        Ok(())
    }
    pub fn upsert_item(&self, it: &Item) -> Result<()> {
        self.conn.execute(
            "INSERT INTO items(id,name,qty,price,category,unit,sku,note,updated) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(id) DO UPDATE SET name=?2,qty=?3,price=?4,category=?5,unit=?6,sku=?7,note=?8,updated=?9",
            params![it.id, it.name, it.qty, it.price, it.category, it.unit, it.sku, it.note, it.updated],
        )?;
        Ok(())
    }
    pub fn upsert_reserve(&self, r: &Reserve) -> Result<()> {
        self.conn.execute(
            "INSERT INTO reserves(rid,item_id,qty,project,doc,date,until,who,status,closed,note) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
             ON CONFLICT(rid) DO UPDATE SET item_id=?2,qty=?3,project=?4,doc=?5,date=?6,until=?7,who=?8,status=?9,closed=?10,note=?11",
            params![r.rid, r.item_id, r.qty, r.project, r.doc, r.date, r.until, r.who, r.status, r.closed, r.note],
        )?;
        Ok(())
    }
    pub fn upsert_project(&self, p: &Project) -> Result<()> {
        self.conn.execute(
            "INSERT INTO projects(name,doc,note) VALUES(?1,?2,?3) ON CONFLICT(name) DO UPDATE SET doc=?2,note=?3",
            params![p.name, p.doc, p.note],
        )?;
        Ok(())
    }
    pub fn ensure_project(&self, name: &str, doc: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Ok(());
        }
        self.conn.execute("INSERT OR IGNORE INTO projects(name,doc) VALUES(?1,?2)", params![name.trim(), doc])?;
        Ok(())
    }
    pub fn upsert_category(&self, c: &Category) -> Result<()> {
        self.conn.execute(
            "INSERT INTO categories(name,keywords,ord) VALUES(?1,?2,?3) ON CONFLICT(name) DO UPDATE SET keywords=?2,ord=?3",
            params![c.name, c.keywords, c.ord],
        )?;
        Ok(())
    }
    pub fn delete_category(&self, name: &str) -> Result<()> {
        self.conn.execute("DELETE FROM categories WHERE name=?1", [name])?;
        Ok(())
    }
    /// Виконати кілька записів атомарно
    pub fn tx<T>(&mut self, f: impl FnOnce(&Db) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        match f(self) {
            Ok(v) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
    /// Повністю замінити дані (використовується перенесенням з Google Таблиці)
    pub fn replace_all(&mut self, s: &Snapshot) -> Result<()> {
        self.tx(|db| {
            db.conn.execute_batch("DELETE FROM reserves; DELETE FROM items; DELETE FROM projects; DELETE FROM categories;")?;
            for c in &s.categories {
                db.upsert_category(c)?;
            }
            for p in &s.projects {
                db.upsert_project(p)?;
            }
            for i in &s.items {
                db.upsert_item(i)?;
            }
            for r in &s.reserves {
                db.upsert_reserve(r)?;
            }
            Ok(())
        })
    }

    fn seed_categories(&self) -> Result<()> {
        for (i, (n, k)) in crate::logic::categories::DEFAULT.iter().enumerate() {
            self.upsert_category(&Category { name: n.to_string(), keywords: k.to_string(), ord: i as i64 })?;
        }
        Ok(())
    }
}
