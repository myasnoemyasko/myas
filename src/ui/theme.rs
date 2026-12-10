//! Оформлення: палітра, шрифти, іконки та спільні «будівельні блоки» інтерфейсу
//! (заголовок сторінки з командною панеллю, картки, плитки-показники, статуси-«пігулки», сповіщення).

use eframe::egui::{self, epaint::Shadow, Color32, FontFamily, FontId, Margin, RichText, Rounding, Stroke, Vec2};
pub use egui_phosphor::regular as ic;

// ── палітра ──
pub const BG: Color32 = Color32::from_rgb(243, 245, 249);
pub const SURFACE: Color32 = Color32::WHITE;
pub const BORDER: Color32 = Color32::from_rgb(226, 231, 238);
pub const TEXT: Color32 = Color32::from_rgb(31, 41, 55);
pub const MUTED: Color32 = Color32::from_rgb(107, 114, 128);
pub const FAINT: Color32 = Color32::from_rgb(156, 163, 175);
pub const ACCENT: Color32 = Color32::from_rgb(47, 111, 237);
pub const ACCENT_D: Color32 = Color32::from_rgb(33, 88, 200);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(232, 239, 253);
pub const SUN: Color32 = Color32::from_rgb(245, 165, 36);
pub const GREEN: Color32 = Color32::from_rgb(22, 128, 61);
pub const GREEN_SOFT: Color32 = Color32::from_rgb(220, 247, 230);
pub const RED: Color32 = Color32::from_rgb(207, 34, 46);
pub const RED_SOFT: Color32 = Color32::from_rgb(254, 228, 228);
pub const AMBER: Color32 = Color32::from_rgb(180, 95, 6);
pub const AMBER_SOFT: Color32 = Color32::from_rgb(254, 243, 210);
pub const GRAY_SOFT: Color32 = Color32::from_rgb(238, 241, 245);
pub const HEAD_BG: Color32 = Color32::from_rgb(246, 248, 251);
pub const BAND_BG: Color32 = Color32::from_rgb(237, 242, 251);
pub const SIDEBAR: Color32 = Color32::from_rgb(24, 34, 51);
pub const SIDEBAR_HOVER: Color32 = Color32::from_rgb(37, 50, 72);
pub const SIDEBAR_TEXT: Color32 = Color32::from_rgb(200, 210, 224);
pub const SIDEBAR_MUTED: Color32 = Color32::from_rgb(120, 136, 158);

pub fn semibold() -> FontFamily {
    FontFamily::Name("sb".into())
}

/// Напівжирний текст (Inter SemiBold)
pub trait Bold {
    fn b(self) -> RichText;
}
impl Bold for RichText {
    fn b(self) -> RichText {
        self.family(semibold())
    }
}
pub fn b(t: impl Into<String>) -> RichText {
    RichText::new(t.into()).family(semibold())
}
pub fn muted(t: impl Into<String>) -> RichText {
    RichText::new(t.into()).color(MUTED)
}
pub fn small(t: impl Into<String>) -> RichText {
    RichText::new(t.into()).size(12.0).color(MUTED)
}

pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("inter".into(), egui::FontData::from_static(include_bytes!("../../assets/Inter-Regular.otf")));
    fonts.font_data.insert("inter_sb".into(), egui::FontData::from_static(include_bytes!("../../assets/Inter-SemiBold.otf")));
    fonts.font_data.insert("phosphor".into(), egui_phosphor::Variant::Regular.font_data());
    fonts.font_data.insert("dejavu".into(), egui::FontData::from_static(include_bytes!("../../assets/DejaVuSans.ttf")));
    let base: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut prop = vec!["inter".to_string(), "phosphor".into()];
    prop.extend(base.iter().cloned());
    prop.push("dejavu".into());
    let mut sb = vec!["inter_sb".to_string(), "phosphor".into()];
    sb.extend(base.iter().cloned());
    sb.push("dejavu".into());
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(semibold(), sb);
    fonts.families.entry(FontFamily::Monospace).or_default().extend(["phosphor".to_string(), "dejavu".into()]);
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    use egui::TextStyle::*;
    style.text_styles = [
        (Small, FontId::proportional(12.0)),
        (Body, FontId::proportional(14.0)),
        (Button, FontId::proportional(14.0)),
        (Monospace, FontId::monospace(13.0)),
        (Heading, FontId::new(22.0, semibold())),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 7.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.combo_height = 320.0;
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = false;
    style.spacing.window_margin = Margin::same(18.0);

    let mut v = egui::Visuals::light();
    v.override_text_color = None;
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = SURFACE;
    v.faint_bg_color = Color32::from_rgb(249, 250, 252);
    v.code_bg_color = GRAY_SOFT;
    v.hyperlink_color = ACCENT;
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(8.0);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_shadow = Shadow { offset: Vec2::new(0.0, 8.0), blur: 28.0, spread: 0.0, color: Color32::from_black_alpha(38) };
    v.popup_shadow = Shadow { offset: Vec2::new(0.0, 4.0), blur: 14.0, spread: 0.0, color: Color32::from_black_alpha(30) };
    v.selection.bg_fill = Color32::from_rgb(207, 223, 252);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT);
    v.striped = false;
    let r = Rounding::same(7.0);
    v.widgets.noninteractive.bg_fill = SURFACE;
    v.widgets.noninteractive.weak_bg_fill = SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.rounding = r;
    v.widgets.inactive.bg_fill = GRAY_SOFT;
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(214, 220, 229));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.rounding = r;
    v.widgets.hovered.bg_fill = Color32::from_rgb(232, 237, 245);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(241, 245, 251);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(160, 185, 235));
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, TEXT);
    v.widgets.hovered.rounding = r;
    v.widgets.hovered.expansion = 0.0;
    v.widgets.active.bg_fill = Color32::from_rgb(220, 230, 248);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(225, 233, 250);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::from_rgb(17, 24, 39));
    v.widgets.active.rounding = r;
    v.widgets.active.expansion = 0.0;
    v.widgets.open = v.widgets.active;
    style.visuals = v;
    ctx.set_style(style);
}

