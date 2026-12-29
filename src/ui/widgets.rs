//! Спільні елементи інтерфейсу.

use super::App;
use crate::db::Snapshot;
use crate::util::{self, norm};
use eframe::egui::{self, Color32, RichText};

pub use super::theme::*;
#[allow(dead_code)]
pub const BLUE: Color32 = ACCENT_D;

/// Текст з однією підсказкою. Звичайний `Label`, коли не влазить, сам показує повний текст,
/// і разом з `on_hover_text` підсказок ставало дві. Виділяти й копіювати текст можна, як і раніше.
pub fn label_tip(ui: &mut egui::Ui, label: egui::Label, click: bool, tip: impl Into<egui::WidgetText>) -> egui::Response {
    let label = if click { label.sense(egui::Sense::click()) } else { label };
    let (pos, galley, r) = label.layout_in_ui(ui);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), galley.text()));
    if ui.is_rect_visible(r.rect) {
        let color = if click { ui.style().interact(&r).text_color() } else { ui.style().visuals.text_color() };
        if ui.style().interaction.selectable_labels {
            egui::text_selection::LabelSelectionState::label_text_selection(ui, &r, pos, galley, color, egui::Stroke::NONE);
        } else {
            ui.painter().add(egui::epaint::TextShape::new(pos, galley, color));
        }
    }
    r.on_hover_text(tip)
}

/// Помилки — вікно по центру; повідомлення «готово» — сповіщення в кутку
pub fn messages(app: &mut App, ctx: &egui::Context) {
    if let Some(m) = app.info.take() {
        app.toasts.push(Toast { text: m, kind: ToastKind::Ok, born: std::time::Instant::now() });
    }
    toasts(ctx, &mut app.toasts);
    if let Some(e) = app.error.clone() {
        let mut open = true;
        egui::Window::new(b("Не вдалося виконати").color(RED)).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut open).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(ic::WARNING_CIRCLE).size(28.0).color(RED));
                ui.label(&e);
            });
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Зрозуміло").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape)) {
                    app.error = None;
                }
            });
        });
        if !open {
            app.error = None;
        }
    }
}

/// Видимий список виключених позицій. Клік по позиції повертає її. Повертає коди, які треба повернути.
pub fn excluded_bar(ui: &mut egui::Ui, snap: &Snapshot, excl: &std::collections::BTreeSet<String>) -> Vec<String> {
    let mut back = vec![];
    let list: Vec<_> = excl.iter().filter_map(|id| snap.item(id)).collect();
    if list.is_empty() {
        return back;
    }
    egui::Frame::none().fill(AMBER_SOFT).rounding(10.0).inner_margin(egui::Margin::symmetric(14.0, 8.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(ic::PROHIBIT).size(18.0).color(AMBER));
            ui.label(b(format!("Виключено зі списків: {}", list.len())).color(AMBER));
            ui.label(small("лишаються на складі · клік по позиції повертає її"));
            if list.len() > 1 && ui.button("Повернути всі").clicked() {
                back = excl.iter().cloned().collect();
            }
        });
        egui::ScrollArea::vertical().id_salt("excl_scroll").max_height(96.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for it in &list {
                    let short: String = if it.name.chars().count() > 48 { it.name.chars().take(47).chain(['…']).collect() } else { it.name.clone() };
                    if ui.button(format!("{}  {short}", ic::ARROW_U_UP_LEFT)).on_hover_text(format!("{} · {}\nКлік — повернути", it.id, it.name)).clicked() {
                        back.push(it.id.clone());
                    }
                }
            });
        });
    });
    ui.add_space(10.0);
    back
}

/// Поле вибору позиції з пошуком. Повертає true, якщо вибір змінився.
pub fn item_picker(ui: &mut egui::Ui, salt: &str, snap: &Snapshot, query: &mut String, selected: &mut String, only_free: bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        search_box(ui, query, "назва або код…", 360.0);
    });
    if let Some(it) = snap.item(selected) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(ic::CHECK_CIRCLE).color(GREEN));
            ui.label(RichText::new(&it.id).color(MUTED));
            label_tip(ui, egui::Label::new(b(&it.name)).truncate(), false, &it.name);
        });
    }
    let q = norm(query);
    if !q.is_empty() {
        let words: Vec<&str> = q.split(' ').collect();
        let found: Vec<_> = snap
            .items
            .iter()
            .filter(|i| (!only_free || i.free() > 0.0) && (i.qty != 0.0 || i.reserved > 0.0))
            .filter(|i| {
                let h = norm(&format!("{} {}", i.id, i.name));
                words.iter().all(|w| h.contains(w))
            })
            .take(40)
            .collect();
        egui::Frame::none().stroke(egui::Stroke::new(1.0_f32, BORDER)).rounding(8.0).inner_margin(6.0).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt(salt).max_height(200.0).show(ui, |ui| {
                if found.is_empty() {
                    ui.label(muted("нічого не знайдено"));
                }
                for it in found {
                    let txt = format!("{}   {}      всього {} · вільно {}", it.id, it.name, util::qty(it.qty), util::qty(it.free()));
                    if ui.add_sized([ui.available_width(), 24.0], egui::SelectableLabel::new(*selected == it.id, txt)).clicked() {
                        *selected = it.id.clone();
                        query.clear();
                        changed = true;
                    }
                }
            });
        });
    }
    changed
}

/// Поле проєкту: текст + випадний список наявних
pub fn project_field(ui: &mut egui::Ui, salt: &str, snap: &Snapshot, project: &mut String, doc: &mut String) {
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(project).hint_text("проєкт (обери або впиши новий)").desired_width(260.0));
        egui::ComboBox::from_id_salt(salt).selected_text(ic::LIST_BULLETS).width(36.0).show_ui(ui, |ui| {
            for p in &snap.projects {
                if ui.selectable_label(*project == p.name, &p.name).clicked() {
                    *project = p.name.clone();
                    if doc.is_empty() {
                        *doc = p.doc.clone();
                    }
                }
            }
        });
    });
}

/// Числове поле з текстом («1 234,5» теж розуміє)
#[allow(dead_code)]
pub fn num_field(ui: &mut egui::Ui, buf: &mut String, hint: &str, width: f32) -> Option<f64> {
    ui.add(egui::TextEdit::singleline(buf).hint_text(hint).desired_width(width));
    util::parse_num(buf)
}

pub fn open_path(p: &std::path::Path) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(p).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(p).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}

/// Відкрити посилання в браузері за замовчуванням
pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}
