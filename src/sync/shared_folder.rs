//! Спільна папка: база лежить у папці, яку синхронізує OneDrive / Google Drive для ПК / мережевий диск.
//! Щоб двоє не писали одночасно (синхронізатори файлів не вміють зливати бази), поруч кладеться
//! файл блокування `myas.lock` з ім'ям користувача і ПК. Блокування оновлюється щохвилини;
//! застаріле (за замовчуванням 10 хв) можна перехопити.

use super::{Config, SyncProvider};
use anyhow::{bail, Result};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

pub struct SharedFolder {
    folder: PathBuf,
    stale: Duration,
}
impl SharedFolder {
    pub fn new(cfg: &Config) -> SharedFolder {
        SharedFolder { folder: PathBuf::from(&cfg.folder), stale: Duration::from_secs(60 * cfg.lock_minutes.unwrap_or(10)) }
    }
    fn lock_path(&self) -> PathBuf {
        self.folder.join("myas.lock")
    }
    fn me() -> String {
        format!("{}@{}", crate::util::user_name(), std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "ПК".into()))
    }
    fn write_lock(&self) -> Result<()> {
        std::fs::write(self.lock_path(), format!("{}\n{}", Self::me(), crate::util::now()))?;
        Ok(())
    }
}
impl SyncProvider for SharedFolder {
    fn title(&self) -> &'static str {
        "Спільна папка"
    }
    fn describe(&self) -> String {
        format!("Спільна база: {}. Одночасно працювати може одна людина — інші бачать, хто зайняв базу.", self.db_path().display())
    }
    fn db_path(&self) -> PathBuf {
        self.folder.join("myas.db")
    }
    fn start(&self) -> Result<Option<String>> {
        if self.folder.as_os_str().is_empty() || !self.folder.is_dir() {
            bail!("Спільна папка не знайдена: «{}». Вкажи її в Налаштуваннях.", self.folder.display());
        }
        let lp = self.lock_path();
        if let Ok(meta) = std::fs::metadata(&lp) {
            let owner = std::fs::read_to_string(&lp).unwrap_or_default().lines().next().unwrap_or("").to_string();
            let age = meta.modified().ok().and_then(|m| SystemTime::now().duration_since(m).ok()).unwrap_or_default();
            if owner != Self::me() && age < self.stale {
                bail!("Базу зараз відкрито у «{}» (оновлено {} хв тому). Зачекай або попроси закрити програму.", owner, age.as_secs() / 60);
            }
            if owner != Self::me() {
                self.write_lock()?;
                return Ok(Some(format!("Перехоплено застаріле блокування від «{}».", owner)));
            }
        }
        self.write_lock()?;
        Ok(None)
    }
    fn heartbeat(&self) {
        let _ = self.write_lock();
    }
    fn stop(&self) {
        let _ = std::fs::remove_file(self.lock_path());
    }
}
