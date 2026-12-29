//! Інтерфейс (egui). Кожна вкладка — окремий файл; уся робота з даними — через `crate::logic`.

mod docs;
mod import;
mod items;
mod overview;
mod pick;
mod refs;
mod reserves;
mod scan;
mod settings;
mod stock;
pub mod theme;
mod widgets;

use crate::db::{Db, Snapshot};
use crate::sync::{self, Config, SyncProvider};
use eframe::egui::{self, Color32, RichText, Vec2};
use theme::ic;
pub use stock::ListLine;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Reserves,
    Receipt,
    Import,
    Pick,
    List,
    Docs,
    Scan,
    Journal,
    Refs,
    Settings,
}

pub struct App {
    pub cfg: Config,
    pub provider: Box<dyn SyncProvider>,
    pub db: Option<Db>,
    pub snap: Snapshot,
    pub tab: Tab,
    pub status: String,
    pub error: Option<String>,
    pub info: Option<String>,
    last_beat: Instant,
    // стани вкладок
    pub ov: overview::State,
    pub rs: reserves::State,
    pub rc: stock::ReceiptState,
    pub ls: stock::ListState,
    pub im: import::State,
    pub pk: pick::State,
    pub rf: refs::State,
    pub st: settings::State,
    pub jr: String,
    pub dc: docs::State,
    pub sc: scan::State,
    /// Діалоги
    pub reserve_dlg: Option<reserves::ReserveDialog>,
    pub history: Option<String>,
    pub item_dlg: Option<items::ItemDialog>,
    pub toasts: Vec<theme::Toast>,
    /// поставити курсор у пошук на наступному кадрі
    pub focus_search: bool,
    /// позиції, які не брати в списки (лишити на складі) — спільні для «Підбору» й «Видаткової»
    pub excl: std::collections::BTreeSet<String>,
    /// відкривати створені звіти (у тестах вимкнено)
    pub open_files: bool,
    frames: u32,
    /// назва компанії в лівій панелі (Налаштування)
    pub company: String,
    pub upd: UpdState,
    /// копія бази, що зараз пишеться
    copying: Option<std::sync::mpsc::Receiver<anyhow::Result<Option<std::path::PathBuf>>>>,
}

/// Стан перевірки / встановлення оновлення
pub enum UpdState {
    Idle,
    Checking(std::sync::mpsc::Receiver<anyhow::Result<Option<crate::update::Release>>>),
    Available(crate::update::Release),
    Installing(crate::update::Release, std::sync::mpsc::Receiver<anyhow::Result<std::path::PathBuf>>),
    Installed(String, std::path::PathBuf),
    Failed(crate::update::Release, String),
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> App {
        App::build(&cc.egui_ctx, Config::load(), true)
    }

