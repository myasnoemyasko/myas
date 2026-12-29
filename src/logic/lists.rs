//! Списки для бухгалтерії (видаткова): розрахунок рядків, файл xlsx, позначка «відвантажено».

use crate::db::Db;
use crate::model::*;
use crate::util::{self, r2};
use anyhow::{bail, Result};
use rust_xlsxwriter::{Format, FormatAlign, FormatBorder, Workbook};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct ListIn {
    pub id: String,
    /// резерв, з якого брати (порожньо — вільний залишок)
    pub rid: String,
    pub qty: f64,
    /// ціна з націнкою за одиницю (для підбору на суму); None — рахується з націнки списку
    pub pm: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct ListReq {
    pub project: String,
    pub markup: f64,
    pub title: String,
    pub lines: Vec<ListIn>,
    pub target: Option<f64>,
    pub ship: bool,
    pub prefix: String,
    /// послуга (напр. монтажні роботи): назва і сума без ПДВ; зі складу не списується
    pub service: Option<(String, f64)>,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub qty: f64,
    pub base: f64,
    pub sb: f64,
    pub markup: f64,
    pub pm: f64,
    pub sm: f64,
    pub vat: f64,
    pub t: f64,
    pub pv: f64,
    pub stock: f64,
    pub src: String,
    pub service: bool,
}

pub struct Built {
    pub rows: Vec<Row>,
    pub total: f64,
    pub warns: Vec<String>,
    /// (rid, взято) і вільний залишок по товарах — для відвантаження
    pub take_res: Vec<(String, String, f64)>,
    pub take_free: Vec<(String, f64)>,
}

pub fn build(db: &Db, req: &ListReq) -> Result<Built> {
    let s = db.snapshot()?;
    let vat = db.setting_f("vat", 20.0) / 100.0;
    let res: HashMap<&str, &Reserve> = s.reserves.iter().map(|r| (r.rid.as_str(), r)).collect();
    // об'єднання по товару
    let mut order: Vec<String> = vec![];
    let mut by: HashMap<String, (Vec<(String, f64)>, f64, Option<f64>)> = HashMap::new();
    for l in req.lines.iter().filter(|l| l.qty > 0.0) {
        if s.item(&l.id).is_none() {
            continue;
        }
        let e = by.entry(l.id.clone()).or_insert_with(|| {
            order.push(l.id.clone());
            (vec![], 0.0, l.pm)
        });
        match res.get(l.rid.as_str()) {
            Some(r) if !l.rid.is_empty() => {
                let take = l.qty.min(r.qty);
                e.0.push((l.rid.clone(), take));
                if l.qty > take {
                    e.1 += l.qty - take;
                }
            }
            _ => e.1 += l.qty,
        }
    }
    if order.is_empty() && req.service.is_none() {
        bail!("Список порожній");
    }
    let mut b = Built { rows: vec![], total: 0.0, warns: vec![], take_res: vec![], take_free: vec![] };
    for id in &order {
        let it = s.item(id).unwrap();
        let (fr, free_take, pmo) = &by[id];
        let q: f64 = fr.iter().map(|x| x.1).sum::<f64>() + free_take;
        let mut src: Vec<String> = fr
            .iter()
            .map(|(rid, take)| {
                let r = res[rid.as_str()];
                format!("Резерв {}{} — {} шт", r.project, if r.doc.is_empty() { String::new() } else { format!(" ({})", r.doc) }, util::qty(*take))
            })
            .collect();
        if *free_take > 0.0 {
            let warn = *free_take > it.free() + 1e-9;
            src.push(format!("Вільний залишок — {} шт{}", util::qty(*free_take), if warn { format!(" ⚠ вільно лише {}", util::qty(it.free())) } else { String::new() }));
            if warn {
                b.warns.push(format!("{}: вільно лише {}, взято {}", it.name, util::qty(it.free()), util::qty(*free_take)));
            }
        }
        let base = r2(it.price);
        let pm = pmo.unwrap_or_else(|| r2(base * (1.0 + req.markup / 100.0)));
        let sm = r2(pm * q);
        let v = r2(sm * vat);
        let t = r2(sm + v);
        b.total += t;
        b.rows.push(Row { name: it.name.clone(), qty: q, base, sb: r2(base * q), markup: if base > 0.0 { pm / base - 1.0 } else { 0.0 }, pm, sm, vat: v, t, pv: r2(t / q), stock: it.qty, src: src.join(" + "), service: false });
        for (rid, take) in fr {
            b.take_res.push((rid.clone(), id.clone(), *take));
        }
        if *free_take > 0.0 {
            b.take_free.push((id.clone(), *free_take));
        }
    }
    if let Some((name, net)) = &req.service {
        let sm = r2(*net);
        let v = r2(sm * vat);
        let t = r2(sm + v);
        b.total += t;
        b.rows.push(Row { name: name.clone(), qty: 1.0, base: sm, sb: sm, markup: 0.0, pm: sm, sm, vat: v, t, pv: t, stock: 0.0, src: "Послуга, зі складу не списується".into(), service: true });
    }
    b.total = r2(b.total);
    Ok(b)
}

/// Рядки списку з результату підбору: кількість розкладається по всіх резервах проєкту на цей товар, решта — вільний залишок
pub fn from_pick(s: &crate::db::Snapshot, o: &crate::logic::pick::Outcome, project: &str) -> Vec<ListIn> {
    let mut out = vec![];
    for l in o.lines.iter().filter(|l| !l.service) {
        let mut left = l.qty;
        if !l.rid.is_empty() {
            for r in s.reserves.iter().filter(|r| r.item_id == l.id && r.project == project && r.status == ST_ACTIVE) {
                if left <= 1e-9 {
                    break;
                }
                let take = left.min(r.qty);
                out.push(ListIn { id: l.id.clone(), rid: r.rid.clone(), qty: take, pm: Some(l.pm) });
                left = r2(left - take);
            }
        }
        if left > 1e-9 {
            out.push(ListIn { id: l.id.clone(), rid: String::new(), qty: left, pm: Some(l.pm) });
        }
    }
    out
}

/// Записати xlsx у форматі списків бухгалтерії
pub fn write_xlsx(path: &Path, title: &str, b: &Built, vat_pct: f64, target: Option<f64>) -> Result<()> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Список")?;
    let bold = Format::new().set_bold();
    let hdr = Format::new().set_bold().set_text_wrap().set_align(FormatAlign::Center).set_align(FormatAlign::VerticalCenter).set_background_color(0xD9E1F2).set_border(FormatBorder::Thin);
    let cell = Format::new().set_border(FormatBorder::Thin);
    let wrap = Format::new().set_border(FormatBorder::Thin).set_text_wrap();
    let money = Format::new().set_border(FormatBorder::Thin).set_num_format("#,##0.00");
    let pct = Format::new().set_border(FormatBorder::Thin).set_num_format("0.00%");
    let tot = Format::new().set_bold().set_border(FormatBorder::Thin).set_num_format("#,##0.00").set_background_color(0xF2F2F2);
    let totl = Format::new().set_bold().set_border(FormatBorder::Thin).set_background_color(0xF2F2F2);
    ws.merge_range(0, 0, 0, 12, title, &Format::new().set_bold().set_font_size(12))?;
    let heads = ["№", "Найменування товару", "Кількість", "Ціна без ПДВ\nта націнки", "Сума без ПДВ\nта націнки", "Націнка", "Ціна без ПДВ\n+ націнка", "Сума без ПДВ\n+ націнка", &format!("ПДВ {}%", vat_pct), "Сума з ПДВ\n+ націнка", "Ціна з ПДВ\n+ націнка", "Залишок\nна складі", "Звідки брати"];
    for (c, h) in heads.iter().enumerate() {
        ws.write_with_format(1, c as u16, *h, &hdr)?;
    }
    ws.set_row_height(1, 32)?;
    let (mut tq, mut tb, mut tm, mut tv, mut tt) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (i, r) in b.rows.iter().enumerate() {
        let row = 2 + i as u32;
        ws.write_with_format(row, 0, (i + 1) as f64, &cell)?;
        ws.write_with_format(row, 1, &r.name, &wrap)?;
        ws.write_with_format(row, 2, r.qty, &cell)?;
        ws.write_with_format(row, 3, r.base, &money)?;
        ws.write_with_format(row, 4, r.sb, &money)?;
        ws.write_with_format(row, 5, r.markup, &pct)?;
        ws.write_with_format(row, 6, r.pm, &money)?;
        ws.write_with_format(row, 7, r.sm, &money)?;
        ws.write_with_format(row, 8, r.vat, &money)?;
        ws.write_with_format(row, 9, r.t, &money)?;
        ws.write_with_format(row, 10, r.pv, &money)?;
        if r.service {
            ws.write_with_format(row, 11, "", &cell)?;
        } else {
            ws.write_with_format(row, 11, r.stock, &cell)?;
        }
        ws.write_with_format(row, 12, &r.src, &wrap)?;
        tq += r.qty;
        tb += r.sb;
        tm += r.sm;
        tv += r.vat;
        tt += r.t;
    }
    let tr = 2 + b.rows.len() as u32;
    ws.write_with_format(tr, 0, "", &totl)?;
    ws.write_with_format(tr, 1, "Разом", &totl)?;
    ws.write_with_format(tr, 2, tq, &tot)?;
    ws.write_with_format(tr, 3, "", &totl)?;
    ws.write_with_format(tr, 4, r2(tb), &tot)?;
    for c in [5u16, 6, 10, 11, 12] {
        ws.write_with_format(tr, c, "", &totl)?;
    }
    ws.write_with_format(tr, 7, r2(tm), &tot)?;
    ws.write_with_format(tr, 8, r2(tv), &tot)?;
    ws.write_with_format(tr, 9, r2(tt), &tot)?;
    if let Some(t) = target {
        ws.write_with_format(tr + 1, 1, "Цільова сума з ПДВ", &bold)?;
        ws.write_with_format(tr + 1, 9, t, &Format::new().set_bold().set_num_format("#,##0.00"))?;
        ws.write_with_format(tr + 2, 1, "Різниця", &bold)?;
        let d = r2(t - r2(tt));
        ws.write_with_format(tr + 2, 9, d, &Format::new().set_bold().set_num_format("#,##0.00").set_background_color(if d.abs() < 0.005 { 0xE2EFDA } else { 0xFDE2D6 }))?;
    }
    for (c, w) in [5.0, 55.0, 10.0, 13.0, 14.0, 9.0, 13.0, 14.0, 13.0, 15.0, 13.0, 10.0, 38.0].iter().enumerate() {
        ws.set_column_width(c as u16, *w)?;
    }
    ws.set_freeze_panes(2, 0)?;
    ws.set_landscape();
    ws.set_paper_size(9);
    ws.set_print_fit_to_pages(1, 0);
    wb.save(path)?;
    Ok(())
}

