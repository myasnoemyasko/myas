//! Myas — локальна складська програма.
//!
//! Шари (кожен можна міняти незалежно):
//! - [`db`]     — сховище SQLite: схема, читання/запис, журнал;
//! - [`logic`]  — бізнес-логіка: резерви, прихід, імпорт звіту бухгалтерії, категорії, підбір на суму, списки;
//! - [`sync`]   — синхронізація: спільний інтерфейс [`sync::SyncProvider`] і окремі провайдери;
//! - [`ui`]     — інтерфейс (egui). Логіку не містить — лише викликає `logic`.

pub mod backup;
pub mod swap;
pub mod db;
pub mod demo;
pub mod logic;
pub mod model;
pub mod scanner;
pub mod sync;
pub mod ui;
pub mod update;
pub mod util;
