//! Прихід / нова позиція і ручний список для бухгалтерії.

use super::{widgets::*, App};
use crate::logic::{self, lists, Receipt};
use crate::model::*;
use crate::util::{self, money};
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct ReceiptState {
    pub new_item: bool,
    pub query: String,
    pub item: String,
    pub code: String,
    pub code_edited: bool,
    pub name: String,
    pub price: String,
    pub qty: String,
    pub category: String,
    pub unit: String,
    pub sku: String,
    pub note: String,
    pub project: String,
    pub doc: String,
}

pub fn receipt_ui(app: &mut App, ui: &mut egui::Ui) {
    let auto = logic::next_item_id(&app.snap);
    let st = &mut app.rc;
    if !st.code_edited {
        st.code = auto.clone();
    }
    page_header(ui, ic::TRAY_ARROW_DOWN, "Прихід товару", "Додати кількість до наявної позиції або завести нову. Код нової позиції підставляється сам", |_| {});
    let mut save = false;
    egui::ScrollArea::vertical().id_salt("rc_scroll").show(ui, |ui| {
    card(ui, |ui| {
    ui.horizontal(|ui| {
        segmented(ui, &mut st.new_item, false, &format!("{}  На наявну позицію", ic::PLUS_CIRCLE));
        segmented(ui, &mut st.new_item, true, &format!("{}  Нова позиція", ic::SPARKLE));
    });
    ui.add_space(10.0);
    egui::Grid::new("rc_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
        if !st.new_item {
            field(ui, "Позиція");
            ui.vertical(|ui| {
                item_picker(ui, "rc_item", &app.snap, &mut st.query, &mut st.item, false);
            });
            ui.end_row();
        } else {
            field(ui, "Код товару");
            ui.horizontal(|ui| {
                if ui.add(egui::TextEdit::singleline(&mut st.code).desired_width(140.0)).changed() {
                    st.code_edited = true;
                }
                if st.code_edited {
                    if ui.button(format!("{}  авто", ic::ARROW_COUNTER_CLOCKWISE)).clicked() {
                        st.code_edited = false;
                    }
                } else {
                    pill(ui, "авто", GREEN, GREEN_SOFT);
                }
                ui.label(small("можна вписати свій код (без пробілів)"));
            });
            ui.end_row();
            field(ui, "Найменування");
            ui.add(egui::TextEdit::singleline(&mut st.name).hint_text("як у бухгалтерії").desired_width(520.0));
            ui.end_row();
            field(ui, "Ціна за од. (собів., без ПДВ)");
            ui.add(egui::TextEdit::singleline(&mut st.price).desired_width(140.0));
            ui.end_row();
            field(ui, "Категорія");
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("rc_cat").width(240.0).selected_text(if st.category.is_empty() { "авто за назвою" } else { &st.category }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.category, String::new(), "авто за назвою");
                    for c in &app.snap.categories {
                        ui.selectable_value(&mut st.category, c.name.clone(), &c.name);
                    }
                });
                ui.label("Од.");
                ui.add(egui::TextEdit::singleline(&mut st.unit).hint_text("шт, м, кг").desired_width(60.0));
                ui.label("Артикул");
                ui.add(egui::TextEdit::singleline(&mut st.sku).desired_width(140.0));
            });
            ui.end_row();
        }
        field(ui, "Кількість");
        ui.add(egui::TextEdit::singleline(&mut st.qty).desired_width(140.0));
        ui.end_row();
        field(ui, "Примітка");
        ui.add(egui::TextEdit::singleline(&mut st.note).desired_width(520.0));
        ui.end_row();
        field(ui, "Одразу зарезервувати");
        project_field(ui, "rc_proj", &app.snap, &mut st.project, &mut st.doc);
        ui.end_row();
        field(ui, "Договір / рахунок");
        ui.add(egui::TextEdit::singleline(&mut st.doc).desired_width(300.0));
        ui.end_row();
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(ic::INFO).color(ACCENT));
        ui.label(small("Прихід записується одразу. Звіт бухгалтерії — не обов'язковий: він лише пропонує зміни, які ти підтверджуєш. Кількість, ціну й назву можна виправити олівцем на Огляді."));
    });
    ui.add_space(6.0);
    if primary(ui, format!("{}  Провести прихід", ic::CHECK)).on_hover_text("Ctrl+Enter").clicked() || ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) {
        save = true;
    }
    });
    });
    if save {
        let st = &mut app.rc;
        let r = Receipt {
            existing: if st.new_item { None } else { Some(st.item.clone()).filter(|s| !s.is_empty()) },
            code: if st.code_edited { st.code.clone() } else { String::new() },
            name: st.name.clone(),
            price: util::parse_num(&st.price).unwrap_or(-1.0),
            qty: util::parse_num(&st.qty).unwrap_or(0.0),
            category: st.category.clone(),
            unit: st.unit.clone(),
            sku: st.sku.clone(),
            note: st.note.clone(),
            project: st.project.clone(),
            doc: st.doc.clone(),
        };
        if st.new_item && r.price < 0.0 {
            app.error = Some("Вкажи ціну за одиницю".into());
        } else if !st.new_item && r.existing.is_none() {
            app.error = Some("Обери позицію зі списку".into());
        } else if let Some((_, msg)) = app.act(|db| logic::receipt(db, &r)) {
            app.info = Some(msg);
            let keep_new = app.rc.new_item;
            app.focus_search = false;
            app.rc = ReceiptState { new_item: keep_new, ..Default::default() };
        }
    }
}

