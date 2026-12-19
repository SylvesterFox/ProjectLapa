#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = unknown_cu_mod_manager_lib::run() {
        eprintln!("UNKNOWN failed to start: {error}");
        std::process::exit(1);
    }
}
