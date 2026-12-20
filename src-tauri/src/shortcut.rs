use crate::state::{notice, AppState};
use qingluo_core::config::TalkStyle;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Registers the talk shortcut (Alt+Space by default), replacing any previous binding.
pub fn register(app: &AppHandle, accel: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let shortcut: Shortcut = accel.parse().map_err(|e| format!("快捷键「{accel}」格式无效：{e}"))?;
    gs.on_shortcut(shortcut, |app, _shortcut, event| match event.state {
        ShortcutState::Pressed => on_pressed(app),
        ShortcutState::Released => on_released(app),
        _ => {}
    })
    .map_err(|e| format!("无法注册全局快捷键「{accel}」：{e}（可能已被其他应用占用）"))?;
    if let Some(st) = app.try_state::<AppState>() {
        *st.shortcut_error.lock().unwrap() = None;
    }
    Ok(())
}

fn on_pressed(app: &AppHandle) {
    let st = app.state::<AppState>();
    let cfg = st.core.config();
    match cfg.talk_style {
        TalkStyle::Hold => {
            if !st.core.is_talking() {
                // 快捷键回调在主线程触发，不在 tokio 运行时上下文里，必须经 in_runtime 进入。
                if let Err(e) = crate::commands::in_runtime(|| st.core.start_talk()) {
                    notice(app, "error", e);
                }
            }
        }
        TalkStyle::Tap => {
            if st.core.is_talking() {
                st.core.stop_talk();
            } else if let Err(e) = crate::commands::in_runtime(|| st.core.start_talk()) {
                notice(app, "error", e);
            }
        }
    }
}

fn on_released(app: &AppHandle) {
    let st = app.state::<AppState>();
    if st.core.config().talk_style == TalkStyle::Hold && st.core.is_talking() {
        st.core.stop_talk();
    }
}
