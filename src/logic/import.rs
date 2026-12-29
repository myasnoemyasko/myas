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
    /// позначка резерву зі звіту: (проєкт, к-сть, договір)
    pub reserve: Option<(String, f64, String)>,
    /// що не так із цим рядком у самому звіті
    pub warn: String,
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
    pub reserve: Option<(String, f64, String)>,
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
    /// звіт — повний залишок складу: позиції, яких у ньому немає, обнулити
    pub full: bool,
    /// разом з обнуленням списати активні резерви на ці позиції
    pub drop_reserves: bool,
    /// привести активні резерви у відповідність до колонок E–F звіту
    pub sync_reserves: bool,
    /// як прочитано звіт (порожньо для короткого формату)
    pub note: String,
}
impl Preview {
    /// Скільки резервів указано у звіті
    pub fn report_reserves(&self) -> usize {
        self.lines.iter().filter(|l| l.reserve.is_some()).count()
    }
    /// Увімкнути / вимкнути «повний залишок»: позначає всі зниклі позиції до обнулення
    pub fn set_full(&mut self, on: bool) {
        self.full = on;
        if !on {
            self.drop_reserves = false;
        }
        for l in self.lines.iter_mut().filter(|l| l.action == Action::Gone) {
            l.apply = on;
            l.warn = gone_warn(l.reserved, on);
        }
    }
}

fn gone_warn(res: f64, zero: bool) -> String {
    match (res > 0.0, zero) {
        (true, true) => format!("⚠ Буде обнулено, хоча є активний резерв {}", util::qty(res)),
        (true, false) => format!("⚠ Активний резерв {}. Немає у звіті — залишиться як є. Якщо позицію перейменовано — впиши цей ID у рядок «Нова позиція»", util::qty(res)),
        (false, true) => "Немає у звіті — буде обнулено".into(),
        (false, false) => "Немає у звіті — залишиться як є. Постав галочку, щоб обнулити".into(),
    }
}

/// Службовий рядок звіту (рахунок, підсумок, шапка), а не товар
pub fn is_service_row(name: &str) -> bool {
    let n = norm(name);
    let n = n.trim_end_matches([':', '.']);
    ["разом", "всього", "усього", "рахунок", "номенклатура"].contains(&n) || (n.len() <= 5 && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '/'))
}