    /// Окремо від вікна — щоб інтерфейс можна було перевіряти тестами
    pub fn build(ctx: &egui::Context, cfg: Config, updates: bool) -> App {
        theme::setup(ctx);
        let provider = sync::provider(&cfg);
        let mut app = App {
            cfg: cfg.clone(),
            provider,
            db: None,
            snap: Snapshot::default(),
            tab: Tab::Overview,
            status: String::new(),
            error: None,
            info: None,
            last_beat: Instant::now(),
            ov: Default::default(),
            rs: Default::default(),
            rc: Default::default(),
            ls: Default::default(),
            im: Default::default(),
            pk: Default::default(),
            rf: Default::default(),
            st: settings::State::from_cfg(&cfg),
            jr: String::new(),
            dc: Default::default(),
            sc: scan::State::new(),
            reserve_dlg: None,
            history: None,
            item_dlg: None,
            toasts: vec![],
            focus_search: false,
            excl: Default::default(),
            open_files: true,
            frames: 0,
            company: "Myas".into(),
            upd: UpdState::Idle,
            copying: None,
        };
        app.connect();
        app.copy_base(); // якщо минулого разу копія не вдалася — надолужити
        crate::update::cleanup();
        // перевірка оновлень — лише один раз, при запуску програми
        let enabled = updates && app.db.as_ref().and_then(|d| d.setting("update_check")).map(|v| v != "0").unwrap_or(true);
        if enabled {
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(crate::update::check());
                ctx.request_repaint();
            });
            app.upd = UpdState::Checking(rx);
        }
        app
    }

    /// Копія бази в папку з налаштувань (якщо її задано)
    pub fn copy_base(&mut self) {
        let Some(db) = &self.db else { return };
        if let Some(dir) = db.setting("backup_dir").filter(|s| !s.trim().is_empty()) {
            self.copying = Some(crate::backup::start(&db.path, std::path::Path::new(&dir)));
        }
    }

    fn poll_copy(&mut self) {
        let Some(rx) = &self.copying else { return };
        match rx.try_recv() {
            Ok(Ok(Some(p))) => self.info = Some(format!("Копію бази збережено: {}", p.file_name().unwrap_or_default().to_string_lossy())),
            Ok(Err(e)) => self.error = Some(format!("Копію бази не збережено: {e:#}")),
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            _ => {}
        }
        self.copying = None;
    }

    /// Відкрити базу згідно з налаштуваннями сховища
    pub fn connect(&mut self) {
        self.db = None;
        match self.provider.start() {
            Ok(w) => {
                if let Some(w) = w {
                    self.info = Some(w);
                }
                match Db::open(&self.provider.db_path()) {
                    Ok(db) => {
                        self.db = Some(db);
                        self.load_base();
                    }
                    Err(e) => self.error = Some(format!("{e:#}")),
                }
            }
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                self.tab = Tab::Settings;
            }
        }
    }

    /// Перечитати все, що залежить від бази
    fn load_base(&mut self) {
        self.reload();
        self.status = self.provider.describe();
        let Some(db) = &self.db else { return };
        self.pk.init(db);
        self.st.load_db(db);
        self.excl = db.setting("excluded_items").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        self.company = db.setting("company").filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Myas".into());
    }

    /// Замінити базу перевіреним файлом; незавершені форми й перегляди стосувалися старої бази — скидаємо
    pub fn swap_base(&mut self, c: &crate::swap::Candidate) {
        let Some(db) = self.db.as_mut() else { return };
        match crate::swap::apply(db, c) {
            Ok(saved) => {
                self.ov = Default::default();
                self.rs = Default::default();
                self.rc = Default::default();
                self.ls = Default::default();
                self.im = Default::default();
                self.pk = Default::default();
                self.rf = Default::default();
                self.dc = Default::default();
                self.reserve_dlg = None;
                self.item_dlg = None;
                self.history = None;
                self.load_base();
                self.info = Some(format!("Базу замінено: позицій {}, у наявності {}, активних резервів {}.\n\nПопередню базу збережено:\n{}", c.items, c.in_stock, c.reserves, saved.display()));
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    pub fn reload(&mut self) {
        if let Some(db) = &self.db {
            match db.snapshot() {
                Ok(s) => {
                    self.snap = s;
                    self.rf.loaded = false;
                }
                Err(e) => self.error = Some(format!("{e:#}")),
            }
        }
    }

    /// Виключити позицію зі списків або повернути її; пам'ятається й після закриття програми
    pub fn exclude(&mut self, id: &str, on: bool) {
        let changed = if on { self.excl.insert(id.to_string()) } else { self.excl.remove(id) };
        if changed {
            let v = serde_json::to_string(&self.excl).unwrap_or_default();
            if let Some(Err(e)) = self.db.as_ref().map(|d| d.set_setting("excluded_items", &v)) {
                self.error = Some(format!("{e:#}"));
            }
        }
    }

    /// Виконати дію з базою, показати результат, оновити знімок
    pub fn act<T>(&mut self, f: impl FnOnce(&mut Db) -> anyhow::Result<T>) -> Option<T> {
        let db = self.db.as_mut()?;
        match f(db) {
            Ok(v) => {
                self.reload();
                Some(v)
            }
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                None
            }
        }
    }
}

struct NavItem {
    tab: Tab,
    icon: &'static str,
    label: &'static str,
    key: &'static str,
}
const NAV: [(&str, &[NavItem]); 4] = [
    ("СКЛАД", &[
        NavItem { tab: Tab::Overview, icon: ic::SQUARES_FOUR, label: "Огляд залишків", key: "Ctrl+1" },
        NavItem { tab: Tab::Reserves, icon: ic::BOOKMARK_SIMPLE, label: "Резерви", key: "Ctrl+2" },
        NavItem { tab: Tab::Receipt, icon: ic::TRAY_ARROW_DOWN, label: "Прихід товару", key: "Ins" },
    ]),
    ("ДОКУМЕНТИ", &[
        NavItem { tab: Tab::Import, icon: ic::FILE_ARROW_DOWN, label: "Звіт бухгалтерії", key: "Ctrl+4" },
        NavItem { tab: Tab::Pick, icon: ic::TARGET, label: "Підбір на суму", key: "Ctrl+5" },
        NavItem { tab: Tab::List, icon: ic::FILE_TEXT, label: "Видаткова (список)", key: "Ctrl+6" },
        NavItem { tab: Tab::Docs, icon: ic::FILES, label: "Створені списки", key: "Ctrl+0" },
        NavItem { tab: Tab::Scan, icon: ic::SCAN, label: "Сканування", key: "Ctrl+D" },
    ]),
    ("ДОВІДНИКИ", &[NavItem { tab: Tab::Refs, icon: ic::TAG, label: "Проєкти й категорії", key: "Ctrl+7" }]),
    ("СЕРВІС", &[
        NavItem { tab: Tab::Journal, icon: ic::CLOCK_COUNTER_CLOCKWISE, label: "Журнал дій", key: "Ctrl+8" },
        NavItem { tab: Tab::Settings, icon: ic::GEAR, label: "Налаштування", key: "Ctrl+9" },
    ]),
];

impl App {
    fn hotkeys(&mut self, ctx: &egui::Context) {
        let (ctrl_n, f5, ins, ctrl_f) = ctx.input(|i| {
            let mut n = None;
            if i.modifiers.command {
                for (k, d) in [(egui::Key::Num1, 1), (egui::Key::Num2, 2), (egui::Key::Num3, 3), (egui::Key::Num4, 4), (egui::Key::Num5, 5), (egui::Key::Num6, 6), (egui::Key::Num7, 7), (egui::Key::Num8, 8), (egui::Key::Num9, 9)] {
                    if i.key_pressed(k) {
                        n = Some(d);
                    }
                }
            }
            if i.modifiers.command && i.key_pressed(egui::Key::Num0) {
                n = Some(10);
            }
            if i.modifiers.command && i.key_pressed(egui::Key::D) {
                n = Some(11);
            }
            (n, i.key_pressed(egui::Key::F5), i.key_pressed(egui::Key::Insert), i.modifiers.command && i.key_pressed(egui::Key::F))
        });
        if let Some(n) = ctrl_n.filter(|n| *n != 11 || self.sc.exe.is_some()) {
            self.tab = [Tab::Overview, Tab::Reserves, Tab::Receipt, Tab::Import, Tab::Pick, Tab::List, Tab::Refs, Tab::Journal, Tab::Settings, Tab::Docs, Tab::Scan][n - 1];
        }
        if f5 {
            self.reload();
            self.toasts.push(theme::Toast { text: "Дані оновлено".into(), kind: theme::ToastKind::Info, born: Instant::now() });
        }
        if ins && self.reserve_dlg.is_none() && self.item_dlg.is_none() {
            self.tab = Tab::Receipt;
        }
        if ctrl_f {
            if self.tab != Tab::Reserves && self.tab != Tab::Journal && self.tab != Tab::Docs {
                self.tab = Tab::Overview;
            }
            self.focus_search = true;
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let today = crate::util::today();
        let active = self.snap.reserves.iter().filter(|r| r.status == crate::model::ST_ACTIVE).count();
        let expired = self.snap.reserves.iter().filter(|r| r.expired(&today)).count();
        egui::SidePanel::left("nav")
            .exact_width(236.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(theme::SIDEBAR).inner_margin(egui::Margin { left: 12.0, right: 12.0, top: 16.0, bottom: 12.0 }))
            .show(ctx, |ui| {
                // логотип
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 9.0, theme::SUN);
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, ic::SUN, egui::FontId::proportional(22.0), Color32::WHITE);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add(egui::Label::new(theme::b(&self.company).size(16.0).color(Color32::WHITE)).truncate());
                        ui.label(RichText::new("Облік складу").size(12.0).color(theme::SIDEBAR_MUTED));
                    });
                });
                ui.add_space(14.0);
                for (group, items) in NAV.iter() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(*group).size(11.0).family(theme::semibold()).color(theme::SIDEBAR_MUTED));
                    ui.add_space(2.0);
                    for it in items.iter() {
                        if it.tab == Tab::Scan && self.sc.exe.is_none() {
                            continue;
                        }
                        let sel = self.tab == it.tab;
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), egui::Sense::click());
                        let p = ui.painter();
                        if sel {
                            p.rect_filled(rect, 8.0, theme::ACCENT);
                        } else if resp.hovered() {
                            p.rect_filled(rect, 8.0, theme::SIDEBAR_HOVER);
                        }
                        let fg = if sel { Color32::WHITE } else { theme::SIDEBAR_TEXT };
                        p.text(rect.left_center() + Vec2::new(12.0, 0.0), egui::Align2::LEFT_CENTER, it.icon, egui::FontId::proportional(18.0), fg);
                        p.text(rect.left_center() + Vec2::new(40.0, 0.0), egui::Align2::LEFT_CENTER, it.label, egui::FontId::proportional(14.0), fg);
                        // лічильники
                        let badge: Option<(String, Color32)> = match it.tab {
                            Tab::Reserves if expired > 0 => Some((expired.to_string(), theme::SUN)),
                            Tab::Reserves => Some((active.to_string(), if sel { Color32::from_rgb(90, 140, 240) } else { theme::SIDEBAR_HOVER })),
                            Tab::Import if self.im.preview.is_some() => Some(("1".into(), theme::SUN)),
                            _ => None,
                        };
                        if let Some((t, bg)) = badge {
                            let g = p.layout_no_wrap(t, egui::FontId::new(11.0, theme::semibold()), Color32::WHITE);
                            let w = g.size().x + 12.0;
                            let br = egui::Rect::from_center_size(rect.right_center() - Vec2::new(8.0 + w / 2.0, 0.0), Vec2::new(w, 18.0));
                            p.rect_filled(br, 9.0, bg);
                            p.galley(br.center() - g.size() / 2.0, g, Color32::WHITE);
                        }
                        if resp.clicked() {
                            self.tab = it.tab;
                        }
                        resp.on_hover_text(it.key).on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                }
                // низ: сховище
                let need = if self.provider.manual() && self.db.is_some() { 132.0 } else { 92.0 };
                ui.add_space((ui.available_height() - need).max(8.0));
                {
                    let (icon, col) = if self.db.is_none() { (ic::WARNING, theme::SUN) } else if matches!(self.cfg.mode, crate::sync::config::Mode::Local) { (ic::HARD_DRIVES, theme::SIDEBAR_TEXT) } else { (ic::CLOUD_CHECK, Color32::from_rgb(110, 200, 140)) };
                    egui::Frame::none().fill(theme::SIDEBAR_HOVER).rounding(8.0).inner_margin(8.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_top(|ui| {
                            ui.label(RichText::new(icon).size(18.0).color(col));
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(theme::b(mode_short(&self.cfg.mode)).size(12.0).color(Color32::WHITE));
                                ui.label(RichText::new(crate::util::user_name()).size(11.0).color(theme::SIDEBAR_MUTED));
                            });
                        });
                    })
                    .response
                    .on_hover_text(&self.status);
                    ui.add_space(6.0);
                    if self.provider.manual() && self.db.is_some() {
                        ui.horizontal(|ui| {
                            ui.visuals_mut().widgets.inactive.weak_bg_fill = theme::SIDEBAR_HOVER;
                            ui.visuals_mut().widgets.inactive.fg_stroke.color = Color32::WHITE;
                            ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
                            if ui.button(format!("{} Відправити", ic::CLOUD_ARROW_UP)).clicked() {
                                match self.provider.push(self.db.as_ref().unwrap()) {
                                    Ok(m) => self.info = Some(m),
                                    Err(e) => self.error = Some(format!("{e:#}")),
                                }
                            }
                            if ui.button(format!("{} Отримати", ic::CLOUD_ARROW_DOWN)).clicked() {
                                match self.provider.pull(self.db.as_mut().unwrap()) {
                                    Ok(m) => {
                                        self.info = Some(m);
                                        self.reload();
                                    }
                                    Err(e) => self.error = Some(format!("{e:#}")),
                                }
                            }
                        });
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("v{} · F5 — оновити · Ctrl+F — пошук", env!("CARGO_PKG_VERSION"))).size(11.0).color(theme::SIDEBAR_MUTED));
                }
            });
    }
}

