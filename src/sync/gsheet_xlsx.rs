//! Обмін з Google Таблицею складу через xlsx.
//! «Отримати»: Google Таблиця → Файл → Завантажити → xlsx (або файл з Google Drive для ПК) → дані замінюються.
//! «Відправити»: база → xlsx з тими самими аркушами/колонками (можна імпортувати в Google Таблицю).
//! Колонки шукаються за заголовками, як у Google-версії, тож порядок колонок не важливий.

use super::{config::app_dir, Config, SyncProvider};
use crate::db::{Db, Snapshot};
use crate::model::*;
use crate::util::{self, norm};
use anyhow::{bail, Context, Result};
use calamine::{open_workbook_auto, Data, Reader};
use rust_xlsxwriter::{Format, Workbook};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct GoogleSheetXlsx {
    file: PathBuf,
}
impl GoogleSheetXlsx {
    pub fn new(cfg: &Config) -> GoogleSheetXlsx {
        GoogleSheetXlsx { file: PathBuf::from(&cfg.exchange_file) }
    }
}
impl SyncProvider for GoogleSheetXlsx {
    fn title(&self) -> &'static str {
        "Обмін з Google Таблицею (xlsx)"
    }
    fn describe(&self) -> String {
        format!("База на цьому ПК. Файл обміну: {}", if self.file.as_os_str().is_empty() { "не вказано".into() } else { self.file.display().to_string() })
    }
    fn db_path(&self) -> PathBuf {
        app_dir().join("data").join("myas.db")
    }
    fn pull(&self, db: &mut Db) -> Result<String> {
        if !self.file.is_file() {
            bail!("Файл обміну не знайдено: {}", self.file.display());
        }
        let s = read_snapshot(&self.file)?;
        let msg = format!("Отримано з «{}»: позицій {}, резервів {}, проєктів {}, категорій {}", self.file.file_name().unwrap_or_default().to_string_lossy(), s.items.len(), s.reserves.len(), s.projects.len(), s.categories.len());
        db.replace_all(&s)?;
        db.log("Синхронізація: отримано", "", &msg, "")?;
        Ok(msg)
    }
    fn push(&self, db: &Db) -> Result<String> {
        let out = if self.file.as_os_str().is_empty() { app_dir().join("Myas (вивантаження).xlsx") } else { self.file.with_file_name(format!("{} (з програми).xlsx", self.file.file_stem().unwrap_or_default().to_string_lossy())) };
        write_snapshot(&out, &db.snapshot()?)?;
        db.log("Синхронізація: відправлено", "", &out.display().to_string(), "")?;
        Ok(format!("Збережено: {}. Імпортуй його в Google Таблицю (Файл → Імпорт → Замінити аркуші).", out.display()))
    }
    fn manual(&self) -> bool {
        true
    }
}

fn s(d: &Data) -> String {
    match d {
        Data::String(x) => x.trim().to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 { format!("{}", *f as i64) } else { f.to_string() }
        }
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => serial_to_iso(dt.as_f64()),
        Data::DateTimeIso(x) => x.chars().take(10).collect(),
        _ => String::new(),
    }
}
fn n(d: &Data) -> f64 {
    match d {
        Data::Float(f) => *f,
        Data::Int(i) => *i as f64,
        Data::String(x) => util::parse_num(x).unwrap_or(0.0),
        _ => 0.0,
    }
}
fn date(d: &Data) -> String {
    match d {
        Data::DateTime(dt) => serial_to_iso(dt.as_f64()),
        Data::Float(f) if *f > 20000.0 => serial_to_iso(*f),
        Data::String(x) => util::parse_date(x).unwrap_or_default(),
        Data::DateTimeIso(x) => x.chars().take(10).collect(),
        _ => String::new(),
    }
}
fn serial_to_iso(v: f64) -> String {
    let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).unwrap();
    (base + chrono::Duration::days(v.floor() as i64)).format("%Y-%m-%d").to_string()
}

