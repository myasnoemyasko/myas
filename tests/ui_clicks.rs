//! Інтерфейс без вікна: кліки по кнопках у таблицях справді спрацьовують.
use eframe::egui::*;
use myas::sync::{Config, Mode};
use myas::ui::{App, Tab};

struct T {
    ctx: Context,
    app: App,
    t: f64,
    texts: Vec<(String, Rect)>,
}
impl T {
    fn new(name: &str) -> T {
        let dir = std::env::temp_dir().join(format!("myas-ui-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut db = myas::db::Db::open(&dir.join("myas.db")).unwrap();
        db.replace_all(&myas::demo::snapshot()).unwrap();
        db.set_setting("lists_folder", &dir.join("lists").to_string_lossy()).unwrap();
        drop(db);
        let ctx = Context::default();
        let app = App::build(&ctx, Config { mode: Mode::SharedFolder, folder: dir.to_string_lossy().into(), ..Default::default() }, false);
        let mut t = T { ctx, app, t: 0.0, texts: vec![] };
        for _ in 0..6 {
            t.frame(vec![]);
        }
        t
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.t += 0.05;
        let ri = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1530.0, 790.0))), time: Some(self.t), events, ..Default::default() };
        let app = &mut self.app;
        let out = self.ctx.run(ri, |ctx| app.draw(ctx));
        self.texts.clear();
        for s in out.shapes {
            collect(&s.shape, s.clip_rect, &mut self.texts);
        }
    }
    fn go(&mut self, tab: Tab) {
        self.app.tab = tab;
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }
    fn click(&mut self, p: Pos2) {
        let b = |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![]);
        self.frame(vec![b(true)]);
        self.frame(vec![b(false)]);
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }
    /// Місце видимого тексту (n-те зверху)
    fn find(&self, s: &str, n: usize) -> Pos2 {
        let mut v: Vec<Pos2> = self.texts.iter().filter(|x| x.0.trim() == s).map(|x| x.1.center()).collect();
        v.sort_by(|a, b| a.y.total_cmp(&b.y));
        *v.get(n).unwrap_or_else(|| panic!("немає «{s}» №{n}: {:?}", self.texts.iter().map(|x| &x.0).collect::<Vec<_>>()))
    }
    fn has(&self, s: &str) -> bool {
        self.texts.iter().any(|x| x.0.contains(s))
    }
}
fn collect(s: &Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|x| collect(x, clip, out)),
        Shape::Text(t) => {
            let r = Rect::from_min_size(t.pos + t.galley.rect.min.to_vec2(), t.galley.size());
            if clip.contains(r.center()) {
                out.push((t.galley.text().to_string(), r));
            }
        }
        _ => {}
    }
}

#[test]
fn overview_icons_react() {
    let mut t = T::new("ov");
    let ic = myas::ui::theme::ic::CLOCK_COUNTER_CLOCKWISE;
    let p = t.find(ic, 1);
    t.click(p);
    assert!(t.app.history.is_some(), "клік по «Історія» в {p:?} не спрацював");
}

#[test]
fn exclude_and_return_in_pick() {
    use myas::ui::theme::ic;
    let mut t = T::new("pick");
    t.app.pk.target = "400000".into();
    t.go(Tab::Pick);
    let p = t.find(&format!("{}  Підібрати", ic::MAGIC_WAND), 0);
    t.click(p);
    let first = t.app.pk.result.clone().expect("немає підбору");
    let gone = first.lines[0].clone();
    // виключаємо перший рядок — програма добирає іншу позицію
    let p = t.find(ic::PROHIBIT, 0);
    t.click(p);
    let r = t.app.pk.result.clone().unwrap();
    assert!(t.app.excl.contains(&gone.id));
    assert!(!r.lines.iter().any(|l| l.id == gone.id) && !r.lines.is_empty());
    assert!(r.diff.abs() < 0.005, "різниця {}", r.diff);
    assert!(t.has("Виключено зі списків: 1"));
    // запам'ятовується в базі
    assert!(t.app.db.as_ref().unwrap().setting("excluded_items").unwrap().contains(&gone.id));
    // закріпити рядок, потім виключити інший — закріплений лишається
    let p = t.find(ic::PUSH_PIN, 0);
    t.click(p);
    let r = t.app.pk.result.clone().unwrap();
    assert_eq!(r.lines.iter().filter(|l| l.pinned).count(), 1, "закріплення");
    let pin = r.lines.iter().find(|l| l.pinned).unwrap().clone();
    // передумали: клік по чипу повертає позицію
    let chip = t.texts.iter().find(|x| x.0.starts_with(ic::ARROW_U_UP_LEFT)).unwrap().1.center();
    t.click(chip);
    assert!(t.app.excl.is_empty() && !t.has("Виключено зі списків"));
    let r = t.app.pk.result.clone().unwrap();
    let l = r.lines.iter().find(|l| l.id == pin.id).unwrap();
    assert!(l.pinned && l.qty == pin.qty && l.pm == pin.pm);
    // новий підбір без закріплень дає той самий список, що й спочатку
    let p = t.find(&format!("{}  Підібрати", ic::MAGIC_WAND), 0);
    t.click(p);
    let ids = |o: &myas::logic::pick::Outcome| o.lines.iter().map(|l| (l.id.clone(), l.qty)).collect::<Vec<_>>();
    assert_eq!(ids(&t.app.pk.result.clone().unwrap()), ids(&first));
}

