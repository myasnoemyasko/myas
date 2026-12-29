//! Резерви: список з фільтрами, масові дії, діалог створення / редагування резерву.

use super::{widgets::*, App};
use crate::db::Snapshot;
use crate::logic::{self, NewReserve};
use crate::model::*;
use crate::util::{self, norm};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::collections::HashSet;

pub struct State {
    pub search: String,
    pub status: String,
    pub project: String,
    pub selected: HashSet<String>,
}
impl Default for State {
    fn default() -> Self {
        State { search: String::new(), status: ST_ACTIVE.into(), project: String::new(), selected: HashSet::new() }
    }
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let today = util::today();
    let st = &mut app.rs;
    let s = &app.snap;
    let focus = std::mem::take(&mut app.focus_search);
    let mut new_res = false;
    page_header(ui, ic::BOOKMARK_SIMPLE, "Резерви", "Під які проєкти відкладено товар. Відвантажене чекає звіту бухгалтерії і списується автоматично", |ui| {
        if primary(ui, format!("{}  Новий резерв", ic::PLUS)).clicked() {
            new_res = true;
        }
    });
    card_frame().inner_margin(egui::Margin::symmetric(12.0, 8.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let r = search_box(ui, &mut st.search, "товар, код, договір…", 300.0);
            if focus {
                r.request_focus();
            }
            ui.label(RichText::new(ic::FUNNEL_SIMPLE).color(FAINT));
            egui::ComboBox::from_id_salt("rs_status").width(220.0).selected_text(if st.status.is_empty() { "Усі статуси" } else { &st.status }).show_ui(ui, |ui| {
                ui.selectable_value(&mut st.status, String::new(), "Усі статуси");
                for x in STATUSES {
                    ui.selectable_value(&mut st.status, x.to_string(), x);
                }
            });
            egui::ComboBox::from_id_salt("rs_proj").width(200.0).selected_text(if st.project.is_empty() { "Усі проєкти" } else { &st.project }).show_ui(ui, |ui| {
                ui.selectable_value(&mut st.project, String::new(), "Усі проєкти");
                for p in &s.projects {
                    ui.selectable_value(&mut st.project, p.name.clone(), &p.name);
                }
            });
        });
    });
    ui.add_space(10.0);
    let words: Vec<String> = norm(&st.search).split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
    let list: Vec<&Reserve> = s
        .reserves
        .iter()
        .filter(|r| (st.status.is_empty() || r.status == st.status) && (st.project.is_empty() || r.project == st.project))
        .filter(|r| {
            if words.is_empty() {
                return true;
            }
            let name = s.item(&r.item_id).map(|i| i.name.as_str()).unwrap_or("");
            let h = norm(&format!("{} {} {} {} {}", r.rid, r.item_id, name, r.doc, r.project));
            words.iter().all(|w| h.contains(w.as_str()))
        })
        .collect();
    let mut action: Option<&'static str> = None;
    let mut toggle_all: Option<bool> = None;
    let list_ids: Vec<String> = list.iter().map(|r| r.rid.clone()).collect();
    let mut edit: Option<String> = None;
    let all_sel = !list.is_empty() && list.iter().all(|r| st.selected.contains(&r.rid));
    fill_card(ui, |ui| {
    ui.horizontal(|ui| {
        ui.label(small(format!("Знайдено {} · виділено {}", list.len(), st.selected.len())));
        ui.add_space(10.0);
        let any = !st.selected.is_empty();
        if ui.add_enabled(any, egui::Button::new(format!("{}  Відвантажено", ic::TRUCK))).on_hover_text("Позначити відвантаженим — чекає звіту бухгалтерії").clicked() {
            action = Some(ST_WAIT);
        }
        if ui.add_enabled(any, egui::Button::new(format!("{}  Зняти резерв", ic::X_CIRCLE))).clicked() {
            action = Some(ST_OFF);
        }
        if any && ui.add(egui::Button::new(RichText::new("Зняти виділення").color(MUTED)).frame(false)).clicked() {
            st.selected.clear();
        }
    });
    let tw = (ui.available_width() / 24.0) as i32;
    TableBuilder::new(ui).id_salt((file!(), tw))
        .striped(true)
        .resizable(true)
        .sense(egui::Sense::hover())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(28.0))
        .column(Column::exact(64.0))
        .column(Column::remainder().at_least(200.0).clip(true))
        .column(Column::exact(70.0))
        .column(Column::initial(120.0).clip(true))
        .column(Column::initial(140.0).clip(true))
        .column(Column::exact(86.0))
        .column(Column::exact(86.0))
        .column(Column::initial(170.0).clip(true))
        .column(Column::exact(60.0))
        .header(30.0, |mut h| {
            h.col(|ui| {
                th(ui, "");
                let mut a = all_sel;
                if ui.checkbox(&mut a, "").on_hover_text("Виділити всі знайдені").changed() {
                    toggle_all = Some(a);
                }
            });
            for t in ["ID", "Товар", "К-сть", "Проєкт", "Договір", "Дата", "Діє до", "Статус", ""] {
                h.col(|ui| {
                    th(ui, t);
                });
            }
        })
        .body(|body| {
            body.rows(30.0, list.len(), |mut row| {
                let r = list[row.index()];
                let exp = r.expired(&today);
                row.col(|ui| {
                    let mut on = st.selected.contains(&r.rid);
                    if ui.checkbox(&mut on, "").changed() {
                        if on {
                            st.selected.insert(r.rid.clone());
                        } else {
                            st.selected.remove(&r.rid);
                        }
                    }
                });
                row.col(|ui| {
                    ui.label(RichText::new(&r.rid).size(12.5).color(MUTED));
                });
                row.col(|ui| {
                    let name = s.item(&r.item_id).map(|i| i.name.clone()).unwrap_or_default();
                    ui.label(RichText::new(&r.item_id).size(12.5).color(FAINT));
                    label_tip(ui, egui::Label::new(&name), false, &name);
                });
                row.col(|ui| {
                    ui.label(b(util::qty(r.qty)));
                });
                row.col(|ui| {
                    ui.label(&r.project);
                });
                row.col(|ui| {
                    ui.label(muted(&r.doc));
                });
                row.col(|ui| {
                    ui.label(util::fmt_date(&r.date));
                });
                row.col(|ui| {
                    ui.label(RichText::new(util::fmt_date(&r.until)).color(if exp { AMBER } else { TEXT }));
                });
                row.col(|ui| {
                    status_pill(ui, &r.status, exp);
                });
                row.col(|ui| {
                    if icon_btn(ui, ic::PENCIL_SIMPLE, "Редагувати").clicked() {
                        edit = Some(r.rid.clone());
                    }
                });
            });
        });
    });
    if let Some(on) = toggle_all {
        if on {
            app.rs.selected.extend(list_ids);
        } else {
            app.rs.selected.clear();
        }
    }
    if new_res {
        app.reserve_dlg = Some(ReserveDialog::new(&app.snap, ""));
    }
    if let Some(stt) = action {
        let rids: Vec<String> = app.rs.selected.iter().cloned().collect();
        if let Some(n) = app.act(|db| logic::set_status(db, &rids, stt)) {
            app.info = Some(format!("Оновлено резервів: {n}{}", if n < rids.len() { " (неактивні пропущено)" } else { "" }));
            app.rs.selected.clear();
        }
    }
    if let Some(rid) = edit {
        app.reserve_dlg = Some(ReserveDialog::edit(&app.snap, &rid));
    }
}

