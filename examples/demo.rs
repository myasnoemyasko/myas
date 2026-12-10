//! Створити демо-базу: `cargo run --example demo` → data/myas.db
//! (або вказати шлях: `cargo run --example demo -- path/to/myas.db`)
fn main() -> anyhow::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "data/myas.db".into());
    let path = std::path::Path::new(&path);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_file(path);
    let mut db = myas::db::Db::open(path)?;
    let s = myas::demo::snapshot();
    db.replace_all(&s)?;
    db.log("Демо-дані", "", &format!("позицій {}, резервів {}, проєктів {}", s.items.len(), s.reserves.len(), s.projects.len()), "")?;
    println!("OK: {} — {} позицій, {} резервів, {} проєктів", path.display(), s.items.len(), s.reserves.len(), s.projects.len());
    Ok(())
}
