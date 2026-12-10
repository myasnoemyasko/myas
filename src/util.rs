//! Дрібні утиліти: округлення, нормалізація тексту, розбір чисел, дати.

/// Округлення до копійок (як у Google-версії: r2_)
pub fn r2(x: f64) -> f64 {
    ((x + f64::EPSILON.copysign(x)) * 100.0).round() / 100.0
}

/// Нормалізація для порівняння назв: нижній регістр, один пробіл
pub fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Розбір числа з тексту бухгалтерії: "1,194.150", "463 672,33", "5,5"
pub fn parse_num(s: &str) -> Option<f64> {
    let t: String = s.chars().filter(|c| !c.is_whitespace() && *c != '\u{a0}').collect();
    if t.is_empty() {
        return None;
    }
    let t = if t.contains('.') {
        t.replace(',', "")
    } else if is_thousands(&t) {
        t.replace(',', "")
    } else {
        t.replacen(',', ".", 1)
    };
    t.parse::<f64>().ok()
}

fn is_thousands(t: &str) -> bool {
    // ^\d{1,3}(,\d{3})+$
    let parts: Vec<&str> = t.split(',').collect();
    parts.len() > 1
        && !parts[0].is_empty()
        && parts[0].len() <= 3
        && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()))
        && parts[1..].iter().all(|p| p.len() == 3)
}

pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}
pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}
/// ISO-дата → дд.мм.рррр для показу
pub fn fmt_date(iso: &str) -> String {
    if iso.len() >= 10 && &iso[4..5] == "-" {
        format!("{}.{}.{}", &iso[8..10], &iso[5..7], &iso[0..4])
    } else {
        iso.to_string()
    }
}
/// дд.мм.рррр або рррр-мм-дд → ISO
pub fn parse_date(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if s.len() >= 10 && &s[4..5] == "-" {
        return Some(s[..10].to_string());
    }
    let p: Vec<&str> = s.split('.').collect();
    if p.len() == 3 && p[2].len() == 4 {
        return Some(format!("{}-{:0>2}-{:0>2}", p[2], p[1], p[0]));
    }
    None
}

/// Гроші у форматі «1 234 567,89»
pub fn money(x: f64) -> String {
    let v = r2(x);
    let neg = v < 0.0;
    let cents = (v.abs() * 100.0).round() as i64;
    let (int, frac) = (cents / 100, cents % 100);
    let s = int.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    format!("{}{},{:02}", if neg { "−" } else { "" }, out, frac)
}

/// Кількість без зайвих нулів: 124, 88,9
pub fn qty(x: f64) -> String {
    let v = (x * 1000.0).round() / 1000.0;
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{}", v).replace('.', ",")
    }
}

/// Ім'я користувача Windows/Linux для журналу
pub fn user_name() -> String {
    std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "користувач".into())
}

/// Наступний ID з префіксом: T0154, R0145
pub fn next_id<'a>(prefix: &str, ids: impl Iterator<Item = &'a str>) -> String {
    let mut max = 0u32;
    for id in ids {
        if let Some(rest) = id.strip_prefix(prefix) {
            if let Ok(n) = rest.parse::<u32>() {
                max = max.max(n);
            }
        }
    }
    format!("{}{:04}", prefix, max + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nums() {
        assert_eq!(parse_num("463,672.33"), Some(463672.33));
        assert_eq!(parse_num("1,194.150"), Some(1194.15));
        assert_eq!(parse_num("5,5"), Some(5.5));
        assert_eq!(parse_num("1 234,50"), Some(1234.5));
        assert_eq!(parse_num("2,000"), Some(2000.0));
        assert_eq!(money(1234567.891), "1 234 567,89");
        assert_eq!(r2(5.005), 5.01);
        assert_eq!(next_id("T", ["T0001", "T0153", "X9"].into_iter()), "T0154");
    }
}
