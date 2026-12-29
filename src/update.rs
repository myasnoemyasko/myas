//! Оновлення з GitHub Releases.
//!
//! - [`check`] — один запит до API GitHub: чи є реліз новіший за поточну версію;
//! - [`install`] — завантажити архів для цієї системи, дістати з нього ЛИШЕ виконуваний файл
//!   і підмінити поточний (старий перейменовується в `*.old`, база й налаштування не чіпаються);
//! - [`restart`] — запустити нову версію і закрити поточну.

use anyhow::{anyhow, bail, Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Репозиторій, з якого беруться оновлення
pub const REPO: &str = "myasnoemyasko/myas";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Release {
    /// версія без «v», напр. "1.3.1"
    pub version: String,
    pub notes: String,
    /// сторінка релізу на GitHub
    pub page: String,
    /// пряме посилання на архів для цієї системи (якщо він є в релізі)
    pub asset_url: Option<String>,
}

/// Назва архіву релізу для поточної системи
pub fn asset_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "Myas-windows-x64.zip"
    } else if cfg!(target_os = "macos") {
        "Myas-macos-arm64.zip"
    } else {
        "Myas-linux-x64.zip"
    }
}

/// Шлях до виконуваного файлу всередині архіву релізу
fn exe_in_zip() -> &'static str {
    if cfg!(target_os = "windows") {
        "Myas/Myas.exe"
    } else if cfg!(target_os = "macos") {
        "Myas/Myas.app/Contents/MacOS/Myas"
    } else {
        "Myas/myas"
    }
}

/// "1.10.2" > "1.9.9"; суфікси на кшталт "-beta" ігноруються
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> { v.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or("").split('.').map(|x| x.parse().unwrap_or(0)).collect() };
    let (a, b) = (parse(candidate), parse(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().try_proxy_from_env(true).timeout_connect(Duration::from_secs(8)).timeout(Duration::from_secs(120)).user_agent(&format!("Myas/{CURRENT}")).build()
}

/// Останній опублікований реліз (без чернеток і пре-релізів)
pub fn latest() -> Result<Release> {
    let v: serde_json::Value = agent()
        .get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .set("Accept", "application/vnd.github+json")
        .call()
        .context("немає зв'язку з GitHub")?
        .into_json()?;
    let tag = v["tag_name"].as_str().ok_or_else(|| anyhow!("у відповіді GitHub немає tag_name"))?;
    let asset_url = v["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"] == asset_name())).and_then(|x| x["browser_download_url"].as_str()).map(String::from);
    Ok(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        notes: v["body"].as_str().unwrap_or("").to_string(),
        page: v["html_url"].as_str().unwrap_or("").to_string(),
        asset_url,
    })
}

/// Чи є новіша версія. `Ok(None)` — оновлень немає.
pub fn check() -> Result<Option<Release>> {
    let r = latest()?;
    Ok(if is_newer(&r.version, CURRENT) { Some(r) } else { None })
}

/// Завантажити й підмінити виконуваний файл. Повертає шлях до нового файлу.
pub fn install(r: &Release) -> Result<PathBuf> {
    let url = r.asset_url.as_deref().ok_or_else(|| anyhow!("у релізі {} немає файлу {}", r.version, asset_name()))?;
    let mut buf = Vec::new();
    // архів для Windows великий (зі скануванням), тож на повільному зв'язку потрібен час
    let slow = ureq::AgentBuilder::new().try_proxy_from_env(true).timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(60)).user_agent(&format!("Myas/{CURRENT}")).build();
    slow.get(url).call().context("не вдалося завантажити оновлення")?.into_reader().take(600 * 1024 * 1024).read_to_end(&mut buf)?;
    let exe = std::env::current_exe()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    replace_exe(&buf, &exe)?;
    if cfg!(target_os = "windows") {
        // програму вже оновлено; модуль сканування лише додаємо, якщо його ще немає
        let _ = add_scanner(&buf, exe.parent().unwrap_or(Path::new(".")));
    }
    Ok(exe)
}

