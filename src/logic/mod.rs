//! Бізнес-логіка. Не залежить від інтерфейсу: усе, що вміє програма, доступне звідси
//! (новий інтерфейс, консольна утиліта чи сервер можуть викликати ці самі функції).

pub mod categories;
pub mod import;
pub mod lists;
pub mod pick;
pub mod report;

use crate::db::{Db, Snapshot};
use crate::model::*;
use crate::util::{self, norm};
use anyhow::{anyhow, bail, Result};

/// Наступний автоматичний код товару (T0154)
pub fn next_item_id(s: &Snapshot) -> String {
    util::next_id("T", s.items.iter().map(|i| i.id.as_str()))
}
pub fn next_reserve_id(s: &Snapshot) -> String {
    util::next_id("R", s.reserves.iter().map(|r| r.rid.as_str()))
}

/// Код товару від оператора: літери, цифри, - . / _ без пробілів
pub fn valid_code(code: &str) -> bool {
    !code.is_empty() && code.chars().all(|c| c.is_alphanumeric() || "-./_".contains(c))
}

pub struct NewReserve {
    pub item_id: String,
    pub qty: f64,
    pub project: String,
    pub doc: String,
    pub until: String,
    pub note: String,
    /// Дозволити резерв більший за вільний залишок
    pub force: bool,
}

/// Поставити резерв. Повертає ID резерву.
pub fn add_reserve(db: &mut Db, n: &NewReserve) -> Result<String> {
    let s = db.snapshot()?;
    let it = s.item(&n.item_id).ok_or_else(|| anyhow!("Позицію {} не знайдено", n.item_id))?;
    if n.qty <= 0.0 {
        bail!("Вкажи кількість");
    }
    if n.project.trim().is_empty() {
        bail!("Вкажи проєкт");
    }
    if n.qty > it.free() + 1e-9 && !n.force {
        bail!("Вільно лише {}, а резервуєш {}", util::qty(it.free()), util::qty(n.qty));
    }
    let rid = next_reserve_id(&s);
    let r = Reserve {
        rid: rid.clone(),
        item_id: it.id.clone(),
        qty: n.qty,
        project: n.project.trim().into(),
        doc: n.doc.trim().into(),
        date: util::today(),
        until: n.until.clone(),
        who: util::user_name(),
        status: ST_ACTIVE.into(),
        closed: String::new(),
        note: n.note.clone(),
    };
    let name = it.name.clone();
    db.tx(|db| {
        db.ensure_project(&r.project, &r.doc)?;
        db.upsert_reserve(&r)?;
        db.log("Резерв", &r.rid, &format!("{} · {} · {} · {}", r.item_id, name, util::qty(r.qty), r.project), &r.item_id)
    })?;
    Ok(rid)
}

/// Змінити статус резервів (відвантажено / знято). Повертає кількість змінених.
pub fn set_status(db: &mut Db, rids: &[String], status: &str) -> Result<usize> {
    let s = db.snapshot()?;
    let today = util::today();
    db.tx(|db| {
        let mut n = 0;
        for rid in rids {
            if let Some(r) = s.reserves.iter().find(|r| &r.rid == rid && r.status == ST_ACTIVE) {
                let mut r = r.clone();
                r.status = status.into();
                r.closed = today.clone();
                db.upsert_reserve(&r)?;
                db.log(status, &r.rid, &format!("{} · {} · {}", r.item_id, util::qty(r.qty), r.project), &r.item_id)?;
                n += 1;
            }
        }
        Ok(n)
    })
}

pub struct Receipt {
    /// Наявна позиція (прихід) або None — нова позиція
    pub existing: Option<String>,
    pub code: String,
    pub name: String,
    pub price: f64,
    pub qty: f64,
    pub category: String,
    pub unit: String,
    pub sku: String,
    pub note: String,
    /// Одразу зарезервувати під проєкт
    pub project: String,
    pub doc: String,
}

