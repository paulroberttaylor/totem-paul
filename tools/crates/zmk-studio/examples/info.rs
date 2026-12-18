//! Read-only probe of a connected ZMK keyboard: device info, lock state, layouts and, if unlocked,
//! layer names and the first layer's bindings. Never writes to the keymap.
use std::collections::HashMap;
use zmk_studio::{Client, Error, LockState, usage_to_keycode};

fn main() -> Result<(), Error> {
    let ports = zmk_studio::find_ports()?;
    println!("ZMK ports: {ports:?}");
    let mut c = match std::env::args().nth(1) {
        Some(p) => Client::open(&p)?,
        None => Client::open_auto()?,
    };
    let info = c.get_device_info()?;
    println!(
        "device: {} (serial: {} bytes)",
        info.name,
        info.serial_number.len()
    );
    let lock = c.get_lock_state()?;
    println!("lock state: {lock:?}");
    if lock == LockState::Locked {
        println!("locked: keymap/layout/behaviour requests need unlocking on the keyboard");
        return Ok(());
    }
    let layouts = c.get_physical_layouts()?;
    for (i, l) in layouts.layouts.iter().enumerate() {
        let active = if i as u32 == layouts.active_layout_index {
            " (active)"
        } else {
            ""
        };
        println!("layout {i}: {} ({} keys){active}", l.name, l.keys.len());
    }
    let mut names = HashMap::new();
    for id in c.list_all_behaviors()? {
        let d = c.get_behavior_details(id)?;
        names.insert(id as i32, d.display_name);
    }
    println!("{} behaviours", names.len());
    let km = c.get_keymap()?;
    println!("unsaved changes: {}", c.check_unsaved_changes()?);
    for l in &km.layers {
        println!(
            "layer {}: {:?} ({} bindings)",
            l.id,
            l.name,
            l.bindings.len()
        );
    }
    if let Some(l) = km.layers.first() {
        println!("-- layer {:?} bindings", l.name);
        for (i, b) in l.bindings.iter().enumerate() {
            let beh = names.get(&b.behavior_id).map(String::as_str).unwrap_or("?");
            let p1 = if beh == "Key Press" {
                usage_to_keycode(b.param1).unwrap_or_else(|| format!("{:#x}", b.param1))
            } else {
                b.param1.to_string()
            };
            println!("{i:2}: {beh} {p1} {}", b.param2);
        }
    }
    Ok(())
}
