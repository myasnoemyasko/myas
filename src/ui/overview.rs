//! Огляд: усі позиції за категоріями, всього / вільно / резерв; клік по назві — резерви.

use super::{reserves::ReserveDialog, widgets::*, App, Tab};
use crate::model::*;
use crate::util::{self, money, norm};
use eframe::egui::{self, Color32, RichText};
use egui_extras::{Column, TableBuilder};
use std::collections::{BTreeMap, HashSet};

pub const SHOW: [&str; 5] = ["Усі позиції", "Тільки з вільним залишком", "Тільки з резервом", "Резерв більший за факт", "З простроченими резервами"];

#[derive(Default)]
pub struct State {
    pub search: String,
    pub project: String,
    pub show: usize,
    pub cat: String,
    pub expanded: HashSet<String>,
    pub mv_proj: String,
    pub mv_qty: String,
    pub mv_rid: String,
    /// редагування коментаря: (код позиції або резерву, текст, чи це резерв)
    pub note_edit: Option<(String, String, bool)>,
}

enum RowKind<'a> {
    Cat(String, usize, f64, f64),
    Item(&'a Item, Vec<&'a Reserve>),
    Res(&'a Reserve),
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let today = util::today();
    let s = &app.snap;
    // підсумки
    let (mut free_sum, mut res_sum, mut warn, mut n) = (0.0, 0.0, 0, 0);
    for it in &s.items {
        if it.qty != 0.0 || it.reserved > 0.0 {
            n += 1;
        }
        free_sum += it.free_sum();
        res_sum += it.reserved * it.price;
        if it.reserved > 0.0 && it.reserved > it.qty + 1e-9 {
            warn += 1;
        }
    }
    let expired = s.reserves.iter().filter(|r| r.expired(&today)).count();
    let mut go_receipt = false;
    let mut report = false;
    page_header(ui, ic::SQUARES_FOUR, "Огляд залишків", "Усе, що є на складі: скільки всього, скільки вільно і під які проєкти зарезервовано", |ui| {
        if primary(ui, format!("{}  Прихід", ic::PLUS)).on_hover_text("Ins").clicked() {
            go_receipt = true;
        }
        if btn(ui, ic::FILE_XLS, "Сформувати звіт").on_hover_text("Залишки на складі в Excel. Якщо ввімкнено пошук або фільтр — лише показані позиції").clicked() {
            report = true;
        }
    });
    let mut set_show: Option<usize> = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let w = ((ui.available_width() - 4.0 * 12.0) / 5.0).max(150.0);
        kpi(ui, w, ic::PACKAGE, "Позицій на складі", &n.to_string(), ACCENT, ACCENT_SOFT);
        if kpi(ui, w, ic::CHECK_CIRCLE, "Вільно, грн", &money(free_sum), GREEN, GREEN_SOFT).on_hover_text("Показати позиції з вільним залишком").clicked() {
            set_show = Some(1);
        }
        if kpi(ui, w, ic::BOOKMARK_SIMPLE, "У резерві, грн", &money(res_sum), ACCENT_D, ACCENT_SOFT).on_hover_text("Показати позиції з резервом").clicked() {
            set_show = Some(2);
        }
        if kpi(ui, w, ic::WARNING, "Резерв більший за факт", &warn.to_string(), if warn > 0 { RED } else { MUTED }, if warn > 0 { RED_SOFT } else { GRAY_SOFT }).on_hover_text("Показати").clicked() {
            set_show = Some(3);
        }
        if kpi(ui, w, ic::CLOCK, "Прострочені резерви", &expired.to_string(), if expired > 0 { AMBER } else { MUTED }, if expired > 0 { AMBER_SOFT } else { GRAY_SOFT }).on_hover_text("Показати").clicked() {
            set_show = Some(4);
        }
    });
    if go_receipt {
        app.tab = Tab::Receipt;
    }
    if let Some(x) = set_show {
        app.ov.show = if app.ov.show == x { 0 } else { x };
    }
    ui.add_space(10.0);
    // фільтри
    let focus = std::mem::take(&mut app.focus_search);
    let st = &mut app.ov;
    card_frame().inner_margin(egui::Margin::symmetric(12.0, 8.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let r = search_box(ui, &mut st.search, "Пошук: назва, код або коментар", 340.0);
            if focus {
                r.request_focus();
            }
            ui.label(RichText::new(ic::FUNNEL_SIMPLE).color(FAINT));
            egui::ComboBox::from_id_salt("ov_proj").width(190.0).selected_text(if st.project.is_empty() { "Усі проєкти" } else if st.project == "—" { "Без резерву" } else { &st.project }).show_ui(ui, |ui| {
                ui.selectable_value(&mut st.project, String::new(), "Усі проєкти");
                ui.selectable_value(&mut st.project, "—".into(), "— без резерву —");
                for p in &s.projects {
                    ui.selectable_value(&mut st.project, p.name.clone(), &p.name);
                }
            });
            egui::ComboBox::from_id_salt("ov_show").width(220.0).selected_text(SHOW[st.show]).show_ui(ui, |ui| {
                for (i, t) in SHOW.iter().enumerate() {
                    ui.selectable_value(&mut st.show, i, *t);
                }
            });
            egui::ComboBox::from_id_salt("ov_cat").width(200.0).selected_text(if st.cat.is_empty() { "Усі категорії" } else { &st.cat }).show_ui(ui, |ui| {
                ui.selectable_value(&mut st.cat, String::new(), "Усі категорії");
                for c in &s.categories {
                    ui.selectable_value(&mut st.cat, c.name.clone(), &c.name);
                }
                ui.selectable_value(&mut st.cat, "Без категорії".into(), "Без категорії");
            });
            let any = !st.search.is_empty() || !st.project.is_empty() || st.show != 0 || !st.cat.is_empty();
            if any && ui.add(egui::Button::new(RichText::new(format!("{}  Скинути", ic::X)).color(MUTED)).frame(false)).clicked() {
                st.search.clear();
                st.project.clear();
                st.show = 0;
                st.cat.clear();
            }
        });
    });
    ui.add_space(10.0);
    let filtered = !st.search.is_empty() || !st.project.is_empty() || st.show != 0 || !st.cat.is_empty();

    // рядки
    let words: Vec<String> = norm(&st.search).split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
    let cat_ord: BTreeMap<&str, i64> = s.categories.iter().map(|c| (c.name.as_str(), c.ord)).collect();
    let mut items: Vec<(&Item, Vec<&Reserve>)> = s
        .items
        .iter()
        .filter_map(|it| {
            let rs: Vec<&Reserve> = s.holding_reserves(&it.id).collect();
            if it.qty == 0.0 && rs.is_empty() {
                return None;
            }
            if !words.is_empty() {
                let notes: Vec<&str> = rs.iter().map(|r| r.note.as_str()).collect();
                let h = norm(&format!("{} {} {} {}", it.id, it.name, it.note, notes.join(" ")));
                if !words.iter().all(|w| h.contains(w.as_str())) {
                    return None;
                }
            }
            let ok = match st.show {
                1 => it.free() > 0.0,
                2 => !rs.is_empty(),
                3 => it.reserved > 0.0 && it.reserved > it.qty + 1e-9,
                4 => rs.iter().any(|r| r.expired(&today)),
                _ => true,
            };
            if !ok {
                return None;
            }
            if st.project == "—" {
                if !rs.is_empty() {
                    return None;
                }
            } else if !st.project.is_empty() && !rs.iter().any(|r| r.project == st.project) {
                return None;
            }
            let c = if it.category.is_empty() { "Без категорії" } else { it.category.as_str() };
            if !st.cat.is_empty() && c != st.cat {
                return None;
            }
            Some((it, rs))
        })
        .collect();
    items.sort_by(|a, b| {
        let ca = if a.0.category.is_empty() { "Без категорії" } else { &a.0.category };
        let cb = if b.0.category.is_empty() { "Без категорії" } else { &b.0.category };
        cat_ord.get(ca).unwrap_or(&999).cmp(cat_ord.get(cb).unwrap_or(&999)).then(ca.cmp(cb)).then(a.0.name.cmp(&b.0.name))
    });
    let mut rows: Vec<RowKind> = vec![];
    let mut cur = String::new();
    for (it, rs) in &items {
        let c = if it.category.is_empty() { "Без категорії".to_string() } else { it.category.clone() };
        if c != cur {
            let grp: Vec<_> = items.iter().filter(|(i, _)| (if i.category.is_empty() { "Без категорії" } else { &i.category }) == c).collect();
            rows.push(RowKind::Cat(c.clone(), grp.len(), grp.iter().map(|(i, _)| i.free_sum()).sum(), grp.iter().map(|(i, _)| i.reserved * i.price).sum()));
            cur = c;
        }
        rows.push(RowKind::Item(it, rs.clone()));
        if !rs.is_empty() && (filtered || st.expanded.contains(&it.id)) {
            let mut v = rs.clone();
            if !st.project.is_empty() && st.project != "—" {
                v.retain(|r| r.project == st.project);
            }
            v.sort_by(|a, b| a.date.cmp(&b.date));
            for r in v {
                rows.push(RowKind::Res(r));
            }
        }
    }

    if report {
        let mut f: Vec<String> = vec![];
        if !st.search.trim().is_empty() {
            f.push(format!("пошук «{}»", st.search.trim()));
        }
        if !st.project.is_empty() {
            f.push(if st.project == "—" { "без резерву".into() } else { format!("проєкт «{}»", st.project) });
        }
        if st.show != 0 {
            f.push(SHOW[st.show].to_lowercase());
        }
        if !st.cat.is_empty() {
            f.push(format!("категорія «{}»", st.cat));
        }
        let list: Vec<&Item> = items.iter().map(|x| x.0).collect();
        let company = if app.company == "Myas" { "" } else { app.company.as_str() };
        match crate::logic::report::make(&app.db.as_ref().unwrap().path, company, &f.join(", "), &list) {
            Ok((p, sum)) => {
                app.info = Some(format!("Звіт сформовано, разом {} грн:\n{}", money(sum), p.display()));
                if app.open_files {
                    open_path(&p);
                }
            }
            Err(e) => app.error = Some(format!("{e:#}")),
        }
    }

    let mut toggle: Option<String> = None;
    let mut edit_item: Option<(String, bool)> = None;
    let mut edit_res: Option<String> = None;
    let mut move_req: Option<(String, f64, String)> = None;
    let mut note_edit = app.ov.note_edit.take();
    let mut note_save: Option<(String, String, bool)> = None;
    let mut mv_proj = std::mem::take(&mut app.ov.mv_proj);
    let mut mv_qty = std::mem::take(&mut app.ov.mv_qty);
    let mut mv_rid = std::mem::take(&mut app.ov.mv_rid);
    let proj_names: Vec<(String, usize)> = s.projects.iter().map(|p| (p.name.clone(), s.reserves.iter().filter(|r| r.project == p.name && r.holds()).count())).collect();
    let mut reserve_for: Option<String> = None;
    let mut history: Option<String> = None;
    let mut status_change: Option<(String, &'static str)> = None;
    let shown = items.len();
    fill_card(ui, |ui| {
    ui.horizontal(|ui| {
        ui.label(small(format!("Показано {shown} поз. · клік по назві розгортає резерви{}", if filtered { " (при фільтрі розгорнуто)" } else { "" })));
    });
    let tw = (ui.available_width() / 24.0) as i32;
    TableBuilder::new(ui).id_salt((file!(), tw))
        .striped(false)
        .resizable(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .sense(egui::Sense::hover())
        .column(Column::exact(62.0))
        .column(Column::remainder().at_least(170.0).clip(true))
        .column(Column::exact(64.0))
        .column(Column::exact(64.0))
        .column(Column::exact(64.0))
        .column(Column::initial(130.0).at_least(90.0).clip(true))
        .column(Column::initial(104.0).at_least(84.0).clip(true))
        .column(Column::remainder().at_least(80.0).clip(true))
        .column(Column::exact(114.0))
        .header(30.0, |mut h| {
            for t in ["Код", "Найменування", "Всього", "Вільно", "Резерв", "Проєкти / договір", "Дата / діє до", "Коментар", ""] {
                h.col(|ui| {
                    th(ui, t);
                });
            }
        })
        .body(|mut body| {
            for row in &rows {
                match row {
                    RowKind::Cat(c, n, f, r) => body.row(32.0, |mut row| {
                        row.col(|ui| {
                            cell_bg(ui, BAND_BG);
                            ui.label(RichText::new(ic::FOLDER_SIMPLE).size(16.0).color(ACCENT));
                        });
                        row.col(|ui| {
                            cell_bg(ui, BAND_BG);
                            ui.label(b(c.as_str()).color(ACCENT_D));
                            ui.label(small(format!("· {n} поз. · вільно на {} · у резерві на {}", money(*f), money(*r))));
                        });
                        for i in 0..7 {
                            row.col(|ui| {
                                cell_bg(ui, BAND_BG);
                                let _ = i;
                            });
                        }
                    }),
                    RowKind::Item(it, rs) => body.row(30.0, |mut row| {
                        let warn = it.reserved > 0.0 && it.reserved > it.qty + 1e-9;
                        let col = if warn { RED } else { TEXT };
                        row.col(|ui| {
                            ui.label(RichText::new(&it.id).size(12.5).color(if warn { RED } else { MUTED }));
                        });
                        row.col(|ui| {
                            let open = app.ov.expanded.contains(&it.id) || (filtered && !rs.is_empty());
                            let arrow = if rs.is_empty() { "     " } else if open { ic::CARET_DOWN } else { ic::CARET_RIGHT };
                            let r = label_tip(ui, egui::Label::new(RichText::new(format!("{arrow}  {}", it.name)).color(col)), true, &it.name);
                            if !rs.is_empty() && r.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if r.clicked() && !rs.is_empty() {
                                toggle = Some(it.id.clone());
                            }
                        });
                        row.col(|ui| {
                            ui.label(util::qty(it.qty));
                        });
                        row.col(|ui| {
                            let f = it.free();
                            if f > 0.0 {
                                pill(ui, &util::qty(f), GREEN, GREEN_SOFT);
                            } else {
                                ui.label(RichText::new(util::qty(f)).color(if f < 0.0 { RED } else { FAINT }));
                            }
                        });
                        row.col(|ui| {
                            ui.label(RichText::new(if it.reserved > 0.0 { util::qty(it.reserved) } else { "—".into() }).color(if it.reserved > 0.0 { ACCENT_D } else { FAINT }));
                        });
                        row.col(|ui| {
                            let mut ps: Vec<&str> = rs.iter().map(|r| r.project.as_str()).collect();
                            ps.sort();
                            ps.dedup();
                            ui.label(muted(ps.join(", ")));
                        });
                        row.col(|_| {});
                        row.col(|ui| {
                            note_cell(ui, &it.id, &it.note, false, &mut note_edit, &mut note_save);
                        });
                        row.col(|ui| {
                            if icon_btn(ui, ic::BOOKMARK_SIMPLE, "Поставити резерв").clicked() {
                                reserve_for = Some(it.id.clone());
                            }
                            if icon_btn(ui, ic::PENCIL_SIMPLE, "Змінити позицію: к-сть, ціна, назва, категорія").clicked() {
                                edit_item = Some((it.id.clone(), false));
                            }
                            if icon_btn(ui, ic::CLOCK_COUNTER_CLOCKWISE, "Історія позиції").clicked() {
                                history = Some(it.id.clone());
                            }
                            if icon_btn_danger(ui, ic::TRASH, "Видалити позицію").clicked() {
                                edit_item = Some((it.id.clone(), true));
                            }
                        });
                    }),
                    RowKind::Res(r) => body.row(28.0, |mut row| {
                        let exp = r.expired(&today);
                        let soft = Color32::from_rgb(250, 251, 253);
                        row.col(|ui| {
                            cell_bg(ui, soft);
                            ui.label(RichText::new(&r.rid).size(11.5).color(FAINT));
                        });
                        row.col(|ui| {
                            cell_bg(ui, soft);
                            ui.add_space(22.0);
                            ui.label(RichText::new(ic::ARROW_ELBOW_DOWN_RIGHT).color(FAINT));
                            if r.status == ST_ACTIVE {
                                let resp = ui.menu_button(RichText::new(format!("{}  {}", r.project, ic::CARET_DOWN)).color(ACCENT_D), |ui| {
                                    ui.set_min_width(300.0);
                                    ui.label(small(format!("Перенести резерв {} ({} шт.) на проєкт:", r.rid, util::qty(r.qty))));
                                    ui.horizontal(|ui| {
                                        field(ui, "скільки");
                                        if mv_rid != r.rid {
                                            mv_rid = r.rid.clone();
                                            mv_qty = util::qty(r.qty);
                                        }
                                        framed(ui, |ui| ui.add(egui::TextEdit::singleline(&mut mv_qty).frame(false).desired_width(70.0)));
                                        ui.label(small(format!("з {}", util::qty(r.qty))));
                                    });
                                    ui.separator();
                                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                                        for (p, n) in &proj_names {
                                            if p == &r.project {
                                                continue;
                                            }
                                            if ui.add(egui::Button::new(format!("{}  {}   {}", ic::ARROW_RIGHT, p, if *n > 0 { format!("· {n} рез.") } else { "· порожній".into() })).frame(false).min_size(egui::vec2(0.0, 26.0))).clicked() {
                                                move_req = Some((r.rid.clone(), util::parse_num(&mv_qty).unwrap_or(r.qty), p.clone()));
                                                ui.close_menu();
                                            }
                                        }
                                        });
                                    });
                                    ui.separator();
                                    ui.label(small("або новий проєкт (додасться в довідник):"));
                                    ui.horizontal(|ui| {
                                        let te = framed(ui, |ui| ui.add(egui::TextEdit::singleline(&mut mv_proj).frame(false).hint_text("назва проєкту").desired_width(180.0)));
                                        let go = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                        if (primary(ui, format!("{}  Перенести", ic::ARROW_RIGHT)).clicked() || go) && !mv_proj.trim().is_empty() {
                                            move_req = Some((r.rid.clone(), util::parse_num(&mv_qty).unwrap_or(r.qty), mv_proj.trim().to_string()));
                                            ui.close_menu();
                                        }
                                    });
                                });
                                resp.response.on_hover_text("Змінити проєкт резерву (весь або частину)");
                            } else {
                                ui.label(RichText::new(&r.project).color(TEXT));
                            }
                            if r.status == ST_WAIT || exp {
                                status_pill(ui, &r.status, exp);
                            }
                        });
                        row.col(|ui| cell_bg(ui, soft));
                        row.col(|ui| cell_bg(ui, soft));
                        row.col(|ui| {
                            cell_bg(ui, soft);
                            ui.label(RichText::new(util::qty(r.qty)).color(ACCENT_D));
                        });
                        row.col(|ui| {
                            cell_bg(ui, soft);
                            ui.label(RichText::new(&r.doc).size(12.5).color(MUTED));
                        });
                        row.col(|ui| {
                            cell_bg(ui, soft);
                            ui.label(RichText::new(format!("{}{}", util::fmt_date(&r.date), if r.until.is_empty() { String::new() } else { format!(" → {}", util::fmt_date(&r.until)) })).size(12.5).color(if exp { AMBER } else { MUTED }));
                        });
                        row.col(|ui| {
                            cell_bg(ui, soft);
                            note_cell(ui, &r.rid, &r.note, true, &mut note_edit, &mut note_save);
                        });
                        row.col(|ui| {
                            cell_bg(ui, soft);
                            if icon_btn(ui, ic::PENCIL_SIMPLE, "Редагувати резерв").clicked() {
                                edit_res = Some(r.rid.clone());
                            }
                            if r.status == ST_ACTIVE {
                                if icon_btn(ui, ic::TRUCK, "Відвантажено — чекає звіту бухгалтерії").clicked() {
                                    status_change = Some((r.rid.clone(), ST_WAIT));
                                }
                                if icon_btn_danger(ui, ic::X_CIRCLE, "Зняти резерв").clicked() {
                                    status_change = Some((r.rid.clone(), ST_OFF));
                                }
                            }
                        });
                    }),
                }
            }
        });
    });
    app.ov.note_edit = note_edit;
    if let Some((id, text, is_res)) = note_save {
        let r = if is_res { app.act(|db| crate::logic::set_reserve_note(db, &id, &text)) } else { app.act(|db| crate::logic::set_item_note(db, &id, &text)) };
        if r.is_some() {
            app.info = Some(format!("Коментар збережено ({id})"));
        }
    }
    app.ov.mv_proj = mv_proj;
    app.ov.mv_qty = mv_qty;
    app.ov.mv_rid = mv_rid;
    if let Some((rid, q, p)) = move_req {
        if let Some(m) = app.act(|db| crate::logic::move_reserve(db, &rid, q, &p, "")) {
            app.info = Some(m);
            app.ov.mv_proj.clear();
            app.ov.mv_qty.clear();
            app.ov.mv_rid.clear();
        }
    }
    if let Some((id, del)) = edit_item {
        app.item_dlg = super::items::ItemDialog::open(app, &id, del);
    }
    if let Some(rid) = edit_res {
        app.reserve_dlg = Some(ReserveDialog::edit(&app.snap, &rid));
    }
    if let Some(id) = toggle {
        if !app.ov.expanded.remove(&id) {
            app.ov.expanded.insert(id);
        }
    }
    if let Some(id) = reserve_for {
        app.reserve_dlg = Some(ReserveDialog::new(&app.snap, &id));
    }
    if let Some(id) = history {
        app.history = Some(id);
    }
    if let Some((rid, stt)) = status_change {
        if app.act(|db| crate::logic::set_status(db, &[rid.clone()], stt)).is_some() {
            app.info = Some(format!("Резерв {rid}: {}", if stt == ST_WAIT { "відвантажено, чекає звіту" } else { "знято" }));
        }
    }
}

