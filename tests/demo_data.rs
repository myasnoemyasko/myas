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
    pick::Params { target, mode, project: project.into(), mmin: 3.0, mmax: 7.0, order: pick::Order::Expensive, frac: true, cats: HashSet::new(), vat: 20.0, fixed: vec![], pins: vec![], service: None, excl: HashSet::new() }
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
    let a = import::apply(&mut d, &pv).unwrap();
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
    let req = lists::ListReq { project: P2.into(), markup: r.markup * 100.0, title: "Тест".into(), lines: lists::from_pick(&s, &r, P2), target: Some(t), ship: true, prefix: "Підбір".into(), service: None };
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

fn list_req(s: &myas::db::Snapshot, project: &str, lines: Vec<lists::ListIn>) -> lists::ListReq {
    let _ = s;
    lists::ListReq { project: project.into(), markup: 5.0, title: "Тест".into(), lines, target: None, ship: true, prefix: "Список".into(), service: None }
}
fn key(s: &myas::db::Snapshot) -> Vec<String> {
    s.reserves.iter().map(|r| format!("{} {} {} {} {} {}", r.rid, r.item_id, r.qty, r.project, r.status, r.closed)).collect()
}

#[test]
fn cancel_list_restores_everything() {
    let mut d = db();
    d.set_setting("lists_folder", &tmp("lists").to_string_lossy()).unwrap();
    let s = d.snapshot().unwrap();
    let r = s.reserves.iter().find(|r| r.status == ST_ACTIVE && r.qty >= 3.0).cloned().unwrap();
    let f = s.items.iter().find(|i| i.free() >= 2.0 && i.id != r.item_id).cloned().unwrap();
    // частина резерву + вільний залишок
    let l = |rid: &str, id: &str, q: f64| lists::ListIn { id: id.into(), rid: rid.into(), qty: q, pm: None };
    let (p1, _) = lists::make(&mut d, &list_req(&s, &r.project, vec![l(&r.rid, &r.item_id, 1.0), l("", &f.id, 2.0)])).unwrap();
    // другий список з того самого резерву (решта повністю) — у ту саму хвилину, файл не перезаписано
    let (p2, _) = lists::make(&mut d, &list_req(&s, &r.project, vec![l(&r.rid, &r.item_id, r.qty - 1.0)])).unwrap();
    assert_ne!(p1, p2);
    let docs = d.docs().unwrap();
    assert_eq!(docs.len(), 2);
    let (second, first) = (docs[0].id, docs[1].id);
    assert!(lists::cancel(&mut d, first).is_err(), "спершу треба скасувати новіший");
    lists::cancel(&mut d, second).unwrap();
    // користувач перейменував файл — програма його знаходить
    let ren = p1.with_file_name(format!("Рахунок 15 {}", p1.file_name().unwrap().to_string_lossy()));
    std::fs::rename(&p1, &ren).unwrap();
    lists::cancel(&mut d, first).unwrap();
    assert_eq!(key(&d.snapshot().unwrap()), key(&s));
    assert!(!p1.exists() && ren.with_file_name(format!("СКАСОВАНО {}", ren.file_name().unwrap().to_string_lossy())).exists());
    assert!(lists::cancel(&mut d, first).is_err(), "двічі не можна");
}

#[test]
fn cancel_refused_after_accounting() {
    let mut d = db();
    d.set_setting("lists_folder", &tmp("lists").to_string_lossy()).unwrap();
    let s = d.snapshot().unwrap();
    let r = s.reserves.iter().find(|r| r.status == ST_ACTIVE).cloned().unwrap();
    lists::make(&mut d, &list_req(&s, &r.project, vec![lists::ListIn { id: r.item_id.clone(), rid: r.rid.clone(), qty: r.qty, pm: None }])).unwrap();
    d.conn.execute("UPDATE reserves SET status=?1 WHERE rid=?2", [ST_DONE, r.rid.as_str()]).unwrap();
    let before = key(&d.snapshot().unwrap());
    let id = d.docs().unwrap()[0].id;
    assert!(lists::cancel(&mut d, id).is_err());
    assert_eq!(key(&d.snapshot().unwrap()), before);
    assert!(d.docs().unwrap()[0].active());
}

