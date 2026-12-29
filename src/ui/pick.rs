//! Підбір на суму: ціль з ПДВ → позиції, кількості й націнка в діапазоні → список для бухгалтерії.

use super::{widgets::*, App};
use crate::db::Db;
use crate::logic::{lists, pick};
use crate::util::{self, money};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, HashSet};

pub struct State {
    pub target: String,
    pub mode: pick::Mode,
    pub project: String,
    pub mmin: String,
    pub mmax: String,
    pub order: pick::Order,
    pub frac: bool,
    pub cats: HashSet<String>,
    pub cats_init: bool,
    pub result: Option<pick::Outcome>,
    pub qtys: Vec<String>,
    pub query: String,
    pub add_item: String,
    pub add_qty: String,
    pub title: String,
    pub ship: bool,
    pub last: Option<std::path::PathBuf>,
    /// закріплені позиції: код → (націнка %, ціна без ПДВ) — як введено
    pub pins: HashMap<String, (String, String)>,
    pub svc_name: String,
    pub svc_sum: String,
    pub svc_vat: bool,
    /// підбір уже робили — після зміни виключень його можна повторити
    picked: bool,
}
impl Default for State {
    fn default() -> Self {
        State {
            target: String::new(), mode: pick::Mode::Free, project: String::new(), mmin: "3".into(), mmax: "7".into(), order: pick::Order::Expensive, frac: true,
            cats: HashSet::new(), cats_init: false, result: None, qtys: vec![], query: String::new(), add_item: String::new(), add_qty: String::new(), title: String::new(), ship: false, last: None,
            pins: HashMap::new(), svc_name: "Монтажні роботи".into(), svc_sum: String::new(), svc_vat: true, picked: false,
        }
    }
}
impl State {
    pub fn init(&mut self, db: &Db) {
        let m = db.setting_f("markup", 5.0);
        self.mmin = util::qty((m - 2.0).max(0.5));
        self.mmax = util::qty((m + 2.0).min(7.0));
    }
}

fn params(app: &App, fixed: Vec<(String, f64)>) -> Result<pick::Params, String> {
    let st = &app.pk;
    let target = util::parse_num(&st.target).ok_or("Вкажи цільову суму з ПДВ")?;
    let all: HashSet<String> = app.snap.categories.iter().map(|c| c.name.clone()).chain(["Без категорії".to_string()]).collect();
    let vat = app.db.as_ref().map(|d| d.setting_f("vat", 20.0)).unwrap_or(20.0);
    let service = if st.svc_sum.trim().is_empty() {
        None
    } else {
        let v = util::parse_num(&st.svc_sum).filter(|v| *v >= 0.0).ok_or("Перевір суму робіт")?;
        let net = if st.svc_vat { util::r2(v / (1.0 + vat / 100.0)) } else { util::r2(v) };
        (net > 0.0).then(|| (if st.svc_name.trim().is_empty() { "Монтажні роботи".to_string() } else { st.svc_name.trim().to_string() }, net))
    };
    let mut pins = vec![];
    let mut rest = vec![];
    for (id, q) in fixed {
        match st.pins.get(&id) {
            Some((_, price)) => pins.push((id, q, util::parse_num(price).filter(|p| *p >= 0.0).ok_or("Перевір ціну закріпленої позиції")?)),
            None => rest.push((id, q)),
        }
    }
    let fixed = rest;
    Ok(pick::Params {
        target,
        mode: st.mode,
        project: if st.mode == pick::Mode::Free { String::new() } else { st.project.clone() },
        mmin: util::parse_num(&st.mmin).unwrap_or(-1.0),
        mmax: util::parse_num(&st.mmax).unwrap_or(-1.0),
        order: st.order,
        frac: st.frac,
        cats: if st.cats.len() == all.len() { HashSet::new() } else { st.cats.clone() },
        vat,
        fixed,
        pins,
        service,
        excl: app.excl.iter().cloned().collect(),
    })
}

/// Підібрати наново після зміни виключень; закріплені позиції лишаються як були
fn repick(app: &mut App) {
    if !app.pk.picked {
        return;
    }
    let st = &app.pk;
    let pinned: Vec<(String, f64)> = st.result.iter().flat_map(|r| r.lines.iter().enumerate()).filter(|(_, l)| l.pinned && !app.excl.contains(&l.id)).map(|(i, l)| (l.id.clone(), st.qtys.get(i).and_then(|q| util::parse_num(q)).unwrap_or(l.qty))).collect();
    app.pk.result = None; // старий список уже не відповідає виключенням
    run(app, pinned);
}