struct Sheet {
    hdr: HashMap<String, usize>,
    rows: Vec<Vec<Data>>,
}
impl Sheet {
    fn col(&self, name: &str) -> Option<usize> {
        self.hdr.get(&norm(name)).copied()
    }
    fn get<'a>(&self, r: &'a [Data], name: &str) -> &'a Data {
        static EMPTY: Data = Data::Empty;
        self.col(name).and_then(|c| r.get(c)).unwrap_or(&EMPTY)
    }
}
fn sheet(wb: &mut calamine::Sheets<std::io::BufReader<std::fs::File>>, name: &str) -> Option<Sheet> {
    let real = wb.sheet_names().iter().find(|n| norm(n) == norm(name)).cloned()?;
    let range = wb.worksheet_range(&real).ok()?;
    let mut rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
    if rows.is_empty() {
        return None;
    }
    let hdr = rows.remove(0).iter().enumerate().map(|(i, d)| (norm(&s(d)), i)).collect();
    Some(Sheet { hdr, rows })
}

/// Прочитати вивантаження Google Таблиці складу (аркуші Склад / Резерви / Проєкти / Категорії)
pub fn read_snapshot(path: &Path) -> Result<Snapshot> {
    let mut wb = open_workbook_auto(path).with_context(|| format!("Не вдалося відкрити {}", path.display()))?;
    let st = sheet(&mut wb, "Склад").context("У файлі немає аркуша «Склад»")?;
    if st.col("ID").is_none() || st.col("Найменування").is_none() {
        bail!("На аркуші «Склад» немає колонок «ID» / «Найменування»");
    }
    let mut out = Snapshot::default();
    for r in &st.rows {
        let id = s(st.get(r, "ID"));
        if id.is_empty() {
            continue;
        }
        out.items.push(Item {
            id,
            name: s(st.get(r, "Найменування")),
            qty: n(st.get(r, "Факт, к-сть")),
            price: n(st.get(r, "Ціна за од. (собів.)")),
            category: s(st.get(r, "Категорія")),
            unit: s(st.get(r, "Од.")),
            sku: s(st.get(r, "Артикул")),
            note: s(st.get(r, "Примітка")),
            updated: s(st.get(r, "Оновлено")),
            reserved: 0.0,
        });
    }
    if let Some(rs) = sheet(&mut wb, "Резерви") {
        for r in &rs.rows {
            let rid = s(rs.get(r, "ID резерву"));
            if rid.is_empty() {
                continue;
            }
            out.reserves.push(Reserve {
                rid,
                item_id: s(rs.get(r, "ID товару")),
                qty: n(rs.get(r, "Кількість")),
                project: s(rs.get(r, "Проєкт")),
                doc: s(rs.get(r, "Договір / рахунок")),
                date: date(rs.get(r, "Дата резерву")),
                until: date(rs.get(r, "Діє до")),
                who: s(rs.get(r, "Хто поставив")),
                status: { let v = s(rs.get(r, "Статус")); if v.is_empty() { ST_ACTIVE.into() } else { v } },
                closed: date(rs.get(r, "Дата закриття")),
                note: s(rs.get(r, "Примітка")),
            });
        }
    }
    if let Some(ps) = sheet(&mut wb, "Проєкти") {
        for r in &ps.rows {
            let name = s(r.first().unwrap_or(&Data::Empty));
            if !name.is_empty() {
                out.projects.push(Project { name, doc: s(r.get(1).unwrap_or(&Data::Empty)), note: s(ps.get(r, "Примітка")) });
            }
        }
    }
    if let Some(cs) = sheet(&mut wb, "Категорії") {
        for (i, r) in cs.rows.iter().enumerate() {
            let name = s(r.first().unwrap_or(&Data::Empty));
            if !name.is_empty() {
                out.categories.push(Category { name, keywords: s(r.get(1).unwrap_or(&Data::Empty)), ord: i as i64 });
            }
        }
    }
    if out.categories.is_empty() {
        out.categories = crate::logic::categories::DEFAULT.iter().enumerate().map(|(i, (n, k))| Category { name: n.to_string(), keywords: k.to_string(), ord: i as i64 }).collect();
    }
    Ok(out)
}