#[test]
fn pick_with_pin_and_service() {
    let s = db().snapshot().unwrap();
    let mut p = params(500_000.0, pick::Mode::Free, "");
    p.service = Some(("Монтажні роботи".into(), 50_000.0));
    let r = pick::calc(&s, &p).unwrap();
    assert!(r.diff.abs() < 0.005, "{}", r.diff);
    let g = r.lines.iter().find(|l| !l.service).unwrap().clone();
    p.pins = vec![(g.id.clone(), g.qty, g.base)]; // закріплено без націнки
    p.fixed = r.lines.iter().filter(|l| !l.service && l.id != g.id).map(|l| (l.id.clone(), l.qty)).collect();
    p.mmax = 30.0;
    let r2 = pick::calc(&s, &p).unwrap();
    let l = r2.lines.iter().find(|l| l.id == g.id).unwrap();
    assert!(l.pinned && l.pm == g.base && l.qty == g.qty);
    assert_eq!(r2.lines.iter().filter(|l| l.id == g.id).count(), 1);
    assert!(r2.diff.abs() < 0.005 && (r2.total - 500_000.0).abs() < 0.005, "{}", r2.diff);
    // у файл потрапляє та сама сума, а послуга не списується зі складу
    let mut d = db();
    d.set_setting("lists_folder", &tmp("lists").to_string_lossy()).unwrap();
    let req = lists::ListReq { service: p.service.clone(), target: Some(500_000.0), ..list_req(&s, "", lists::from_pick(&s, &r2, "")) };
    let (_, b) = lists::make(&mut d, &req).unwrap();
    assert!((b.total - 500_000.0).abs() < 0.005, "{}", b.total);
    assert_eq!(b.take_free.len(), r2.lines.len() - 1);
    p.pins = vec![(g.id, g.qty, 9_999_999.0)];
    assert!(pick::calc(&s, &p).is_err());
}

#[test]
fn close_project_both_ways() {
    for st in [ST_DONE, ST_OFF] {
        let mut d = db();
        let n = logic::close_project(&mut d, P0, st).unwrap();
        assert!(n > 0);
        let s = d.snapshot().unwrap();
        assert!(!s.projects.iter().any(|p| p.name == P0));
        assert!(!s.reserves.iter().any(|r| r.project == P0 && r.status == ST_ACTIVE));
    }
}

#[test]
fn report_marks_and_service_rows() {
    let p = |m: &str| import::parse_reserve(m, "дог 1", 5.0).map(|x| (x.0, x.1));
    assert_eq!(p("школа 2 шт"), Some(("школа".into(), 2.0)));
    assert_eq!(p("школа"), Some(("школа".into(), 5.0)));
    assert_eq!(p("Об'єкт 14 - 1,5 шт."), Some(("Об'єкт 14".into(), 1.5)));
    assert_eq!(p("вільне"), None);
    assert_eq!(p(""), None);
    assert_eq!(p("12,5"), None);
    for x in ["201", "Разом", "Всього:", "Рахунок", "номенклатура"] {
        assert!(import::is_service_row(x), "{x}");
    }
    for x in ["Кабель 201", "Болт М8", "20110-A"] {
        assert!(!import::is_service_row(x), "{x}");
    }
}

