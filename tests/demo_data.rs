//! Тести на вигаданих демо-даних (`myas::demo`).
use myas::db::Db;
use myas::logic::{self, import, lists, pick};
use myas::model::*;
use myas::sync::gsheet_xlsx;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("myas-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn db() -> Db {
    let mut db = Db::open(&tmp("myas.db")).unwrap();
    db.replace_all(&myas::demo::snapshot()).unwrap();
    db
}

fn params(target: f64, mode: pick::Mode, project: &str) -> pick::Params {
    pick::Params { target, mode, project: project.into(), mmin: 3.0, mmax: 7.0, order: pick::Order::Expensive, frac: true, cats: HashSet::new(), vat: 20.0, fixed: vec![] }
}

/// Собівартість активних резервів проєкту
fn reserve_base(s: &myas::db::Snapshot, project: &str) -> f64 {
    s.reserves.iter().filter(|r| r.project == project && r.status == ST_ACTIVE).map(|r| r.qty * s.item(&r.item_id).unwrap().price).sum()
}

const P0: &str = "СЕС «Сонячна Долина» 1 МВт";
const P1: &str = "Ферма «Зелений Гай» 150 кВт";
const P2: &str = "Логістичний центр «Демо-Склад» 300 кВт";

#[test]
fn demo_data_is_consistent() {
    let s = db().snapshot().unwrap();
    assert!(s.items.len() >= 40);
    assert!(s.reserves.len() >= 20);
    assert!(s.items.iter().all(|i| i.reserved <= i.qty + 1e-9), "резерв не більший за факт");
    assert!(s.items.iter().all(|i| !i.category.is_empty()), "у кожної позиції є категорія");
}

#[test]
fn gsheet_xlsx_roundtrip() {
    let s = db().snapshot().unwrap();
    let p = tmp("table.xlsx");
    gsheet_xlsx::write_snapshot(&p, &s).unwrap();
    let s2 = gsheet_xlsx::read_snapshot(&p).unwrap();
    assert_eq!(s.items.len(), s2.items.len());
    assert_eq!(s.reserves.len(), s2.reserves.len());
    assert_eq!(s.projects.len(), s2.projects.len());
    let a = s.items.iter().find(|i| i.id == "D0005").unwrap();
    let b = s2.items.iter().find(|i| i.id == "D0005").unwrap();
    assert_eq!((a.qty, a.price, &a.name), (b.qty, b.price, &b.name));
}

/// Звіт бухгалтерії у форматі «назва | БО | сума / | Кіл. | к-сть»
fn write_report(path: &Path, rows: &[(String, f64, f64)]) {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    let mut r = 0u32;
    for (name, qty, price) in rows {
        ws.write_string(r, 0, name).unwrap();
        ws.write_string(r, 1, "БО").unwrap();
        ws.write_number(r, 2, qty * price).unwrap();
        ws.write_string(r + 1, 1, "Кіл.").unwrap();
        ws.write_number(r + 1, 2, *qty).unwrap();
        r += 2;
    }
    wb.save(path).unwrap();
}

#[test]
fn accountant_report_preview_and_apply() {
    let mut d = db();
    let s = d.snapshot().unwrap();
    let mut rows: Vec<(String, f64, f64)> = s.items.iter().map(|i| (i.name.clone(), i.qty, i.price)).collect();
    rows[0].1 -= 1.0; // к-сть змінилась
    rows[1].2 += 100.0; // ціна змінилась
    rows.remove(44); // позиції немає у звіті
    rows.push(("Нова демо-позиція зі звіту".into(), 5.0, 10.0));
    let p = tmp("report.xlsx");
    write_report(&p, &rows);
    let pv = import::load_preview(&d, &p).unwrap();
    let (changes, new, gone, _warn) = import::stats(&pv.lines);
    assert_eq!(pv.total, rows.len());
    assert_eq!(new, 1);
    assert_eq!(gone, 1);
    assert_eq!(changes, 4);
    // зникла позиція за замовчуванням не обнуляється
    assert!(pv.lines.iter().filter(|l| l.action == import::Action::Gone).all(|l| !l.apply));
    let a = import::apply(&mut d, &pv.lines, &pv.file, &pv.file_date).unwrap();
    assert_eq!(a.new, 1);
    let s2 = d.snapshot().unwrap();
    assert_eq!(s2.item("D0001").unwrap().qty, s.item("D0001").unwrap().qty - 1.0);
    assert_eq!(s2.item("D0045").unwrap().qty, s.item("D0045").unwrap().qty);
}