impl App {
    fn poll_update(&mut self) {
        let next = match &self.upd {
            UpdState::Checking(rx) => match rx.try_recv() {
                Ok(Ok(Some(r))) => Some(UpdState::Available(r)),
                Ok(_) | Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(UpdState::Idle),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            },
            UpdState::Installing(r, rx) => match rx.try_recv() {
                Ok(Ok(p)) => Some(UpdState::Installed(r.version.clone(), p)),
                Ok(Err(e)) => Some(UpdState::Failed(r.clone(), format!("{e:#}"))),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(UpdState::Failed(r.clone(), "оновлення перервано".into())),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            },
            _ => None,
        };
        if let Some(n) = next {
            self.upd = n;
        }
    }

    fn update_banner(&mut self, ui: &mut egui::Ui) {
        let mut act: Option<u8> = None; // 1 оновити, 2 що нового, 3 пізніше, 4 перезапустити
        let (icon, col, soft, text, buttons): (&str, Color32, Color32, String, &[(&str, u8)]) = match &self.upd {
            UpdState::Available(r) => (ic::ARROW_CIRCLE_UP, theme::ACCENT_D, theme::ACCENT_SOFT, format!("Доступна нова версія {} (у вас {})", r.version, crate::update::CURRENT), &[("Оновити", 1), ("Що нового", 2), ("Пізніше", 3)]),
            UpdState::Installing(r, _) => (ic::DOWNLOAD_SIMPLE, theme::ACCENT_D, theme::ACCENT_SOFT, format!("Завантажую версію {}…", r.version), &[]),
            UpdState::Installed(v, _) => (ic::CHECK_CIRCLE, theme::GREEN, theme::GREEN_SOFT, format!("Версію {v} встановлено. Перезапустіть програму, щоб перейти на неї."), &[("Перезапустити", 4), ("Пізніше", 3)]),
            UpdState::Failed(_, e) => (ic::WARNING, theme::AMBER, theme::AMBER_SOFT, format!("Не вдалося оновити автоматично: {e}"), &[("Завантажити вручну", 2), ("Закрити", 3)]),
            _ => return,
        };
        egui::Frame::none().fill(soft).rounding(10.0).inner_margin(egui::Margin::symmetric(14.0, 8.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(20.0).color(col));
                ui.label(theme::b(text).color(col));
                if matches!(self.upd, UpdState::Installing(..)) {
                    ui.spinner();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (i, (t, a)) in buttons.iter().enumerate().rev() {
                        let r = if i == 0 { theme::primary(ui, *t) } else { ui.button(*t) };
                        if r.clicked() {
                            act = Some(*a);
                        }
                    }
                });
            });
        });
        ui.add_space(10.0);
        match act {
            Some(1) => {
                if let UpdState::Available(r) = &self.upd {
                    let r = r.clone();
                    let (tx, rx) = std::sync::mpsc::channel();
                    let ctx = ui.ctx().clone();
                    let r2 = r.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::update::install(&r2));
                        ctx.request_repaint();
                    });
                    self.upd = UpdState::Installing(r, rx);
                }
            }
            Some(2) => {
                let page = match &self.upd {
                    UpdState::Available(r) | UpdState::Failed(r, _) => r.page.clone(),
                    _ => String::new(),
                };
                if !page.is_empty() {
                    widgets::open_url(&page);
                }
            }
            Some(3) => self.upd = UpdState::Idle,
            Some(4) => {
                if let UpdState::Installed(_, p) = &self.upd {
                    self.provider.stop();
                    crate::update::restart(p);
                }
            }
            _ => {}
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.draw(ctx);
        scan::place(self, frame);
    }

    /// Колір під інтерфейсом — той самий, що й фон сторінок
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.copy_base();
        if let Some(rx) = self.copying.take() {
            // вікно вже закрите; довше не чекаємо — копія надолужиться при наступному запуску
            let _ = rx.recv_timeout(std::time::Duration::from_secs(15));
        }
        self.provider.stop();
    }
}

