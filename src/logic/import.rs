//! Імпорт звіту бухгалтерії (xlsx/xls/ods): формат «назва | БО | сума», наступний рядок «| Кіл. | кількість».
//! Спершу будується попередній перегляд змін, застосовується лише після підтвердження оператора.

use crate::db::{Db, Snapshot};
use crate::model::*;
use crate::util::{self, norm, r2};
use anyhow::{bail, Context, Result};
use calamine::{open_workbook_auto, Data, Reader};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct ReportItem {
    pub name: String,
    pub sum: f64,
    pub qty: f64,
    pub price: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    New,
    Gone,
    Qty,
    Price,
    QtyPrice,
    Same,
}
impl Action {
    pub fn label(&self) -> &'static str {
        match self {
            Action::New => "Нова позиція",
            Action::Gone => "Зникла зі звіту",
            Action::Qty => "Зміна кількості",
            Action::Price => "Зміна ціни",
            Action::QtyPrice => "Зміна к-сті і ціни",
            Action::Same => "Без змін",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Line {
    pub apply: bool,
    pub action: Action,
    /// ID наявної позиції; для «Нова позиція» оператор може вписати ID старої (перейменування)
    pub id: String,
    pub name: String,
    pub was: f64,
    pub will: f64,
    pub p_was: f64,
    pub p_will: f64,
    pub reserved: f64,
    pub warn: String,
}
impl Line {
    pub fn is_warn(&self) -> bool {
        self.warn.starts_with('⚠')
    }
}

pub struct Preview {
    pub file: String,
    pub file_date: String,
    pub total: usize,
    pub lines: Vec<Line>,
}

pub struct Cols {
    pub name: usize,
    pub flag: usize,
    pub val: usize,
    pub sheet: String,
}
impl Cols {
    pub fn from_db(db: &Db) -> Cols {
        let c = |k: &str, d: &str| col_idx(&db.setting(k).unwrap_or_else(|| d.into()));
        Cols { name: c("import_col_name", "A"), flag: c("import_col_flag", "B"), val: c("import_col_val", "C"), sheet: db.setting("import_sheet").unwrap_or_default() }
    }
}
pub fn col_idx(s: &str) -> usize {
    s.trim().to_uppercase().chars().filter(|c| c.is_ascii_uppercase()).fold(0usize, |n, c| n * 26 + (c as usize - 64)).saturating_sub(1)
}

fn cell_str(d: &Data) -> String {
    match d {
        Data::String(s) => s.clone(),
        Data::Float(f) => f.to_string(),
        Data::Int(i) => i.to_string(),
        Data::Empty => String::new(),
        other => other.to_string(),
    }
}
fn cell_num(d: &Data) -> Option<f64> {
    match d {
        Data::Float(f) => Some(*f),
        Data::Int(i) => Some(*i as f64),
        Data::String(s) => util::parse_num(s),
        _ => None,
    }
}

/// Прочитати рядки потрібного аркуша
pub fn read_rows(path: &Path, sheet: &str) -> Result<Vec<Vec<Data>>> {
    let mut wb = open_workbook_auto(path).with_context(|| format!("Не вдалося відкрити {}", path.display()))?;
    let names = wb.sheet_names().to_vec();
    let name = if sheet.trim().is_empty() {
        names.first().cloned().context("У файлі немає аркушів")?
    } else {
        names.iter().find(|n| norm(n) == norm(sheet)).cloned().with_context(|| format!("У файлі немає аркуша «{sheet}»"))?
    };
    let range = wb.worksheet_range(&name)?;
    Ok(range.rows().map(|r| r.to_vec()).collect())
}

pub fn parse_report(rows: &[Vec<Data>], c: &Cols) -> Vec<ReportItem> {
    let get = |r: &Vec<Data>, i: usize| r.get(i).cloned().unwrap_or(Data::Empty);
    let mut out = vec![];
    let mut i = 0;
    while i + 1 < rows.len() {
        let (a, b) = (&rows[i], &rows[i + 1]);
        if norm(&cell_str(&get(a, c.flag))) == "бо" && norm(&cell_str(&get(b, c.flag))).trim_end_matches('.') == "кіл" {
            let name = cell_str(&get(a, c.name)).trim().to_string();
            if !name.is_empty() && !["разом", "всього"].contains(&norm(&name).as_str()) {
                let sum = cell_num(&get(a, c.val)).unwrap_or(0.0);
                let qty = cell_num(&get(b, c.val)).unwrap_or(0.0);
                out.push(ReportItem { name, sum, qty, price: if qty != 0.0 { sum / qty } else { 0.0 } });
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

/// Побудувати попередній перегляд змін
pub fn preview(s: &Snapshot, report: &[ReportItem], tol: f64) -> Vec<Line> {
    let mut res_act: HashMap<&str, f64> = HashMap::new();
    for r in s.reserves.iter().filter(|r| r.status == ST_ACTIVE) {
        *res_act.entry(r.item_id.as_str()).or_default() += r.qty;
    }
    let mut by_name: HashMap<String, Vec<&Item>> = HashMap::new();
    for it in &s.items {
        by_name.entry(norm(&it.name)).or_default().push(it);
    }
    let mut rep_count: HashMap<String, usize> = HashMap::new();
    for r in report {
        *rep_count.entry(norm(&r.name)).or_default() += 1;
    }
    let mut used: HashSet<String> = HashSet::new();
    let mut lines = vec![];
    let mut pending = vec![];
    let mk = |m: &Item, r: &ReportItem, price_changed: bool, res: f64| -> Line {
        let qch = (r.qty - m.qty).abs() > 1e-9;
        let action = match (qch, price_changed) {
            (true, true) => Action::QtyPrice,
            (true, false) => Action::Qty,
            (false, true) => Action::Price,
            _ => Action::Same,
        };
        let mut w = vec![];
        if r.qty < res {
            w.push(format!("⚠ Активний резерв {} > нова к-сть {}: після застосування закрий або зменш резерв", util::qty(res), util::qty(r.qty)));
        }
        if price_changed {
            w.push(format!("Ціна за од. змінилась: {} → {}", util::money(m.price), util::money(r.price)));
        }
        Line { apply: true, action, id: m.id.clone(), name: m.name.clone(), was: m.qty, will: r.qty, p_was: m.price, p_will: r.price, reserved: res, warn: w.join("; ") }
    };
    // 1) точні збіги назва + ціна
    for r in report {
        let t = tol.max(r.price.abs() * 0.0005);
        let cand = by_name.get(&norm(&r.name)).and_then(|v| v.iter().find(|m| !used.contains(&m.id) && (m.price - r.price).abs() <= t).copied());
        match cand {
            Some(m) => {
                used.insert(m.id.clone());
                lines.push(mk(m, r, false, *res_act.get(m.id.as_str()).unwrap_or(&0.0)));
            }
            None => pending.push(r),
        }
    }
    // 2) та сама назва, одна партія — ціна змінилась; інакше нова позиція
    for r in pending {
        let key = norm(&r.name);
        let c: Vec<&Item> = by_name.get(&key).map(|v| v.iter().filter(|m| !used.contains(&m.id)).copied().collect()).unwrap_or_default();
        if c.len() == 1 && rep_count.get(&key) == Some(&1) {
            used.insert(c[0].id.clone());
            lines.push(mk(c[0], r, true, *res_act.get(c[0].id.as_str()).unwrap_or(&0.0)));
            continue;
        }
        let same: Vec<String> = by_name.get(&key).map(|v| v.iter().map(|m| format!("{} ({})", m.id, util::money(m.price))).collect()).unwrap_or_default();
        lines.push(Line {
            apply: true, action: Action::New, id: String::new(), name: r.name.clone(), was: 0.0, will: r.qty, p_was: 0.0, p_will: r.price, reserved: 0.0,
            warn: format!("{}Якщо це перейменована стара позиція — впиши її ID", if same.is_empty() { String::new() } else { format!("Є така ж назва з іншою ціною: {}. ", same.join(", ")) }),
        });
    }
    // 3) зниклі
    for m in s.items.iter().filter(|m| !used.contains(&m.id) && m.qty != 0.0) {
        let res = *res_act.get(m.id.as_str()).unwrap_or(&0.0);
        lines.push(Line {
            apply: false, action: Action::Gone, id: m.id.clone(), name: m.name.clone(), was: m.qty, will: 0.0, p_was: m.price, p_will: m.price, reserved: res,
            warn: if res > 0.0 { format!("⚠ Активний резерв {}. Немає у звіті — залишиться як є. Якщо позицію перейменовано — впиши цей ID у рядок «Нова позиція»", util::qty(res)) } else { "Немає у звіті — залишиться як є. Постав галочку, щоб обнулити".into() },
        });
    }
    let rank = |a: Action| match a { Action::New => 1, Action::Gone => 2, Action::QtyPrice => 3, Action::Qty => 4, Action::Price => 5, Action::Same => 9 };
    lines.sort_by_key(|l| (if l.is_warn() { 0 } else { 10 }) + rank(l.action));
    lines
}

pub struct Applied {
    pub changed: usize,
    pub new: usize,
    pub renamed: usize,
    pub closed_wait: usize,
    pub errors: Vec<String>,
}

/// Застосувати відмічені рядки. file_date — дата звіту (ISO): відвантажені до неї резерви закриваються.
pub fn apply(db: &mut Db, lines: &[Line], file_name: &str, file_date: &str) -> Result<Applied> {
    let s = db.snapshot()?;
    let label = format!("Звіт «{}» {}", file_name, util::fmt_date(&util::today()));
    let mapped: HashSet<String> = lines.iter().filter(|l| l.apply && l.action == Action::New && !l.id.trim().is_empty()).map(|l| l.id.trim().to_string()).collect();
    let mut next = crate::logic::next_item_id(&s);
    let cats = s.categories.clone();
    db.tx(|db| {
        let mut a = Applied { changed: 0, new: 0, renamed: 0, closed_wait: 0, errors: vec![] };
        for l in lines.iter().filter(|l| l.apply) {
            match l.action {
                Action::New => {
                    let id = l.id.trim();
                    if !id.is_empty() {
                        let Some(old) = s.item(id) else {
                            a.errors.push(format!("ID {} не знайдено — «{}» пропущено", id, l.name));
                            continue;
                        };
                        let mut it = old.clone();
                        db.log("Імпорт: перейменування", id, &format!("{} → {}", it.name, l.name), id)?;
                        it.name = l.name.clone();
                        it.qty = l.will;
                        it.price = l.p_will;
                        it.updated = label.clone();
                        db.upsert_item(&it)?;
                        a.renamed += 1;
                    } else {
                        let it = Item { id: next.clone(), name: l.name.clone(), qty: l.will, price: l.p_will, category: super::categories::auto(&cats, &l.name), updated: label.clone(), ..Default::default() };
                        db.upsert_item(&it)?;
                        db.log("Імпорт: нова позиція", &it.id, &format!("{} · {} × {}", it.name, util::qty(it.qty), util::money(it.price)), &it.id)?;
                        next = util::next_id("T", [next.as_str()].into_iter());
                        a.new += 1;
                    }
                    a.changed += 1;
                }
                Action::Gone => {
                    if mapped.contains(&l.id) {
                        continue;
                    }
                    if let Some(m) = s.item(&l.id) {
                        let mut it = m.clone();
                        db.log("Імпорт: зникла зі звіту", &it.id, &format!("було {} → 0 · {}", util::qty(it.qty), file_name), &it.id)?;
                        it.qty = 0.0;
                        it.updated = label.clone();
                        db.upsert_item(&it)?;
                        a.changed += 1;
                    }
                }
                act => {
                    if let Some(m) = s.item(&l.id) {
                        let mut it = m.clone();
                        if act != Action::Same {
                            db.log(&format!("Імпорт: {}", act.label().to_lowercase()), &it.id, &format!("було {} → стало {} · {}", util::qty(it.qty), util::qty(l.will), file_name), &it.id)?;
                            it.qty = l.will;
                            it.price = l.p_will;
                            a.changed += 1;
                        }
                        it.updated = label.clone();
                        db.upsert_item(&it)?;
                    }
                }
            }
        }
        // відвантажені до дати звіту резерви тепер враховані бухгалтерією
        for r in s.reserves.iter().filter(|r| r.status == ST_WAIT && !r.closed.is_empty() && r.closed.as_str() <= file_date) {
            let mut r = r.clone();
            r.status = ST_DONE.into();
            db.upsert_reserve(&r)?;
            a.closed_wait += 1;
        }
        db.log("Імпорт: застосовано", "", &format!("{} · змінено {} · нових {} · перейменовано {} · закрито відвантажених {}", file_name, a.changed, a.new, a.renamed, a.closed_wait), "")?;
        Ok(a)
    })
}

/// Повний цикл читання: файл → попередній перегляд
pub fn load_preview(db: &Db, path: &Path) -> Result<Preview> {
    let c = Cols::from_db(db);
    let rows = read_rows(path, &c.sheet)?;
    let rep = parse_report(&rows, &c);
    if rep.is_empty() {
        bail!("У файлі не знайдено позицій. Формат: назва | БО | сума, наступний рядок | Кіл. | кількість (колонки A–C).");
    }
    let s = db.snapshot()?;
    let file_date = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| util::today());
    let tol = db.setting_f("import_tol", 0.01);
    let mut lines = preview(&s, &rep, tol);
    // за налаштуванням: позиції, яких немає у звіті, одразу позначити до обнулення
    if db.setting("import_zero_missing").as_deref() == Some("1") {
        for l in lines.iter_mut().filter(|l| l.action == Action::Gone && l.reserved == 0.0) {
            l.apply = true;
            l.warn = "Немає у звіті — буде обнулено (так у Налаштуваннях)".into();
        }
    }
    Ok(Preview { file: path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(), file_date, total: rep.len(), lines })
}

/// Сумарна статистика перегляду
pub fn stats(lines: &[Line]) -> (usize, usize, usize, usize) {
    let c = |a: Action| lines.iter().filter(|l| l.action == a).count();
    (lines.len() - c(Action::Same), c(Action::New), c(Action::Gone), lines.iter().filter(|l| l.is_warn()).count())
}

#[allow(dead_code)]
fn _unused(_: f64) -> f64 {
    r2(0.0)
}
