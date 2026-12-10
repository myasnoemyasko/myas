//! Заготовка прямої синхронізації з хмарними API (Google Sheets API, Microsoft Graph).
//!
//! Як дописати (приблизний план):
//! 1. Авторизація OAuth 2.0 (device code flow — без вбудованого браузера): отримати токен,
//!    зберегти refresh-токен у `%APPDATA%\Myas\token.json`.
//! 2. `pull`: прочитати аркуші «Склад», «Резерви», «Проєкти», «Категорії» (Sheets API values.batchGet
//!    або Graph `/workbook/worksheets/{name}/usedRange`) → зібрати `Snapshot` → `db.replace_all`.
//!    Для розбору можна перевикористати `gsheet_xlsx::snapshot_from_rows` — формат аркушів той самий.
//! 3. `push`: записати ті самі аркуші (values.batchUpdate / Graph range PATCH).
//! 4. Для злиття одночасних змін — порівнювати поле `updated` і журнал (див. таблицю `journal`).
//!
//! Мережевий клієнт (напр. crate `ureq`) підключається лише тут — решта програми не зміниться.

use super::{config::app_dir, Config, SyncProvider};
use crate::db::Db;
use anyhow::{bail, Result};
use std::path::PathBuf;

pub struct RemoteApi {
    kind: &'static str,
}
impl RemoteApi {
    pub fn google(_: &Config) -> RemoteApi {
        RemoteApi { kind: "Google Sheets API" }
    }
    pub fn microsoft(_: &Config) -> RemoteApi {
        RemoteApi { kind: "Microsoft Graph (OneDrive / SharePoint)" }
    }
}
impl SyncProvider for RemoteApi {
    fn title(&self) -> &'static str {
        self.kind
    }
    fn describe(&self) -> String {
        format!("{}: режим підготовлено в коді (src/sync/remote_api.rs), але ще не підключено. Поки база працює локально.", self.kind)
    }
    fn db_path(&self) -> PathBuf {
        app_dir().join("data").join("myas.db")
    }
    fn pull(&self, _db: &mut Db) -> Result<String> {
        bail!("{}: ще не реалізовано. Скористайся «Спільна папка» (OneDrive) або обміном через xlsx.", self.kind)
    }
    fn push(&self, _db: &Db) -> Result<String> {
        bail!("{}: ще не реалізовано.", self.kind)
    }
    fn manual(&self) -> bool {
        true
    }
}
