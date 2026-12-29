//! Довідники (проєкти, категорії) і журнал дій.

use super::{widgets::*, App};
use crate::logic::{self, categories};
use crate::model::*;
use crate::util::norm;
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct State {
    /// редагування проєктів: (стара назва, нова назва, договір, примітка)
    pub projects: Vec<(String, String, String, String)>,
    pub cats: Vec<Category>,
    pub loaded: bool,
    pub new_cat: String,
    pub new_proj: String,
    pub new_doc: String,
    pub del_proj: Option<String>,
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    if !app.rf.loaded {
        app.rf.projects = app.snap.projects.iter().map(|p| (p.name.clone(), p.name.clone(), p.doc.clone(), p.note.clone())).collect();
        app.rf.cats = app.snap.categories.clone();
        app.rf.loaded = true;
    }
    let mut save_proj: Option<usize> = None;
    let mut save_cats = false;
    let mut auto = false;
    let mut del_cat: Option<usize> = None;
    let mut del_proj: Option<String> = None;
    let mut add_proj = false;
    page_header(ui, ic::TAG, "Проєкти й категорії", "Довідники. Зміна назви проєкту чи договору переноситься в усі його резерви", |_| {});
    let wide = ui.available_width() > 1250.0;
    if wide {
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        card(ui, |ui| {
        ui.label(b("Проєкти").size(15.0));
        ui.label(small("Зміна назви чи договору переноситься в усі резерви проєкту."));
        egui::ScrollArea::vertical().auto_shrink([false, true]).id_salt("rf_proj").max_height(520.0).show(ui, |ui| {
            egui::Grid::new("rf_pg").striped(true).num_columns(4).show(ui, |ui| {
                ui.label(small("Проєкт"));
                ui.label(small("Договір / рахунок"));
                ui.label(small("Активних"));
                ui.label(small(""));
                ui.end_row();
                for (i, p) in app.rf.projects.iter_mut().enumerate() {
                    ui.add_sized([180.0, 24.0], egui::TextEdit::singleline(&mut p.1));
                    ui.add_sized([(ui.available_width() - 110.0).clamp(160.0, 300.0), 24.0], egui::TextEdit::singleline(&mut p.2));
                    pill(ui, &app.snap.reserves.iter().filter(|r| r.project == p.0 && r.status == ST_ACTIVE).count().to_string(), ACCENT_D, ACCENT_SOFT);
                    let changed = p.0 != p.1 || app.snap.projects.iter().find(|x| x.name == p.0).map(|x| x.doc != p.2).unwrap_or(true);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(changed, egui::Button::new(ic::FLOPPY_DISK)).on_hover_text("Зберегти й перенести в резерви").clicked() {
                            save_proj = Some(i);
                        }
                        if icon_btn_danger(ui, ic::TRASH, "Видалити проєкт").clicked() {
                            del_proj = Some(p.0.clone());
                        }
                    });
                    ui.end_row();
                }
            });
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let r1 = ui.add(egui::TextEdit::singleline(&mut app.rf.new_proj).hint_text("новий проєкт").desired_width(180.0));
            ui.add(egui::TextEdit::singleline(&mut app.rf.new_doc).hint_text("договір / рахунок").desired_width(170.0));
            let enter = r1.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if primary(ui, format!("{}  Додати", ic::PLUS)).clicked() || enter {
                add_proj = true;
            }
        });
        });
        let ui = &mut cols[1];
        card(ui, |ui| {
        ui.label(b("Категорії").size(15.0));
        ui.label(small("Ключові слова через кому; спрацьовує перший збіг зверху вниз (порядок — число зліва)."));
        egui::ScrollArea::vertical().auto_shrink([false, true]).id_salt("rf_cat").max_height(440.0).show(ui, |ui| {
            egui::Grid::new("rf_cg").striped(true).num_columns(5).show(ui, |ui| {
                for h in ["№", "Категорія", "Ключові слова", "Поз.", ""] {
                    ui.label(small(h));
                }
                ui.end_row();
                for (i, c) in app.rf.cats.iter_mut().enumerate() {
                    ui.add(egui::DragValue::new(&mut c.ord).range(0..=999));
                    ui.add_sized([150.0, 24.0], egui::TextEdit::singleline(&mut c.name));
                    ui.add_sized([(ui.available_width() - 90.0).clamp(180.0, 420.0), 44.0], egui::TextEdit::multiline(&mut c.keywords));
                    ui.label(app.snap.items.iter().filter(|it| it.category == c.name).count().to_string());
                    if icon_btn_danger(ui, ic::TRASH, "Видалити категорію").clicked() {
                        del_cat = Some(i);
                    }
                    ui.end_row();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.rf.new_cat).hint_text("нова категорія").desired_width(160.0));
            if ui.button(ic::PLUS).clicked() && !app.rf.new_cat.trim().is_empty() {
                let ord = app.rf.cats.iter().map(|c| c.ord).max().unwrap_or(0) + 1;
                app.rf.cats.push(Category { name: app.rf.new_cat.trim().into(), keywords: String::new(), ord });
                app.rf.new_cat.clear();
            }
            if primary(ui, format!("{}  Зберегти", ic::FLOPPY_DISK)).clicked() {
                save_cats = true;
            }
            if btn(ui, ic::MAGIC_WAND, "Розставити порожнім").clicked() {
                auto = true;
            }
        });
        });
    });
    } else {
    egui::ScrollArea::vertical().id_salt("rf_narrow").show(ui, |ui| {
        card(ui, |ui| {
        ui.label(b("Проєкти").size(15.0));
        ui.label(small("Зміна назви чи договору переноситься в усі резерви проєкту."));
        egui::ScrollArea::vertical().auto_shrink([false, true]).id_salt("rf_proj").max_height(520.0).show(ui, |ui| {
            egui::Grid::new("rf_pg").striped(true).num_columns(4).show(ui, |ui| {
                ui.label(small("Проєкт"));
                ui.label(small("Договір / рахунок"));
                ui.label(small("Активних"));
                ui.label(small(""));
                ui.end_row();
                for (i, p) in app.rf.projects.iter_mut().enumerate() {
                    ui.add_sized([180.0, 24.0], egui::TextEdit::singleline(&mut p.1));
                    ui.add_sized([(ui.available_width() - 110.0).clamp(160.0, 300.0), 24.0], egui::TextEdit::singleline(&mut p.2));
                    pill(ui, &app.snap.reserves.iter().filter(|r| r.project == p.0 && r.status == ST_ACTIVE).count().to_string(), ACCENT_D, ACCENT_SOFT);
                    let changed = p.0 != p.1 || app.snap.projects.iter().find(|x| x.name == p.0).map(|x| x.doc != p.2).unwrap_or(true);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(changed, egui::Button::new(ic::FLOPPY_DISK)).on_hover_text("Зберегти й перенести в резерви").clicked() {
                            save_proj = Some(i);
                        }
                        if icon_btn_danger(ui, ic::TRASH, "Видалити проєкт").clicked() {
                            del_proj = Some(p.0.clone());
                        }
                    });
                    ui.end_row();
                }
            });
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let r1 = ui.add(egui::TextEdit::singleline(&mut app.rf.new_proj).hint_text("новий проєкт").desired_width(180.0));
            ui.add(egui::TextEdit::singleline(&mut app.rf.new_doc).hint_text("договір / рахунок").desired_width(170.0));
            let enter = r1.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if primary(ui, format!("{}  Додати", ic::PLUS)).clicked() || enter {
                add_proj = true;
            }
        });
        });
        ui.add_space(10.0);
        card(ui, |ui| {
        ui.label(b("Категорії").size(15.0));
        ui.label(small("Ключові слова через кому; спрацьовує перший збіг зверху вниз (порядок — число зліва)."));
        egui::ScrollArea::vertical().auto_shrink([false, true]).id_salt("rf_cat").max_height(440.0).show(ui, |ui| {
            egui::Grid::new("rf_cg").striped(true).num_columns(5).show(ui, |ui| {
                for h in ["№", "Категорія", "Ключові слова", "Поз.", ""] {
                    ui.label(small(h));
                }
                ui.end_row();
                for (i, c) in app.rf.cats.iter_mut().enumerate() {
                    ui.add(egui::DragValue::new(&mut c.ord).range(0..=999));
                    ui.add_sized([150.0, 24.0], egui::TextEdit::singleline(&mut c.name));
                    ui.add_sized([(ui.available_width() - 90.0).clamp(180.0, 420.0), 44.0], egui::TextEdit::multiline(&mut c.keywords));
                    ui.label(app.snap.items.iter().filter(|it| it.category == c.name).count().to_string());
                    if icon_btn_danger(ui, ic::TRASH, "Видалити категорію").clicked() {
                        del_cat = Some(i);
                    }
                    ui.end_row();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.rf.new_cat).hint_text("нова категорія").desired_width(160.0));
            if ui.button(ic::PLUS).clicked() && !app.rf.new_cat.trim().is_empty() {
                let ord = app.rf.cats.iter().map(|c| c.ord).max().unwrap_or(0) + 1;
                app.rf.cats.push(Category { name: app.rf.new_cat.trim().into(), keywords: String::new(), ord });
                app.rf.new_cat.clear();
            }
            if primary(ui, format!("{}  Зберегти", ic::FLOPPY_DISK)).clicked() {
                save_cats = true;
            }
            if btn(ui, ic::MAGIC_WAND, "Розставити порожнім").clicked() {
                auto = true;
            }
        });
        });
    });
    }
    if add_proj {
        let (n, d) = (app.rf.new_proj.clone(), app.rf.new_doc.clone());
        if app.act(|db| logic::add_project(db, &n, &d)).is_some() {
            app.info = Some(format!("Проєкт «{}» додано", n.trim()));
            app.rf.new_proj.clear();
            app.rf.new_doc.clear();
            app.rf.loaded = false;
        }
    }
    if let Some(p) = del_proj {
        app.rf.del_proj = Some(p);
    }
    if let Some(p) = app.rf.del_proj.clone() {
        let mut keep = true;
        egui::Window::new(b(format!("{}  Видалити проєкт?", ic::TRASH))).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ui.ctx(), |ui| {
            let act: Vec<&Reserve> = app.snap.reserves.iter().filter(|r| r.project == p && r.status == ST_ACTIVE).collect();
            let sum: f64 = act.iter().filter_map(|r| app.snap.item(&r.item_id).map(|i| i.price * r.qty)).sum();
            let n = act.len();
            let mut go: Option<&str> = None;
            ui.set_max_width(520.0);
            if n == 0 {
                ui.label(format!("Активних резервів у проєкті «{p}» немає. Його буде прибрано з довідника, історія резервів лишається."));
                ui.add_space(6.0);
                if primary(ui, "Видалити проєкт").clicked() {
                    go = Some(ST_OFF);
                }
            } else {
                ui.label(b(format!("У проєкті «{p}» {n} активних резервів на {} грн. Що з ними зробити?", crate::util::money(sum))));
                ui.add_space(6.0);
                if primary(ui, "Списати резерви і видалити проєкт").clicked() {
                    go = Some(ST_DONE);
                }
                ui.label(small("Товар уже відвантажено на об'єкт — резерви закриваються як «Відвантажено»."));
                ui.add_space(6.0);
                if ui.button("Зняти резерви і видалити проєкт").clicked() {
                    go = Some(ST_OFF);
                }
                ui.label(small("Товар лишається на складі й стає вільним — резерви закриваються як «Знято»."));
            }
            ui.add_space(6.0);
            if btn(ui, ic::ARROW_U_UP_LEFT, "Скасувати").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                keep = false;
            }
            if let Some(st) = go {
                if let Some(k) = app.act(|db| logic::close_project(db, &p, st)) {
                    app.info = Some(format!("Проєкт «{p}» видалено. Резервів закрито: {k}"));
                    app.rf.loaded = false;
                }
                keep = false;
            }
        });
        if !keep {
            app.rf.del_proj = None;
        }
    }
    if let Some(i) = del_cat {
        let name = app.rf.cats.remove(i).name;
        app.act(|db| db.delete_category(&name));
    }
    if let Some(i) = save_proj {
        let (old, name, doc, note) = app.rf.projects[i].clone();
        let p = Project { name: name.trim().into(), doc: doc.trim().into(), note };
        if let Some(n) = app.act(|db| logic::update_project(db, &old, &p)) {
            app.info = Some(format!("Проєкт «{}» збережено. Оновлено резервів: {n}", p.name));
            app.rf.loaded = false;
        }
    }
    if save_cats {
        let cats = app.rf.cats.clone();
        let before: Vec<String> = app.snap.categories.iter().map(|c| c.name.clone()).collect();
        if app
            .act(|db| {
                db.tx(|db| {
                    for n in before.iter().filter(|n| !cats.iter().any(|c| &c.name == *n)) {
                        db.delete_category(n)?;
                    }
                    for c in &cats {
                        db.upsert_category(c)?;
                    }
                    Ok(())
                })
            })
            .is_some()
        {
            app.info = Some("Категорії збережено".into());
            app.rf.loaded = false;
        }
    }
    if auto {
        let cats = app.snap.categories.clone();
        let items: Vec<Item> = app.snap.items.iter().filter(|i| i.category.is_empty()).cloned().collect();
        if let Some(n) = app.act(|db| {
            db.tx(|db| {
                for mut it in items.clone() {
                    it.category = categories::auto(&cats, &it.name);
                    db.upsert_item(&it)?;
                }
                Ok(items.len())
            })
        }) {
            app.info = Some(format!("Категорії розставлено: {n} позицій"));
        }
    }
}