#[test]
fn full_report_with_reserves() {
    let mut d = db();
    let s = d.snapshot().unwrap();
    let r = s.reserves.iter().find(|r| r.status == ST_ACTIVE && r.qty >= 2.0).cloned().unwrap();
    let gone = s.items.iter().find(|i| i.id != r.item_id && i.qty > 0.0 && s.reserves.iter().any(|x| x.item_id == i.id && x.status == ST_ACTIVE)).cloned().unwrap();
    let path = tmp("full.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    let mut n = 0u32;
    for i in s.items.iter().filter(|i| i.id != gone.id) {
        ws.write_string(n, 0, &i.name).unwrap();
        ws.write_string(n, 1, "БО").unwrap();
        ws.write_string(n + 1, 1, "Кіл.").unwrap();
        if i.id != "D0003" {
            ws.write_number(n, 2, i.qty * i.price).unwrap();
            ws.write_number(n + 1, 2, i.qty).unwrap();
        }
        if i.id == r.item_id {
            ws.write_string(n + 1, 4, format!("{} 1 шт", r.project.to_lowercase())).unwrap();
        }
        n += 2;
    }
    wb.save(&path).unwrap();
    let mut pv = import::load_preview(&d, &path).unwrap();
    assert_eq!(pv.report_reserves(), 1);
    pv.set_full(true);
    pv.sync_reserves = true;
    import::apply(&mut d, &pv).unwrap();
    let s2 = d.snapshot().unwrap();
    assert_eq!(s2.item(&gone.id).unwrap().qty, 0.0);
    assert_eq!(s2.item("D0003").unwrap().qty, 0.0);
    assert_eq!(s2.item("D0003").unwrap().price, s.item("D0003").unwrap().price, "ціну без кількості не чіпаємо");
    let act: Vec<_> = s2.reserves.iter().filter(|r| r.status == ST_ACTIVE).collect();
    assert_eq!(act.len(), 1);
    assert_eq!((act[0].rid.as_str(), act[0].qty, act[0].project.as_str()), (r.rid.as_str(), 1.0, r.project.as_str()));
}

/// Повна оборотно-сальдова відомість: початок, обороти, кінець і накладні під кожним товаром
#[test]
fn full_turnover_report() {
    use calamine::Data;
    let e = || Data::Empty;
    let s = |x: &str| if x.is_empty() { Data::Empty } else { Data::String(x.into()) };
    let n = |x: f64| if x == 0.0 { Data::Empty } else { Data::Float(x) };
    let mut rows = vec![
        vec![s("Рахунок"), s("Показ-\nники"), s("Сальдо на початок періоду"), e(), s("Обороти за період"), e(), s("Сальдо на кінець періоду"), e(), e()],
        vec![s("Номенклатура"), e(), s("Дебет"), s("Кредит"), s("Дебет"), s("Кредит"), s("Дебет"), e(), s("Кредит")],
    ];
    // назва, сума/к-сть: початок, кінець (дебет), кінець (кредит)
    let mut add = |name: &str, start: (f64, f64), end: (f64, f64), credit: (f64, f64)| {
        rows.push(vec![s(name), s("БО"), n(start.0), e(), e(), e(), n(end.0), e(), n(credit.0)]);
        rows.push(vec![e(), s("Кіл."), n(start.1), e(), e(), e(), n(end.1), e(), n(credit.1)]);
    };
    let z = (0.0, 0.0);
    let doc = "Надходження товарів і послуг 0000-000001 від 01.02.2025 10:00:00";
    add("201", (1.0, 1.0), (1.0, 1.0), z);
    add("Кабель А", (500.0, 50.0), (100.0, 10.0), z);
    add(doc, (500.0, 50.0), (100.0, 10.0), z);
    add("Продано Б", (70.0, 7.0), z, z);
    add(doc, (70.0, 7.0), z, z);
    add("Панель В", z, (1000.0, 54.0), z);
    add("<...>", z, (0.0, -46.0), z);
    add(doc, z, (1000.0, 100.0), z);
    add("Канал Г", z, (30.0, -1.0), z);
    add("Борг Д", z, z, (20.0, 2.0));
    add("Разом", (1.0, 1.0), (1110.0, 61.0), z);
    let c = import::Cols { name: 0, flag: 1, val: 2, sheet: String::new() };
    let (r, note) = import::parse_full(&rows, &c);
    assert_eq!(r.iter().map(|x| (x.name.as_str(), x.qty)).collect::<Vec<_>>(), [("Кабель А", 10.0), ("Продано Б", 0.0), ("Панель В", 54.0), ("Канал Г", -1.0), ("Борг Д", -2.0)]);
    assert_eq!((r[0].price, r[2].price), (10.0, 1000.0 / 54.0));
    assert!((r.iter().map(|x| x.qty * x.price).sum::<f64>() - 1110.0).abs() < 1e-9);
    assert!(r[0].warn.is_empty() && r[2].warn.is_empty() && r[3].warn.contains("від'ємний") && r[4].warn.contains("від'ємний"));
    assert!(note.contains("збігається") && !note.contains('⚠'), "{note}");
    // звіт вносимо як є: склад дорівнює звіту до копійки, і повторне внесення нічого не міняє
    let mut d = Db::open(&tmp("full.db")).unwrap();
    for _ in 0..2 {
        let lines = import::preview(&d.snapshot().unwrap(), &r, 0.01);
        assert!(lines.iter().all(|l| l.apply));
        let pv = import::Preview { file: "звіт".into(), file_date: "2026-12-29".into(), total: r.len(), lines, full: false, drop_reserves: false, sync_reserves: false, note: String::new(), report_sum: 1110.0 };
        import::apply(&mut d, &pv).unwrap();
        let s = d.snapshot().unwrap();
        assert_eq!(s.items.len(), 4);
        assert!((s.items.iter().map(|i| i.qty * i.price).sum::<f64>() - 1110.0).abs() < 1e-9);
        assert!((s.items.iter().map(|i| i.free_sum()).sum::<f64>() - 1110.0).abs() < 1e-9);
    }
    for x in ["Кабель від 10 до 20 мм", "Кабель 201", "Щит від 12.10"] {
        assert!(!import::is_batch_row(x), "{x}");
    }
}
