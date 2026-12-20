use crate::state::AppState;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "显示轻落", true, None::<&str>)?;
    let talk = MenuItem::with_id(app, "talk", "开始 / 结束说话", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "停止当前任务", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "退出轻落", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &talk, &stop, &sep, &quit])?;
    let mut builder = TrayIconBuilder::with_id("qingluo-tray")
        .menu(&menu)
        .tooltip("轻落 · 听懂中文指令的桌面助手")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "talk" => {
                let st = app.state::<AppState>();
                if st.core.is_talking() {
                    st.core.stop_talk();
                } else if let Err(e) = crate::commands::in_runtime(|| st.core.start_talk()) {
                    crate::state::notice(app, "error", e);
                }
            }
            "stop" => {
                let st = app.state::<AppState>();
                st.core.handle_escape();
                st.tts.stop();
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    // macOS 菜单栏图标使用单色模板图（由系统按亮/暗模式自动着色），尺寸与其他菜单栏应用一致（18pt）。
    #[cfg(target_os = "macos")]
    {
        let template = tauri::image::Image::from_bytes(include_bytes!("../icons/tray-template.png"))?;
        builder = builder.icon(template).icon_as_template(true);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
