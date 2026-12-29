//! Заміна бази програми іншим файлом бази (.db). Вибраний файл лише читається,
//! а поточна база перед заміною зберігається поруч, у папці «Копії перед заміною».
use crate::db::{Db, SCHEMA_VERSION};
use anyhow::{bail, Context, Result};
use rusqlite::{Connection, DatabaseName, OpenFlags};
use std::path::{Path, PathBuf};

pub const SAFE_DIR: &str = "Копії перед заміною";
/// Налаштування цього комп'ютера: вони не беруться з чужого файлу
const KEEP: [&str; 2] = ["backup_dir", "lists_folder"];

/// Перевірений файл бази; працюємо з його тимчасовою копією
pub struct Candidate {
    pub src: PathBuf,
    tmp: PathBuf,
    pub items: i64,
    pub in_stock: i64,
    pub reserves: i64,
    /// дата й дія останнього запису журналу
    pub last: String,
}
impl Drop for Candidate {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.tmp);
    }
}

fn describe(c: &Connection) -> rusqlite::Result<(i64, i64, i64, String)> {
    let n = |q: &str| c.query_row(q, [], |r| r.get::<_, i64>(0));
    let last = c.query_row("SELECT ts || ' · ' || action FROM journal ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap_or_else(|_| "журнал порожній".into());
    Ok((n("SELECT count(*) FROM items")?, n("SELECT count(*) FROM items WHERE qty > 0")?, n("SELECT count(*) FROM reserves WHERE status = 'Активний'")?, last))
}

/// Те саме про поточну базу — щоб порівняти перед заміною
pub fn current(db: &Db) -> (i64, i64, i64, String) {
    describe(&db.conn).unwrap_or_default()
}

/// Прочитати й перевірити вибраний файл. Нічого не змінює.
pub fn check(db: &Db, src: &Path) -> Result<Candidate> {
    if let (Ok(a), Ok(b)) = (src.canonicalize(), db.path.canonicalize()) {
        if a == b {
            bail!("Це та сама база, з якою програма вже працює.");
        }
    }
    for ext in ["-journal", "-wal"] {
        let mut side = src.as_os_str().to_owned();
        side.push(ext);
        if std::fs::metadata(&side).is_ok_and(|m| m.len() > 0) {
            bail!("Цю базу зараз змінює інша програма. Закрий її та вибери файл ще раз.");
        }
    }
    let data = std::fs::read(src).with_context(|| format!("Не вдалося прочитати {}", src.display()))?;
    if !data.starts_with(b"SQLite format 3\0") {
        bail!("Це не файл бази Myas (.db). Звіт бухгалтерії відкривай на сторінці «Звіт бухгалтерії».");
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = std::env::temp_dir().join(format!("myas-swap-{}-{stamp}.db", std::process::id()));
    std::fs::write(&tmp, &data)?;
    let mut cand = Candidate { src: src.to_path_buf(), tmp, items: 0, in_stock: 0, reserves: 0, last: String::new() };
    let c = Connection::open_with_flags(&cand.tmp, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let state: String = c.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0)).unwrap_or_else(|e| e.to_string());
    if state != "ok" {
        bail!("Файл бази пошкоджений: {state}");
    }
    let ver: i64 = c
        .query_row("SELECT value FROM settings WHERE key = 'schema_version'", [], |r| r.get::<_, String>(0))
        .ok()
        .and_then(|v| v.parse().ok())
        .context("Це не база програми Myas.")?;
    if ver > SCHEMA_VERSION {
        bail!("Базу створено новішою версією програми. Спершу онови програму.");
    }
    (cand.items, cand.in_stock, cand.reserves, cand.last) = describe(&c).context("Це не база програми Myas.")?;
    drop(c);
    // привести до поточного вигляду й переконатися, що всі дані читаються
    Db::open(&cand.tmp).and_then(|d| d.snapshot()).context("Не вдалося прочитати дані з файлу")?;
    Ok(cand)
}

fn safety_copy(db: &Db) -> Result<PathBuf> {
    let dir = db.path.parent().unwrap_or(Path::new(".")).join(SAFE_DIR);
    std::fs::create_dir_all(&dir)?;
    let data = std::fs::read(&db.path)?;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S").to_string();
    for n in 0..100 {
        let p = dir.join(if n == 0 { format!("База до заміни {stamp}.db") } else { format!("База до заміни {stamp}_{n:02}.db") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => {
                std::io::Write::write_all(&mut f, &data)?;
                f.sync_all()?;
                if std::fs::read(&p)? != data {
                    bail!("копія записалася з помилкою");
                }
                return Ok(p);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    bail!("не вдалося створити файл копії")
}

/// Замінити всі дані бази даними з файлу. Повертає шлях до копії попередньої бази.
pub fn apply(db: &mut Db, cand: &Candidate) -> Result<PathBuf> {
    let saved = safety_copy(db).context("Поточну базу не вдалося зберегти, тому заміну не виконано")?;
    // налаштування й запис журналу кладемо в тимчасову копію: сама заміна — одна дія SQLite, без проміжних станів
    let from = Db::open(&cand.tmp)?;
    for k in KEEP {
        from.set_setting(k, &db.setting(k).unwrap_or_default())?;
    }
    from.log("Заміна бази", "", &format!("з файлу {} · попередня: {}", cand.src.display(), saved.display()), "")?;
    drop(from);
    db.conn
        .restore(DatabaseName::Main, &cand.tmp, None::<fn(rusqlite::backup::Progress)>)
        .with_context(|| format!("Базу не замінено. Копія попередньої: {}", saved.display()))?;
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replace_base_from_file() {
        let root = std::env::temp_dir().join(format!("myas-swap-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (a, b) = (root.join("a.db"), root.join("b.db"));
        let mut db = Db::open(&a).unwrap();
        db.set_setting("backup_dir", "D:/копії").unwrap();
        db.log("стара", "", "", "").unwrap();
        {
            let mut o = Db::open(&b).unwrap();
            o.replace_all(&crate::demo::snapshot()).unwrap();
            o.set_setting("backup_dir", "X:/чуже").unwrap();
            o.log("демо", "", "", "").unwrap();
        }
        let (was, src) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        // непридатні файли відхиляються, база не змінюється
        let bad = root.join("звіт.xls");
        std::fs::write(&bad, b"not a base").unwrap();
        let other = root.join("other.db");
        Connection::open(&other).unwrap().execute_batch("CREATE TABLE t(x)").unwrap();
        for p in [&a, &bad, &other, &root.join("немає.db")] {
            assert!(check(&db, p).is_err(), "{}", p.display());
        }
        let c = check(&db, &b).unwrap();
        assert!(c.items >= 40 && c.last.contains("демо"));
        assert_eq!(std::fs::read(&a).unwrap(), was);
        let saved = apply(&mut db, &c).unwrap();
        assert_eq!(db.snapshot().unwrap().items.len() as i64, c.items);
        assert_eq!(db.setting("backup_dir").as_deref(), Some("D:/копії"));
        assert_eq!(db.journal(None, 1).unwrap()[0].action, "Заміна бази");
        assert_eq!((std::fs::read(&saved).unwrap(), std::fs::read(&b).unwrap()), (was, src));
        let tmp = c.tmp.clone();
        drop(c);
        assert!(!tmp.exists());
        // база й далі записується та читається наново
        db.log("після", "", "", "").unwrap();
        drop(db);
        assert_eq!(Db::open(&a).unwrap().journal(None, 1).unwrap()[0].action, "після");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
