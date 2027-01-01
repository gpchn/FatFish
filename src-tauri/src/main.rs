// Prevents additional console window on Windows in release, include if in dev too (console output).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    fatfish_lib::run()
}
