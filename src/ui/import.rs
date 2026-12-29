//! Імпорт звіту бухгалтерії: файл → попередній перегляд → застосування після підтвердження.

use super::{widgets::*, App};
use crate::logic::import::{self, Action, Preview};
use crate::util::{self, money};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

#[derive(Default)]
pub struct State {
    pub preview: Option<Preview>,
    pub only_changes: bool,
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let mut open = false;
    let has = app.im.preview.is_some();
    page_header(ui, ic::FILE_ARROW_DOWN, "Звіт бухгалтерії", "Залишки по рахунку або повна оборотно-сальдова відомість (рядки БО і Кіл.). Зміни застосовуються лише після підтвердження", |ui| {
        if has {
            if primary(ui, format!("{}  Відкрити інший звіт…", ic::FOLDER_OPEN)).clicked() {
                open = true;
            }
        }
    });
    if app.im.preview.is_none() {
        ui.add_space(40.0);
        card(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(30.0);
                ui.label(RichText::new(ic::FILE_XLS).size(64.0).color(ACCENT));
                ui.label(b("Відкрий файл звіту від бухгалтерії").size(17.0));
                ui.label(muted("Програма покаже, що зміниться. Нічого не застосовується без підтвердження."));
                ui.add_space(12.0);
                if primary(ui, format!("{}  Вибрати файл (xlsx / xls / ods)…", ic::FOLDER_OPEN)).clicked() {
                    open = true;
                }
                ui.add_space(30.0);
            });
        });
    }
    if open {
        if let Some(path) = rfd::FileDialog::new().add_filter("Excel", &["xlsx", "xlsm", "xls", "ods"]).pick_file() {
            match import::load_preview(app.db.as_ref().unwrap(), &path) {
                Ok(p) => app.im.preview = Some(p),
                Err(e) => app.error = Some(format!("{e:#}")),
            }
        }
        open = false;
    }
    let _ = open;
    let active: Vec<String> = app.snap.reserves.iter().filter(|r| r.status == crate::model::ST_ACTIVE).map(|r| r.item_id.clone()).collect();
    let only_changes = &mut app.im.only_changes;
    let Some(pv) = app.im.preview.as_mut() else {
        return;
    };
    let (changes, new, gone, warn) = import::stats(&pv.lines);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let w = ((ui.available_width() - 4.0 * 12.0) / 5.0).max(150.0);
        kpi(ui, w, ic::FILE_XLS, &pv.file, &format!("{} поз.", pv.total), ACCENT, ACCENT_SOFT);
        kpi(ui, w, ic::PENCIL_SIMPLE, "Зміни", &changes.to_string(), AMBER, AMBER_SOFT);
        kpi(ui, w, ic::SPARKLE, "Нові позиції", &new.to_string(), ACCENT_D, ACCENT_SOFT);
        kpi(ui, w, ic::MINUS_CIRCLE, "Зникли зі звіту", &gone.to_string(), MUTED, GRAY_SOFT);
        kpi(ui, w, ic::WARNING, "Попередження", &warn.to_string(), if warn > 0 { RED } else { GREEN }, if warn > 0 { RED_SOFT } else { GREEN_SOFT });
    });
    if !pv.note.is_empty() {
        ui.add_space(8.0);
        ui.label(if pv.note.contains('⚠') { RichText::new(&pv.note).color(RED) } else { muted(&pv.note) });
    }
    ui.add_space(10.0);
    let only = *only_changes;
    let idx: Vec<usize> = (0..pv.lines.len()).filter(|&i| !only || pv.lines[i].action != Action::Same).collect();
    let mut apply = false;
    let mut cancel = false;
    fill_card(ui, |ui| {
    ui.horizontal(|ui| {
        if primary(ui, format!("{}  Застосувати відмічене", ic::CHECK)).clicked() {
            apply = true;
        }
        if btn(ui, ic::X, "Скасувати").clicked() {
            cancel = true;
        }
        ui.add_space(10.0);
        ui.checkbox(only_changes, "Показувати лише зміни");
    });
    if gone > 0 {
        let mut full = pv.full;
        if ui.checkbox(&mut full, format!("Звіт — повний залишок складу: {gone} поз., яких у ньому немає, обнулити")).changed() {
            pv.set_full(full);
        }
        let held = active.iter().filter(|id| pv.lines.iter().any(|l| l.action == Action::Gone && &l.id == *id)).count();
        if pv.full && held > 0 {
            ui.checkbox(&mut pv.drop_reserves, format!("Також списати {held} активних резервів на ці позиції (товар уже відвантажено)"));
        }
    }
    let rr = pv.report_reserves();
    if rr > 0 {
        ui.checkbox(&mut pv.sync_reserves, format!("Актуалізувати резерви за звітом (колонки поруч із сумою): у звіті {rr}, решту активних ({} зараз) буде списано", active.len()));
    }
    let tw = (ui.available_width() / 24.0) as i32;
    TableBuilder::new(ui).id_salt((file!(), tw))
        .striped(true)
        .resizable(true)
        .sense(egui::Sense::hover())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(28.0))
        .column(Column::exact(140.0))
        .column(Column::exact(80.0))
        .column(Column::remainder().at_least(260.0).clip(true))
        .column(Column::exact(80.0))
        .column(Column::exact(80.0))
        .column(Column::exact(100.0))
        .column(Column::exact(70.0))
        .column(Column::initial(320.0).clip(true))
        .header(30.0, |mut h| {
            for t in ["", "Дія", "Код", "Найменування", "Було", "Стане", "Ціна стане", "Резерв", "Попередження"] {
                h.col(|ui| {
                    th(ui, t);
                });
            }
        })
        .body(|body| {
            body.rows(30.0, idx.len(), |mut row| {
                let l = &mut pv.lines[idx[row.index()]];
                let (col, soft) = if l.is_warn() { (RED, RED_SOFT) } else if l.action == Action::New { (ACCENT_D, ACCENT_SOFT) } else if l.action == Action::Same { (MUTED, GRAY_SOFT) } else { (AMBER, AMBER_SOFT) };
                row.col(|ui| {
                    ui.checkbox(&mut l.apply, "");
                });
                row.col(|ui| {
                    pill(ui, l.action.label(), col, soft);
                });
                row.col(|ui| {
                    if l.action == Action::New {
                        ui.add(egui::TextEdit::singleline(&mut l.id).hint_text("ID старої").desired_width(70.0)).on_hover_text("Якщо це перейменована стара позиція — впиши її код");
                    } else {
                        ui.label(&l.id);
                    }
                });
                row.col(|ui| {
                    label_tip(ui, egui::Label::new(&l.name), false, &l.name);
                });
                row.col(|ui| {
                    ui.label(if l.action == Action::New { String::new() } else { util::qty(l.was) });
                });
                row.col(|ui| {
                    ui.label(b(util::qty(l.will)));
                });
                row.col(|ui| {
                    ui.label(money(l.p_will));
                });
                row.col(|ui| {
                    let t = ui.label(if l.reserved > 0.0 { util::qty(l.reserved) } else { String::new() });
                    if let Some((p, q, d)) = &l.reserve {
                        t.on_hover_text(format!("У звіті: {p} · {} · {d}", util::qty(*q)));
                        ui.label(RichText::new(ic::BOOKMARK_SIMPLE).color(ACCENT)).on_hover_text(format!("У звіті: {p} · {} · {d}", util::qty(*q)));
                    }
                });
                row.col(|ui| {
                    if !l.warn.is_empty() {
                        label_tip(ui, egui::Label::new(RichText::new(&l.warn).size(12.5).color(col)), false, &l.warn);
                    }
                });
            });
        });
    });
    if apply {
        let pv = app.im.preview.take().unwrap();
        match app.act(|db| import::apply(db, &pv)) {
            Some(a) => {
                let conflicts = app.snap.items.iter().filter(|i| i.reserved > 0.0 && i.reserved > i.qty + 1e-9).count();
                let base: f64 = app.snap.items.iter().map(|i| i.qty * i.price).sum();
                let diff = util::r2(base) - util::r2(pv.report_sum);
                let check = if diff.abs() < 0.005 {
                    format!("Сума складу {} дорівнює звіту.", money(base))
                } else {
                    format!("Сума складу {}, у звіті {}, різниця {}: є позиції, яких немає у звіті або які не відмічено.", money(base), money(pv.report_sum), money(diff))
                };
                app.info = Some(format!(
                    "Імпорт застосовано.\n{check}\nЗмінено: {}, нових: {}, перейменовано: {}\nВідвантажених резервів закрито: {}{}{}{}",
                    a.changed,
                    a.new,
                    a.renamed,
                    a.closed_wait,
                    if a.res_new + a.res_off > 0 { format!("\nРезервів за звітом додано: {}, списано: {}", a.res_new, a.res_off) } else { String::new() },
                    if conflicts > 0 { format!("\n\n⚠ Позицій, де резерв більший за факт: {conflicts}. Закрий або зменш ці резерви (Огляд → «Резерв більший за факт»).") } else { String::new() },
                    if a.errors.is_empty() { String::new() } else { format!("\n\nПропущено:\n{}", a.errors.join("\n")) }
                ));
            }
            None => app.im.preview = Some(pv),
        }
    } else if cancel {
        app.im.preview = None;
    }
}
