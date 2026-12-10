//! Створити базу з вивантаження Google Таблиці складу (аркуші Склад / Резерви / Проєкти / Категорії):
//! `cargo run --example import_gsheet -- table.xlsx data/myas.db`
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    anyhow::ensure!(a.len() == 3, "використання: import_gsheet <table.xlsx> <myas.db>");
    let s = myas::sync::gsheet_xlsx::read_snapshot(std::path::Path::new(&a[1]))?;
    let _ = std::fs::remove_file(&a[2]);
    let mut db = myas::db::Db::open(std::path::Path::new(&a[2]))?;
    db.replace_all(&s)?;
    db.log("Перенесення з Google Таблиці", "", &format!("позицій {}, резервів {}, проєктів {}, категорій {}", s.items.len(), s.reserves.len(), s.projects.len(), s.categories.len()), "")?;
    println!("OK: {} позицій, {} резервів", s.items.len(), s.reserves.len());
    Ok(())
}
