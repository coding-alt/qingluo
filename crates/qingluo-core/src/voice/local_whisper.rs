//! In-process whisper.cpp transcription for offline use (feature `local-whisper`).

use std::path::Path;

pub fn run_file(path: &Path, wav: &[u8], language: &str, prompt: &str) -> Result<String, String> {
    let (samples, rate) = crate::voice::audio::decode_wav(wav)?;
    let samples = if rate != crate::voice::audio::TARGET_RATE { crate::voice::audio::resample_mono(&samples, rate, crate::voice::audio::TARGET_RATE) } else { samples };
    if samples.len() < 1600 { return Ok(String::new()); }
    #[cfg(feature = "local-whisper")]
    {
        imp::run(path, &samples, language, prompt)
    }
    #[cfg(not(feature = "local-whisper"))]
    {
        let _ = (path, samples, language, prompt);
        Err("本机离线转写没有编译进当前版本，请改用云端转写或本机 Whisper 服务。".into())
    }
}

#[cfg(feature = "local-whisper")]
mod imp {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, OnceLock};
    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

    type Cache = Mutex<HashMap<PathBuf, Arc<WhisperContext>>>;

    fn cache() -> &'static Cache {
        static C: OnceLock<Cache> = OnceLock::new();
        C.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn context(path: &Path) -> Result<Arc<WhisperContext>, String> {
        if !path.exists() { return Err(format!("找不到本机语音模型文件：{}。请先在「设置 → 语音」下载模型。", path.display())); }
        {
            let c = cache().lock().unwrap();
            if let Some(ctx) = c.get(path) { return Ok(ctx.clone()); }
        }
        let p = path.to_string_lossy().to_string();
        let ctx = WhisperContext::new_with_params(&p, WhisperContextParameters::default()).map_err(|e| format!("加载本机语音模型失败：{e}"))?;
        let ctx = Arc::new(ctx);
        cache().lock().unwrap().insert(path.to_path_buf(), ctx.clone());
        Ok(ctx)
    }

    pub fn run(path: &Path, samples: &[f32], language: &str, prompt: &str) -> Result<String, String> {
        let ctx = context(path)?;
        let mut state = ctx.create_state().map_err(|e| format!("初始化转写状态失败：{e}"))?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        let threads = std::thread::available_parallelism().map(|n| n.get().min(8) as i32).unwrap_or(4);
        params.set_n_threads(threads);
        params.set_language(Some(if language.is_empty() { "zh" } else { language }));
        params.set_translate(false);
        params.set_no_context(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        if !prompt.is_empty() { params.set_initial_prompt(prompt); }
        state.full(params, samples).map_err(|e| format!("本机转写失败：{e}"))?;
        let n = state.full_n_segments().map_err(|e| format!("读取转写结果失败：{e}"))?;
        let mut out = String::new();
        for i in 0..n {
            if let Ok(seg) = state.full_get_segment_text(i) {
                out.push_str(&seg);
            }
        }
        Ok(out.trim().to_string())
    }
}

#[cfg(all(test, feature = "local-whisper"))]
mod tests {
    use super::*;

    /// 手工验证：用真实模型文件转写一段中文语音（默认忽略，不参与自动测试）。
    /// 运行：QINGLUO_WHISPER_MODEL=<ggml 模型路径> QINGLUO_WHISPER_WAV=<16k 单声道 wav> \
    ///       cargo test -p qingluo-core local_whisper_transcribes_real_speech -- --ignored --nocapture
    #[test]
    #[ignore]
    fn local_whisper_transcribes_real_speech() {
        let model = std::env::var("QINGLUO_WHISPER_MODEL").expect("set QINGLUO_WHISPER_MODEL");
        let wav_path = std::env::var("QINGLUO_WHISPER_WAV").expect("set QINGLUO_WHISPER_WAV");
        let wav = std::fs::read(&wav_path).expect("read wav");
        let prompt = std::env::var("QINGLUO_WHISPER_PROMPT").unwrap_or_default();
        let text = run_file(Path::new(&model), &wav, "zh", &prompt).expect("transcribe");
        println!("TRANSCRIBED: {text}");
        assert!(text.contains('滚') || text.contains('滾') || text.contains('屏') || text.contains('平'), "unexpected transcript: {text}");
    }
}