#[test]
fn pick_exact_to_kopeck() {
    let s = db().snapshot().unwrap();
    let t0 = myas::util::r2(reserve_base(&s, P0) * 1.05 * 1.2 + 0.37);
    let t1 = myas::util::r2(reserve_base(&s, P1) * 1.05 * 1.2 + 85_000.13);
    for (t, m, p) in [(t0, pick::Mode::Reserve, P0), (t1, pick::Mode::Both, P1), (500_000.0, pick::Mode::Free, ""), (77_777.77, pick::Mode::Free, "")] {
        let r = pick::calc(&s, &params(t, m, p)).unwrap();
        let chk: f64 = r.lines.iter().map(|l| l.t).sum();
        println!("{t:>12} {m:?} → {} різниця {} націнка {:.2}% позицій {}", r.total, r.diff, r.markup * 100.0, r.lines.len());
        assert!(r.diff.abs() < 0.005, "ціль {t} не досягнута");
        assert!((myas::util::r2(chk) - r.total).abs() < 0.005);
        assert!((0.03 - 1e-6..=0.07 + 1e-6).contains(&r.markup));
    }
}

#[test]
fn pick_stress() {
    let s = db().snapshot().unwrap();
    let mut seed: u64 = 7;
    let mut rnd = || {
        seed = seed * 16807 % 2147483647;
        seed as f64 / 2147483647.0
    };
    let (mut exact, mut n) = (0, 0);
    for _ in 0..120 {
        let t = ((3_000.0 + rnd() * 1_500_000.0) * 100.0).round() / 100.0;
        if let Ok(r) = pick::calc(&s, &params(t, pick::Mode::Free, "")) {
            if r.short.is_none() && r.over.is_none() {
                n += 1;
                if r.diff.abs() < 0.005 {
                    exact += 1;
                }
            }
        }
    }
    println!("точно до копійки: {exact} з {n}");
    assert!(n > 100 && exact as f64 >= n as f64 * 0.95);
}

#[test]
fn list_xlsx_ships_reserves() {
    let mut d = db();
    let dir = tmp("lists");
    d.set_setting("lists_folder", &dir.to_string_lossy()).unwrap();
    let s = d.snapshot().unwrap();
    let t = myas::util::r2(reserve_base(&s, P2) * 1.05 * 1.2 + 0.55);
    let r = pick::calc(&s, &params(t, pick::Mode::Reserve, P2)).unwrap();
    let req = lists::ListReq { project: P2.into(), markup: r.markup * 100.0, title: "Тест".into(), lines: lists::from_pick(&s, &r, P2), target: Some(t), ship: true, prefix: "Підбір".into() };
    let (path, b) = lists::make(&mut d, &req).unwrap();
    assert!(path.exists());
    assert!((b.total - t).abs() < 0.005);
    let s2 = d.snapshot().unwrap();
    assert!(s2.reserves.iter().any(|x| x.project == P2 && x.status == ST_WAIT));
    for it in s.reserves.iter().filter(|x| x.project == P2).map(|x| x.item_id.clone()) {
        let before: f64 = s.reserves.iter().filter(|x| x.project == P2 && x.item_id == it && x.holds()).map(|x| x.qty).sum();
        let after: f64 = s2.reserves.iter().filter(|x| x.project == P2 && x.item_id == it && x.holds()).map(|x| x.qty).sum();
        assert!((before - after).abs() < 1e-9);
    }
}

#[test]
fn manual_edit_move_delete() {
    let mut d = db();
    let s = d.snapshot().unwrap();
    let r = s.reserves.iter().find(|r| r.project == P0 && r.status == ST_ACTIVE && r.qty >= 2.0).cloned().unwrap();
    let m = logic::move_reserve(&mut d, &r.rid, 1.0, "Нова черга (демо)", "").unwrap();
    assert!(m.contains("додано"), "{m}");
    let s2 = d.snapshot().unwrap();
    assert!(s2.projects.iter().any(|p| p.name == "Нова черга (демо)"));
    assert_eq!(s2.reserves.iter().find(|x| x.rid == r.rid).unwrap().qty, r.qty - 1.0);
    let new_rid = s2.reserves.iter().find(|x| x.project == "Нова черга (демо)").unwrap().rid.clone();
    logic::move_reserve(&mut d, &new_rid, 1.0, P0, "").unwrap();
    logic::add_project(&mut d, "Порожній", "").unwrap();
    assert!(logic::add_project(&mut d, "порожній", "").is_err());
    logic::delete_project(&mut d, "Порожній").unwrap();
    assert!(logic::delete_project(&mut d, P0).is_err());
    let it = d.snapshot().unwrap().item(&r.item_id).cloned().unwrap();
    let mut n = it.clone();
    n.id = "X-1".into();
    n.qty += 3.0;
    logic::update_item(&mut d, &it.id, &n).unwrap();
    logic::set_item_note(&mut d, "X-1", "коментар").unwrap();
    let s3 = d.snapshot().unwrap();
    assert!(s3.item(&it.id).is_none());
    assert_eq!(s3.item("X-1").unwrap().note, "коментар");
    assert!(s3.reserves.iter().any(|x| x.item_id == "X-1"));
    assert!(logic::delete_item(&mut d, "X-1").unwrap() >= 1);
    let s4 = d.snapshot().unwrap();
    assert!(s4.item("X-1").is_none() && !s4.reserves.iter().any(|x| x.item_id == "X-1"));
}
