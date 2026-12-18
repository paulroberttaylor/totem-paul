use std::time::Duration;

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "TOTEM".into());
    match zmk_ble::read_batteries_blocking(&name, Duration::from_secs(20)) {
        Ok(kb) => {
            println!("{}", kb.name);
            for r in &kb.readings {
                println!("  {}: {}%", r.display_label(), r.percent);
            }
            println!("{}", serde_json::to_string(&kb).unwrap());
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