/// Прихід / нова позиція. Повертає (ID товару, повідомлення).
pub fn receipt(db: &mut Db, r: &Receipt) -> Result<(String, String)> {
    let s = db.snapshot()?;
    if r.qty <= 0.0 {
        bail!("Вкажи кількість");
    }
    let label = format!("Вручну {} ({})", util::fmt_date(&util::today()), util::user_name());
    let cats = s.categories.clone();
    let res_id = next_reserve_id(&s);
    let (id, msg) = db.tx(|db| {
        let (id, msg);
        if let Some(eid) = &r.existing {
            let mut it = s.item(eid).cloned().ok_or_else(|| anyhow!("Обери позицію зі списку"))?;
            let was = it.qty;
            it.qty += r.qty;
            it.updated = label.clone();
            db.upsert_item(&it)?;
            db.log("Прихід вручну", &it.id, &format!("{} · +{} (було {}, стало {})", it.name, util::qty(r.qty), util::qty(was), util::qty(it.qty)), &it.id)?;
            id = it.id.clone();
            msg = format!("{} · {}: +{}", it.id, it.name, util::qty(r.qty));
        } else {
            let name = r.name.trim();
            if name.is_empty() {
                bail!("Вкажи найменування");
            }
            let code = r.code.trim();
            if !code.is_empty() {
                if !valid_code(code) {
                    bail!("Код може містити лише літери, цифри та символи - . / _ (без пробілів)");
                }
                if let Some(b) = s.items.iter().find(|i| norm(&i.id) == norm(code)) {
                    bail!("Код «{}» уже зайнятий: {}. Вкажи інший або залиш автоматичний.", code, b.name);
                }
            }
            let same = if code.is_empty() { s.items.iter().find(|i| norm(&i.name) == norm(name) && (i.price - r.price).abs() <= 0.01) } else { None };
            if let Some(same) = same {
                let mut it = same.clone();
                it.qty += r.qty;
                it.updated = label.clone();
                db.upsert_item(&it)?;
                db.log("Прихід вручну", &it.id, &format!("{} · +{} (така позиція вже була)", it.name, util::qty(r.qty)), &it.id)?;
                id = it.id.clone();
                msg = format!("{} · {}: +{} (додано до наявної позиції)", it.id, it.name, util::qty(r.qty));
            } else {
                let nid = if code.is_empty() { next_item_id(&s) } else { code.to_string() };
                let cat = if r.category.trim().is_empty() { categories::auto(&cats, name) } else { r.category.trim().to_string() };
                let it = Item { id: nid.clone(), name: name.into(), qty: r.qty, price: r.price, category: cat, unit: r.unit.clone(), sku: r.sku.clone(), note: r.note.clone(), updated: label.clone(), reserved: 0.0 };
                db.upsert_item(&it)?;
                db.log("Нова позиція вручну", &nid, &format!("{} · {} × {}", name, util::qty(r.qty), util::money(r.price)), &nid)?;
                id = nid.clone();
                msg = format!("Нова позиція {} · {}", nid, name);
            }
        }
        if !r.project.trim().is_empty() {
            db.ensure_project(&r.project, &r.doc)?;
            let res = Reserve { rid: res_id.clone(), item_id: id.clone(), qty: r.qty, project: r.project.trim().into(), doc: r.doc.trim().into(), date: util::today(), until: String::new(), who: util::user_name(), status: ST_ACTIVE.into(), closed: String::new(), note: "Резерв при приході".into() };
            db.upsert_reserve(&res)?;
            db.log("Резерв", &res.rid, &format!("{} · {} · {}", id, util::qty(r.qty), res.project), &id)?;
        }
        Ok((id, msg))
    })?;
    Ok((id, msg))
}

/// Зміна договору / назви проєкту з перенесенням у резерви (як у Google-версії)
pub fn update_project(db: &mut Db, old_name: &str, p: &Project) -> Result<usize> {
    let s = db.snapshot()?;
    let old = s.projects.iter().find(|x| x.name == old_name).cloned().unwrap_or_default();
    db.tx(|db| {
        let mut n = 0;
        if old_name != p.name {
            db.conn.execute("DELETE FROM projects WHERE name=?1", [old_name])?;
        }
        db.upsert_project(p)?;
        for r in &s.reserves {
            if norm(&r.project) != norm(old_name) {
                continue;
            }
            let mut r2 = r.clone();
            let mut ch = false;
            if old_name != p.name {
                r2.project = p.name.clone();
                ch = true;
            }
            if old.doc != p.doc && ((!old.doc.is_empty() && norm(&r.doc) == norm(&old.doc)) || (r.doc.is_empty() && r.status == ST_ACTIVE)) {
                r2.doc = p.doc.clone();
                ch = true;
            }
            if ch {
                db.upsert_reserve(&r2)?;
                n += 1;
            }
        }
        db.log("Проєкт змінено", "", &format!("{} → {} · договір «{}» → «{}» · резервів {}", old_name, p.name, old.doc, p.doc, n), "")?;
        Ok(n)
    })
}

// ───────────── ручне керування без звіту бухгалтерії ─────────────

