//! Розділ «Сканування»: сторінка модуля документів усередині вікна програми.

use super::{widgets::*, App, Tab};
use crate::scanner::{self, Server};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

#[derive(Default)]
pub enum Phase {
    #[default]
    Off,
    Starting(Receiver<anyhow::Result<Server>>),
    Ready(Server),
    Failed(String),
}

#[derive(Default)]
pub struct State {
    pub exe: Option<PathBuf>,
    phase: Phase,
    /// де на екрані місце для сторінки (у пікселях) — заповнюється, коли розділ відкрито
    slot: Option<[i32; 4]>,
    #[cfg(windows)]
    view: Option<view::View>,
}

impl State {
    pub fn new() -> State {
        State { exe: scanner::find(), ..Default::default() }
    }
    fn begin(&mut self, ctx: &egui::Context, own: (String, String)) {
        let Some(exe) = self.exe.clone() else { return };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(scanner::start(&exe, &own));
            ctx.request_repaint();
        });
        self.phase = Phase::Starting(rx);
    }
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let own = app.db.as_ref().map(|d| (d.setting("company").unwrap_or_default(), d.setting("company_codes").unwrap_or_default())).unwrap_or_default();
    let st = &mut app.sc;
    let next = match &mut st.phase {
        Phase::Starting(rx) => match rx.try_recv() {
            Ok(Ok(s)) => Some(Phase::Ready(s)),
            Ok(Err(e)) => Some(Phase::Failed(format!("{e:#}"))),
            Err(TryRecvError::Disconnected) => Some(Phase::Failed("запуск перервано".into())),
            Err(TryRecvError::Empty) => None,
        },
        Phase::Ready(s) => (!s.alive()).then(|| Phase::Failed("Модуль сканування закрився".into())),
        _ => None,
    };
    if let Some(n) = next {
        st.phase = n;
        #[cfg(windows)]
        {
            st.view = None;
        }
    }
    if matches!(st.phase, Phase::Off) {
        st.begin(ui.ctx(), own.clone());
    }
    let url = match &st.phase {
        Phase::Ready(s) => Some(s.url()),
        _ => None,
    };
    let mut change = false;
    page_header(ui, ic::SCAN, "Сканування документів", "Програма сама читає, називає й розкладає документи по папках бази", |ui| {
        if url.is_some() && btn(ui, ic::FOLDER_OPEN, "Змінити папку бази").clicked() {
            change = true;
        }
    });
    if let (true, Some(u)) = (change, &url) {
        if let Some(p) = rfd::FileDialog::new().pick_folder() {
            match scanner::set_base(u, &p) {
                Ok(_) => {
                    app.info = Some(format!("База документів: {}", p.display()));
                    #[cfg(windows)]
                    if let Some(v) = &app.sc.view {
                        v.reload();
                    }
                }
                Err(e) => app.error = Some(format!("{e:#}")),
            }
        }
    }
    let st = &mut app.sc;
    match &st.phase {
        Phase::Ready(_) => {
            let k = ui.ctx().pixels_per_point();
            let r = ui.available_rect_before_wrap();
            st.slot = Some([(r.min.x * k).round() as i32, (r.min.y * k).round() as i32, (r.width() * k).round() as i32, (r.height() * k).round() as i32]);
        }
        Phase::Failed(e) => {
            let e = e.clone();
            let mut again = false;
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.label(RichText::new(ic::WARNING_CIRCLE).size(48.0).color(RED));
                ui.label(b("Сканування не запустилося").size(17.0));
                ui.label(muted(e));
                ui.add_space(8.0);
                again = primary(ui, "Спробувати ще раз").clicked();
            });
            if again {
                st.begin(ui.ctx(), own);
            }
        }
        _ => {
            ui.vertical_centered(|ui| {
                ui.add_space(100.0);
                ui.spinner();
                ui.label(muted("Запускаю сканування…"));
            });
        }
    }
}

/// Після малювання кадру: показати, пересунути або сховати сторінку
pub fn place(app: &mut App, frame: &eframe::Frame) {
    let blocked = app.error.is_some() || app.reserve_dlg.is_some() || app.item_dlg.is_some() || app.history.is_some();
    let slot = app.sc.slot.take().filter(|s| app.tab == Tab::Scan && !blocked && s[2] > 0 && s[3] > 0);
    #[cfg(windows)]
    {
        let st = &mut app.sc;
        if st.view.is_none() {
            if let (Some(s), Phase::Ready(srv)) = (slot, &st.phase) {
                match view::View::new(frame, &srv.page(), &srv.url(), s) {
                    Ok(v) => st.view = Some(v),
                    Err(e) => st.phase = Phase::Failed(format!("Не вдалося показати сторінку: {e}")),
                }
            }
        }
        if let Some(v) = &mut st.view {
            v.place(slot);
        }
    }
    #[cfg(not(windows))]
    let _ = (slot, frame);
}

#[cfg(windows)]
mod view {
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder};

    pub struct View {
        web: WebView,
        _ctx: WebContext,
        shown: Option<[i32; 4]>,
    }
    fn rect(s: [i32; 4]) -> Rect {
        Rect { position: PhysicalPosition::new(s[0], s[1]).into(), size: PhysicalSize::new(s[2], s[3]).into() }
    }
    impl View {
        pub fn new(frame: &eframe::Frame, page: &str, origin: &str, s: [i32; 4]) -> wry::Result<View> {
            let mut ctx = WebContext::new(Some(crate::sync::config::app_dir().join("data").join("webview")));
            let origin = origin.to_string();
            let web = WebViewBuilder::new_with_web_context(&mut ctx)
                .with_url(page)
                .with_bounds(rect(s))
                // лише сторінка модуля: жодних інших адрес і вікон
                .with_navigation_handler(move |u| u.starts_with(&origin) || u.starts_with("about:") || u.starts_with("blob:"))
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .build_as_child(frame)?;
            Ok(View { web, _ctx: ctx, shown: Some(s) })
        }
        pub fn reload(&self) {
            let _ = self.web.reload();
        }
        pub fn place(&mut self, slot: Option<[i32; 4]>) {
            if slot == self.shown {
                return;
            }
            match slot {
                Some(s) => {
                    let _ = self.web.set_bounds(rect(s));
                    if self.shown.is_none() {
                        let _ = self.web.set_visible(true);
                    }
                }
                None => {
                    let _ = self.web.set_visible(false);
                    let _ = self.web.focus_parent(); // клавіатура — знову програмі
                }
            }
            self.shown = slot;
        }
    }
}
