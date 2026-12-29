//! Створені списки для бухгалтерії: відкрити файл, скасувати список (резерви повертаються, як були).

use super::{widgets::*, App};
use crate::logic::lists;
use crate::model::Doc;
use crate::util::{money, norm};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

#[derive(Default)]
pub struct State {
    pub search: String,
    pub cancel: Option<Doc>,
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    page_header(ui, ic::FILES, "Створені списки", "Усі сформовані файли для бухгалтерії. Скасування повертає резерви й вільний залишок, як були до списку", |_| {});
    let docs = app.db.as_ref().and_then(|d| d.docs().ok()).unwrap_or_default();
    let focus = std::mem::take(&mut app.focus_search);
    card_frame().inner_margin(egui::Margin::symmetric(12.0, 8.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let r = search_box(ui, &mut app.dc.search, "файл або проєкт…", 380.0);
        if focus {
            r.request_focus();
        }
    });
    ui.add_space(10.0);
    let q = norm(&app.dc.search);
    let rows: Vec<&Doc> = docs.iter().filter(|d| q.is_empty() || norm(&format!("{} {}", d.file, d.project)).contains(&q)).collect();
    if rows.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            ui.label(RichText::new(ic::FILES).size(48.0).color(FAINT));
            ui.label(muted(if docs.is_empty() { "Ще не створено жодного списку" } else { "Нічого не знайдено" }));
        });
        return;
    }
    let mut cancel: Option<Doc> = None;
    fill_card(ui, |ui| {
        let tw = (ui.available_width() / 24.0) as i32;
        TableBuilder::new(ui)
            .id_salt((file!(), tw))
            .striped(true)
            .resizable(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(140.0))
            .column(Column::remainder().at_least(260.0).clip(true))
            .column(Column::initial(170.0).clip(true))
            .column(Column::exact(130.0))
            .column(Column::exact(150.0))
            .column(Column::exact(210.0))
            .header(30.0, |mut h| {
                for t in ["Коли", "Файл", "Проєкт", "Сума з ПДВ", "Стан", ""] {
                    h.col(|ui| {
                        th(ui, t);
                    });
                }
            })
            .body(|body| {
                body.rows(32.0, rows.len(), |mut row| {
                    let d = rows[row.index()];
                    let path = std::path::Path::new(&d.path);
                    row.col(|ui| {
                        ui.label(small(&d.ts)).on_hover_text(&d.user);
                    });
                    row.col(|ui| {
                        label_tip(ui, egui::Label::new(&d.file), false, &d.path);
                    });
                    row.col(|ui| {
                        ui.label(if d.project.is_empty() { "вільний залишок" } else { &d.project });
                    });
                    row.col(|ui| {
                        ui.label(b(money(d.total)));
                    });
                    row.col(|ui| {
                        if !d.active() {
                            pill(ui, "Скасовано", RED, RED_SOFT);
                        } else if d.shipped {
                            pill(ui, "Відвантажено", AMBER, AMBER_SOFT);
                        } else {
                            pill(ui, "Лише файл", MUTED, GRAY_SOFT);
                        }
                    });
                    row.col(|ui| {
                        if icon_btn(ui, ic::FILE_XLS, "Відкрити файл").clicked() {
                            match lists::locate(d) {
                                Some(p) => open_path(&p),
                                None => app.error = Some(format!("Файлу немає на місці: {}", d.path)),
                            }
                        }
                        if icon_btn(ui, ic::FOLDER_OPEN, "Відкрити папку зі списком").clicked() {
                            match path.parent().filter(|p| p.is_dir()) {
                                Some(p) => open_path(p),
                                None => app.error = Some(format!("Папки немає на місці: {}", d.path)),
                            }
                        }
                        if d.active() && ui.button("Скасувати список").clicked() {
                            cancel = Some(d.clone());
                        }
                    });
                });
            });
    });
    if cancel.is_some() {
        app.dc.cancel = cancel;
    }
}

pub fn dialog(app: &mut App, ctx: &egui::Context) {
    let Some(d) = app.dc.cancel.clone() else { return };
    let (mut keep, mut go) = (true, false);
    egui::Window::new(b(format!("{}  Скасувати список?", ic::ARROW_U_UP_LEFT))).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_max_width(540.0);
        ui.label(b(&d.file));
        ui.label(format!("{} грн з ПДВ", money(d.total)));
        ui.add_space(6.0);
        ui.label(if d.shipped { "Резерви й вільний залишок повернуться у стан, який був до цього списку." } else { "Список був без відвантаження, тож резерви не зміняться." });
        ui.label(small("Файл отримає позначку «СКАСОВАНО», щоб його не переплутати. Дія записується в журнал."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            go = primary(ui, "Так, скасувати список").clicked();
            if ui.button("Ні, лишити").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                keep = false;
            }
        });
    });
    if go {
        if let Some(c) = app.act(|db| lists::cancel(db, d.id)) {
            app.info = Some(format!("Список скасовано. Повернуто резервів: {}, прибрано: {}{}", c.restored, c.removed, c.file_warn.map(|w| format!("\nУвага: {w}")).unwrap_or_default()));
        }
        keep = false;
    }
    if !keep {
        app.dc.cancel = None;
    }
}
