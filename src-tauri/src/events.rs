use crate::state::AppState;
use qingluo_core::types::CoreEvent;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize};

pub fn spawn_pump(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let core = app.state::<AppState>().core.clone();
        let mut rx = core.subscribe();
        loop {
            match rx.recv().await {
                Ok(ev) => handle_event(&app, &ev),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
}

fn show_confirm(app: &AppHandle) {
    let Some(w) = app.get_webview_window("confirm") else { return; };
    let lw = 400.0f64;
    let lh = 116.0f64;
    let monitor = app.primary_monitor().ok().flatten();
    if let Some(m) = monitor {
        let scale = m.scale_factor();
        let ms = m.size();
        let mp = m.position();
        let x = mp.x as f64 + (ms.width as f64 - lw * scale) / 2.0;
        let y = mp.y as f64 + ms.height as f64 * 0.16;
        let _ = w.set_position(PhysicalPosition::new(x, y));
        let _ = w.set_size(PhysicalSize::new((lw * scale) as u32, (lh * scale) as u32));
    }
    let _ = w.show();
}

fn handle_event(app: &AppHandle, ev: &CoreEvent) {
    match ev {
        CoreEvent::ConfirmRequest { request } => {
            *app.state::<AppState>().pending_confirm.lock().unwrap() = Some(request.clone());
            show_confirm(app);
        }
        CoreEvent::ConfirmResolved { id, .. } => {
            let st = app.state::<AppState>();
            let mut pending = st.pending_confirm.lock().unwrap();
            if pending.as_ref().map(|r| r.id == *id).unwrap_or(false) {
                *pending = None;
            }
            if pending.is_none() {
                if let Some(w) = app.get_webview_window("confirm") {
                    let _ = w.hide();
                }
            }
        }
        _ => {}
    }
    let _ = app.emit("core-event", ev);
}
