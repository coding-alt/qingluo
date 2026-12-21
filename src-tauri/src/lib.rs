mod commands;
mod events;
mod shortcut;
mod state;
mod tray;

use qingluo_core::types::UserInput;
use state::AppState;
use std::sync::{Arc, Mutex};
use tauri::Manager;

/// 悬浮层当前可见提示卡在全局逻辑坐标中的矩形（见 commands::set_overlay_hit_rects）。
pub(crate) static OVERLAY_HIT_RECTS: Mutex<Vec<[f64; 4]>> = Mutex::new(Vec::new());

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::set_config,
            commands::save_api_key,
            commands::delete_api_key,
            commands::test_provider,
            commands::list_models,
            commands::submit_task,
            commands::stop_task,
            commands::set_mode,
            commands::confirm_reply,
            commands::pending_confirm,
            commands::start_talk,
            commands::stop_talk,
            commands::stop_speaking,
            commands::tts_preview,
            commands::start_live,
            commands::stop_live,
            commands::list_tasks,
            commands::get_task,
            commands::delete_task,
            commands::save_routine_from_task,
            commands::list_routines,
            commands::update_routine,
            commands::delete_routine,
            commands::run_routine,
            commands::list_app_notes,
            commands::add_app_note,
            commands::delete_app_note,
            commands::list_memories,
            commands::add_memory,
            commands::delete_memory,
            commands::list_targets,
            commands::permissions,
            commands::open_permission,
            commands::accept_disclosure,
            commands::complete_onboarding,
            commands::export_data,
            commands::delete_all_data,
            commands::check_update,
            commands::control_info,
            commands::voice_catalog,
            commands::speech_models,
            commands::install_speech_model,
            commands::remove_speech_model,
            commands::curated,
            commands::presets,
            commands::preset_detail,
            commands::state_dump,
            commands::set_overlay_hit_rects,
        ])
        .setup(|app| {
            let state = AppState::create()?;
            let cfg = state.core.config();
            let accel = cfg.shortcut.clone();
            let core = state.core.clone();
            let tts = state.tts.clone();
            app.manage(state);

            // Overlay: a full-screen, transparent, click-through canvas on the primary display.
            if let Some(overlay) = app.get_webview_window("overlay") {
                let _ = overlay.set_ignore_cursor_events(true);
                if let Ok(Some(m)) = app.primary_monitor() {
                    let _ = overlay.set_position(*m.position());
                    let _ = overlay.set_size(*m.size());
                }
            }
            // 悬浮层默认鼠标穿透；光标移到回答气泡/卡片等提示上时临时接收鼠标事件，让关闭按钮可点。
            {
                let poll_app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let mut ignoring = true;
                    loop {
                        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                        let rects = crate::OVERLAY_HIT_RECTS.lock().map(|g| g.clone()).unwrap_or_default();
                        let hit = if rects.is_empty() {
                            false
                        } else {
                            match poll_app.state::<AppState>().core.platform().cursor_position() {
                                Ok((x, y)) => commands::point_in_any(&rects, x as f64, y as f64),
                                Err(_) => false,
                            }
                        };
                        let want_ignore = !hit;
                        if want_ignore != ignoring {
                            if let Some(overlay) = poll_app.get_webview_window("overlay") {
                                let _ = overlay.set_ignore_cursor_events(want_ignore);
                            }
                            ignoring = want_ignore;
                        }
                    }
                });
            }
            tray::build(app.handle())?;

            let handle = app.handle().clone();
            if let Err(e) = shortcut::register(&handle, &accel) {
                *handle.state::<AppState>().shortcut_error.lock().unwrap() = Some(e);
            }
            events::spawn_pump(handle.clone());

            // User takeover detection + Esc×2 global stop.
            let core_input = core.clone();
            let core_esc = core.clone();
            let _ = qingluo_platform::start_input_listener(
                Arc::new(move |input: UserInput| core_input.handle_user_input(&input)),
                Arc::new(move || {
                    core_esc.handle_escape();
                    tts.stop();
                }),
            );

            // Loopback-only control service for the CLI and MCP clients.
            let core_ctl = core.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = core_ctl.start_control_server().await {
                    eprintln!("本机控制服务启动失败：{e}");
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    // Closing the main window keeps 轻落 running in the tray.
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("启动轻落失败")
        .run(|app_handle, event| {
            // macOS：点击 Dock 图标时恢复/显示主窗口（窗口被最小化或隐藏后都要能呼起）。
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                tray::show_main(app_handle);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app_handle, event);
        });
}
