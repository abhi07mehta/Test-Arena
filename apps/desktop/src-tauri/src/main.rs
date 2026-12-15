// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::load_plan,
            commands::run_plan,
            commands::list_runs,
            commands::load_run,
            commands::read_screenshot,
            commands::open_report,
            commands::app_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Test-Arena");
}
