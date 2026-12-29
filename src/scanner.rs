//! Модуль «Сканування документів»: окрема програма, яка читає й розкладає документи.
//!
//! Лежить у папці `scanner` поруч із програмою. Myas запускає її без власного вікна,
//! на вільному порту цього комп'ютера, і показує її сторінку у своєму вікні.
//! Якщо папки немає, розділ у меню не з'являється.

use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// Знайти програму сканування: `scanner/*.exe` поруч із Myas
pub fn find() -> Option<PathBuf> {
    let dir = crate::sync::config::app_dir().join("scanner");
    std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
}

pub struct Server {
    child: Child,
    pub port: u16,
}

impl Server {
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }
    pub fn page(&self) -> String {
        format!("{}?embed=1", self.url())
    }
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

/// Запустити й дочекатися готовності (викликати не з потоку інтерфейсу).
/// Програма сама завершиться, коли закриється Myas: вона стежить за `--parent`.
/// `own` — (назва, коди) власної компанії: у документах вона є завжди, але це не контрагент.
pub fn start(exe: &Path, own: &(String, String)) -> Result<Server> {
    let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let mut cmd = Command::new(exe);
    cmd.arg("--no-window").arg(format!("--port={port}")).arg(format!("--parent={}", std::process::id()));
    cmd.env("MYAS_OWN_NAME", &own.0).env("MYAS_OWN_CODES", &own.1);
    if let Some(d) = exe.parent() {
        cmd.current_dir(d);
    }
    let child = cmd.spawn().with_context(|| format!("Не вдалося запустити {}", exe.display()))?;
    let mut s = Server { child, port };
    let t0 = Instant::now();
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(2)).build();
    while t0.elapsed() < Duration::from_secs(60) {
        if !s.alive() {
            bail!("Модуль сканування закрився одразу після запуску");
        }
        if agent.get(&format!("{}alive", s.url())).call().is_ok() {
            return Ok(s);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = s.child.kill();
    bail!("Модуль сканування не відповідає")
}

/// Вказати модулю іншу папку бази документів
pub fn set_base(url: &str, folder: &Path) -> Result<()> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build();
    let page = agent.get(url).call()?.into_string()?;
    let token = page.split("const T=\"").nth(1).and_then(|x| x.split('"').next()).ok_or_else(|| anyhow!("Модуль сканування відповів незрозуміло"))?;
    match agent.post(&format!("{url}api/base")).set("X-Token", token).send_json(serde_json::json!({ "path": folder.to_string_lossy() })) {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(_, r)) => {
            let v: serde_json::Value = r.into_json().unwrap_or_default();
            bail!("{}", v["error"].as_str().unwrap_or("Не вдалося змінити папку"))
        }
        Err(e) => Err(e.into()),
    }
}