/// Сформувати список: файл xlsx у папці списків (підпапка проєкту) + за потреби відвантаження. Повертає шлях.
pub fn make(db: &mut Db, req: &ListReq) -> Result<(PathBuf, Built)> {
    let b = build(db, req)?;
    let vat_pct = db.setting_f("vat", 20.0);
    let root = db.setting("lists_folder").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| db.path.parent().unwrap_or(Path::new(".")).join("Списки для бухгалтерії"));
    let proj = if req.project.is_empty() { "вільний залишок".to_string() } else { req.project.clone() };
    let dir = root.join(sanitize(&proj));
    std::fs::create_dir_all(&dir)?;
    let stem = format!("{} {} {}", if req.prefix.is_empty() { "Список" } else { &req.prefix }, sanitize(&proj), chrono::Local::now().format("%d.%m.%Y %H-%M"));
    // два списки за одну хвилину не перезаписують один одного
    let mut path = dir.join(format!("{stem}.xlsx"));
    let mut k = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({k}).xlsx"));
        k += 1;
    }
    write_xlsx(&path, &req.title, &b, vat_pct, req.target)?;
    let s = db.snapshot()?;
    let today = util::today();
    let fname = path.file_name().unwrap().to_string_lossy().to_string();
    let markup = req.markup;
    let total = b.total;
    let ship = req.ship;
    let project = req.project.clone();
    let target = req.target;
    let (take_res, take_free) = (b.take_res.clone(), b.take_free.clone());
    let full = path.to_string_lossy().to_string();
    db.tx(|db| {
        let mut undo = Undo::default();
        if ship {
            let mut next = crate::logic::next_reserve_id(&s);
            let mut bump = || {
                let cur = next.clone();
                next = util::next_id("R", [cur.as_str()].into_iter());
                cur
            };
            for (rid, item, take) in &take_res {
                let Some(r) = s.reserves.iter().find(|r| &r.rid == rid) else { continue };
                undo.before.push(r.clone());
                if *take >= r.qty - 1e-9 {
                    let mut r2_ = r.clone();
                    r2_.status = ST_WAIT.into();
                    r2_.closed = today.clone();
                    db.upsert_reserve(&r2_)?;
                } else {
                    let mut left = r.clone();
                    left.qty = r2(r.qty - take);
                    db.upsert_reserve(&left)?;
                    let nrid = bump();
                    undo.created.push(nrid.clone());
                    db.upsert_reserve(&Reserve { rid: nrid, item_id: item.clone(), qty: *take, project: r.project.clone(), doc: r.doc.clone(), date: today.clone(), until: String::new(), who: util::user_name(), status: ST_WAIT.into(), closed: today.clone(), note: format!("Частина резерву {} · {}", rid, fname) })?;
                }
                db.log(ST_WAIT, rid, &format!("{} · {} · {} · {}", item, util::qty(*take), r.project, fname), item)?;
            }
            for (item, q) in &take_free {
                let rid = bump();
                undo.created.push(rid.clone());
                db.upsert_reserve(&Reserve { rid: rid.clone(), item_id: item.clone(), qty: *q, project: project.clone(), doc: String::new(), date: today.clone(), until: String::new(), who: util::user_name(), status: ST_WAIT.into(), closed: today.clone(), note: format!("З вільного залишку · {}", fname) })?;
                db.log(ST_WAIT, &rid, &format!("{} · {} з вільного · {}", item, util::qty(*q), fname), item)?;
            }
        }
        db.add_doc(&fname, &full, &project, total, ship, &undo)?;
        db.log(
            if target.is_some() { "Підбір на суму" } else { "Список для бухгалтерії" },
            "",
            &format!("{} · націнка {:.2}% · сума з ПДВ {}{}{}", fname, markup, util::money(total), target.map(|t| format!(" · ціль {}", util::money(t))).unwrap_or_default(), if ship { " · відвантажено" } else { "" }),
            "",
        )
    })?;
    Ok((path, b))
}

