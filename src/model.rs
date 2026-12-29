//! Моделі даних.

use serde::{Deserialize, Serialize};

pub const ST_ACTIVE: &str = "Активний";
pub const ST_WAIT: &str = "Відвантажено (чекає звіту)";
pub const ST_DONE: &str = "Відвантажено";
pub const ST_OFF: &str = "Знято";
pub const STATUSES: [&str; 4] = [ST_ACTIVE, ST_WAIT, ST_DONE, ST_OFF];

/// Позиція складу (партія). Ключ партії при імпорті = назва + ціна за одиницю.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub qty: f64,
    pub price: f64,
    pub category: String,
    pub unit: String,
    pub sku: String,
    pub note: String,
    pub updated: String,
    /// Обчислюється: активні + «чекає звіту»
    #[serde(skip)]
    pub reserved: f64,
}
impl Item {
    pub fn free(&self) -> f64 {
        self.qty - self.reserved
    }
    /// Вартість вільного; від'ємний залишок зі звіту бухгалтерії входить зі своєю сумою
    pub fn free_sum(&self) -> f64 {
        if self.qty < 0.0 { self.sum() } else { self.free().max(0.0) * self.price }
    }
    pub fn sum(&self) -> f64 {
        self.qty * self.price
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Reserve {
    pub rid: String,
    pub item_id: String,
    pub qty: f64,
    pub project: String,
    pub doc: String,
    pub date: String,
    pub until: String,
    pub who: String,
    pub status: String,
    pub closed: String,
    pub note: String,
}
impl Reserve {
    /// Чи займає резерв товар (активний або відвантажений, але ще не списаний бухгалтерією)
    pub fn holds(&self) -> bool {
        self.status == ST_ACTIVE || self.status == ST_WAIT
    }
    pub fn expired(&self, today: &str) -> bool {
        self.status == ST_ACTIVE && !self.until.is_empty() && self.until.as_str() < today
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub doc: String,
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Category {
    pub name: String,
    pub keywords: String,
    pub ord: i64,
}

/// Створений список для бухгалтерії (файл xlsx) і дані, щоб його скасувати
#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub id: i64,
    pub ts: String,
    pub user: String,
    pub file: String,
    pub path: String,
    pub project: String,
    pub total: f64,
    pub shipped: bool,
    pub undo: String,
    pub status: String,
    pub cancelled: String,
}
impl Doc {
    pub fn active(&self) -> bool {
        self.status == "active"
    }
}

/// Що повернути при скасуванні списку: резерви «як були» і коди створених резервів
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Undo {
    pub before: Vec<Reserve>,
    pub created: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LogEntry {
    pub ts: String,
    pub user: String,
    pub action: String,
    pub reference: String,
    pub details: String,
    pub item_id: String,
}
