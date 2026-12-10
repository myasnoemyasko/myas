//! Картка позиції: ручне редагування (без звіту бухгалтерії) і видалення з підтвердженням.

use super::{widgets::*, App};
use crate::logic;
use crate::util::{self, money};
use eframe::egui::{self, RichText};

pub struct ItemDialog {
    pub old_id: String,
    pub id: String,
    pub name: String,
    pub qty: String,
    pub price: String,
    pub category: String,
    pub unit: String,
    pub sku: String,
    pub note: String,
    pub confirm_delete: bool,
    pub msg: String,
}

impl ItemDialog {
    pub fn open(app: &App, id: &str, delete: bool) -> Option<ItemDialog> {
        let it = app.snap.item(id)?;
        Some(ItemDialog {
            old_id: it.id.clone(),
            id: it.id.clone(),
            name: it.name.clone(),
            qty: util::qty(it.qty),
            price: format!("{:.2}", it.price).replace('.', ","),
            category: it.category.clone(),
            unit: it.unit.clone(),
            sku: it.sku.clone(),
            note: it.note.clone(),
            confirm_delete: delete,
            msg: String::new(),
        })
    }
}

pub fn dialog(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.item_dlg.take() else { return };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if d.confirm_delete {
            d.confirm_delete = false;
            app.item_dlg = Some(d);
        }
        return;
    }
    let Some(it) = app.snap.item(&d.old_id).cloned() else { return };
    let reserves: Vec<_> = app.snap.reserves.iter().filter(|r| r.item_id == it.id).cloned().collect();
    let holding = reserves.iter().filter(|r| r.holds()).count();
    let mut open = true;
    let mut save = false;
    let mut delete = false;
    egui::Window::new(b(format!("{}  Позиція {}", ic::PENCIL_SIMPLE, it.id)).size(16.0))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, -30.0])
        .show(ctx, |ui| {
            ui.set_width(580.0);
            if d.confirm_delete {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(ic::TRASH).size(34.0).color(RED));
                    ui.vertical(|ui| {
                        ui.label(b("Видалити позицію зі складу?").size(16.0));
                        ui.add(egui::Label::new(RichText::new(format!("{} · {}", it.id, it.name)).color(TEXT)).wrap());
                        ui.label(muted(format!("Кількість {} · ціна {}", util::qty(it.qty), money(it.price))));
                        if !reserves.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("{}  Разом з нею буде видалено резервів: {} (активних {})", ic::WARNING, reserves.len(), holding)).color(if holding > 0 { RED } else { AMBER }));
                        }
                        ui.label(small("Запис про видалення лишиться в журналі. Повернути можна лише новим приходом."));
                    });
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let r = ui.scope(|ui| {
                        let w = &mut ui.visuals_mut().widgets;
                        w.inactive.weak_bg_fill = RED;
                        w.hovered.weak_bg_fill = egui::Color32::from_rgb(170, 25, 35);
                        w.inactive.bg_stroke = egui::Stroke::NONE;
                        ui.add(egui::Button::new(b(format!("{}  Так, видалити", ic::TRASH)).color(egui::Color32::WHITE)).min_size(egui::vec2(0.0, 30.0)))
                    });
                    if r.inner.clicked() {
                        delete = true;
                    }
                    if btn(ui, ic::ARROW_U_UP_LEFT, "Скасувати").clicked() {
                        d.confirm_delete = false;
                    }
                });
                return;
            }
            egui::Grid::new("it_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                field(ui, "Код");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.id).desired_width(140.0));
                    if d.id.trim() != d.old_id {
                        ui.label(small("резерви перейдуть на новий код"));
                    }
                });
                ui.end_row();
                field(ui, "Найменування");
                ui.add(egui::TextEdit::multiline(&mut d.name).desired_rows(2).desired_width(420.0));
                ui.end_row();
                field(ui, "Кількість");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.qty).desired_width(110.0));
                    if it.reserved > 0.0 {
                        ui.label(small(format!("у резерві {}", util::qty(it.reserved))));
                    }
                });
                ui.end_row();
                field(ui, "Ціна за од. (собів., без ПДВ)");
                ui.add(egui::TextEdit::singleline(&mut d.price).desired_width(140.0));
                ui.end_row();
                field(ui, "Категорія");
                egui::ComboBox::from_id_salt("it_cat").width(260.0).selected_text(if d.category.is_empty() { "без категорії" } else { &d.category }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.category, String::new(), "без категорії");
                    for c in &app.snap.categories {
                        ui.selectable_value(&mut d.category, c.name.clone(), &c.name);
                    }
                });
                ui.end_row();
                field(ui, "Од. / артикул");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.unit).hint_text("шт, м, кг").desired_width(70.0));
                    ui.add(egui::TextEdit::singleline(&mut d.sku).hint_text("артикул").desired_width(200.0));
                });
                ui.end_row();
                field(ui, "Примітка");
                ui.add(egui::TextEdit::singleline(&mut d.note).desired_width(420.0));
                ui.end_row();
            });
            if !it.updated.is_empty() {
                ui.label(small(format!("Останнє оновлення: {}", it.updated)));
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
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(format!("{}  Видалити позицію", ic::TRASH)).color(RED)).frame(false)).clicked() {
                        d.confirm_delete = true;
                    }
                });
            });
        });
    if delete {
        let id = it.id.clone();
        if let Some(n) = app.act(|db| logic::delete_item(db, &id)) {
            app.info = Some(format!("Позицію {id} видалено{}", if n > 0 { format!(", резервів: {n}") } else { String::new() }));
            app.ov.expanded.remove(&id);
            open = false;
        }
    } else if save {
        let qty = util::parse_num(&d.qty);
        let price = util::parse_num(&d.price);
        if qty.is_none() || price.is_none() {
            d.msg = "Кількість і ціна — числа (можна з комою)".into();
        } else {
            let mut n = it.clone();
            n.id = d.id.trim().into();
            n.name = d.name.trim().replace('\n', " ");
            n.qty = qty.unwrap();
            n.price = price.unwrap();
            n.category = d.category.clone();
            n.unit = d.unit.trim().into();
            n.sku = d.sku.trim().into();
            n.note = d.note.trim().into();
            match app.db.as_mut().map(|db| logic::update_item(db, &d.old_id, &n)) {
                Some(Ok(m)) => {
                    app.reload();
                    app.info = Some(m);
                    open = false;
                }
                Some(Err(e)) => d.msg = format!("{e:#}"),
                None => {}
            }
        }
    }
    if open {
        app.item_dlg = Some(d);
    }
}
