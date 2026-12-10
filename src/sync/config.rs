//! Налаштування сховища: файл `myas-config.json` поруч із програмою
//! (не в базі, бо від них залежить, де саме лежить база).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Mode {
    /// База поруч із програмою, без синхронізації
    #[default]
    Local,
    /// База у спільній/синхронізованій папці (OneDrive, Google Drive для ПК, мережевий диск)
    SharedFolder,
    /// Обмін з Google Таблицею складу через xlsx-файл
    GoogleSheetXlsx,
    /// Пряма синхронізація з Google Sheets API (заготовка)
    GoogleSheetsApi,
    /// Пряма синхронізація з Microsoft OneDrive / SharePoint через Graph API (заготовка)
    MicrosoftGraph,
}
impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Local, Mode::SharedFolder, Mode::GoogleSheetXlsx, Mode::GoogleSheetsApi, Mode::MicrosoftGraph];
    pub fn title(&self) -> &'static str {
        match self {
            Mode::Local => "Без синхронізації (база на цьому ПК)",
            Mode::SharedFolder => "Спільна папка (OneDrive / Google Drive для ПК / мережевий диск)",
            Mode::GoogleSheetXlsx => "Обмін з Google Таблицею через xlsx",
            Mode::GoogleSheetsApi => "Google Sheets API (напряму) — заготовка",
            Mode::MicrosoftGraph => "Microsoft OneDrive / SharePoint (Graph API) — заготовка",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Config {
    pub mode: Mode,
    /// Для SharedFolder: папка, де лежить спільна база
    pub folder: String,
    /// Для GoogleSheetXlsx: файл обміну (вивантаження таблиці складу у xlsx)
    pub exchange_file: String,
    /// Для API-режимів: ID таблиці / диска тощо
    pub remote_id: String,
    /// Через скільки хвилин чуже блокування вважати застарілим
    pub lock_minutes: Option<u64>,
}

impl Config {
    pub fn path() -> PathBuf {
        app_dir().join("myas-config.json")
    }
    pub fn load() -> Config {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) -> anyhow::Result<()> {
        std::fs::write(Self::path(), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

/// Папка програми (де лежить .exe); для розробки — поточна
pub fn app_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
}
