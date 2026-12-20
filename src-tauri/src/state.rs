use qingluo_core::config::{AppConfig, KEYRING_SERVICE};
use qingluo_core::core::{CoreDeps, CoreInner};
use qingluo_core::secrets::{resolve_secret, KeyringStore};
use qingluo_core::types::{ConfirmRequest, CoreEvent};
use qingluo_core::voice::tts::{build_tts, SystemTts, TtsService};
use qingluo_platform::Platform;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub core: Arc<CoreInner>,
    pub data_dir: PathBuf,
    pub tts: Arc<TtsService>,
    pub pending_confirm: Mutex<Option<ConfirmRequest>>,
    pub shortcut_error: Mutex<Option<String>>,
}

impl AppState {
    pub fn create() -> Result<AppState, String> {
        let data_dir = std::env::var_os("QINGLUO_DATA_DIR").map(PathBuf::from).unwrap_or_else(AppConfig::data_dir);
        std::fs::create_dir_all(&data_dir).map_err(|e| format!("无法创建数据目录：{e}"))?;
        let config_path = data_dir.join("config.json");
        let config = AppConfig::load_or_default(&config_path);
        let store = Arc::new(qingluo_core::store::Store::open(&data_dir.join("qingluo.db"))?);
        let secrets = Arc::new(KeyringStore::new(KEYRING_SERVICE));
        let platform: Arc<dyn Platform> = qingluo_platform::create_native_platform().map_err(|e| e.to_string())?;
        let deps = CoreDeps { config, config_path, store, secrets, platform, data_dir: data_dir.clone(), backend_override: None };
        let core = CoreInner::new(deps)?;
        let tts = Arc::new(TtsService::new(Arc::new(SystemTts::new(None, 1.0))));

        // Hooks let the core speak, stop speech, and play realtime audio without knowing the UI.
        {
            let tts_h = tts.clone();
            let core_weak = Arc::downgrade(&core);
            let speak = Arc::new(move |text: &str| {
                let Some(core) = core_weak.upgrade() else { return; };
                let cfg = core.config();
                if !cfg.tts.enabled || cfg.tts.engine == qingluo_core::config::TtsEngine::Off { return; }
                refresh_tts(&core, &tts_h);
                tts_h.speak(text);
            });
            let tts_s = tts.clone();
            let stop_speaking = Arc::new(move || { tts_s.stop(); });
            let tts_speaking = tts.clone();
            let is_speaking = Arc::new(move || tts_speaking.is_speaking());
            let inner_h = core.clone();
            let stop_live = Arc::new(move || { inner_h.stop_live(); });
            core.set_hooks(qingluo_core::core::CoreHooks {
                speak: Some(speak),
                stop_speaking: Some(stop_speaking),
                is_speaking: Some(is_speaking),
                stop_live: Some(stop_live),
                ..Default::default()
            });
        }

        let state = AppState { core, data_dir, tts, pending_confirm: Mutex::new(None), shortcut_error: Mutex::new(None) };
        refresh_tts(&state.core, &state.tts);
        Ok(state)
    }
}

/// Rebuilds the TTS engine from the current settings (falls back to the system voice).
pub fn refresh_tts(core: &CoreInner, tts: &TtsService) {
    let cfg = core.config();
    let key = resolve_secret(core.secrets().as_ref(), &cfg.tts.key_account());
    match build_tts(&cfg.tts, key) {
        Ok(engine) => tts.set_engine(engine),
        Err(_) => tts.set_engine(Arc::new(SystemTts::new(None, cfg.tts.speed))),
    }
}

/// Emits a notice to the frontend (used for errors that happen outside any command).
pub fn notice(app: &tauri::AppHandle, level: &str, message: impl Into<String>) {
    use tauri::Emitter;
    let _ = app.emit("core-event", CoreEvent::Notice { level: level.into(), message: message.into() });
}