// ── блоки ──

/// Заголовок сторінки: іконка, назва, підзаголовок і командна панель праворуч.
pub fn page_header(ui: &mut egui::Ui, icon: &str, title: &str, sub: &str, actions: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 10.0, ACCENT_SOFT);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, FontId::proportional(22.0), ACCENT);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(title).size(20.0).family(semibold()).color(TEXT));
            if !sub.is_empty() {
                ui.label(small(sub));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), actions);
    });
    ui.add_space(8.0);
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(SURFACE)
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0_f32, BORDER))
        .inner_margin(Margin::same(14.0))
        .shadow(Shadow { offset: Vec2::new(0.0, 1.0), blur: 4.0, spread: 0.0, color: Color32::from_black_alpha(10) })
}

/// Біла картка на всю ширину
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    card_frame()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Картка з назвою секції
pub fn section<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    card(ui, |ui| {
        ui.label(b(title).size(15.0).color(TEXT));
        ui.add_space(4.0);
        add(ui)
    })
}

/// Картка, що займає решту висоти (під таблиці)
pub fn fill_card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    card_frame()
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height((ui.available_height() - 18.0).max(80.0));
            add(ui)
        })
        .inner
}

/// Плитка-показник
/// `w` — повна ширина плитки
pub fn kpi(ui: &mut egui::Ui, w: f32, icon: &str, label: &str, value: &str, color: Color32, soft: Color32) -> egui::Response {
    let w = w - 30.0;
    let resp = card_frame()
        .inner_margin(Margin::symmetric(14.0, 12.0))
        .show(ui, |ui| {
            ui.set_width(w);
            ui.set_height(40.0);
            ui.horizontal_centered(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 9.0, soft);
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, FontId::proportional(20.0), color);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add(egui::Label::new(small(label)).truncate());
                    ui.add(egui::Label::new(RichText::new(value).size(18.0).family(semibold()).color(TEXT)).truncate());
                });
            });
        })
        .response;
    resp.interact(egui::Sense::click())
}

/// «Пігулка» статусу
pub fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::none().fill(bg).rounding(Rounding::same(10.0)).inner_margin(Margin::symmetric(8.0, 1.0)).show(ui, |ui| {
        ui.label(RichText::new(text).size(12.0).family(semibold()).color(fg));
    });
}

pub fn status_pill(ui: &mut egui::Ui, status: &str, expired: bool) {
    use crate::model::*;
    let (fg, bg, t) = match status {
        _ if expired && status == ST_ACTIVE => (AMBER, AMBER_SOFT, "Прострочено"),
        ST_ACTIVE => (GREEN, GREEN_SOFT, "Активний"),
        ST_WAIT => (ACCENT_D, ACCENT_SOFT, "Чекає звіту"),
        ST_DONE => (MUTED, GRAY_SOFT, "Списано"),
        ST_OFF => (MUTED, GRAY_SOFT, "Знято"),
        s => (MUTED, GRAY_SOFT, s),
    };
    pill(ui, t, fg, bg);
}

/// Основна (синя) кнопка
pub fn primary(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    let t = RichText::new(text.into()).family(semibold()).color(Color32::WHITE);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = ACCENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.hovered.weak_bg_fill = ACCENT_D;
        w.hovered.bg_stroke = Stroke::NONE;
        w.active.weak_bg_fill = Color32::from_rgb(25, 70, 170);
        ui.add(egui::Button::new(t).min_size(Vec2::new(0.0, 30.0)))
    })
    .inner
}

/// Звичайна кнопка з іконкою
pub fn btn(ui: &mut egui::Ui, icon: &str, text: &str) -> egui::Response {
    ui.add(egui::Button::new(format!("{icon}  {text}")).min_size(Vec2::new(0.0, 30.0)))
}

/// Маленька кнопка-іконка з підказкою
pub fn icon_btn(ui: &mut egui::Ui, icon: &str, tip: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(icon).size(15.0)).frame(false).min_size(Vec2::new(24.0, 22.0))).on_hover_text(tip)
}

