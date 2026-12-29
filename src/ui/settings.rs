//! Налаштування: сховище й синхронізація, перенесення даних, параметри розрахунків, резервна копія.

use super::{widgets::*, App};
use crate::db::Db;
use crate::sync::{self, gsheet_xlsx, Config, Mode, SyncProvider};
use eframe::egui::{self, Color32, RichText};

#[derive(Default)]
pub struct State {
    pub mode: Mode,
    pub folder: String,
    pub exchange: String,
    pub remote: String,
    pub lock_min: String,
    pub vat: String,
    pub markup: String,
    pub lists_folder: String,
    pub sheet: String,
    pub col_name: String,
    pub col_flag: String,
    pub col_val: String,
    pub zero_missing: bool,
    pub company: String,
    pub company_codes: String,
    pub demo_confirm: bool,
    /// вибраний файл бази, що чекає підтвердження
    pub swap: Option<crate::swap::Candidate>,
    pub update_check: bool,
}
impl State {
    pub fn from_cfg(c: &Config) -> State {
        State { mode: c.mode, folder: c.folder.clone(), exchange: c.exchange_file.clone(), remote: c.remote_id.clone(), lock_min: c.lock_minutes.unwrap_or(10).to_string(), ..Default::default() }
    }
    pub fn load_db(&mut self, db: &Db) {
        let g = |k: &str, d: &str| db.setting(k).unwrap_or_else(|| d.into());
        self.vat = g("vat", "20");
        self.markup = g("markup", "5");
        self.lists_folder = g("lists_folder", "");
        self.sheet = g("import_sheet", "");
        self.col_name = g("import_col_name", "A");
        self.col_flag = g("import_col_flag", "B");
        self.col_val = g("import_col_val", "C");
        self.zero_missing = g("import_zero_missing", "0") == "1";
        self.company = g("company", "Myas");
        self.company_codes = g("company_codes", "");
        self.update_check = g("update_check", "1") != "0";
    }
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().id_salt("set_scroll").show(ui, |ui| {
        page_header(ui, ic::GEAR, "Налаштування", "Де лежить база і як синхронізуватися, перенесення з Google, параметри розрахунків", |_| {});
        // ── сховище
        section(ui, "Сховище й синхронізація", |ui| {
            let st = &mut app.st;
            ui.horizontal_wrapped(|ui| {
                for m in Mode::ALL {
                    let (icon, sub) = match m {
                        Mode::Local => (ic::HARD_DRIVES, "база на цьому ПК"),
                        Mode::SharedFolder => (ic::FOLDER_USER, "OneDrive / Google Drive / мережа"),
                        Mode::GoogleSheetXlsx => (ic::FILE_XLS, "обмін файлом xlsx"),
                        Mode::GoogleSheetsApi => (ic::GOOGLE_LOGO, "заготовка"),
                        Mode::MicrosoftGraph => (ic::MICROSOFT_OUTLOOK_LOGO, "заготовка"),
                    };
                    let sel = st.mode == m;
                    let r = egui::Frame::none()
                        .fill(if sel { ACCENT_SOFT } else { SURFACE })
                        .stroke(egui::Stroke::new(if sel { 1.5_f32 } else { 1.0_f32 }, if sel { ACCENT } else { BORDER }))
                        .rounding(10.0)
                        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_width(200.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icon).size(22.0).color(if sel { ACCENT } else { MUTED }));
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.add(egui::Label::new(b(short_mode(m)).color(TEXT)).truncate());
                                    ui.add(egui::Label::new(small(sub)).truncate());
                                });
                            });
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_text(m.title());
                    if r.clicked() {
                        st.mode = m;
                    }
                }
            });
            ui.add_space(6.0);
            match st.mode {
                Mode::SharedFolder => {
                    ui.horizontal(|ui| {
                        field(ui, "Спільна папка");
                        ui.add(egui::TextEdit::singleline(&mut st.folder).desired_width(480.0));
                        if ui.button(ic::FOLDER_OPEN).clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                st.folder = p.display().to_string();
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        field(ui, "Чуже блокування вважати застарілим через, хв");
                        ui.add(egui::TextEdit::singleline(&mut st.lock_min).desired_width(50.0));
                    });
                    ui.label(small("Напр. папка OneDrive «Компанія\\Склад» або Google Drive для ПК. Якщо в папці ще немає бази — скопіюй туди поточну кнопкою нижче."));
                }
                Mode::GoogleSheetXlsx => {
                    ui.horizontal(|ui| {
                        field(ui, "Файл обміну (xlsx)");
                        ui.add(egui::TextEdit::singleline(&mut st.exchange).desired_width(480.0));
                        if ui.button(ic::FOLDER_OPEN).clicked() {
                            if let Some(p) = rfd::FileDialog::new().add_filter("Excel", &["xlsx"]).pick_file() {
                                st.exchange = p.display().to_string();
                            }
                        }
                    });
                    ui.label(small("«Отримати» — замінити дані з файлу (Google Таблиця → Файл → Завантажити → xlsx). «Відправити» — зберегти базу в такому ж форматі. Кнопки — внизу лівої панелі."));
                }
                Mode::GoogleSheetsApi | Mode::MicrosoftGraph => {
                    ui.horizontal(|ui| {
                        field(ui, "ID таблиці / диска");
                        ui.add(egui::TextEdit::singleline(&mut st.remote).desired_width(420.0));
                    });
                    ui.label(RichText::new("Заготовка під пряму синхронізацію (src/sync/remote_api.rs). Поки база працює локально.").small().color(AMBER));
                }
                Mode::Local => {
                    ui.label(RichText::new(sync::local::Local::new(&Config::default()).describe()).small().color(Color32::GRAY));
                }
            }
            let (mut apply, mut copy) = (false, false);
            ui.horizontal(|ui| {
                if primary(ui, format!("{}  Застосувати сховище", ic::CHECK)).clicked() {
                    apply = true;
                }
                if st.mode == Mode::SharedFolder && btn(ui, ic::COPY, "Скопіювати поточну базу в цю папку").clicked() {
                    copy = true;
                }
            });
            if apply {
                let cfg = Config { mode: st.mode, folder: st.folder.trim().into(), exchange_file: st.exchange.trim().into(), remote_id: st.remote.trim().into(), lock_minutes: st.lock_min.trim().parse().ok() };
                match cfg.save() {
                    Ok(_) => {
                        app.provider.stop();
                        app.cfg = cfg.clone();
                        app.provider = sync::provider(&cfg);
                        app.connect();
                        if app.error.is_none() {
                            app.info = Some(format!("Сховище: {}", app.provider.describe()));
                        }
                    }
                    Err(e) => app.error = Some(format!("Не вдалося зберегти налаштування: {e}")),
                }
            } else if copy {
                if let Some(db) = app.db.as_ref() {
                    let dst = std::path::Path::new(app.st.folder.trim()).join("myas.db");
                    if dst.exists() {
                        app.error = Some(format!("У папці вже є база: {}. Нічого не змінено.", dst.display()));
                    } else {
                        match std::fs::copy(&db.path, &dst) {
                            Ok(_) => app.info = Some(format!("Скопійовано в {}. Тепер натисни «Застосувати сховище».", dst.display())),
                            Err(e) => app.error = Some(format!("{e}")),
                        }
                    }
                }
            }
        });
        if app.db.is_none() {
            return;
        }
        // ── перенесення з Google Таблиці
        ui.add_space(10.0);
        section(ui, "Перенесення даних з Google Таблиці", |ui| {
            ui.label(small("Google Таблиця → Файл → Завантажити → Microsoft Excel (.xlsx). Дані в програмі буде ЗАМІНЕНО (журнал зберігається)."));
            ui.horizontal(|ui| {
            if btn(ui, ic::DOWNLOAD_SIMPLE, "Завантажити з xlsx-вивантаження…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Excel", &["xlsx"]).pick_file() {
                    match gsheet_xlsx::read_snapshot(&p) {
                        Ok(s) => {
                            let msg = format!("Перенесено: позицій {}, резервів {}, проєктів {}, категорій {}", s.items.len(), s.reserves.len(), s.projects.len(), s.categories.len());
                            if app.act(|db| {
                                db.replace_all(&s)?;
                                db.log("Перенесення з Google Таблиці", "", &msg, "")
                            })
                            .is_some()
                            {
                                app.info = Some(msg);
                                app.rf.loaded = false;
                            }
                        }
                        Err(e) => app.error = Some(format!("{e:#}")),
                    }
                }
            }
            if btn(ui, ic::UPLOAD_SIMPLE, "Вивантажити базу у форматі Google Таблиці…").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name("Myas (з програми).xlsx").save_file() {
                    match app.db.as_ref().unwrap().snapshot().and_then(|s| gsheet_xlsx::write_snapshot(&p, &s)) {
                        Ok(_) => app.info = Some(format!("Збережено: {}", p.display())),
                        Err(e) => app.error = Some(format!("{e:#}")),
                    }
                }
            }
            });
        });
        // ── параметри
        ui.add_space(10.0);
        section(ui, "Розрахунки, списки, імпорт", |ui| {
            let st = &mut app.st;
            egui::Grid::new("set_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                field(ui, "Оновлення");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut st.update_check, "Перевіряти оновлення на GitHub при запуску програми");
                    ui.label(small(format!("зараз v{}", crate::update::CURRENT)));
                });
                ui.end_row();
                field(ui, "Назва компанії (ліва панель)");
                ui.add(egui::TextEdit::singleline(&mut st.company).desired_width(260.0));
                ui.end_row();
                field(ui, "ЄДРПОУ та ІПН компанії");
                ui.add(egui::TextEdit::singleline(&mut st.company_codes).hint_text("через кому").desired_width(260.0)).on_hover_text("Щоб сканування не приймало вашу компанію за контрагента. Діє після перезапуску програми");
                ui.end_row();
                field(ui, "ПДВ, %");
                ui.add(egui::TextEdit::singleline(&mut st.vat).desired_width(60.0));
                ui.end_row();
                field(ui, "Націнка за замовчуванням, %");
                ui.add(egui::TextEdit::singleline(&mut st.markup).desired_width(60.0));
                ui.end_row();
                field(ui, "Папка для списків (xlsx)");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut st.lists_folder).hint_text("поруч з базою: «Списки для бухгалтерії»").desired_width(420.0));
                    if ui.button(ic::FOLDER_OPEN).clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            st.lists_folder = p.display().to_string();
                        }
                    }
                });
                ui.end_row();
                field(ui, "Звіт бухгалтерії: аркуш");
                ui.add(egui::TextEdit::singleline(&mut st.sheet).hint_text("порожньо = перший").desired_width(260.0));
                ui.end_row();
                field(ui, "Колонки: назва / ознака / значення");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut st.col_name).desired_width(30.0));
                    ui.add(egui::TextEdit::singleline(&mut st.col_flag).desired_width(30.0));
                    ui.add(egui::TextEdit::singleline(&mut st.col_val).desired_width(30.0));
                });
                ui.end_row();
                field(ui, "Позиції, яких немає у звіті");
                ui.checkbox(&mut st.zero_missing, "одразу пропонувати обнулити (за замовчуванням — залишати як є)");
                ui.end_row();
            });
            ui.add_space(4.0);
            if primary(ui, format!("{}  Зберегти параметри", ic::FLOPPY_DISK)).clicked() {
                let kv = [("vat", st.vat.clone()), ("markup", st.markup.clone()), ("lists_folder", st.lists_folder.clone()), ("import_sheet", st.sheet.clone()), ("import_col_name", st.col_name.clone()), ("import_col_flag", st.col_flag.clone()), ("import_col_val", st.col_val.clone()), ("import_zero_missing", if st.zero_missing { "1".to_string() } else { "0".to_string() }), ("company", st.company.clone()), ("company_codes", st.company_codes.clone()), ("update_check", if st.update_check { "1".to_string() } else { "0".to_string() })];
                if app.act(|db| {
                    for (k, v) in &kv {
                        db.set_setting(k, v.trim())?;
                    }
                    Ok(())
                })
                .is_some()
                {
                    app.info = Some("Параметри збережено".into());
                    app.company = if app.st.company.trim().is_empty() { "Myas".into() } else { app.st.company.trim().to_string() };
                }
            }
        });
        // ── база й резервна копія
        ui.add_space(10.0);
        section(ui, "База даних і резервна копія", |ui| {
            let path = app.db.as_ref().unwrap().path.clone();
            ui.label(small(format!("База: {}", path.display())));
            ui.horizontal(|ui| {
                if btn(ui, ic::DATABASE, "Замінити базу з файлу…").on_hover_text("Вибрати файл бази (.db), наприклад одну з копій. Програма покаже, що в ньому, і спитає підтвердження").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("База Myas", &["db"]).pick_file() {
                        match crate::swap::check(app.db.as_ref().unwrap(), &p) {
                            Ok(c) => app.st.swap = Some(c),
                            Err(e) => app.error = Some(format!("{e:#}")),
                        }
                    }
                }
                if btn(ui, ic::ARCHIVE, "Створити копію бази").clicked() {
                    let dst = path.with_file_name(format!("myas-копія-{}.db", chrono::Local::now().format("%Y-%m-%d_%H-%M")));
                    match std::fs::copy(&path, &dst) {
                        Ok(_) => app.info = Some(format!("Копія: {}", dst.display())),
                        Err(e) => app.error = Some(format!("{e}")),
                    }
                }
                if btn(ui, ic::FOLDER_OPEN, "Відкрити папку бази").clicked() {
                    open_path(path.parent().unwrap_or(&path));
                }
                if btn(ui, ic::FLASK, "Заповнити демо-даними…").on_hover_text("Замінити позиції, резерви, проєкти й категорії вигаданими демо-даними").clicked() {
                    app.st.demo_confirm = true;
                }
            });
            ui.add_space(6.0);
            let dir = app.db.as_ref().unwrap().setting("backup_dir").unwrap_or_default();
            ui.label(small(if dir.is_empty() { "Автоматична копія вимкнена".to_string() } else { format!("Автоматична копія при закритті програми: {dir}") }));
            ui.horizontal(|ui| {
                let mut new: Option<String> = None;
                if btn(ui, ic::CLOUD_ARROW_UP, "Папка для автокопій…").on_hover_text("Щоразу новий файл, наявні не змінюються. Програма працює зі своєю базою, копії лише пише").clicked() {
                    new = rfd::FileDialog::new().pick_folder().map(|p| p.display().to_string());
                }
                if !dir.is_empty() && btn(ui, ic::PROHIBIT, "Вимкнути автокопію").clicked() {
                    new = Some(String::new());
                }
                if let Some(v) = new {
                    if app.act(|db| db.set_setting("backup_dir", &v)).is_some() {
                        app.copy_base();
                    }
                }
            });
        });
    });
    swap_window(app, ui.ctx());
    if app.st.demo_confirm {
        let mut keep = true;
        egui::Window::new(b(format!("{}  Демо-дані", ic::FLASK))).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ui.ctx(), |ui| {
            ui.label("Усі позиції, резерви, проєкти й категорії в поточній базі буде ЗАМІНЕНО вигаданими демо-даними.");
            ui.label(small("Журнал лишається. Перед цим варто створити копію бази."));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if primary(ui, "Так, заповнити").clicked() {
                    let snap = crate::demo::snapshot();
                    if app.act(|db| {
                        db.replace_all(&snap)?;
                        db.log("Демо-дані", "", &format!("позицій {}, резервів {}, проєктів {}", snap.items.len(), snap.reserves.len(), snap.projects.len()), "")
                    }).is_some() {
                        app.info = Some("Базу заповнено демо-даними".into());
                    }
                    keep = false;
                }
                if btn(ui, ic::ARROW_U_UP_LEFT, "Скасувати").clicked() {
                    keep = false;
                }
            });
        });
        if !keep {
            app.st.demo_confirm = false;
        }
    }
}