fn run(app: &mut App, fixed: Vec<(String, f64)>) {
    app.pk.picked = true;
    match params(app, fixed).and_then(|p| pick::calc(&app.snap, &p)) {
        Ok(r) => {
            app.pk.qtys = r.lines.iter().map(|l| util::qty(l.qty)).collect();
            if app.pk.title.is_empty() || app.pk.title.starts_with("Список для видаткової накладної") {
                app.pk.title = format!("Список для видаткової накладної{} — на суму {} грн з ПДВ", if app.pk.mode == pick::Mode::Free { String::new() } else { format!(" — {}", app.pk.project) }, money(r.target));
            }
            app.pk.result = Some(r);
        }
        Err(e) => app.error = Some(e),
    }
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    if !app.pk.cats_init {
        app.pk.cats = app.snap.categories.iter().map(|c| c.name.clone()).chain(["Без категорії".to_string()]).collect();
        app.pk.cats_init = true;
    }
    page_header(ui, ic::TARGET, "Підбір на суму", "Вкажи суму з ПДВ — програма сама набере товар і підбере націнку в межах діапазону, різниця 0,00", |_| {});
    let projects: Vec<(String, usize)> = {
        let mut m: std::collections::BTreeMap<String, usize> = Default::default();
        for r in app.snap.reserves.iter().filter(|r| r.status == crate::model::ST_ACTIVE) {
            *m.entry(r.project.clone()).or_default() += 1;
        }
        m.into_iter().collect()
    };
    let mut calc = false;
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    egui::ScrollArea::vertical().id_salt("pk_scroll").show(ui, |ui| {
    {
        let st = &mut app.pk;
        card(ui, |ui| {
        egui::Grid::new("pk_form").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            field(ui, "Цільова сума з ПДВ, грн");
            let r = ui.add(egui::TextEdit::singleline(&mut st.target).hint_text("напр. 741822,40").desired_width(200.0).font(egui::FontId::new(16.0, semibold())));
            if r.lost_focus() && enter {
                calc = true;
            }
            ui.end_row();
            field(ui, "Звідки брати");
            ui.horizontal(|ui| {
                ui.radio_value(&mut st.mode, pick::Mode::Free, "Вільний залишок");
                ui.radio_value(&mut st.mode, pick::Mode::Reserve, "Резерв проєкту");
                ui.radio_value(&mut st.mode, pick::Mode::Both, "Резерв + вільний");
                if st.mode != pick::Mode::Free {
                    egui::ComboBox::from_id_salt("pk_proj").width(220.0).selected_text(if st.project.is_empty() { "обери проєкт" } else { &st.project }).show_ui(ui, |ui| {
                        for (p, n) in &projects {
                            ui.selectable_value(&mut st.project, p.clone(), format!("{p} ({n} рез.)"));
                        }
                    });
                }
            });
            ui.end_row();
            field(ui, "Націнка, %");
            ui.horizontal(|ui| {
                ui.label("від");
                ui.add(egui::TextEdit::singleline(&mut st.mmin).desired_width(50.0));
                ui.label("до");
                ui.add(egui::TextEdit::singleline(&mut st.mmax).desired_width(50.0));
                ui.add_space(16.0);
                ui.label("Спершу брати");
                egui::ComboBox::from_id_salt("pk_order")
                    .selected_text(match st.order {
                        pick::Order::Expensive => "дорожчі позиції",
                        pick::Order::Cheap => "дешевші позиції",
                        pick::Order::Stock => "найбільший залишок (грн)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.order, pick::Order::Expensive, "дорожчі позиції");
                        ui.selectable_value(&mut st.order, pick::Order::Cheap, "дешевші позиції");
                        ui.selectable_value(&mut st.order, pick::Order::Stock, "найбільший залишок (грн)");
                    });
                ui.checkbox(&mut st.frac, "Дробова к-сть для метражу/ваги");
            });
            ui.end_row();
            field(ui, "Роботи (послуга)");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut st.svc_name).desired_width(220.0));
                ui.add(egui::TextEdit::singleline(&mut st.svc_sum).hint_text("сума, грн").desired_width(110.0));
                ui.radio_value(&mut st.svc_vat, true, "з ПДВ");
                ui.radio_value(&mut st.svc_vat, false, "без ПДВ");
                ui.label(small("входить у цільову суму, без націнки, зі складу не списується"));
            });
            ui.end_row();
            field(ui, "Категорії (вільний залишок)");
            ui.horizontal_wrapped(|ui| {
                if ui.add(egui::Button::new(RichText::new("усі").color(ACCENT)).frame(false)).clicked() {
                    st.cats = app.snap.categories.iter().map(|c| c.name.clone()).chain(["Без категорії".to_string()]).collect();
                }
                if ui.add(egui::Button::new(RichText::new("жодної").color(ACCENT)).frame(false)).clicked() {
                    st.cats.clear();
                }
                for c in app.snap.categories.iter().map(|c| c.name.clone()).chain(["Без категорії".to_string()]) {
                    let mut on = st.cats.contains(&c);
                    if chip(ui, &mut on, &c) {
                        if on {
                            st.cats.insert(c);
                        } else {
                            st.cats.remove(&c);
                        }
                    }
                }
            });
            ui.end_row();
        });
        ui.add_space(6.0);
        if primary(ui, format!("{}  Підібрати", ic::MAGIC_WAND)).on_hover_text("Enter у полі суми").clicked() {
            calc = true;
        }
        });
    }
    if calc {
        app.pk.pins.clear();
        run(app, vec![]);
    }
    ui.add_space(10.0);
    let back = excluded_bar(ui, &app.snap, &app.excl);
    if !back.is_empty() {
        for id in &back {
            app.exclude(id, false);
        }
        repick(app);
        return;
    }
    let Some(r) = app.pk.result.clone() else {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(ic::TARGET).size(48.0).color(FAINT));
            ui.label(muted("Тут з'явиться підібраний список"));
        });
        return;
    };
    ui.add_space(10.0);
    // підсумок
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let w = ((ui.available_width() - 4.0 * 12.0) / 5.0).max(150.0);
        let ok = r.diff.abs() < 0.005;
        kpi(ui, w, ic::TARGET, "Ціль з ПДВ", &money(r.target), ACCENT, ACCENT_SOFT);
        kpi(ui, w, ic::CALCULATOR, "Підібрано з ПДВ", &money(r.total), ACCENT, ACCENT_SOFT);
        kpi(ui, w, if ok { ic::CHECK_CIRCLE } else { ic::WARNING }, "Різниця", &money(r.diff), if ok { GREEN } else { RED }, if ok { GREEN_SOFT } else { RED_SOFT });
        kpi(ui, w, ic::PERCENT, "Націнка", &format!("{:.2}%", r.markup * 100.0), ACCENT_D, ACCENT_SOFT);
        kpi(ui, w, ic::PACKAGE, "Позицій · собівартість", &format!("{} · {}", r.lines.len(), money(r.base)), MUTED, GRAY_SOFT);
    });
    ui.add_space(6.0);
    if let Some(sh) = r.short {
        ui.label(RichText::new(match r.capacity {
            Some(c) if c < r.target => format!("Не вистачає товару: увесь доступний залишок при макс. націнці — {} грн. Розшир категорії / джерело.", money(c)),
            _ => format!("Не вдалося скласти суму: бракує {} грн. Розшир діапазон націнки, категорії або зміни порядок підбору.", money(sh)),
        }).color(RED));
    }
    if r.short.is_some() && !app.excl.is_empty() {
        ui.label(RichText::new("Частину товару виключено зі списків — поверни позицію вище, якщо без неї не виходить.").color(AMBER));
    }
    if let Some(o) = r.over {
        ui.label(RichText::new(format!("Резерву забагато: навіть при мінімальній націнці перевищення {} грн.", money(o))).color(RED));
    }
    if r.short.is_none() && r.over.is_none() && r.diff.abs() >= 0.005 {
        ui.label(RichText::new("Точно до копійки не вийшло — підкоригуй кількість і натисни «Перерахувати».").color(AMBER));
    }
    for w in &r.warns {
        ui.label(RichText::new(format!("⚠ {w}")).color(RED));
    }
    let mut remove: Option<usize> = None;
    let mut exclude: Option<String> = None;
    let mut recalc = false;
    let mut add: Option<(String, f64)> = None;
    card(ui, |ui| {
    {
        let (qtys, pins) = (&mut app.pk.qtys, &mut app.pk.pins);
        let tw = (ui.available_width() / 24.0) as i32;
        TableBuilder::new(ui).id_salt((file!(), tw))
            .striped(true)
            .resizable(true)
            .max_scroll_height(360.0)
            .sense(egui::Sense::hover())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::remainder().at_least(280.0).clip(true))
            .column(Column::initial(170.0))
            .column(Column::exact(80.0))
            .column(Column::exact(90.0))
            .column(Column::exact(100.0))
            .column(Column::exact(80.0))
            .column(Column::exact(100.0))
            .column(Column::exact(120.0))
            .column(Column::exact(94.0))
            .header(30.0, |mut h| {
                for t in ["Найменування", "Звідки", "Доступно", "К-сть", "Ціна собів.", "Націнка", "Ціна з нац.", "Сума з ПДВ", ""] {
                    h.col(|ui| {
                        th(ui, t);
                    });
                }
            })
            .body(|body| {
                body.rows(30.0, r.lines.len(), |mut row| {
                    let i = row.index();
                    let l = &r.lines[i];
                    let fx = l.pm_fix.is_some();
                    let pinned = l.pinned && pins.contains_key(&l.id);
                    row.col(|ui| {
                        label_tip(ui, egui::Label::new(&l.name), false, &l.name);
                    });
                    row.col(|ui| {
                        let src = l.src();
                        if l.service || l.pinned {
                            pill(ui, &if l.pinned { format!("{} {src}", ic::PUSH_PIN) } else { src }, AMBER, AMBER_SOFT);
                        } else if src.contains("езерв") {
                            pill(ui, &src, ACCENT_D, ACCENT_SOFT);
                        } else {
                            pill(ui, &src, GREEN, GREEN_SOFT);
                        }
                    });
                    row.col(|ui| {
                        ui.label(if l.service { "—".to_string() } else { util::qty(l.res_qty + l.free) });
                    });
                    row.col(|ui| {
                        if l.service {
                            ui.label("1");
                        } else if let Some(q) = qtys.get_mut(i) {
                            ui.add(egui::TextEdit::singleline(q).desired_width(70.0));
                        }
                    });
                    row.col(|ui| {
                        ui.label(money(l.base));
                    });
                    row.col(|ui| {
                        if pinned {
                            let (pct, price) = pins.get_mut(&l.id).unwrap();
                            let r = ui.add(egui::TextEdit::singleline(pct).desired_width(60.0)).on_hover_text("Націнка для цієї позиції, % (можна 0)");
                            if r.changed() {
                                if let Some(v) = util::parse_num(pct) {
                                    *price = format!("{:.2}", l.base * (1.0 + v / 100.0));
                                }
                            }
                            recalc |= r.lost_focus() && enter;
                            return;
                        }
                        ui.label(RichText::new(format!("{:.2}%", l.markup() * 100.0)).color(if fx { AMBER } else { TEXT })).on_hover_text(if fx { "ціна вирівняна на кілька копійок, щоб сума зійшлась точно" } else { "" });
                    });
                    row.col(|ui| {
                        if pinned {
                            let (pct, price) = pins.get_mut(&l.id).unwrap();
                            let r = ui.add(egui::TextEdit::singleline(price).desired_width(84.0)).on_hover_text("Ціна без ПДВ для цієї позиції, грн");
                            if r.changed() {
                                if let Some(v) = util::parse_num(price).filter(|_| l.base > 0.0) {
                                    *pct = format!("{:.2}", (v / l.base - 1.0) * 100.0);
                                }
                            }
                            recalc |= r.lost_focus() && enter;
                            return;
                        }
                        ui.label(RichText::new(money(l.pm)).color(if fx { AMBER } else { TEXT }));
                    });
                    row.col(|ui| {
                        ui.label(b(money(l.t)));
                    });
                    row.col(|ui| {
                        if l.service {
                            return;
                        }
                        let tip = if l.pinned { "Відкріпити — позиція знову рахуватиметься із загальною націнкою" } else { "Закріпити: задати свою націнку чи ціну, решта перерахується під ціль" };
                        if icon_btn(ui, if l.pinned { ic::PUSH_PIN_SLASH } else { ic::PUSH_PIN }, tip).clicked() {
                            if pins.remove(&l.id).is_none() {
                                pins.insert(l.id.clone(), (format!("{:.2}", l.markup() * 100.0), format!("{:.2}", l.pm)));
                            }
                            recalc = true;
                        }
                        if icon_btn(ui, ic::PROHIBIT, "Виключити: лишити на складі, підібрати замість неї іншу").clicked() {
                            exclude = Some(l.id.clone());
                        }
                        if icon_btn_danger(ui, ic::TRASH, "Прибрати й перерахувати").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            });
    }
    recalc |= remove.is_some();
    ui.separator();
    field(ui, "Додати позицію з вільного залишку");
    item_picker(ui, "pk_add", &app.snap, &mut app.pk.query, &mut app.pk.add_item, true);
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.pk.add_qty).hint_text("к-сть").desired_width(80.0));
        if ui.add_enabled(!app.pk.add_item.is_empty(), egui::Button::new(format!("{}  Додати", ic::PLUS))).clicked() {
            add = Some((app.pk.add_item.clone(), util::parse_num(&app.pk.add_qty).unwrap_or(1.0)));
        }
        if ui.add_enabled(!app.pk.add_item.is_empty(), egui::Button::new(format!("{}  Виключити", ic::PROHIBIT))).on_hover_text("Не брати цю позицію у списки, лишити на складі").clicked() {
            exclude = Some(app.pk.add_item.clone());
            app.pk.add_item.clear();
        }
        if btn(ui, ic::ARROWS_CLOCKWISE, "Перерахувати").on_hover_text("Після зміни кількостей").clicked() {
            recalc = true;
        }
    });
    });
    if let Some(id) = exclude {
        app.pk.pins.remove(&id);
        app.exclude(&id, true);
        repick(app);
        return;
    }
    if let Some((id, _)) = &add {
        let id = id.clone();
        app.exclude(&id, false); // додали вручну — отже, вже не виключена
    }
    if recalc || add.is_some() {
        let mut fixed: Vec<(String, f64)> = r.lines.iter().enumerate().filter(|(i, l)| Some(*i) != remove && !l.service).map(|(i, l)| (l.id.clone(), app.pk.qtys.get(i).and_then(|q| util::parse_num(q)).unwrap_or(l.qty))).collect();
        if let Some(a) = add {
            fixed.push(a);
            app.pk.add_item.clear();
            app.pk.add_qty.clear();
        }
        run(app, fixed);
        return;
    }
    let mut make = false;
    ui.add_space(10.0);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            field(ui, "Заголовок списку");
            ui.add(egui::TextEdit::singleline(&mut app.pk.title).desired_width(ui.available_width() - 10.0));
        });
        ui.checkbox(&mut app.pk.ship, "Позначити відвантаженим (резерви й вільний залишок → «чекає звіту»)");
        ui.horizontal(|ui| {
            if primary(ui, format!("{}  Сформувати список для бухгалтерії (xlsx)", ic::FILE_XLS)).clicked() {
                make = true;
            }
            if let Some(p) = &app.pk.last {
                if btn(ui, ic::FOLDER_OPEN, "Відкрити папку").clicked() {
                    open_path(p.parent().unwrap_or(p));
                }
            }
        });
    });
    if make {
        let project = if app.pk.mode == pick::Mode::Free { String::new() } else { app.pk.project.clone() };
        let req = lists::ListReq { project: project.clone(), markup: r.markup * 100.0, title: app.pk.title.clone(), lines: lists::from_pick(&app.snap, &r, &project), target: Some(r.target), ship: app.pk.ship, prefix: "Підбір".into(), service: r.lines.iter().find(|l| l.service).map(|l| (l.name.clone(), l.pm)) };
        if let Some((path, b)) = app.act(|db| lists::make(db, &req)) {
            app.info = Some(format!("Збережено: {}\nСума з ПДВ: {} грн · ціль {} · різниця {}", path.display(), money(b.total), money(r.target), money(util::r2(r.target - b.total))));
            app.pk.last = Some(path);
            if app.pk.ship {
                app.pk.result = None;
            }
        }
    }
    });
}