/// Зберегти зміни позиції (назва, к-сть, ціна, категорія…). Код можна змінити — резерви й журнал переходять на новий.
pub fn update_item(db: &mut Db, old_id: &str, it: &Item) -> Result<String> {
    let s = db.snapshot()?;
    let old = s.item(old_id).cloned().ok_or_else(|| anyhow!("Позицію {old_id} не знайдено"))?;
    let new_id = it.id.trim().to_string();
    if it.name.trim().is_empty() {
        bail!("Найменування не може бути порожнім");
    }
    if it.qty < 0.0 || it.price < 0.0 {
        bail!("Кількість і ціна не можуть бути від'ємними");
    }
    if new_id != old.id {
        if !valid_code(&new_id) {
            bail!("Код «{new_id}» некоректний: без пробілів, до 30 символів");
        }
        if s.item(&new_id).is_some() {
            bail!("Код {new_id} вже зайнятий іншою позицією");
        }
    }
    let mut ch: Vec<String> = vec![];
    if new_id != old.id {
        ch.push(format!("код {} → {}", old.id, new_id));
    }
    if it.name.trim() != old.name {
        ch.push(format!("назва «{}» → «{}»", old.name, it.name.trim()));
    }
    if (it.qty - old.qty).abs() > 1e-9 {
        ch.push(format!("к-сть {} → {}", util::qty(old.qty), util::qty(it.qty)));
    }
    if (it.price - old.price).abs() > 1e-9 {
        ch.push(format!("ціна {} → {}", util::money(old.price), util::money(it.price)));
    }
    if it.category != old.category {
        ch.push(format!("категорія «{}» → «{}»", old.category, it.category));
    }
    for (a, b, l) in [(&old.unit, &it.unit, "од."), (&old.sku, &it.sku, "артикул"), (&old.note, &it.note, "примітка")] {
        if a.trim() != b.trim() {
            ch.push(format!("{l} «{}» → «{}»", a, b.trim()));
        }
    }
    if ch.is_empty() {
        return Ok("Змін немає".into());
    }
    let mut n = it.clone();
    n.id = new_id.clone();
    n.name = it.name.trim().into();
    n.updated = format!("Вручну {} ({})", util::fmt_date(&util::today()), util::user_name());
    let details = ch.join(" · ");
    db.tx(|db| {
        if new_id != old.id {
            db.conn.execute("DELETE FROM items WHERE id=?1", [&old.id])?;
            db.conn.execute("UPDATE reserves SET item_id=?1 WHERE item_id=?2", [&new_id, &old.id])?;
            db.conn.execute("UPDATE journal SET item_id=?1 WHERE item_id=?2", [&new_id, &old.id])?;
        }
        db.upsert_item(&n)?;
        db.log("Позицію змінено вручну", &new_id, &details, &new_id)
    })?;
    Ok(format!("{}: {}", new_id, details))
}

/// Видалити позицію разом з її резервами. Журнал лишається.
pub fn delete_item(db: &mut Db, id: &str) -> Result<usize> {
    let s = db.snapshot()?;
    let it = s.item(id).cloned().ok_or_else(|| anyhow!("Позицію {id} не знайдено"))?;
    let n = s.reserves.iter().filter(|r| r.item_id == id).count();
    db.tx(|db| {
        db.conn.execute("DELETE FROM reserves WHERE item_id=?1", [id])?;
        db.conn.execute("DELETE FROM items WHERE id=?1", [id])?;
        db.log("Позицію видалено", id, &format!("{} · к-сть {} · ціна {} · резервів видалено {}", it.name, util::qty(it.qty), util::money(it.price), n), id)
    })?;
    Ok(n)
}

/// Перенести резерв (повністю або частину `qty`) на інший проєкт. Якщо проєкту немає — створюється.
pub fn move_reserve(db: &mut Db, rid: &str, qty: f64, project: &str, doc: &str) -> Result<String> {
    let s = db.snapshot()?;
    let r = s.reserves.iter().find(|r| r.rid == rid).cloned().ok_or_else(|| anyhow!("Резерв {rid} не знайдено"))?;
    let project = project.trim();
    if project.is_empty() {
        bail!("Вкажи проєкт");
    }
    if qty <= 0.0 {
        bail!("Вкажи кількість");
    }
    if qty > r.qty + 1e-9 {
        bail!("У резерві лише {}", util::qty(r.qty));
    }
    let existed = s.projects.iter().any(|p| norm(&p.name) == norm(project));
    let pdoc = if !doc.trim().is_empty() { doc.trim().to_string() } else { s.projects.iter().find(|p| norm(&p.name) == norm(project)).map(|p| p.doc.clone()).unwrap_or_default() };
    let proj_name = s.projects.iter().find(|p| norm(&p.name) == norm(project)).map(|p| p.name.clone()).unwrap_or_else(|| project.to_string());
    let whole = (qty - r.qty).abs() < 1e-9;
    let new_rid = if whole { r.rid.clone() } else { next_reserve_id(&s) };
    db.tx(|db| {
        db.ensure_project(&proj_name, &pdoc)?;
        if whole {
            let mut r2 = r.clone();
            r2.project = proj_name.clone();
            r2.doc = pdoc.clone();
            db.upsert_reserve(&r2)?;
        } else {
            let mut a = r.clone();
            a.qty = util::r2(r.qty - qty);
            db.upsert_reserve(&a)?;
            let b = Reserve { rid: new_rid.clone(), qty, project: proj_name.clone(), doc: pdoc.clone(), date: util::today(), who: util::user_name(), note: format!("перенесено з {}", r.rid), ..r.clone() };
            db.upsert_reserve(&b)?;
        }
        db.log("Резерв перенесено", &new_rid, &format!("{} · {} з «{}» на «{}»{}", r.item_id, util::qty(qty), r.project, proj_name, if existed { "" } else { " (новий проєкт)" }), &r.item_id)
    })?;
    Ok(format!("{} {} → «{}»{}", if whole { "Резерв" } else { "Частину резерву" }, util::qty(qty), proj_name, if existed { String::new() } else { " · проєкт додано в довідник".into() }))
}

