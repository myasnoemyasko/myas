//! Сховище й синхронізація.
//!
//! Кожен спосіб — окремий провайдер, що реалізує [`SyncProvider`]. Щоб додати новий
//! (напр. Microsoft OneDrive через Graph API), створи файл у цій папці, реалізуй трейт
//! і допиши варіант у [`Mode`] та [`provider`]. Решта програми не змінюється.

pub mod config;
pub mod gsheet_xlsx;
pub mod local;
pub mod remote_api;
pub mod shared_folder;

use crate::db::Db;
use anyhow::Result;
pub use config::{Config, Mode};
use std::path::PathBuf;

pub trait SyncProvider {
    /// Назва для інтерфейсу
    fn title(&self) -> &'static str;
    /// Коротке пояснення, як працює
    fn describe(&self) -> String;
    /// Де лежить робоча база
    fn db_path(&self) -> PathBuf;
    /// Перед початком роботи (напр. захопити блокування спільної бази). Повертає попередження, якщо є.
    fn start(&self) -> Result<Option<String>> {
        Ok(None)
    }
    /// Під час роботи, раз на хвилину (оновити блокування тощо)
    fn heartbeat(&self) {}
    /// Перед закриттям програми
    fn stop(&self) {}
    /// Отримати зміни ззовні («Синхронізувати → Отримати»)
    fn pull(&self, _db: &mut Db) -> Result<String> {
        Ok("Для цього режиму отримувати нічого не треба — база одна.".into())
    }
    /// Відправити зміни назовні («Синхронізувати → Відправити»)
    fn push(&self, _db: &Db) -> Result<String> {
        Ok("Для цього режиму відправляти нічого не треба — зміни записуються одразу.".into())
    }
    /// Чи підтримує ручні pull/push (показувати кнопки)
    fn manual(&self) -> bool {
        false
    }
}

/// Створити провайдер за налаштуваннями
pub fn provider(cfg: &Config) -> Box<dyn SyncProvider> {
    match cfg.mode {
        Mode::Local => Box::new(local::Local::new(cfg)),
        Mode::SharedFolder => Box::new(shared_folder::SharedFolder::new(cfg)),
        Mode::GoogleSheetXlsx => Box::new(gsheet_xlsx::GoogleSheetXlsx::new(cfg)),
        Mode::GoogleSheetsApi => Box::new(remote_api::RemoteApi::google(cfg)),
        Mode::MicrosoftGraph => Box::new(remote_api::RemoteApi::microsoft(cfg)),
    }
}
