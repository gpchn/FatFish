mod chat;
mod commands;
mod db;
mod events;
mod llm;
mod logs;
mod memory;
mod persona;
mod scheduler;
mod settings;
mod state;
mod tools;
mod turn_loop;

use state::AppState;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager, WindowEvent,
};

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .manage(AppState::new())
        .setup(|app| {
            logs::init(app.handle().clone());
            let (db_arc, busy_arc) = {
                let state = app.state::<AppState>();
                (state.db.clone(), state.busy.clone())
            };
            persona::ensure_default_persona_file();
            let stickers = state::data_dir().join("stickers");
            let _ = std::fs::create_dir_all(&stickers);
            let sticker_readme = stickers.join("README.txt");
            if !sticker_readme.exists() {
                let _ = std::fs::write(
                    &sticker_readme,
                    "把表情包图片（png / jpg / jpeg / gif / webp）放进这个 stickers 文件夹，大肥鱼就可以用它们代替文字回复。文件名就是表情包名，例如 无语.png、开心.gif。",
                );
            }

            // ---- System tray ----
            let open = MenuItem::with_id(app, "open", "打开", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;

            let mut tray = TrayIconBuilder::with_id("main-tray")
                .menu(&menu)
                .tooltip("大肥鱼")
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => show_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let tauri::tray::TrayIconEvent::Click {
                        button: tauri::tray::MouseButton::Left,
                        button_state: tauri::tray::MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            // ---- Turn-taking engine (burst collection + reply decision) ----
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            turn_loop::init_sender(tx);
            tauri::async_runtime::spawn(turn_loop::run_loop(
                app.handle().clone(),
                db_arc.clone(),
                busy_arc.clone(),
                rx,
            ));

            // ---- Autonomous background engine ----
            tauri::async_runtime::spawn(scheduler::main_loop(
                app.handle().clone(),
                db_arc,
                busy_arc,
            ));

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::send_message,
            commands::notify_user_typing,
            commands::list_messages,
            commands::get_config,
            commands::save_config,
            commands::test_connection,
            commands::on_window_focused,
            commands::open_settings,
            commands::get_user_avatar,
            commands::save_user_avatar,
            commands::clear_user_avatar,
            commands::read_sticker,
            commands::clear_chat_history,
            logs::get_logs,
            logs::clear_logs,
            logs::export_logs
        ])
        .run(tauri::generate_context!())
        .expect("error while running FatFish");
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
