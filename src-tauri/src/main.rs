// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Claude Code runs `scuttle.exe --statusline` for its status bar (see live.rs).
    if std::env::args().any(|a| a == "--statusline") {
        scuttle_lib::statusline_main();
        return;
    }
    scuttle_lib::run()
}