/// Кнопка-іконка небезпечної дії (червона при наведенні)
pub fn icon_btn_danger(ui: &mut egui::Ui, icon: &str, tip: &str) -> egui::Response {
    let r = ui.add(egui::Button::new(RichText::new(icon).size(15.0).color(MUTED)).frame(false).min_size(Vec2::new(24.0, 22.0))).on_hover_text(tip);
    if r.hovered() {
        ui.painter().rect_filled(r.rect, 5.0, RED_SOFT);
        ui.painter().text(r.rect.center(), egui::Align2::CENTER_CENTER, icon, FontId::proportional(15.0), RED);
    }
    r
}

/// Заголовок колонки таблиці
pub fn th(ui: &mut egui::Ui, t: &str) {
    let r = ui.max_rect().expand2(Vec2::new(4.0, 2.0));
    ui.painter().rect_filled(r, 0.0, HEAD_BG);
    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0_f32, BORDER));
    ui.label(RichText::new(t).size(12.5).family(semibold()).color(MUTED));
}

/// Підфарбувати клітинку рядка
pub fn cell_bg(ui: &egui::Ui, c: Color32) {
    ui.painter().rect_filled(ui.max_rect().expand2(Vec2::new(4.0, 1.0)), 0.0, c);
}

/// Підпис поля форми
pub fn field(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).color(MUTED));
}

/// Рядок пошуку з іконкою
pub fn search_box(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    egui::Frame::none().fill(SURFACE).stroke(Stroke::new(1.0_f32, Color32::from_rgb(214, 220, 229))).rounding(Rounding::same(7.0)).inner_margin(Margin::symmetric(8.0, 2.0)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(ic::MAGNIFYING_GLASS).color(FAINT));
            let r = ui.add(egui::TextEdit::singleline(text).hint_text(hint).frame(false).desired_width(width - 52.0).margin(Margin::symmetric(0.0, 4.0)));
            if !text.is_empty() && ui.add(egui::Button::new(RichText::new(ic::X).color(FAINT)).frame(false)).on_hover_text("Очистити").clicked() {
                text.clear();
            }
            r
        })
        .inner
    })
    .inner
}

// ── сповіщення ──
#[derive(Clone, Copy, PartialEq)]
pub enum ToastKind {
    Ok,
    Info,
    Warn,
}
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub born: std::time::Instant,
}

pub fn toasts(ctx: &egui::Context, list: &mut Vec<Toast>) {
    list.retain(|t| t.born.elapsed().as_secs_f32() < 4.0 + t.text.len() as f32 / 40.0);
    if list.is_empty() {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
    let mut close: Option<usize> = None;
    egui::Area::new(egui::Id::new("toasts")).anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -18.0)).order(egui::Order::Foreground).show(ctx, |ui| {
        for (i, t) in list.iter().enumerate().rev() {
            let (icon, col) = match t.kind {
                ToastKind::Ok => (ic::CHECK_CIRCLE, GREEN),
                ToastKind::Info => (ic::INFO, ACCENT),
                ToastKind::Warn => (ic::WARNING, AMBER),
            };
            let r = egui::Frame::none()
                .fill(SURFACE)
                .rounding(Rounding::same(10.0))
                .stroke(Stroke::new(1.0_f32, BORDER))
                .shadow(Shadow { offset: Vec2::new(0.0, 6.0), blur: 20.0, spread: 0.0, color: Color32::from_black_alpha(40) })
                .inner_margin(Margin::symmetric(14.0, 10.0))
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new(icon).size(20.0).color(col));
                        ui.label(&t.text);
                    });
                })
                .response;
            // кольорова смужка зліва
            ui.painter().rect_filled(egui::Rect::from_min_size(r.rect.min + Vec2::new(0.0, 8.0), Vec2::new(3.0, r.rect.height() - 16.0)), 2.0, col);
            if r.interact(egui::Sense::click()).on_hover_text("Клік — закрити").clicked() {
                close = Some(i);
            }
            ui.add_space(8.0);
        }
    });
    if let Some(i) = close {
        list.remove(i);
    }
}

/// Чип-перемикач (увімк./вимк.)
pub fn chip(ui: &mut egui::Ui, on: &mut bool, text: &str) -> bool {
    let t = if *on { RichText::new(format!("{}  {text}", ic::CHECK)).color(ACCENT_D) } else { RichText::new(text).color(MUTED) };
    let r = ui.add(egui::Button::new(t).fill(if *on { ACCENT_SOFT } else { SURFACE }).stroke(Stroke::new(1.0_f32, if *on { Color32::from_rgb(170, 195, 245) } else { BORDER })).rounding(14.0));
    if r.clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// Поле з рамкою (для меню, де рамки вимкнені стилем)
pub fn framed<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none().fill(SURFACE).stroke(Stroke::new(1.0_f32, Color32::from_rgb(200, 208, 220))).rounding(Rounding::same(6.0)).inner_margin(Margin::symmetric(6.0, 3.0)).show(ui, add).inner
}