/// Файл списку на диску. Якщо його перейменували, дописавши щось спереду («Рахунок 15 Список….xlsx»), теж знаходимо.
pub fn locate(d: &Doc) -> Option<PathBuf> {
    let p = PathBuf::from(&d.path);
    if p.is_file() {
        return Some(p);
    }
    let mut found = std::fs::read_dir(p.parent()?).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|x| x.is_file() && x.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&d.file)));
    let one = found.next()?;
    found.next().is_none().then_some(one) // кілька схожих — не вгадуємо
}

pub struct Cancelled {
    pub restored: usize,
    pub removed: usize,
    /// файл не вдалося перейменувати (напр. відкритий в Excel)
    pub file_warn: Option<String>,
}

/// Скасувати список: резерви повертаються у стан до нього, файл отримує позначку «СКАСОВАНО».
/// Якщо після списку резерви вже змінювались — нічого не робимо й пояснюємо чому.
pub fn cancel(db: &mut Db, id: i64) -> Result<Cancelled> {
    let docs = db.docs()?;
    let Some(d) = docs.iter().find(|d| d.id == id).cloned() else { bail!("Список не знайдено") };
    if !d.active() {
        bail!("Цей список уже скасовано");
    }
    let undo: Undo = if d.undo.trim().is_empty() { Undo::default() } else { serde_json::from_str(&d.undo)? };
    let s = db.snapshot()?;
    let find = |rid: &str| s.reserves.iter().find(|r| r.rid == rid);
    let mut touched: std::collections::HashSet<&str> = undo.created.iter().map(|x| x.as_str()).collect();
    touched.extend(undo.before.iter().map(|r| r.rid.as_str()));
    for later in docs.iter().filter(|x| x.id > id && x.active()) {
        let u: Undo = serde_json::from_str(&later.undo).unwrap_or_default();
        if u.before.iter().any(|r| touched.contains(r.rid.as_str())) {
            bail!("Після цього списку з того самого резерву створено «{}». Спершу скасуй його.", later.file);
        }
    }
    for rid in &undo.created {
        match find(rid) {
            Some(r) if r.status == ST_WAIT => {}
            Some(r) => bail!("Резерв {rid} вже у стані «{}» — скасувати список не можна", r.status),
            None => bail!("Резерву {rid} вже немає — скасувати список не можна"),
        }
    }
    for old in &undo.before {
        let Some(cur) = find(&old.rid) else { bail!("Резерву {} вже немає — скасувати список не можна", old.rid) };
        let mark = format!("Частина резерву {} ·", old.rid);
        let part: f64 = undo.created.iter().filter_map(|x| find(x)).filter(|r| r.note.starts_with(&mark)).map(|r| r.qty).sum();
        let ok = if part > 0.0 { cur.status == ST_ACTIVE && (cur.qty + part - old.qty).abs() < 0.006 } else { cur.status == ST_WAIT && (cur.qty - old.qty).abs() < 1e-6 };
        if !ok {
            bail!("Резерв {} після списку змінювали (зараз «{}», {} шт) — скасувати список не можна", old.rid, cur.status, util::qty(cur.qty));
        }
    }
    let (restored, removed) = (undo.before.len(), undo.created.len());
    db.tx(|db| {
        for old in &undo.before {
            let mut r = find(&old.rid).unwrap().clone();
            r.qty = old.qty;
            r.status = old.status.clone();
            r.closed = old.closed.clone();
            db.upsert_reserve(&r)?;
            db.log("Повернуто резерв", &r.rid, &format!("{} · {} · {} · скасовано «{}»", r.item_id, util::qty(r.qty), r.status, d.file), &r.item_id)?;
        }
        for rid in &undo.created {
            let r = find(rid).unwrap();
            db.conn.execute("DELETE FROM reserves WHERE rid=?1", [rid])?;
            db.log("Прибрано резерв списку", rid, &format!("{} · {} · скасовано «{}»", r.item_id, util::qty(r.qty), d.file), &r.item_id)?;
        }
        db.conn.execute("UPDATE docs SET status='cancelled', cancelled=?1 WHERE id=?2", rusqlite::params![util::now(), id])?;
        db.log("Список скасовано", "", &format!("{} · повернуто резервів {restored}, прибрано {removed}", d.file), "")
    })?;
    let mut file_warn = None;
    if let Some(p) = locate(&d) {
        let to = p.with_file_name(format!("СКАСОВАНО {}", p.file_name().unwrap_or_default().to_string_lossy()));
        if to.exists() {
            file_warn = Some("файл із позначкою «СКАСОВАНО» вже є".into());
        } else if let Err(e) = std::fs::rename(&p, &to) {
            file_warn = Some(format!("файл не перейменовано (можливо, відкритий): {e}"));
        } else {
            db.conn.execute("UPDATE docs SET path=?1 WHERE id=?2", rusqlite::params![to.to_string_lossy(), id])?;
        }
    } else {
        file_warn = Some("файл не знайдено, тож позначки «СКАСОВАНО» немає".into());
    }
    Ok(Cancelled { restored, removed, file_warn })
}

pub fn sanitize(s: &str) -> String {
    s.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect::<String>().trim().to_string()
}
