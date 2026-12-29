//! Звіт «Залишки на складі»: простий аркуш А4 для друку — товари за категоріями, підсумки, разом.
use crate::model::Item;
use crate::util::{self, r2};
use anyhow::{bail, Result};
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Workbook};
use std::path::{Path, PathBuf};

pub const DIR: &str = "Звіти по складу";
const LINE: u32 = 0xD9DEE7;
const DARK: u32 = 0x1F2A44;
const SOFT: u32 = 0xEDF2FC;
const GRAY: u32 = 0x6B7280;

/// Записати звіт. Позиції йдуть у переданому порядку (уже за категоріями). Повертає разом, грн.
pub fn write_xlsx(path: &Path, company: &str, filter: &str, items: &[&Item]) -> Result<f64> {
    let items: Vec<&Item> = items.iter().copied().filter(|i| i.qty != 0.0).collect();
    if items.is_empty() {
        bail!("Немає позицій із залишком — звіт був би порожній.");
    }
    let with_res = items.iter().any(|i| i.reserved > 0.0);
    let mut heads = vec!["№", "Найменування", "Кількість"];
    let mut widths = vec![5.0, 58.0, 12.0];
    if with_res {
        heads.push("У резерві");
        widths.push(12.0);
    }
    heads.extend(["Ціна без ПДВ", "Сума без ПДВ"]);
    widths.extend([16.0, 18.0]);
    let last = heads.len() as u16 - 1;

    let base = || Format::new().set_font_name("Calibri").set_font_size(11).set_align(FormatAlign::VerticalCenter);
    let cell = || base().set_border_bottom(FormatBorder::Thin).set_border_bottom_color(Color::RGB(LINE));
    let minus = |f: Format, v: f64| if v < 0.0 { f.set_font_color(Color::RGB(0xC0392B)) } else { f };
    // «_0» — поле завширшки з цифру праворуч: на відміну від відступу, однакове в Excel і LibreOffice
    let num = |f: Format| f.set_align(FormatAlign::Right).set_num_format("#,##0.00_0;-#,##0.00_0");
    // дробова кількість — рівно стільки знаків, скільки є
    let count = |f: Format, v: f64| {
        let d = (0..3).find(|d| (v * 10f64.powi(*d) - (v * 10f64.powi(*d)).round()).abs() < 1e-6).unwrap_or(3) as usize;
        let p = if d == 0 { "#,##0".to_string() } else { format!("#,##0.{}", "0".repeat(d)) };
        f.set_align(FormatAlign::Right).set_num_format(format!("{p}_0;-{p}_0"))
    };
    let head = base().set_bold().set_font_color(Color::White).set_background_color(Color::RGB(DARK)).set_text_wrap();
    let cat = || base().set_bold().set_font_color(Color::RGB(DARK)).set_background_color(Color::RGB(SOFT));
    let total = || base().set_bold().set_font_size(12).set_border_top(FormatBorder::Medium).set_border_top_color(Color::RGB(DARK));

    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Залишки")?;
    ws.set_screen_gridlines(false);
    for (c, w) in widths.iter().enumerate() {
        ws.set_column_width(c as u16, *w)?;
    }
    ws.write_with_format(0, 0, "Залишки на складі", &base().set_bold().set_font_size(18).set_font_color(Color::RGB(DARK)))?;
    ws.set_row_height(0, 28)?;
    let mut sub = format!("станом на {} · суми в гривнях", util::fmt_date(&util::today()));
    if !company.trim().is_empty() {
        sub = format!("{} · {sub}", company.trim());
    }
    ws.write_with_format(1, 0, sub, &base().set_font_color(Color::RGB(GRAY)))?;
    if !filter.is_empty() {
        ws.write_with_format(2, 0, format!("Відбір: {filter}"), &base().set_font_color(Color::RGB(GRAY)))?;
    }
    const HEAD: u32 = 3;
    for (c, h) in heads.iter().enumerate() {
        ws.write_with_format(HEAD, c as u16, *h, &match c {
            0 => head.clone().set_align(FormatAlign::Center),
            1 => head.clone().set_align(FormatAlign::Left),
            _ => head.clone().set_align(FormatAlign::Right).set_indent(1),
        })?;
    }
    ws.set_row_height(HEAD, 24)?;

    let name = |i: &Item| if i.category.is_empty() { "Без категорії".to_string() } else { i.category.clone() };
    let mut row = HEAD + 1;
    let mut sum = 0.0;
    let mut cur: Option<String> = None;
    for (n, it) in items.iter().enumerate() {
        let c = name(it);
        if cur.as_ref() != Some(&c) {
            let part = r2(items.iter().filter(|i| name(i) == c).map(|i| r2(i.sum())).sum());
            for k in 0..=last {
                ws.write_blank(row, k, &cat())?;
            }
            ws.write_with_format(row, 0, &c, &cat().set_align(FormatAlign::Left).set_indent(1))?;
            ws.write_with_format(row, last, part, &num(cat()))?;
            ws.set_row_height(row, 21)?;
            row += 1;
            cur = Some(c);
        }
        let s = r2(it.sum());
        sum += s;
        ws.write_with_format(row, 0, (n + 1) as f64, &cell().set_align(FormatAlign::Center).set_font_color(Color::RGB(GRAY)))?;
        ws.write_with_format(row, 1, &it.name, &cell().set_text_wrap())?;
        ws.write_with_format(row, 2, it.qty, &minus(count(cell(), it.qty), it.qty))?;
        if with_res {
            if it.reserved > 0.0 {
                ws.write_with_format(row, 3, it.reserved, &count(cell(), it.reserved))?;
            } else {
                ws.write_blank(row, 3, &cell())?;
            }
        }
        ws.write_with_format(row, last - 1, it.price, &minus(num(cell()), it.price))?;
        ws.write_with_format(row, last, s, &num(cell()))?;
        // довгі назви переносяться — висота рядка за довжиною назви
        let wide: f64 = it.name.chars().map(|c| if c.is_uppercase() { 1.25 } else { 1.0 }).sum();
        let lines = (wide / 61.0).ceil().max(1.0);
        ws.set_row_height(row, 5.0 + 15.0 * lines)?;
        row += 1;
    }
    let sum = r2(sum);
    for k in 0..=last {
        ws.write_blank(row, k, &total())?;
    }
    ws.write_with_format(row, 0, format!("Разом: {} поз.", items.len()), &total().set_align(FormatAlign::Left).set_indent(1))?;
    ws.write_with_format(row, last, sum, &num(total()))?;
    ws.set_row_height(row, 26)?;

    ws.set_freeze_panes(HEAD + 1, 0)?;
    ws.set_repeat_rows(HEAD, HEAD)?;
    ws.set_print_area(0, 0, row, last)?;
    ws.set_paper_size(9);
    ws.set_print_fit_to_pages(1, 0);
    ws.set_print_center_horizontally(true);
    ws.set_margins(0.5, 0.4, 0.5, 0.6, 0.3, 0.3);
    ws.set_footer("&R&9Сторінка &P з &N");
    wb.save(path)?;
    Ok(sum)
}

/// Новий файл у папці «Звіти по складу» поруч із базою; наявні звіти не перезаписуються
pub fn make(db: &Path, company: &str, filter: &str, items: &[&Item]) -> Result<(PathBuf, f64)> {
    let dir = db.parent().unwrap_or(Path::new(".")).join(DIR);
    std::fs::create_dir_all(&dir)?;
    let stem = format!("Залишки на складі {}", chrono::Local::now().format("%d.%m.%Y %H-%M"));
    let mut path = dir.join(format!("{stem}.xlsx"));
    let mut k = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({k}).xlsx"));
        k += 1;
    }
    let sum = write_xlsx(&path, company, filter, items)?;
    Ok((path, sum))
}