/// Вікно історії позиції
pub fn history_window(app: &mut App, ctx: &egui::Context) {
    let Some(id) = app.history.clone() else { return };
    let Some(it) = app.snap.item(&id).cloned() else {
        app.history = None;
        return;
    };
    let log = app.db.as_ref().and_then(|db| db.journal(Some(&id), 500).ok()).unwrap_or_default();
    let mut open = true;
    egui::Window::new(b(format!("{}  Історія позиції {}", ic::CLOCK_COUNTER_CLOCKWISE, it.id))).open(&mut open).default_size([860.0, 560.0]).show(ctx, |ui| {
        ui.label(b(&it.name).size(16.0));
        ui.horizontal(|ui| {
            pill(ui, &format!("Всього {}", util::qty(it.qty)), TEXT, GRAY_SOFT);
            pill(ui, &format!("Вільно {}", util::qty(it.free())), GREEN, GREEN_SOFT);
            pill(ui, &format!("Резерв {}", util::qty(it.reserved)), ACCENT_D, ACCENT_SOFT);
            pill(ui, &format!("Ціна {}", money(it.price)), TEXT, GRAY_SOFT);
            if !it.category.is_empty() {
                pill(ui, &it.category, MUTED, GRAY_SOFT);
            }
        });
        ui.label(small(&it.updated));
        ui.separator();
        ui.label(b("Резерви"));
        egui::Grid::new("hist_res").striped(true).show(ui, |ui| {
            for h in ["ID", "Проєкт", "Договір", "К-сть", "Дата", "Діє до", "Статус"] {
                ui.label(small(h));
            }
            ui.end_row();
            for r in app.snap.reserves.iter().filter(|r| r.item_id == id) {
                ui.label(&r.rid);
                ui.label(&r.project);
                ui.label(&r.doc);
                ui.label(util::qty(r.qty));
                ui.label(util::fmt_date(&r.date));
                ui.label(util::fmt_date(&r.until));
                status_pill(ui, &r.status, r.expired(&util::today()));
                ui.end_row();
            }
        });
        ui.separator();
        ui.label(b(format!("Рух ({})", log.len())));
        egui::ScrollArea::vertical().id_salt("hist_log").max_height(280.0).show(ui, |ui| {
            egui::Grid::new("hist_log_g").striped(true).show(ui, |ui| {
                for e in &log {
                    ui.label(RichText::new(&e.ts).small());
                    ui.label(format!("{} {}", e.action, if e.reference.starts_with('R') { e.reference.as_str() } else { "" }));
                    ui.label(&e.details);
                    ui.label(small(&e.user));
                    ui.end_row();
                }
            });
        });
    });
    if !open {
        app.history = None;
    }
}

