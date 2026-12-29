//! Копія бази в іншу папку (наприклад, на Google Drive). Кожна копія — новий файл:
//! наявні файли не змінюються й не видаляються. Програма копії лише пише, працює завжди зі своєю базою.
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

const PREFIX: &str = "Копія складу ";

fn last(dir: &Path) -> Result<Option<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(PREFIX)) && p.extension().is_some_and(|x| x == "db")).collect();
    v.sort();
    Ok(v.pop())
}

/// Записати копію. None — з минулої копії нічого не змінилося.
fn save(data: &[u8], dir: &Path) -> Result<Option<PathBuf>> {
    if !dir.is_dir() {
        // створюємо лише останню папку: якщо диска немає, має бути помилка, а не папка деінде
        std::fs::create_dir(dir).with_context(|| format!("папка для копій недоступна: {}", dir.display()))?;
    }
    if let Some(p) = last(dir)? {
        if std::fs::read(&p).is_ok_and(|b| b == data) {
            return Ok(None);
        }
    }
    let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S").to_string();
    for n in 0..100 {
        let p = dir.join(if n == 0 { format!("{PREFIX}{stamp}.db") } else { format!("{PREFIX}{stamp}_{n:02}.db") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => {
                std::io::Write::write_all(&mut f, data)?;
                f.sync_all()?;
                if std::fs::read(&p)? != data {
                    bail!("копія записалася з помилкою: {}", p.display());
                }
                return Ok(Some(p));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    bail!("не вдалося створити файл копії")
}

/// Почати копіювання у фоні. База читається одразу, поки з нею ніхто не працює.
pub fn start(db: &Path, dir: &Path) -> Receiver<Result<Option<PathBuf>>> {
    let (tx, rx) = channel();
    let data = std::fs::read(db);
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        let _ = tx.send(data.map_err(Into::into).and_then(|d| save(&d, &dir)));
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_file_only_when_changed() {
        let root = std::env::temp_dir().join(format!("myas-backup-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (db, dir) = (root.join("myas.db"), root.join("копії"));
        std::fs::write(&db, b"one").unwrap();
        let go = || start(&db, &dir).recv().unwrap();
        let a = go().unwrap().unwrap();
        assert!(go().unwrap().is_none());
        std::fs::write(&db, b"two").unwrap();
        let b = go().unwrap().unwrap();
        assert_ne!(a, b);
        assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()), (b"one".to_vec(), b"two".to_vec()));
        assert!(go().unwrap().is_none());
        // диска немає — помилка, нічого не створено
        assert!(start(&db, &root.join("немає").join("копії")).recv().unwrap().is_err());
        assert!(!root.join("немає").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