/// Додати папку `scanner` з архіву. Наявну не чіпаємо: у ній можуть лежати документи користувача.
pub fn add_scanner(zip_bytes: &[u8], dir: &Path) -> Result<bool> {
    let dst = dir.join("scanner");
    if dst.exists() {
        return Ok(false);
    }
    let tmp = dir.join("scanner.new");
    let _ = std::fs::remove_dir_all(&tmp);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))?;
    let mut any = false;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        let Some(name) = f.enclosed_name() else { continue };
        let Ok(rel) = name.strip_prefix("Myas/scanner") else { continue };
        let to = tmp.join(rel);
        if f.is_dir() {
            continue;
        }
        std::fs::create_dir_all(to.parent().unwrap_or(&tmp))?;
        std::io::copy(&mut f, &mut std::fs::File::create(&to)?)?;
        any = true;
    }
    if any {
        std::fs::rename(&tmp, &dst)?;
    }
    Ok(any)
}

/// Дістати з архіву виконуваний файл і поставити його на місце `exe`
pub fn replace_exe(zip_bytes: &[u8], exe: &Path) -> Result<()> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).context("пошкоджений архів оновлення")?;
    let mut data = Vec::new();
    {
        let mut f = z.by_name(exe_in_zip()).with_context(|| format!("в архіві немає {}", exe_in_zip()))?;
        f.read_to_end(&mut data)?;
    }
    if data.len() < 1024 {
        bail!("файл програми в архіві підозріло малий");
    }
    let new = exe.with_extension("new");
    let old = exe.with_extension("old");
    std::fs::write(&new, &data).with_context(|| format!("немає права запису в {}", new.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755))?;
    }
    let _ = std::fs::remove_file(&old);
    // Windows не дає перезаписати запущений exe, але дозволяє його перейменувати
    std::fs::rename(exe, &old).context("не вдалося відсунути стару версію")?;
    if let Err(e) = std::fs::rename(&new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(e).context("не вдалося поставити нову версію");
    }
    Ok(())
}

/// Прибрати залишки попереднього оновлення (`*.old`, `*.new`)
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        for ext in ["old", "new"] {
            let _ = std::fs::remove_file(exe.with_extension(ext));
        }
    }
}

/// Запустити нову версію і завершити поточну
pub fn restart(exe: &Path) -> ! {
    let _ = std::process::Command::new(exe).spawn();
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(is_newer("1.3.1", "1.3.0"));
        assert!(is_newer("v2.0.0", "1.9.9"));
        assert!(is_newer("1.10.0", "1.9.0"));
        assert!(!is_newer("1.3.0", "1.3.0"));
        assert!(!is_newer("1.2.3", "1.3.0"));
        assert!(!is_newer("1.3.0-beta", "1.3.0"));
    }

    #[test]
    fn replace_from_zip() {
        let dir = std::env::temp_dir().join(format!("myas-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(if cfg!(windows) { "Myas.exe" } else { "myas" });
        std::fs::write(&exe, b"old version").unwrap();
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let o: zip::write::SimpleFileOptions = Default::default();
            w.start_file("Myas/data/myas.db", o).unwrap();
            std::io::Write::write_all(&mut w, b"demo db must not be extracted").unwrap();
            w.start_file(exe_in_zip(), o).unwrap();
            std::io::Write::write_all(&mut w, &vec![7u8; 4096]).unwrap();
            w.start_file("Myas/scanner/_internal/a.txt", o).unwrap();
            std::io::Write::write_all(&mut w, b"new").unwrap();
            w.start_file("Myas/scanner/../../evil.txt", o).unwrap();
            w.finish().unwrap();
        }
        // модуль сканування додається, якщо його немає; наявний не змінюється
        assert!(add_scanner(buf.get_ref(), &dir).unwrap());
        let a = dir.join("scanner").join("_internal").join("a.txt");
        assert_eq!(std::fs::read(&a).unwrap(), b"new");
        std::fs::write(&a, b"mine").unwrap();
        assert!(!add_scanner(buf.get_ref(), &dir).unwrap());
        assert_eq!(std::fs::read(&a).unwrap(), b"mine");
        assert!(!dir.join("data").exists() && !dir.join("evil.txt").exists());
        replace_exe(buf.get_ref(), &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap().len(), 4096);
        assert_eq!(std::fs::read(exe.with_extension("old")).unwrap(), b"old version");
        assert!(!dir.join("data").exists(), "база з архіву не розпаковується");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