/// Діалог нового резерву або редагування наявного
pub struct ReserveDialog {
    pub rid: Option<String>,
    pub item: String,
    pub query: String,
    pub qty: String,
    pub project: String,
    pub doc: String,
    pub until: String,
    pub note: String,
    pub status: String,
    pub force: bool,
    pub msg: String,
    pub pick_mode: bool,
}
impl ReserveDialog {
    pub fn new(_s: &Snapshot, item: &str) -> Self {
        ReserveDialog { rid: None, item: item.into(), query: String::new(), qty: String::new(), project: String::new(), doc: String::new(), until: String::new(), note: String::new(), status: ST_ACTIVE.into(), force: false, msg: String::new(), pick_mode: false }
    }
    pub fn edit(s: &Snapshot, rid: &str) -> Self {
        let r = s.reserves.iter().find(|r| r.rid == rid).cloned().unwrap_or_default();
        ReserveDialog { rid: Some(r.rid.clone()), item: r.item_id.clone(), query: String::new(), qty: util::qty(r.qty), project: r.project.clone(), doc: r.doc.clone(), until: util::fmt_date(&r.until), note: r.note.clone(), status: r.status.clone(), force: true, msg: String::new(), pick_mode: false }
    }
}

pub fn dialog(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.reserve_dlg.take() else { return };
    let mut open = true;
    let mut save = false;
    let title = if d.rid.is_some() { format!("{}  Резерв {}", ic::PENCIL_SIMPLE, d.rid.as_deref().unwrap_or("")) } else { format!("{}  Поставити резерв", ic::BOOKMARK_SIMPLE) };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return;
    }
    egui::Window::new(b(title).size(16.0)).open(&mut open).collapsible(false).default_width(640.0).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
        ui.set_width(560.0);
        if d.rid.is_none() && (d.item.is_empty() || !d.query.is_empty() || d.pick_mode) {
            d.pick_mode = true;
            field(ui, "Товар");
            item_picker(ui, "rd_item", &app.snap, &mut d.query, &mut d.item, false);
        } else if let Some(it) = app.snap.item(&d.item) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&it.id).color(MUTED));
                label_tip(ui, egui::Label::new(b(&it.name).size(15.0)).truncate(), false, &it.name);
            });
            if d.rid.is_none() && ui.add(egui::Button::new(RichText::new("змінити товар").color(ACCENT)).frame(false)).clicked() {
                d.pick_mode = true;
            }
        }
        if let Some(it) = app.snap.item(&d.item) {
            ui.horizontal(|ui| {
                pill(ui, &format!("Всього {}", util::qty(it.qty)), TEXT, GRAY_SOFT);
                pill(ui, &format!("Вільно {}", util::qty(it.free())), GREEN, GREEN_SOFT);
                pill(ui, &format!("У резерві {}", util::qty(it.reserved)), ACCENT_D, ACCENT_SOFT);
            });
            ui.add_space(4.0);
        }
        egui::Grid::new("rd_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            field(ui, "Кількість");
            ui.add(egui::TextEdit::singleline(&mut d.qty).desired_width(120.0));
            ui.end_row();
            field(ui, "Проєкт");
            project_field(ui, "rd_proj", &app.snap, &mut d.project, &mut d.doc);
            ui.end_row();
            field(ui, "Договір / рахунок");
            ui.add(egui::TextEdit::singleline(&mut d.doc).desired_width(300.0));
            ui.end_row();
            field(ui, "Діє до");
            ui.add(egui::TextEdit::singleline(&mut d.until).hint_text("дд.мм.рррр (необов'язково)").desired_width(160.0));
            ui.end_row();
            field(ui, "Примітка");
            ui.add(egui::TextEdit::singleline(&mut d.note).desired_width(300.0));
            ui.end_row();
            if d.rid.is_some() {
                field(ui, "Статус");
                egui::ComboBox::from_id_salt("rd_status").selected_text(&d.status).show_ui(ui, |ui| {
                    for x in STATUSES {
                        ui.selectable_value(&mut d.status, x.to_string(), x);
                    }
                });
                ui.end_row();
            }
        });
        if d.rid.is_none() {
            ui.checkbox(&mut d.force, "Дозволити більше, ніж вільно");
        }
        if !d.msg.is_empty() {
            ui.label(RichText::new(format!("{}  {}", ic::WARNING, d.msg)).color(RED));
        }
        ui.add_space(6.0);
        ui.separator();
        ui.horizontal(|ui| {
            if primary(ui, format!("{}  Зберегти", ic::FLOPPY_DISK)).on_hover_text("Ctrl+Enter").clicked() || ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) {
                save = true;
            }
            ui.label(small("Esc — закрити"));
        });
    });
    if save {
        let qty = util::parse_num(&d.qty).unwrap_or(0.0);
        let until = util::parse_date(&d.until).unwrap_or_default();
        if !d.until.trim().is_empty() && until.is_empty() {
            d.msg = "Дата у форматі дд.мм.рррр".into();
        } else if let Some(rid) = d.rid.clone() {
            let mut r = app.snap.reserves.iter().find(|r| r.rid == rid).cloned().unwrap_or_default();
            r.qty = qty;
            r.project = d.project.trim().into();
            r.doc = d.doc.trim().into();
            r.until = until;
            r.note = d.note.clone();
            if r.status != d.status {
                r.closed = if d.status == ST_ACTIVE { String::new() } else { util::today() };
                r.status = d.status.clone();
            }
            if app.act(|db| {
                db.ensure_project(&r.project, &r.doc)?;
                db.upsert_reserve(&r)?;
                db.log("Резерв змінено", &r.rid, &format!("{} · {} · {} · {}", r.item_id, util::qty(r.qty), r.project, r.status), &r.item_id)
            })
            .is_some()
            {
                open = false;
            }
        } else {
            let n = NewReserve { item_id: d.item.clone(), qty, project: d.project.clone(), doc: d.doc.clone(), until, note: d.note.clone(), force: d.force };
            match app.db.as_mut().map(|db| logic::add_reserve(db, &n)) {
                Some(Ok(rid)) => {
                    app.reload();
                    app.info = Some(format!("Додано резерв {rid}"));
                    open = false;
                }
                Some(Err(e)) => d.msg = format!("{e:#}"),
                None => {}
            }
        }
    }
    if open {
        app.reserve_dlg = Some(d);
    }
}