/// Клітинка коментаря: клік — редагувати, Enter або клік поза полем — зберегти, Esc — скасувати
fn note_cell(ui: &mut egui::Ui, id: &str, note: &str, is_res: bool, edit: &mut Option<(String, String, bool)>, save: &mut Option<(String, String, bool)>) {
    let editing = matches!(edit, Some((eid, _, r)) if eid == id && *r == is_res);
    if editing {
        let (_, text, _) = edit.as_mut().unwrap();
        let te = ui.add(egui::TextEdit::singleline(text).hint_text("коментар…").desired_width(ui.available_width() - 4.0));
        if !te.has_focus() && !te.lost_focus() {
            te.request_focus();
        }
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if esc {
            *edit = None;
        } else if te.lost_focus() {
            let (eid, t, r) = edit.take().unwrap();
            if t.trim() != note.trim() {
                *save = Some((eid, t, r));
            }
        }
    } else {
        let txt = if note.is_empty() { RichText::new(ic::CHAT_TEXT).size(14.0).color(egui::Color32::from_rgb(200, 206, 215)) } else { RichText::new(note).size(13.0).color(MUTED) };
        let tip = if note.is_empty() { "Додати коментар".to_string() } else { format!("{note}\n\n(клік — змінити)") };
        let r = label_tip(ui, egui::Label::new(txt).truncate(), true, tip);
        if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        if r.clicked() {
            *edit = Some((id.to_string(), note.to_string(), is_res));
        }
    }
}