fn swap_window(app: &mut App, ctx: &egui::Context) {
    let Some(c) = app.st.swap.take() else { return };
    let now = app.db.as_ref().map(crate::swap::current).unwrap_or_default();
    let (mut yes, mut no) = (false, false);
    egui::Window::new(b(format!("{}  Замінити базу?", ic::DATABASE))).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.label(small(c.src.display().to_string()));
        ui.add_space(6.0);
        egui::Grid::new("swap_grid").num_columns(3).spacing([24.0, 6.0]).show(ui, |ui| {
            for (t, a, z) in [
                ("", "Зараз".to_string(), "У файлі".to_string()),
                ("Позицій", now.0.to_string(), c.items.to_string()),
                ("У наявності", now.1.to_string(), c.in_stock.to_string()),
                ("Активних резервів", now.2.to_string(), c.reserves.to_string()),
                ("Останній запис", now.3.clone(), c.last.clone()),
            ] {
                ui.label(small(t));
                ui.label(a);
                ui.label(b(z));
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.label("Усі дані програми стануть такими, як у цьому файлі.");
        ui.label(small(format!("Поточну базу буде збережено в папку «{}». Вибраний файл не змінюється.", crate::swap::SAFE_DIR)));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            yes = primary(ui, "Так, замінити").clicked();
            no = btn(ui, ic::ARROW_U_UP_LEFT, "Скасувати").clicked();
        });
    });
    if yes {
        app.swap_base(&c);
    } else if !no {
        app.st.swap = Some(c);
    }
}

fn short_mode(m: Mode) -> &'static str {
    match m {
        Mode::Local => "Без синхронізації",
        Mode::SharedFolder => "Спільна папка",
        Mode::GoogleSheetXlsx => "Google Таблиця (xlsx)",
        Mode::GoogleSheetsApi => "Google Sheets API",
        Mode::MicrosoftGraph => "Microsoft OneDrive",
    }
}
