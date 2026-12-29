//! Підбір товару на суму: ціль з ПДВ → позиції, кількості, одна націнка в діапазоні, різниця 0,00.
//! Алгоритм той самий, що в Google-версії (pickCalc / pickBalance_).

use crate::db::Snapshot;
use crate::model::*;
use crate::util::{norm, r2};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Free,
    Reserve,
    Both,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Expensive,
    Cheap,
    Stock,
}

#[derive(Clone, Debug)]
pub struct Params {
    pub target: f64,
    pub mode: Mode,
    pub project: String,
    /// у відсотках
    pub mmin: f64,
    pub mmax: f64,
    pub order: Order,
    pub frac: bool,
    /// порожньо = усі категорії
    pub cats: HashSet<String>,
    pub vat: f64,
    /// ручна правка: (id, qty) — без підбору
    pub fixed: Vec<(String, f64)>,
    /// закріплені позиції: (id, qty, ціна без ПДВ) — підбір їх не змінює
    pub pins: Vec<(String, f64, f64)>,
    /// послуга: назва і сума без ПДВ — частина цілі, зі складу не списується
    pub service: Option<(String, f64)>,
    /// виключені позиції: лишаються на складі, підбір їх не бере
    pub excl: HashSet<String>,
}

#[derive(Clone, Debug)]
pub struct PLine {
    pub id: String,
    pub rid: String,
    pub name: String,
    pub base: f64,
    pub qty: f64,
    pub res_qty: f64,
    pub free: f64,
    pub frac: bool,
    pub pm: f64,
    pub t: f64,
    pub pm_fix: Option<f64>,
    pub pinned: bool,
    pub service: bool,
}
impl PLine {
    pub fn markup(&self) -> f64 {
        if self.base > 0.0 { self.pm / self.base - 1.0 } else { 0.0 }
    }
    pub fn src(&self) -> String {
        if self.service {
            "Послуга".into()
        } else if self.rid.is_empty() {
            "Вільний".into()
        } else if self.qty > self.res_qty + 1e-9 {
            format!("Резерв {} + вільний {}", crate::util::qty(self.res_qty), crate::util::qty(r2(self.qty - self.res_qty)))
        } else {
            "Резерв".into()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub lines: Vec<PLine>,
    pub target: f64,
    pub total: f64,
    pub diff: f64,
    pub markup: f64,
    pub base: f64,
    pub short: Option<f64>,
    pub over: Option<f64>,
    pub capacity: Option<f64>,
    pub warns: Vec<String>,
}

const FRAC_UNITS: [&str; 9] = ["м", "м.", "кг", "м2", "м²", "л", "т", "пог.м", "м.п."];
const FRAC_NAME: [&str; 9] = ["кабел", "провід", "провод", "профіл", "стрічк", "гофр", "смуга", "лоток", "сип"];

fn frac_ok(it: &Item, allow: bool) -> bool {
    if !allow {
        return false;
    }
    let nonint = it.qty.round() != it.qty;
    if !it.unit.trim().is_empty() {
        return FRAC_UNITS.contains(&norm(&it.unit).as_str()) || nonint;
    }
    let n = norm(&it.name) + " ";
    nonint || FRAC_NAME.iter().any(|w| n.contains(w)) || n.contains("шина ")
}
fn floor_q(x: f64, frac: bool) -> f64 {
    if frac { ((x * 100.0) + 1e-9).floor() / 100.0 } else { (x + 1e-9).floor() }
}

pub fn total(lines: &mut [PLine], m: f64, vat: f64) -> f64 {
    let mut tot = 0.0;
    for l in lines.iter_mut() {
        l.pm = l.pm_fix.unwrap_or_else(|| r2(l.base * (1.0 + m)));
        let sm = r2(l.pm * l.qty);
        l.t = r2(sm + r2(sm * vat));
        tot += l.t;
    }
    r2(tot)
}

/// Підбір: закріплені позиції й послуга займають свою частину цілі, решту добирає алгоритм
pub fn calc(s: &Snapshot, p: &Params) -> Result<Outcome, String> {
    if !p.excl.is_empty() {
        let mut s2 = s.clone();
        s2.items.retain(|i| !p.excl.contains(&i.id));
        s2.reserves.retain(|r| !p.excl.contains(&r.item_id));
        return calc(&s2, &Params { excl: HashSet::new(), ..p.clone() });
    }
    if p.pins.is_empty() && p.service.is_none() {
        return calc_pool(s, p);
    }
    if p.target <= 0.0 {
        return Err("Вкажи цільову суму з ПДВ".into());
    }
    if p.mode != Mode::Free && p.project.is_empty() {
        return Err("Обери проєкт, з резерву якого підбирати".into());
    }
    let vat = p.vat / 100.0;
    let mut own: Vec<PLine> = vec![];
    let mut warns = vec![];
    for (id, q, price) in &p.pins {
        let Some(it) = s.item(id) else { continue };
        if *q <= 0.0 {
            continue;
        }
        if *price < 0.0 {
            return Err(format!("{}: ціна не може бути від'ємною", it.name));
        }
        let res: Vec<&Reserve> = s.reserves.iter().filter(|r| p.mode != Mode::Free && r.status == ST_ACTIVE && r.project == p.project && &r.item_id == id).collect();
        let pm = r2(*price);
        let l = PLine {
            id: id.clone(), rid: res.first().map(|r| r.rid.clone()).unwrap_or_default(), name: it.name.clone(), base: r2(it.price), qty: *q,
            res_qty: res.iter().map(|r| r.qty).sum(), free: it.free().max(0.0), frac: frac_ok(it, p.frac), pm, t: line_t(pm, *q, vat), pm_fix: None, pinned: true, service: false,
        };
        if l.qty > l.res_qty + l.free + 1e-9 {
            warns.push(format!("{}: доступно {}, взято {}", l.name, crate::util::qty(l.res_qty + l.free), crate::util::qty(l.qty)));
        }
        own.push(l);
    }
    if let Some((name, net)) = &p.service {
        let pm = r2(*net);
        own.push(PLine { id: String::new(), rid: String::new(), name: name.clone(), base: pm, qty: 1.0, res_qty: 0.0, free: 0.0, frac: false, pm, t: line_t(pm, 1.0, vat), pm_fix: None, pinned: false, service: true });
    }
    let own_t = r2(own.iter().map(|l| l.t).sum());
    let own_base = r2(own.iter().filter(|l| !l.service).map(|l| r2(l.base * l.qty)).sum());
    let rest = r2(p.target - own_t);
    if rest < 0.0 {
        return Err(format!("Закріплені позиції й роботи вже дають {} грн з ПДВ — це більше за ціль", crate::util::money(own_t)));
    }
    let mut out = if rest == 0.0 {
        Outcome::default()
    } else {
        let ids: HashSet<&str> = p.pins.iter().map(|x| x.0.as_str()).collect();
        let mut s2 = s.clone();
        s2.items.retain(|i| !ids.contains(i.id.as_str()));
        s2.reserves.retain(|r| !ids.contains(r.item_id.as_str()));
        calc_pool(&s2, &Params { target: rest, pins: vec![], service: None, ..p.clone() })?
    };
    out.target = p.target;
    out.total = r2(out.total + own_t);
    out.diff = r2(p.target - out.total);
    out.base = r2(out.base + own_base);
    out.capacity = out.capacity.map(|c| r2(c + own_t));
    warns.append(&mut out.warns);
    out.warns = warns;
    out.lines.splice(0..0, own);
    Ok(out)
}

fn calc_pool(s: &Snapshot, p: &Params) -> Result<Outcome, String> {
    if !p.fixed.is_empty() || p.mode == Mode::Free {
        return calc_once(s, p, 0);
    }
    let mut best: Option<Outcome> = None;
    for t in 0..3 {
        let r = calc_once(s, p, t)?;
        if r.short.is_none() && r.over.is_none() && r.diff.abs() < 0.005 {
            return Ok(r);
        }
        if best.as_ref().map_or(true, |b| r.diff.abs() < b.diff.abs()) {
            best = Some(r);
        }
    }
    Ok(best.unwrap())
}

fn calc_once(s: &Snapshot, p: &Params, trim: u8) -> Result<Outcome, String> {
    let vat = p.vat / 100.0;
    let t = p.target;
    if t <= 0.0 {
        return Err("Вкажи цільову суму з ПДВ".into());
    }
    let (mmin, mmax) = (p.mmin / 100.0, p.mmax / 100.0);
    if mmin < 0.0 || mmax < mmin {
        return Err("Перевір діапазон націнки (від ≤ до)".into());
    }
    if p.mode != Mode::Free && p.project.is_empty() {
        return Err("Обери проєкт, з резерву якого підбирати".into());
    }
    let stock: HashMap<&str, &Item> = s.items.iter().map(|i| (i.id.as_str(), i)).collect();
    let res_act: Vec<&Reserve> = s.reserves.iter().filter(|r| r.status == ST_ACTIVE && r.project == p.project).collect();
    let mut res_of: HashMap<&str, Vec<&Reserve>> = HashMap::new();
    for r in &res_act {
        res_of.entry(r.item_id.as_str()).or_default().push(r);
    }
    let cat_ok = |it: &Item| p.cats.is_empty() || p.cats.contains(if it.category.is_empty() { "Без категорії" } else { &it.category });
    let b = |m: f64| t / ((1.0 + vat) * (1.0 + m));
    let goal = b((mmin + mmax) / 2.0);
    let mut lines: Vec<PLine> = vec![];
    let mut idx: HashMap<String, usize> = HashMap::new();
    let mut warns = vec![];
    let line_for = |lines: &mut Vec<PLine>, idx: &mut HashMap<String, usize>, it: &Item, rid: &str, res_of: &HashMap<&str, Vec<&Reserve>>| -> usize {
        if let Some(&i) = idx.get(&it.id) {
            return i;
        }
        let rq: f64 = res_of.get(it.id.as_str()).map(|v| v.iter().map(|r| r.qty).sum()).unwrap_or(0.0);
        lines.push(PLine { id: it.id.clone(), rid: rid.into(), name: it.name.clone(), base: r2(it.price), qty: 0.0, res_qty: if rid.is_empty() { 0.0 } else { rq }, free: it.free().max(0.0), frac: frac_ok(it, p.frac), pm: 0.0, t: 0.0, pm_fix: None, pinned: false, service: false });
        idx.insert(it.id.clone(), lines.len() - 1);
        lines.len() - 1
    };
    let mut sum = 0.0;
    if !p.fixed.is_empty() {
        for (id, q) in &p.fixed {
            let Some(it) = stock.get(id.as_str()) else { continue };
            if *q <= 0.0 {
                continue;
            }
            let rid = res_of.get(id.as_str()).and_then(|v| v.first()).map(|r| r.rid.clone()).unwrap_or_default();
            let i = line_for(&mut lines, &mut idx, it, &rid, &res_of);
            lines[i].qty += q;
        }
        for l in &lines {
            if l.qty > l.res_qty + l.free + 1e-9 {
                warns.push(format!("{}: доступно {}, взято {}", l.name, crate::util::qty(l.res_qty + l.free), crate::util::qty(l.qty)));
            }
        }
    } else {
        if p.mode != Mode::Free {
            for r in &res_act {
                let Some(it) = stock.get(r.item_id.as_str()) else { continue };
                let i = line_for(&mut lines, &mut idx, it, &r.rid, &res_of);
                lines[i].qty += r.qty;
                sum += lines[i].base * r.qty;
            }
            if sum > b(mmin) {
                let mut order: Vec<usize> = (0..lines.len()).collect();
                match trim {
                    1 => order.sort_by(|&a, &c| lines[a].base.partial_cmp(&lines[c].base).unwrap()),
                    2 => order.sort_by(|&a, &c| (lines[c].base * lines[c].qty).partial_cmp(&(lines[a].base * lines[a].qty)).unwrap()),
                    _ => order.sort_by(|&a, &c| lines[c].base.partial_cmp(&lines[a].base).unwrap()),
                }
                for i in order {
                    let ex = sum - goal;
                    if ex <= 0.0 {
                        break;
                    }
                    let k = lines[i].qty.min(floor_q(ex / lines[i].base, lines[i].frac));
                    lines[i].qty = r2(lines[i].qty - k);
                    sum -= k * lines[i].base;
                }
                let mut cheap: Vec<usize> = (0..lines.len()).filter(|&i| lines[i].qty > 0.0).collect();
                cheap.sort_by(|&a, &c| lines[a].base.partial_cmp(&lines[c].base).unwrap());
                for i in cheap {
                    while lines[i].qty >= 1.0 && sum > b(mmin) {
                        lines[i].qty -= 1.0;
                        sum -= lines[i].base;
                    }
                }
            }
        }
        if p.mode != Mode::Reserve && sum < goal {
            let mut cand: Vec<&Item> = s.items.iter().filter(|x| x.free() > 0.0 && x.price > 0.0 && cat_ok(x)).collect();
            match p.order {
                Order::Cheap => cand.sort_by(|a, c| a.price.partial_cmp(&c.price).unwrap()),
                Order::Stock => cand.sort_by(|a, c| (r2(c.price) * c.free()).partial_cmp(&(r2(a.price) * a.free())).unwrap()),
                Order::Expensive => cand.sort_by(|a, c| c.price.partial_cmp(&a.price).unwrap()),
            }
            let free_used = |lines: &Vec<PLine>, idx: &HashMap<String, usize>, id: &str| idx.get(id).map(|&i| (lines[i].qty - lines[i].res_qty).max(0.0)).unwrap_or(0.0);
            for it in &cand {
                let room = goal - sum;
                let base = r2(it.price);
                if room < base * 0.01 {
                    continue;
                }
                let frac = frac_ok(it, p.frac);
                let can = (it.free() - free_used(&lines, &idx, &it.id)).max(0.0);
                let q = floor_q(can, frac).min(floor_q(room / base, frac));
                if q <= 0.0 {
                    continue;
                }
                let rid = idx.get(&it.id).map(|&i| lines[i].rid.clone()).unwrap_or_default();
                let i = line_for(&mut lines, &mut idx, it, &rid, &res_of);
                lines[i].qty = r2(lines[i].qty + q);
                sum += q * base;
            }
            // другий прохід: найбільші позиції, що влазять у верхню межу
            let (lo, hi) = (b(mmax), b(mmin));
            for _ in 0..200 {
                if sum >= lo {
                    break;
                }
                let mut best: Option<(&Item, f64, bool, f64)> = None;
                for it in &cand {
                    let base = r2(it.price);
                    let frac = frac_ok(it, p.frac);
                    let left = it.free() - free_used(&lines, &idx, &it.id);
                    let unit = if frac { 0.01 } else { 1.0 };
                    if left < unit || base * unit > hi - sum {
                        continue;
                    }
                    if best.map_or(true, |b| base > b.1) {
                        best = Some((it, base, frac, left));
                    }
                }
                let Some((it, base, frac, left)) = best else { break };
                let unit: f64 = if frac { 0.01 } else { 1.0 };
                let q = unit.max(floor_q(left, frac).min(floor_q((goal - sum) / base, frac)).min(floor_q((hi - sum) / base, frac)));
                let rid = idx.get(&it.id).map(|&i| lines[i].rid.clone()).unwrap_or_default();
                let i = line_for(&mut lines, &mut idx, it, &rid, &res_of);
                lines[i].qty = r2(lines[i].qty + q);
                sum += q * base;
            }
            // третій прохід (обмін)
            if sum < lo {
                let mut by_base = cand.clone();
                by_base.sort_by(|a, c| a.price.partial_cmp(&c.price).unwrap());
                for it in by_base {
                    let bb = r2(it.price);
                    let left = it.free() - free_used(&lines, &idx, &it.id);
                    if left < 1.0 || sum + bb <= hi {
                        continue;
                    }
                    let ns = sum + bb;
                    let (mut need, mut can) = (ns - hi, ns - lo);
                    let mut rem: Vec<(usize, f64)> = vec![];
                    let mut ord: Vec<usize> = (0..lines.len()).filter(|&i| lines[i].id != it.id && lines[i].qty - lines[i].res_qty >= 1.0).collect();
                    ord.sort_by(|&a, &c| lines[c].base.partial_cmp(&lines[a].base).unwrap());
                    for i in ord {
                        if need <= 0.0 {
                            break;
                        }
                        let l = &lines[i];
                        let k = (l.qty - l.res_qty).floor().min((can / l.base).floor()).min((need / l.base).ceil());
                        if k > 0.0 && k * l.base <= can {
                            rem.push((i, k));
                            need -= k * l.base;
                            can -= k * l.base;
                        }
                    }
                    if need <= 0.0 {
                        for (i, k) in rem {
                            lines[i].qty = r2(lines[i].qty - k);
                            sum -= k * lines[i].base;
                        }
                        let rid = idx.get(&it.id).map(|&i| lines[i].rid.clone()).unwrap_or_default();
                        let i = line_for(&mut lines, &mut idx, it, &rid, &res_of);
                        lines[i].qty = r2(lines[i].qty + 1.0);
                        sum += bb;
                        if sum >= lo {
                            break;
                        }
                    }
                }
            }
        }
    }
    let mut act: Vec<PLine> = lines.into_iter().filter(|l| l.qty > 0.0).collect();
    if act.is_empty() {
        return Err(if p.mode == Mode::Reserve && !res_act.is_empty() {
            format!("З резерву «{}» не вдається скласти таку суму: навіть одна одиниця найдешевшої позиції дорожча за ціль.", p.project)
        } else {
            "Нічого не підібрано: немає доступного товару за цими умовами".into()
        });
    }
    let sum: f64 = act.iter().map(|l| l.base * l.qty).sum();
    let m0 = t / ((1.0 + vat) * sum) - 1.0;
    let mut out = Outcome { target: t, warns, ..Default::default() };
    let m;
    if m0 > mmax + 1e-9 {
        m = mmax;
        out.short = Some(r2(t - total(&mut act, mmax, vat)));
        if p.fixed.is_empty() && p.mode != Mode::Reserve {
            let cap: f64 = s.items.iter().filter(|x| x.free() > 0.0 && cat_ok(x)).map(|x| r2(x.price) * x.free()).sum::<f64>()
                + res_act.iter().map(|r| stock.get(r.item_id.as_str()).map(|i| r2(i.price) * r.qty).unwrap_or(0.0)).sum::<f64>();
            out.capacity = Some(r2(cap * (1.0 + mmax) * (1.0 + vat)));
        }
    } else if m0 < mmin - 1e-9 {
        m = mmin;
        out.over = Some(r2(total(&mut act, mmin, vat) - t));
    } else {
        let mut best: Option<(f64, f64)> = None;
        for k in -4..=4 {
            let mm = (m0 * 10000.0).round() / 10000.0 + k as f64 / 10000.0;
            if mm < mmin - 1e-12 || mm > mmax + 1e-12 {
                continue;
            }
            let d = (t - total(&mut act, mm, vat)).abs();
            if best.map_or(true, |b| d < b.1) {
                best = Some((mm, d));
            }
        }
        m = best.map(|b| b.0).unwrap_or(m0);
    }
    let mut tot = total(&mut act, m, vat);
    if r2(t - tot) != 0.0 && out.short.is_none() && out.over.is_none() {
        balance(&mut act, t, m, mmin, mmax, vat, p.mode == Mode::Reserve);
        tot = total(&mut act, m, vat);
    }
    out.markup = m;
    out.total = tot;
    out.diff = r2(t - tot);
    out.base = r2(act.iter().map(|l| r2(l.base * l.qty)).sum());
    out.lines = act;
    Ok(out)
}

fn line_t(p: f64, q: f64, vat: f64) -> f64 {
    let sm = r2(p * q);
    r2(sm + r2(sm * vat))
}

/// Докопійкове вирівнювання: а) ціна одного рядка; б) розподіл + ДП по 1–4 рядках; в) кількість + ціна одного рядка
pub fn balance(act: &mut [PLine], t: f64, m: f64, mmin: f64, mmax: f64, vat: f64, res_only: bool) -> bool {
    let ok_mk = |l: &PLine, p: f64| {
        let mk = p / l.base - 1.0;
        mk >= mmin - 0.0005 && mk <= mmax + 0.0005
    };
    let mut tot = total(act, m, vat);
    // а)
    let mut ord: Vec<usize> = (0..act.len()).collect();
    ord.sort_by(|&a, &b| act[a].qty.partial_cmp(&act[b].qty).unwrap());
    for &i in ord.iter().take(12) {
        for dp in 1..=10000 {
            for sg in [1.0, -1.0] {
                let p = r2(act[i].pm + sg * dp as f64 / 100.0);
                if p <= 0.0 || !ok_mk(&act[i], p) {
                    continue;
                }
                if r2(tot - act[i].t + line_t(p, act[i].qty, vat)) == t {
                    act[i].pm_fix = Some(p);
                    return true;
                }
            }
        }
    }
    // б) грубо
    let mut need = ((t - tot) * 100.0).round() as i64;
    let mut big: Vec<usize> = (0..act.len()).collect();
    big.sort_by(|&a, &b| act[b].qty.partial_cmp(&act[a].qty).unwrap());
    for i in big {
        let eff = 1.2 * act[i].qty;
        if (need.abs() as f64) < eff * 2.0 {
            continue;
        }
        let mut dp = (need as f64 / eff).trunc() as i64;
        let mut p = r2(act[i].pm + dp as f64 / 100.0);
        while dp != 0 && (!ok_mk(&act[i], p) || p <= 0.0) {
            dp += if dp > 0 { -1 } else { 1 };
            p = r2(act[i].pm + dp as f64 / 100.0);
        }
        if dp == 0 {
            continue;
        }
        let before = act[i].t;
        act[i].pm_fix = Some(p);
        tot = total(act, m, vat);
        need = ((t - tot) * 100.0).round() as i64;
        if act[i].t == before {
            act[i].pm_fix = None;
        }
    }
    tot = total(act, m, vat);
    need = ((t - tot) * 100.0).round() as i64;
    if need != 0 {
        let w = need.abs() + 3000;
        let mut cand: Vec<usize> = (0..act.len()).collect();
        cand.sort_by(|&a, &b| act[a].qty.partial_cmp(&act[b].qty).unwrap());
        cand.truncate(16);
        let mut states: HashMap<i64, Vec<(usize, i64)>> = HashMap::from([(0, vec![])]);
        for (ci, &i) in cand.iter().enumerate() {
            if states.contains_key(&need) {
                break;
            }
            let mut seen: HashMap<i64, i64> = HashMap::new();
            for dp in -60i64..=60 {
                if dp == 0 {
                    continue;
                }
                let p = r2(act[i].pm + dp as f64 / 100.0);
                if p <= 0.0 || !ok_mk(&act[i], p) {
                    continue;
                }
                let d = ((line_t(p, act[i].qty, vat) - act[i].t) * 100.0).round() as i64;
                if d != 0 && seen.get(&d).map_or(true, |&x| x.abs() > dp.abs()) {
                    seen.insert(d, dp);
                }
            }
            let mut next = states.clone();
            for (delta, picks) in &states {
                if picks.len() >= 4 {
                    continue;
                }
                for (&d, &dp) in &seen {
                    let nd = delta + d;
                    if nd.abs() > w {
                        continue;
                    }
                    if next.get(&nd).map_or(true, |ex| ex.len() > picks.len() + 1) {
                        let mut v = picks.clone();
                        v.push((ci, dp));
                        next.insert(nd, v);
                    }
                }
            }
            states = next;
        }
        if let Some(sol) = states.get(&need) {
            for &(ci, dp) in sol {
                let i = cand[ci];
                act[i].pm_fix = Some(r2(act[i].pm + dp as f64 / 100.0));
            }
            return true;
        }
    }
    // в) кількість + ціна одного рядка
    tot = total(act, m, vat);
    let mut ord: Vec<usize> = (0..act.len()).collect();
    ord.sort_by(|&a, &b| (act[b].frac as u8).cmp(&(act[a].frac as u8)).then(act[a].qty.partial_cmp(&act[b].qty).unwrap()));
    for i in ord {
        let step = if act[i].frac { 0.01 } else { 1.0 };
        let max_up = if res_only { 0.0 } else { ((act[i].res_qty + act[i].free) - act[i].qty).max(0.0) };
        let rest = r2(tot - act[i].t);
        let kmax = if act[i].frac { 4000 } else { 1500 };
        for k in 1..=kmax {
            for sg in [-1.0, 1.0] {
                let q = r2(act[i].qty + sg * k as f64 * step);
                if q <= 0.0 || (sg > 0.0 && k as f64 * step > max_up + 1e-9) {
                    continue;
                }
                let want = r2(t - rest);
                let p0 = r2(want / (1.0 + vat) / q);
                for d in -3..=3 {
                    let p = r2(p0 + d as f64 / 100.0);
                    if p <= 0.0 || !ok_mk(&act[i], p) {
                        continue;
                    }
                    if line_t(p, q, vat) == want {
                        act[i].qty = q;
                        act[i].pm_fix = Some(p);
                        return true;
                    }
                }
            }
        }
    }
    false
}
