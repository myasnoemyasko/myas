//! Перевірити оновлення з командного рядка: `cargo run --example check_update`
fn main() {
    println!("поточна версія: {}", myas::update::CURRENT);
    match myas::update::latest() {
        Ok(r) => println!("останній реліз: {} ({}) файл: {:?}; новіший: {}", r.version, r.page, r.asset_url, myas::update::is_newer(&r.version, myas::update::CURRENT)),
        Err(e) => println!("помилка: {e:#}"),
    }
}