/// Новий (можна порожній) проєкт
pub fn add_project(db: &mut Db, name: &str, doc: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        bail!("Вкажи назву проєкту");
    }
    let s = db.snapshot()?;
    if s.projects.iter().any(|p| norm(&p.name) == norm(name)) {
        bail!("Проєкт «{name}» вже є");
    }
    db.tx(|db| {
        db.upsert_project(&Project { name: name.into(), doc: doc.trim().into(), note: String::new() })?;
        db.log("Новий проєкт", "", &format!("{name} · {}", doc.trim()), "")
    })
}

/// Видалити проєкт без активних резервів
pub fn delete_project(db: &mut Db, name: &str) -> Result<()> {
    let s = db.snapshot()?;
    let n = s.reserves.iter().filter(|r| r.project == name && r.holds()).count();
    if n > 0 {
        bail!("У проєкті «{name}» є {n} активних резервів — спершу перенеси або зніми їх");
    }
    db.tx(|db| {
        db.conn.execute("DELETE FROM projects WHERE name=?1", [name])?;
        db.log("Проєкт видалено", "", name, "")
    })
}

/// Видалити проєкт разом з рішенням щодо активних резервів: `ST_DONE` — списати (товар уже на об'єкті),
/// `ST_OFF` — зняти (товар лишається на складі й стає вільним). Історія резервів зберігається.
pub fn close_project(db: &mut Db, name: &str, status: &str) -> Result<usize> {
    if status != ST_DONE && status != ST_OFF {
        bail!("Невідома дія з резервами");
    }
    let s = db.snapshot()?;
    let today = util::today();
    db.tx(|db| {
        let mut n = 0;
        for r in s.reserves.iter().filter(|r| r.project == name && r.status == ST_ACTIVE) {
            let mut r = r.clone();
            r.status = status.into();
            r.closed = today.clone();
            db.upsert_reserve(&r)?;
            db.log(status, &r.rid, &format!("{} · {} · {} · проєкт видалено", r.item_id, util::qty(r.qty), name), &r.item_id)?;
            n += 1;
        }
        db.conn.execute("DELETE FROM projects WHERE name=?1", [name])?;
        db.log("Проєкт видалено", "", &format!("{name} · резервів закрито {n} («{status}»)"), "")?;
        Ok(n)
    })
}

/// Коментар до позиції (поле «примітка»)
pub fn set_item_note(db: &mut Db, id: &str, note: &str) -> Result<()> {
    let s = db.snapshot()?;
    let mut it = s.item(id).cloned().ok_or_else(|| anyhow!("Позицію {id} не знайдено"))?;
    if it.note.trim() == note.trim() {
        return Ok(());
    }
    let old = std::mem::replace(&mut it.note, note.trim().to_string());
    db.tx(|db| {
        db.upsert_item(&it)?;
        db.log("Коментар", id, &format!("«{}» → «{}»", old, it.note), id)
    })
}

/// Коментар до резерву
pub fn set_reserve_note(db: &mut Db, rid: &str, note: &str) -> Result<()> {
    let s = db.snapshot()?;
    let mut r = s.reserves.iter().find(|r| r.rid == rid).cloned().ok_or_else(|| anyhow!("Резерв {rid} не знайдено"))?;
    if r.note.trim() == note.trim() {
        return Ok(());
    }
    let old = std::mem::replace(&mut r.note, note.trim().to_string());
    db.tx(|db| {
        db.upsert_reserve(&r)?;
        db.log("Коментар до резерву", rid, &format!("«{}» → «{}»", old, r.note), &r.item_id)
    })
}