/// «школа 2 шт» → (школа, 2); «ферма» → (ферма, вся кількість); «вільне» → немає резерву
pub fn parse_reserve(mark: &str, doc: &str, qty: f64) -> Option<(String, f64, String)> {
    let mark = mark.split_whitespace().collect::<Vec<_>>().join(" ");
    let low = norm(&mark);
    if qty <= 0.0 || low.is_empty() || low.starts_with("вільн") || util::parse_num(&mark).is_some() {
        return None;
    }
    let (mut name, mut q) = (mark.clone(), qty);
    let head = ["шт.", "шт"].iter().find_map(|u| low.ends_with(u).then(|| mark.chars().take(mark.chars().count() - u.chars().count()).collect::<String>()));
    if let Some(h) = head {
        let h = h.trim_end();
        let cut = h.rfind(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.')).map(|i| i + h[i..].chars().next().unwrap().len_utf8()).unwrap_or(0);
        if let Some(n) = util::parse_num(&h[cut..]).filter(|n| *n > 0.0) {
            q = n;
            name = h[..cut].trim_end_matches([' ', '-', '–', '—', ',', ':', '(']).to_string();
        }
    }
    if name.is_empty() {
        return None;
    }
    Some((name, q, doc.trim().to_string()))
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

/// Рядок партії (накладної) під товаром, а не сам товар:
/// «Надходження товарів і послуг 0000-000001 від 01.02.2025 10:00:00» або «<...>» (партію не вказано)
pub fn is_batch_row(name: &str) -> bool {
    let n = name.trim();
    if n == "<...>" || n == "<…>" {
        return true;
    }
    let Some((head, tail)) = n.rsplit_once(" від ") else { return false };
    let date = tail.split_whitespace().next().unwrap_or("");
    let p: Vec<&str> = date.split('.').collect();
    let digits = |s: &str, n: usize| s.len() == n && s.chars().all(|c| c.is_ascii_digit());
    p.len() == 3 && digits(p[0], 2) && digits(p[1], 2) && digits(p[2], 4) && head.chars().any(|c| c.is_ascii_digit())
}

/// Колонки повної оборотно-сальдової відомості: (дебет, кредит) сальдо на кінець періоду.
/// None — у файлі лише одне сальдо, тоді діють колонки з налаштувань.
fn closing_cols(rows: &[Vec<Data>]) -> Option<(usize, usize)> {
    let head = &rows[..rows.len().min(20)];
    for (i, r) in head.iter().enumerate() {
        let txt: Vec<String> = r.iter().map(|c| norm(&cell_str(c))).collect();
        let Some(end) = txt.iter().position(|t| t.starts_with("сальдо на кінець")) else { continue };
        if !txt.iter().any(|t| t.starts_with("сальдо на початок") || t.starts_with("обороти")) {
            return None;
        }
        let credit = head.get(i + 1).and_then(|n| n.iter().enumerate().skip(end + 1).find(|(_, c)| norm(&cell_str(c)) == "кредит").map(|(k, _)| k)).unwrap_or(end + 1);
        return Some((end, credit));
    }
    None
}

pub fn parse_report(rows: &[Vec<Data>], c: &Cols) -> Vec<ReportItem> {
    parse_full(rows, c).0
}

/// Товари звіту й пояснення, як його прочитано (для повної відомості)
pub fn parse_full(rows: &[Vec<Data>], c: &Cols) -> (Vec<ReportItem>, String) {
    let get = |r: &Vec<Data>, i: usize| r.get(i).cloned().unwrap_or(Data::Empty);
    let closing = closing_cols(rows);
    let val = |r: &Vec<Data>| match closing {
        Some((d, k)) => cell_num(&get(r, d)).unwrap_or(0.0) - cell_num(&get(r, k)).unwrap_or(0.0),
        None => cell_num(&get(r, c.val)).unwrap_or(0.0),
    };
    // позначки резерву пишуть поруч із залишком; у повній відомості — праворуч від останньої колонки
    let mark = closing.map(|(_, k)| k + 1).unwrap_or(c.val + 2);
    let mut out: Vec<ReportItem> = vec![];
    let mut parts: Vec<Vec<(f64, f64)>> = vec![];
    let mut total = None;
    let mut open = false; // попередній рядок — товар, до якого належать партії
    let mut i = 0;
    while i + 1 < rows.len() {
        let (a, b) = (&rows[i], &rows[i + 1]);
        if norm(&cell_str(&get(a, c.flag))) != "бо" || norm(&cell_str(&get(b, c.flag))).trim_end_matches('.') != "кіл" {
            i += 1;
            continue;
        }
        i += 2;
        let name = cell_str(&get(a, c.name)).trim().to_string();
        let (sum, qty) = (val(a), val(b));
        if is_batch_row(&name) {
            if open {
                parts.last_mut().unwrap().push((sum, qty));
            }
            continue;
        }
        open = !name.is_empty() && !is_service_row(&name);
        if norm(&name).starts_with("разом") {
            total = Some(sum);
        }
        if open {
            let price = if qty != 0.0 { sum / qty } else { 0.0 };
            out.push(ReportItem { name, sum, qty, price, reserve: parse_reserve(&cell_str(&get(b, mark)), &cell_str(&get(b, mark + 1)), qty), warn: String::new() });
            parts.push(vec![]);
        }
    }
    for (r, p) in out.iter_mut().zip(&parts) {
        // кількість списали, а суму ні (партію не вказано): ціна «сума / к-сть» була б хибною — беремо з партій
        let lost: f64 = p.iter().filter(|x| x.1 < 0.0 && x.0.abs() < 0.005).map(|x| -x.1).sum();
        if lost > 0.0 {
            let good = p.iter().filter(|x| x.0 > 0.0 && x.1 > 0.0).fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1));
            if good.1 > 0.0 {
                r.price = good.0 / good.1;
            }
            r.warn = format!("⚠ У звіті списано {} без суми — уточни в бухгалтерії; ціну взято з накладних", util::qty(lost));
        }
        if r.qty < 0.0 {
            r.warn = format!("⚠ У звіті від'ємний залишок {} — уточни в бухгалтерії", util::qty(r.qty));
        }
    }
    let note = if closing.is_some() {
        let sum: f64 = out.iter().map(|r| r.sum).sum();
        let left = out.iter().filter(|r| r.qty != 0.0 || r.sum.abs() >= 0.005).count();
        let check = match total {
            Some(t) if (t - sum).abs() < 1.0 => format!("сума {} збігається з «Разом»", util::money(sum)),
            Some(t) => format!("⚠ сума {} не збігається з «Разом» {}", util::money(sum), util::money(t)),
            None => format!("сума {}", util::money(sum)),
        };
        format!("Повна оборотна відомість: взято сальдо на кінець періоду, накладні пропущено. Товарів {}, із залишком {left}; {check}.", out.len())
    } else {
        String::new()
    };
    (out, note)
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
        if !r.warn.is_empty() {
            w.push(r.warn.clone());
        }
        if r.qty < res {
            w.push(format!("⚠ Активний резерв {} > нова к-сть {}: після застосування закрий або зменш резерв", util::qty(res), util::qty(r.qty)));
        }
        if price_changed {
            w.push(format!("Ціна за од. змінилась: {} → {}", util::money(m.price), util::money(r.price)));
        }
        Line { apply: r.qty >= 0.0, action, id: m.id.clone(), name: m.name.clone(), was: m.qty, will: r.qty, p_was: m.price, p_will: r.price, reserved: res, warn: w.join("; "), reserve: r.reserve.clone() }
    };
    // 1) точні збіги назва + ціна
    for r in report.iter().filter(|r| r.qty != 0.0) {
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
            apply: r.qty >= 0.0, action: Action::New, id: String::new(), name: r.name.clone(), was: 0.0, will: r.qty, p_was: 0.0, p_will: r.price, reserved: 0.0, reserve: r.reserve.clone(),
            warn: format!("{}{}Якщо це перейменована стара позиція — впиши її ID", if r.warn.is_empty() { String::new() } else { format!("{}. ", r.warn) }, if same.is_empty() { String::new() } else { format!("Є така ж назва з іншою ціною: {}. ", same.join(", ")) }),
        });
    }
    // у звіті кількість порожня: ціни немає, тож звіряємо лише за назвою і ціну не чіпаємо
    for r in report.iter().filter(|r| r.qty == 0.0) {
        let Some(m) = by_name.get(&norm(&r.name)).and_then(|v| v.iter().find(|m| !used.contains(&m.id)).copied()) else { continue };
        used.insert(m.id.clone());
        let mut l = mk(m, &ReportItem { price: m.price, ..r.clone() }, false, *res_act.get(m.id.as_str()).unwrap_or(&0.0));
        if r.sum != 0.0 {
            l.apply = false;
            l.warn = format!("⚠ У звіті є сума {}, але немає кількості — перевір у бухгалтерії", util::money(r.sum));
        }
        lines.push(l);
    }
    // 3) зниклі
    for m in s.items.iter().filter(|m| !used.contains(&m.id) && m.qty != 0.0) {
        let res = *res_act.get(m.id.as_str()).unwrap_or(&0.0);
        lines.push(Line {
            apply: false, action: Action::Gone, id: m.id.clone(), name: m.name.clone(), was: m.qty, will: 0.0, p_was: m.price, p_will: m.price, reserved: res, reserve: None,
            warn: gone_warn(res, false),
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
    pub res_new: usize,
    pub res_off: usize,
    pub errors: Vec<String>,
}

/// Застосувати відмічені рядки. file_date — дата звіту (ISO): відвантажені до неї резерви закриваються.
pub fn apply(db: &mut Db, pv: &Preview) -> Result<Applied> {
    let (lines, file_name, file_date) = (&pv.lines[..], pv.file.as_str(), pv.file_date.as_str());
    let s = db.snapshot()?;
    let label = format!("Звіт «{}» {}", file_name, util::fmt_date(&util::today()));
    let mapped: HashSet<String> = lines.iter().filter(|l| l.apply && l.action == Action::New && !l.id.trim().is_empty()).map(|l| l.id.trim().to_string()).collect();
    let mut next = crate::logic::next_item_id(&s);
    let cats = s.categories.clone();
    db.tx(|db| {
        let mut a = Applied { changed: 0, new: 0, renamed: 0, closed_wait: 0, res_new: 0, res_off: 0, errors: vec![] };
        // резерви зі звіту: (код товару, проєкт, к-сть, договір)
        let mut wanted: Vec<(String, String, f64, String)> = vec![];
        let mut zeroed: HashSet<String> = HashSet::new();
        for l in lines.iter().filter(|l| l.apply) {
            if let Some((p, q, d)) = &l.reserve {
                let id = match l.action {
                    Action::New if l.id.trim().is_empty() => next.clone(),
                    _ => l.id.trim().to_string(),
                };
                wanted.push((id, p.clone(), *q, d.clone()));
            }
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
                        zeroed.insert(it.id.clone());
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
        // резерви за звітом / резерви на позиції, яких уже немає
        let today = util::today();
        let mut kept: HashSet<String> = HashSet::new();
        if pv.sync_reserves {
            let mut rid = crate::logic::next_reserve_id(&s);
            for (item, proj, q, doc) in &wanted {
                let known = s.projects.iter().find(|p| norm(&p.name) == norm(proj));
                let name = known.map(|p| p.name.clone()).unwrap_or_else(|| proj.clone());
                let doc = if doc.is_empty() { known.map(|p| p.doc.clone()).unwrap_or_default() } else { doc.clone() };
                db.ensure_project(&name, &doc)?;
                let old = s.reserves.iter().find(|r| r.status == ST_ACTIVE && &r.item_id == item && norm(&r.project) == norm(&name) && !kept.contains(&r.rid));
                let r = match old {
                    Some(r) => Reserve { qty: *q, doc: if doc.is_empty() { r.doc.clone() } else { doc }, ..r.clone() },
                    None => {
                        let cur = rid.clone();
                        rid = util::next_id("R", [cur.as_str()].into_iter());
                        a.res_new += 1;
                        Reserve { rid: cur, item_id: item.clone(), qty: *q, project: name, doc, date: today.clone(), until: String::new(), who: util::user_name(), status: ST_ACTIVE.into(), closed: String::new(), note: "за звітом бухгалтерії".into() }
                    }
                };
                kept.insert(r.rid.clone());
                if old.map_or(true, |o| (o.qty - r.qty).abs() > 1e-9 || o.doc != r.doc) {
                    db.upsert_reserve(&r)?;
                    db.log("Резерв за звітом", &r.rid, &format!("{} · {} · {} · {}", r.item_id, util::qty(r.qty), r.project, r.doc), &r.item_id)?;
                }
            }
        }
        for r in s.reserves.iter().filter(|r| r.status == ST_ACTIVE && !kept.contains(&r.rid)) {
            let why = if pv.sync_reserves { "списано: немає в актуальних резервах звіту" } else if pv.drop_reserves && zeroed.contains(&r.item_id) { "списано: немає у звіті" } else { continue };
            let mut r = r.clone();
            r.status = ST_DONE.into();
            r.closed = today.clone();
            r.note = if r.note.is_empty() { why.into() } else { format!("{} · {why}", r.note) };
            db.upsert_reserve(&r)?;
            db.log("Резерв списано за звітом", &r.rid, &format!("{} · {} · {}", r.item_id, util::qty(r.qty), r.project), &r.item_id)?;
            a.res_off += 1;
        }
        db.log("Імпорт: застосовано", "", &format!("{} · змінено {} · нових {} · перейменовано {} · закрито відвантажених {}", file_name, a.changed, a.new, a.renamed, a.closed_wait), "")?;
        Ok(a)
    })
}

/// Повний цикл читання: файл → попередній перегляд
pub fn load_preview(db: &Db, path: &Path) -> Result<Preview> {
    let c = Cols::from_db(db);
    let rows = read_rows(path, &c.sheet)?;
    let (rep, note) = parse_full(&rows, &c);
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
    Ok(Preview { file: path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(), file_date, total: rep.len(), lines, full: false, drop_reserves: false, sync_reserves: false, note })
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