/// Записати базу у форматі Google Таблиці
pub fn write_snapshot(path: &Path, sn: &Snapshot) -> Result<()> {
    let mut wb = Workbook::new();
    let h = Format::new().set_bold().set_background_color(0x1F4E78).set_font_color(0xFFFFFF);
    let mut held: HashMap<&str, f64> = HashMap::new();
    for r in sn.reserves.iter().filter(|r| r.holds()) {
        *held.entry(r.item_id.as_str()).or_default() += r.qty;
    }
    {
        let ws = wb.add_worksheet();
        ws.set_name("Склад")?;
        let cols = ["ID", "Найменування", "Факт, к-сть", "Ціна за од. (собів.)", "Сума (собів.)", "Резерв", "Вільно", "Оновлено", "Примітка", "Категорія", "Од.", "Артикул"];
        for (c, t) in cols.iter().enumerate() {
            ws.write_with_format(0, c as u16, *t, &h)?;
        }
        for (i, it) in sn.items.iter().enumerate() {
            let r = 1 + i as u32;
            let res = held.get(it.id.as_str()).copied().unwrap_or(0.0);
            ws.write(r, 0, &it.id)?;
            ws.write(r, 1, &it.name)?;
            ws.write(r, 2, it.qty)?;
            ws.write(r, 3, it.price)?;
            ws.write(r, 4, util::r2(it.qty * it.price))?;
            ws.write(r, 5, res)?;
            ws.write(r, 6, it.qty - res)?;
            ws.write(r, 7, &it.updated)?;
            ws.write(r, 8, &it.note)?;
            ws.write(r, 9, &it.category)?;
            ws.write(r, 10, &it.unit)?;
            ws.write(r, 11, &it.sku)?;
        }
        ws.set_column_width(1, 70)?;
    }
    {
        let ws = wb.add_worksheet();
        ws.set_name("Резерви")?;
        let cols = ["ID резерву", "ID товару", "Найменування", "Кількість", "Проєкт", "Договір / рахунок", "Дата резерву", "Діє до", "Хто поставив", "Статус", "Дата закриття", "Примітка"];
        for (c, t) in cols.iter().enumerate() {
            ws.write_with_format(0, c as u16, *t, &h)?;
        }
        let names: HashMap<&str, &str> = sn.items.iter().map(|i| (i.id.as_str(), i.name.as_str())).collect();
        for (i, r) in sn.reserves.iter().enumerate() {
            let row = 1 + i as u32;
            let vals = [r.rid.as_str(), &r.item_id, names.get(r.item_id.as_str()).copied().unwrap_or(""), "", &r.project, &r.doc, &util::fmt_date(&r.date), &util::fmt_date(&r.until), &r.who, &r.status, &util::fmt_date(&r.closed), &r.note];
            for (c, v) in vals.iter().enumerate() {
                if c != 3 {
                    ws.write(row, c as u16, *v)?;
                }
            }
            ws.write(row, 3, r.qty)?;
        }
    }
    {
        let ws = wb.add_worksheet();
        ws.set_name("Проєкти")?;
        for (c, t) in ["Проєкт", "Договір / рахунок (за замовч.)", "Примітка"].iter().enumerate() {
            ws.write_with_format(0, c as u16, *t, &h)?;
        }
        for (i, p) in sn.projects.iter().enumerate() {
            ws.write(1 + i as u32, 0, &p.name)?;
            ws.write(1 + i as u32, 1, &p.doc)?;
            ws.write(1 + i as u32, 2, &p.note)?;
        }
    }
    {
        let ws = wb.add_worksheet();
        ws.set_name("Категорії")?;
        for (c, t) in ["Категорія", "Ключові слова"].iter().enumerate() {
            ws.write_with_format(0, c as u16, *t, &h)?;
        }
        for (i, c) in sn.categories.iter().enumerate() {
            ws.write(1 + i as u32, 0, &c.name)?;
            ws.write(1 + i as u32, 1, &c.keywords)?;
        }
    }
    wb.save(path)?;
    Ok(())
}