// ───────────── ручний список для бухгалтерії ─────────────
pub struct ListLine {
    pub on: bool,
    pub id: String,
    pub rid: String,
    pub name: String,
    pub src: String,
    pub avail: f64,
    pub qty: String,
}
#[derive(Default)]
pub struct ListState {
    pub project: String,
    pub markup: String,
    pub title: String,
    pub lines: Vec<ListLine>,
    pub query: String,
    pub add_item: String,
    pub add_qty: String,
    pub ship: bool,
    /// рядки виключених позицій: повернуться, коли виключення знімуть
    pub held: Vec<ListLine>,
    pub last: Option<std::path::PathBuf>,
}

pub fn list_ui(app: &mut App, ui: &mut egui::Ui) {
    let def_markup = app.db.as_ref().map(|d| d.setting_f("markup", 5.0)).unwrap_or(5.0);
    if app.ls.markup.is_empty() {
        app.ls.markup = util::qty(def_markup);
    }
    page_header(ui, ic::FILE_TEXT, "Видаткова (список для бухгалтерії)", "Собівартість + націнка + ПДВ. Резерви проєкту підтягуються одразу, вільний залишок додається вручну", |_| {});
    let mut load = false;
    let mut go = false;
    egui::ScrollArea::vertical().id_salt("ls_scroll").show(ui, |ui| {
    let st = &mut app.ls;
    section(ui, "Параметри", |ui| {
    ui.horizontal(|ui| {
        field(ui, "Проєкт");
        let projs: Vec<String> = {
            let mut v: Vec<String> = app.snap.reserves.iter().filter(|r| r.status == ST_ACTIVE).map(|r| r.project.clone()).collect();
            v.sort();
            v.dedup();
            v
        };
        egui::ComboBox::from_id_salt("ls_proj").width(240.0).selected_text(if st.project.is_empty() { "— лише вільний залишок —" } else { &st.project }).show_ui(ui, |ui| {
            if ui.selectable_value(&mut st.project, String::new(), "— лише вільний залишок —").changed() {
                load = true;
            }
            for p in projs {
                if ui.selectable_value(&mut st.project, p.clone(), &p).changed() {
                    load = true;
                }
            }
        });
        ui.add_space(12.0);
        field(ui, "Націнка, %");
        ui.add(egui::TextEdit::singleline(&mut st.markup).desired_width(60.0));
    });
    if load {
        st.lines.retain(|l| l.rid.is_empty());
        st.held.retain(|l| l.rid.is_empty());
        for r in app.snap.reserves.iter().filter(|r| r.status == ST_ACTIVE && r.project == st.project) {
            let name = app.snap.item(&r.item_id).map(|i| i.name.clone()).unwrap_or_default();
            st.lines.push(ListLine { on: true, id: r.item_id.clone(), rid: r.rid.clone(), name, src: format!("Резерв {}", r.rid), avail: r.qty, qty: util::qty(r.qty) });
        }
        let doc = app.snap.reserves.iter().find(|r| r.project == st.project && !r.doc.is_empty()).map(|r| r.doc.clone());
        st.title = format!("Список для видаткової накладної{}{}", if st.project.is_empty() { String::new() } else { format!(" — {}", st.project) }, doc.map(|d| format!(" ({d})")).unwrap_or_default());
    }
    if st.title.is_empty() {
        st.title = "Список для видаткової накладної".into();
    }
    ui.horizontal(|ui| {
        field(ui, "Заголовок");
        ui.add(egui::TextEdit::singleline(&mut st.title).desired_width(ui.available_width() - 10.0));
    });
    });
    ui.add_space(10.0);
    for id in excluded_bar(ui, &app.snap, &app.excl) {
        app.exclude(&id, false);
    }
    // виключені рядки відкладаємо, повернуті — ставимо назад
    let st = &mut app.ls;
    let all: Vec<ListLine> = st.lines.drain(..).chain(st.held.drain(..)).collect();
    let (held, lines) = all.into_iter().partition(|l| app.excl.contains(&l.id));
    st.held = held;
    st.lines = lines;
    let mut exclude: Option<String> = None;
    let mut include: Option<String> = None;
    let mut remove: Option<usize> = None;
    section(ui, &format!("Позиції ({})", st.lines.len()), |ui| {
        egui::ScrollArea::vertical().id_salt("ls_lines").max_height(340.0).show(ui, |ui| {
            egui::Grid::new("ls_grid").striped(true).num_columns(6).min_col_width(20.0).spacing([14.0, 6.0]).show(ui, |ui| {
                for h in ["", "Найменування", "Звідки", "Доступно", "Кількість", ""] {
                    ui.label(small(h));
                }
                ui.end_row();
                for (i, l) in st.lines.iter_mut().enumerate() {
                    ui.checkbox(&mut l.on, "");
                    ui.label(&l.name);
                    if l.rid.is_empty() {
                        pill(ui, &l.src, GREEN, GREEN_SOFT);
                    } else {
                        pill(ui, &l.src, ACCENT_D, ACCENT_SOFT);
                    }
                    ui.label(muted(util::qty(l.avail)));
                    ui.add(egui::TextEdit::singleline(&mut l.qty).desired_width(80.0));
                    ui.horizontal(|ui| {
                        if icon_btn(ui, ic::PROHIBIT, "Виключити: лишити на складі, не брати у списки").clicked() {
                            exclude = Some(l.id.clone());
                        }
                        if icon_btn_danger(ui, ic::TRASH, "Прибрати").clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.end_row();
                }
            });
            if st.lines.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(14.0);
                    ui.label(RichText::new(ic::FILE_DASHED).size(36.0).color(FAINT));
                    ui.label(muted("Обери проєкт або додай позиції з вільного залишку"));
                    ui.add_space(10.0);
                });
            }
        });
        ui.separator();
        field(ui, "Додати з вільного залишку");
    item_picker(ui, "ls_add", &app.snap, &mut st.query, &mut st.add_item, true);
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.add_qty).hint_text("к-сть").desired_width(80.0));
        if ui.add_enabled(!st.add_item.is_empty(), egui::Button::new(format!("{}  Додати", ic::PLUS))).clicked() {
            if let Some(it) = app.snap.item(&st.add_item) {
                let q = util::parse_num(&st.add_qty).unwrap_or(it.free());
                st.lines.push(ListLine { on: true, id: it.id.clone(), rid: String::new(), name: it.name.clone(), src: "Вільний".into(), avail: it.free(), qty: util::qty(q) });
                include = Some(st.add_item.clone());
                st.add_item.clear();
                st.add_qty.clear();
            }
        }
    });
    });
    if let Some(i) = remove {
        st.lines.remove(i);
    }
    if let Some(id) = exclude {
        app.exclude(&id, true);
    }
    if let Some(id) = include {
        app.exclude(&id, false); // додали вручну — отже, вже не виключена
    }
    let st = &mut app.ls;
    ui.add_space(10.0);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            if primary(ui, format!("{}  Сформувати xlsx", ic::FILE_XLS)).clicked() {
                go = true;
            }
            if let Some(p) = &st.last {
                if btn(ui, ic::FOLDER_OPEN, "Відкрити папку").clicked() {
                    open_path(p.parent().unwrap_or(p));
                }
            }
            ui.add_space(10.0);
            ui.checkbox(&mut st.ship, "Позначити відвантаженим (резерви → «чекає звіту»)");
        });
    });
    });
    let st = &mut app.ls;
    if go {
        let m = util::parse_num(&st.markup).unwrap_or(def_markup);
        if !(0.5..=7.0).contains(&m) {
            app.status = format!("Увага: націнка {m}% поза звичним діапазоном 0,5–7%");
        }
        let req = lists::ListReq {
            project: st.project.clone(),
            markup: m,
            title: st.title.clone(),
            lines: st.lines.iter().filter(|l| l.on).map(|l| lists::ListIn { id: l.id.clone(), rid: l.rid.clone(), qty: util::parse_num(&l.qty).unwrap_or(0.0), pm: None }).collect(),
            target: None,
            ship: st.ship,
            prefix: "Список".into(),
            service: None,
        };
        if let Some((path, b)) = app.act(|db| lists::make(db, &req)) {
            app.info = Some(format!("Збережено: {}\nСума з ПДВ: {} грн{}", path.display(), money(b.total), if b.warns.is_empty() { String::new() } else { format!("\n⚠ {}", b.warns.join("\n⚠ ")) }));
            app.ls.last = Some(path);
            if app.ls.ship {
                app.ls.lines.clear();
            }
        }
    }
}

/// Перемикач-сегмент (як вкладки)
fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, cur: &mut T, val: T, text: &str) {
    let sel = *cur == val;
    let t = if sel { b(text).color(ACCENT_D) } else { RichText::new(text).color(MUTED) };
    let r = ui.add(egui::Button::new(t).fill(if sel { ACCENT_SOFT } else { SURFACE }).stroke(egui::Stroke::new(1.0_f32, if sel { ACCENT } else { BORDER })).min_size(egui::vec2(0.0, 32.0)));
    if r.clicked() {
        *cur = val;
    }
}
