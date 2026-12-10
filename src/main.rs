// Без консольного вікна у Windows
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result<()> {
    myas::ui::run()
}