pub fn journal_ui(app: &mut App, ui: &mut egui::Ui) {
    page_header(ui, ic::CLOCK_COUNTER_CLOCKWISE, "Журнал дій", "Хто, коли і що змінив — останні 3000 записів", |_| {});
    let focus = std::mem::take(&mut app.focus_search);
    card_frame().inner_margin(egui::Margin::symmetric(12.0, 8.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let r = search_box(ui, &mut app.jr, "фільтр: дія, код, проєкт, користувач…", 380.0);
        if focus {
            r.request_focus();
        }
    });
    ui.add_space(10.0);
    let log = app.db.as_ref().and_then(|db| db.journal(None, 3000).ok()).unwrap_or_default();
    let q = norm(&app.jr);
    let rows: Vec<&LogEntry> = log.iter().filter(|e| q.is_empty() || norm(&format!("{} {} {} {} {}", e.action, e.reference, e.details, e.user, e.item_id)).contains(&q)).collect();
    fill_card(ui, |ui| {
    ui.label(small(format!("Записів: {}", rows.len())));
    let tw = (ui.available_width() / 24.0) as i32;
    egui_extras::TableBuilder::new(ui).id_salt((file!(), tw))
        .striped(true)
        .resizable(true)
        .column(egui_extras::Column::exact(150.0))
        .column(egui_extras::Column::exact(130.0))
        .column(egui_extras::Column::initial(280.0).clip(true))
        .column(egui_extras::Column::exact(70.0))
        .column(egui_extras::Column::remainder().clip(true))
        .header(30.0, |mut h| {
            for t in ["Коли", "Хто", "Дія", "Код", "Деталі"] {
                h.col(|ui| {
                    th(ui, t);
                });
            }
        })
        .body(|body| {
            body.rows(28.0, rows.len(), |mut row| {
                let e = rows[row.index()];
                row.col(|ui| {
                    ui.label(RichText::new(&e.ts).size(12.5).color(MUTED));
                });
                row.col(|ui| {
                    ui.label(small(&e.user));
                });
                row.col(|ui| {
                    ui.label(b(&e.action).color(ACCENT_D));
                });
                row.col(|ui| {
                    ui.label(if e.reference.is_empty() { &e.item_id } else { &e.reference });
                });
                row.col(|ui| {
                    label_tip(ui, egui::Label::new(&e.details), false, &e.details);
                });
            });
        });
    });
}