#[test]
fn exclude_and_return_in_list() {
    use myas::ui::theme::ic;
    let mut t = T::new("list");
    let it = t.app.snap.items.iter().find(|i| i.free() > 1.0).cloned().unwrap();
    t.app.ls.lines.push(myas::ui::ListLine { on: true, id: it.id.clone(), rid: String::new(), name: it.name.clone(), src: "Вільний".into(), avail: it.free(), qty: "1".into() });
    t.go(Tab::List);
    let p = t.find(ic::PROHIBIT, 0);
    t.click(p);
    assert!(t.app.ls.lines.is_empty() && t.app.ls.held.len() == 1 && t.has("Виключено зі списків: 1"));
    let chip = t.texts.iter().find(|x| x.0.starts_with(ic::ARROW_U_UP_LEFT)).unwrap().1.center();
    t.click(chip);
    assert!(t.app.ls.lines.len() == 1 && t.app.ls.lines[0].qty == "1" && t.app.excl.is_empty());
}

#[test]
fn every_page_draws() {
    let mut t = T::new("pages");
    for tab in [Tab::Overview, Tab::Reserves, Tab::Receipt, Tab::Import, Tab::Pick, Tab::List, Tab::Docs, Tab::Refs, Tab::Journal, Tab::Settings] {
        t.go(tab);
        assert!(t.app.error.is_none() && t.texts.len() > 10);
    }
}

/// Новий комп'ютер: порожня база → вибрали файл → підтвердили → у програмі дані з файлу
#[test]
fn replace_base_from_file() {
    let mut t = T::new("swap");
    let file = std::env::temp_dir().join(format!("myas-ui-swap-src-{}.db", std::process::id()));
    std::fs::copy(&t.app.db.as_ref().unwrap().path, &file).unwrap();
    let want = t.app.snap.items.len();
    t.app.act(|db| db.replace_all(&Default::default())).unwrap();
    assert!(t.app.snap.items.is_empty());
    let pick = |t: &mut T| {
        t.app.st.swap = Some(myas::swap::check(t.app.db.as_ref().unwrap(), &file).unwrap());
        t.go(Tab::Settings);
    };
    pick(&mut t);
    let no = t.texts.iter().find(|x| x.0.contains("Скасувати")).unwrap().1.center();
    t.click(no);
    assert!(t.app.st.swap.is_none() && t.app.snap.items.is_empty());
    pick(&mut t);
    let yes = t.find("Так, замінити", 0);
    t.click(yes);
    assert!(t.app.error.is_none() && t.app.st.swap.is_none());
    assert_eq!(t.app.snap.items.len(), want);
    std::fs::remove_file(&file).unwrap();
}

/// Наведення на довгу назву показує одну підсказку, а не дві
#[test]
fn one_tooltip_on_long_name() {
    let mut t = T::new("tip");
    let long = "Дуже довга назва товару, яка точно не поміщається в колонку таблиці ".repeat(5).trim().to_string();
    t.app.act(|db| {
        let mut it = db.items()?.into_iter().find(|i| i.qty > 0.0).unwrap();
        it.name = long.clone();
        it.category = String::new();
        db.replace_all(&myas::db::Snapshot { items: vec![it], ..Default::default() })
    })
    .unwrap();
    t.go(Tab::Overview);
    let p = t.texts.iter().find(|x| x.0.contains("Дуже довга")).unwrap().1.left_center() + vec2(80.0, 0.0);
    let before = t.texts.iter().filter(|x| x.0.contains("Дуже довга")).count();
    t.frame(vec![Event::PointerMoved(p)]);
    for _ in 0..40 {
        t.frame(vec![]);
    }
    let after = t.texts.iter().filter(|x| x.0.contains("Дуже довга")).count();
    assert_eq!(after - before, 1);
}

/// Кнопка «Сформувати звіт»: файл є, сума в ньому дорівнює сумі складу
#[test]
fn stock_report_button() {
    use calamine::{open_workbook_auto, Data, Reader};
    let mut t = T::new("report");
    t.app.open_files = false;
    t.go(Tab::Overview);
    let p = t.texts.iter().find(|x| x.0.contains("Сформувати звіт")).unwrap().1.center();
    t.click(p);
    assert!(t.app.error.is_none(), "{:?}", t.app.error);
    let dir = t.app.db.as_ref().unwrap().path.with_file_name(myas::logic::report::DIR);
    let f = std::fs::read_dir(&dir).unwrap().flatten().next().unwrap().path();
    let mut wb = open_workbook_auto(&f).unwrap();
    let r = wb.worksheet_range("Залишки").unwrap();
    let last = r.rows().last().unwrap();
    let items: Vec<_> = t.app.snap.items.iter().filter(|i| i.qty != 0.0).collect();
    let want: f64 = items.iter().map(|i| i.qty * i.price).sum();
    assert_eq!(last[0].to_string(), format!("Разом: {} поз.", items.len()));
    assert!(matches!(last.last().unwrap(), Data::Float(x) if (x - want).abs() < 0.5), "{last:?} {want}");
    std::fs::remove_dir_all(&dir).unwrap();
}