impl App {
    /// Один кадр інтерфейсу
    pub fn draw(&mut self, ctx: &egui::Context) {
        self.poll_copy();
        if self.copying.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        if self.last_beat.elapsed().as_secs() >= 60 {
            self.provider.heartbeat();
            self.last_beat = Instant::now();
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(30));
        // розгорнути вікно на весь екран після появи (Windows ігнорує це під час створення)
        if self.frames < 3 {
            self.frames += 1;
            if self.frames == 2 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
            ctx.request_repaint();
        }
        self.hotkeys(ctx);
        self.sidebar(ctx);

        self.poll_update();
        egui::CentralPanel::default().frame(egui::Frame::none().fill(theme::BG).inner_margin(egui::Margin { left: 22.0, right: 22.0, top: 14.0, bottom: 10.0 })).show(ctx, |ui| {
            self.update_banner(ui);
            if self.db.is_none() && self.tab != Tab::Settings && self.tab != Tab::Scan {
                ui.vertical_centered(|ui| {
                    ui.add_space(90.0);
                    ui.label(RichText::new(ic::DATABASE).size(56.0).color(theme::FAINT));
                    ui.label(theme::b("База не відкрита").size(20.0));
                    ui.label(theme::muted("Перевір налаштування сховища."));
                    ui.add_space(8.0);
                    if theme::primary(ui, format!("{}  Відкрити налаштування", ic::GEAR)).clicked() {
                        self.tab = Tab::Settings;
                    }
                });
                return;
            }
            match self.tab {
                Tab::Overview => overview::ui(self, ui),
                Tab::Reserves => reserves::ui(self, ui),
                Tab::Receipt => stock::receipt_ui(self, ui),
                Tab::Import => import::ui(self, ui),
                Tab::Pick => pick::ui(self, ui),
                Tab::List => stock::list_ui(self, ui),
                Tab::Docs => docs::ui(self, ui),
                Tab::Scan => scan::ui(self, ui),
                Tab::Journal => refs::journal_ui(self, ui),
                Tab::Refs => refs::ui(self, ui),
                Tab::Settings => settings::ui(self, ui),
            }
        });

        reserves::dialog(self, ctx);
        items::dialog(self, ctx);
        overview::history_window(self, ctx);
        docs::dialog(self, ctx);
        widgets::messages(self, ctx);
    }
}

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 760.0]).with_min_inner_size([1024.0, 640.0]).with_title("Myas — облік складу").with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon.png")).unwrap_or_default()),
        ..Default::default()
    };
    eframe::run_native("Myas", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

fn mode_short(m: &crate::sync::config::Mode) -> &'static str {
    use crate::sync::config::Mode::*;
    match m {
        Local => "Локальна база",
        SharedFolder => "Спільна папка",
        GoogleSheetXlsx => "Обмін з Google (xlsx)",
        GoogleSheetsApi => "Google Sheets API",
        MicrosoftGraph => "Microsoft OneDrive",
    }
}
