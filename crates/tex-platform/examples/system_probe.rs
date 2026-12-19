//! Manual check of `tex_platform`'s read-only system calls.
//!
//! `cargo run -p tex-platform --example system_probe` prints whether hibernation is allowed and
//! what the recycle bin holds. It never runs a system action.

use tex_platform::{hibernate_allowed, recycle_bin};

fn main() {
    println!("hibernate allowed: {}", hibernate_allowed());
    match recycle_bin() {
        Some(info) => println!("recycle bin: {} items, {} bytes", info.items, info.bytes),
        None => println!("recycle bin: unavailable"),
    }
}
