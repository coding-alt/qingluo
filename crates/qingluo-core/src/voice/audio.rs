//! Microphone capture (cpal), resampling to 16 kHz mono, WAV encoding and a simple energy VAD.

use std::sync::mpsc;
use std::sync::Arc;

pub const TARGET_RATE: u32 = 16000;

pub fn resample_mono(input: &[f32], from_hz: u32, to_hz: u32) -> Vec<f32> {
    if from_hz == to_hz || input.is_empty() { return input.to_vec(); }
    let ratio = from_hz as f64 / to_hz as f64;
    let out_len = ((input.len() as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src = i as f64 * ratio;
        let i0 = src.floor() as usize;
        let frac = (src - i0 as f64) as f32;
        let a = input[i0.min(input.len() - 1)];
        let b = input[(i0 + 1).min(input.len() - 1)];
        out.push(a + (b - a) * frac);
    }
    out
}

/// Streaming linear resampler that carries the fractional position across callbacks.
pub struct StreamResampler {
    ratio: f64,
    pos: f64,
    buf: Vec<f32>,
}

impl StreamResampler {
    pub fn new(from_hz: u32, to_hz: u32) -> Self {
        Self { ratio: from_hz as f64 / to_hz.max(1) as f64, pos: 0.0, buf: Vec::new() }
    }

    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if input.is_empty() { return vec![]; }
        if (self.ratio - 1.0).abs() < f64::EPSILON {
            return input.to_vec();
        }
        self.buf.extend_from_slice(input);
        let mut out = Vec::new();
        while self.pos + 1.0 < self.buf.len() as f64 {
            let i = self.pos.floor() as usize;
            let frac = (self.pos - i as f64) as f32;
            out.push(self.buf[i] + (self.buf[i + 1] - self.buf[i]) * frac);
            self.pos += self.ratio;
        }
        let drop_n = (self.pos.floor() as usize).min(self.buf.len().saturating_sub(1));
        if drop_n > 0 {
            self.buf.drain(..drop_n);
            self.pos -= drop_n as f64;
        }
        out
    }
}

/// Encodes mono f32 samples as a 16-bit PCM WAV file.
pub fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let spec = hound::WavSpec { channels: 1, sample_rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        if let Ok(mut w) = hound::WavWriter::new(&mut cursor, spec) {
            for &s in samples {
                let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                let _ = w.write_sample(v);
            }
            let _ = w.finalize();
        }
    }
    cursor.into_inner()
}

pub fn decode_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let mut r = hound::WavReader::new(std::io::Cursor::new(bytes)).map_err(|e| format!("无法解析音频：{e}"))?;
    let spec = r.spec();
    if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 16 {
        return Err("仅支持 16 位 PCM 音频".into());
    }
    let ch = spec.channels.max(1) as usize;
    let mut out = Vec::new();
    let mut acc = 0f32;
    let mut n = 0usize;
    for s in r.samples::<i16>() {
        let v = s.map_err(|e| format!("音频数据损坏：{e}"))? as f32 / 32768.0;
        acc += v;
        n += 1;
        if n == ch { out.push(acc / ch as f32); acc = 0.0; n = 0; }
    }
    Ok((out, spec.sample_rate))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadEvent {
    Silence,
    SpeechStart,
    Speech,
    SpeechEnd,
}

/// Energy based voice activity detector with a silence hangover (default 800 ms).
pub struct Vad {
    threshold: f32,
    silence_ms: u32,
    min_speech_ms: u32,
    sample_rate: u32,
    voiced_ms: u32,
    silent_ms: u32,
    in_speech: bool,
}

impl Vad {
    pub fn new(threshold: f32, silence_ms: u32) -> Self {
        Self { threshold, silence_ms, min_speech_ms: 120, sample_rate: TARGET_RATE, voiced_ms: 0, silent_ms: 0, in_speech: false }
    }

    pub fn with_rate(mut self, rate: u32) -> Self { self.sample_rate = rate.max(1); self }

    pub fn rms(samples: &[f32]) -> f32 {
        if samples.is_empty() { return 0.0; }
        let sum: f32 = samples.iter().map(|s| s * s).sum();
        (sum / samples.len() as f32).sqrt()
    }

    pub fn reset(&mut self) { self.voiced_ms = 0; self.silent_ms = 0; self.in_speech = false; }
    pub fn in_speech(&self) -> bool { self.in_speech }

    pub fn push(&mut self, samples: &[f32]) -> VadEvent {
        let chunk_ms = (samples.len() as u64 * 1000 / self.sample_rate as u64) as u32;
        let voiced = Self::rms(samples) >= self.threshold;
        if voiced {
            self.silent_ms = 0;
            if self.in_speech {
                self.voiced_ms = self.voiced_ms.saturating_add(chunk_ms);
                VadEvent::Speech
            } else {
                self.voiced_ms = self.voiced_ms.saturating_add(chunk_ms);
                if self.voiced_ms >= self.min_speech_ms {
                    self.in_speech = true;
                    VadEvent::SpeechStart
                } else {
                    VadEvent::Silence
                }
            }
        } else {
            self.voiced_ms = 0;
            if self.in_speech {
                self.silent_ms = self.silent_ms.saturating_add(chunk_ms);
                if self.silent_ms >= self.silence_ms {
                    self.in_speech = false;
                    self.silent_ms = 0;
                    VadEvent::SpeechEnd
                } else {
                    VadEvent::Speech
                }
            } else {
                VadEvent::Silence
            }
        }
    }
}

/// Handle to a running microphone capture. Dropping it does not stop the microphone; call `stop`.
pub struct RecorderHandle {
    stop: Arc<dyn Fn() + Send + Sync>,
}

impl RecorderHandle {
    pub fn stop(&self) { (self.stop)(); }
}

pub struct AudioInput;

impl AudioInput {
    pub fn default_input_name() -> Option<String> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            use cpal::traits::{DeviceTrait, HostTrait};
            let host = cpal::default_host();
            let device = host.default_input_device()?;
            device.name().ok()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        { None }
    }

    /// Starts capturing 16 kHz mono audio and calls `on_chunk` from the audio thread.
    pub fn start(on_chunk: Box<dyn Fn(&[f32]) + Send + Sync + 'static>) -> Result<RecorderHandle, String> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        std::thread::Builder::new().name("qingluo-audio".into()).spawn(move || match build_stream(on_chunk) {
            Ok((_stream, _rate)) => {
                let _ = ready_tx.send(Ok(()));
                let _ = stop_rx.recv();
                // Stream is dropped here, releasing the microphone.
            }
            Err(e) => { let _ = ready_tx.send(Err(e)); }
        }).map_err(|e| format!("无法创建音频线程：{e}"))?;
        match ready_rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(Ok(())) => {
                let stop_tx = std::sync::Mutex::new(stop_tx);
                Ok(RecorderHandle { stop: Arc::new(move || { let _ = stop_tx.lock().unwrap().send(()); }) })
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Err("启动麦克风超时。请检查系统隐私设置里的麦克风权限。".into()),
        }
    }

    /// Starts live-mode capture. On macOS this uses AVAudioEngine with hardware acoustic echo
    /// cancellation (so the assistant can keep listening while speaking); when voice processing
    /// is unavailable it falls back to the normal microphone stream.
    pub fn start_live(on_chunk: Box<dyn Fn(&[f32]) + Send + Sync + 'static>) -> Result<(RecorderHandle, bool), String> {
        let chunk: Arc<dyn Fn(&[f32]) + Send + Sync> = Arc::from(on_chunk);
        #[cfg(target_os = "macos")]
        {
            let chunk_cb = chunk.clone();
            match crate::voice::native_audio::start_capture(Box::new(move |samples| chunk_cb(samples)), true) {
                Ok((stop, aec)) => return Ok((RecorderHandle { stop }, aec)),
                Err(e) => {
                    eprintln!("轻落：原生回声消除音频不可用（{e}），改用普通麦克风");
                }
            }
        }
        let handle = Self::start(Box::new(move |samples| chunk(samples)))?;
        Ok((handle, false))
    }
}

fn build_stream(on_chunk: Box<dyn Fn(&[f32]) + Send + Sync + 'static>) -> Result<(cpal::Stream, u32), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or_else(|| "没有找到可用的麦克风。".to_string())?;
    let supported = device.default_input_config().map_err(|e| format!("无法读取麦克风配置：{e}"))?;
    let channels = supported.channels().max(1) as usize;
    let rate = supported.sample_rate().0;
    let err_fn = |e| eprintln!("音频输入错误：{e}");
    let on_chunk: Arc<dyn Fn(&[f32]) + Send + Sync> = Arc::from(on_chunk);
    let config: cpal::StreamConfig = supported.config();
    // Resampling happens upstream: build_input_stream yields native-rate mono chunks which we
    // resample inside the callback closures below.
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => {
            let on_chunk = on_chunk.clone();
            let mut rs = StreamResampler::new(rate, TARGET_RATE);
            device.build_input_stream(&config, move |data: &[f32], _| {
                let mono: Vec<f32> = data.chunks(channels).map(|c| c.iter().sum::<f32>() / channels as f32).collect();
                let out = rs.process(&mono);
                if !out.is_empty() { on_chunk(&out); }
            }, err_fn, None)
        }
        cpal::SampleFormat::I16 => {
            let on_chunk = on_chunk.clone();
            let mut rs = StreamResampler::new(rate, TARGET_RATE);
            device.build_input_stream(&config, move |data: &[i16], _| {
                let mono: Vec<f32> = data.chunks(channels).map(|c| c.iter().map(|s| *s as f32 / 32768.0).sum::<f32>() / channels as f32).collect();
                let out = rs.process(&mono);
                if !out.is_empty() { on_chunk(&out); }
            }, err_fn, None)
        }
        cpal::SampleFormat::U16 => {
            let on_chunk = on_chunk.clone();
            let mut rs = StreamResampler::new(rate, TARGET_RATE);
            device.build_input_stream(&config, move |data: &[u16], _| {
                let mono: Vec<f32> = data.chunks(channels).map(|c| c.iter().map(|s| (*s as f32 - 32768.0) / 32768.0).sum::<f32>() / channels as f32).collect();
                let out = rs.process(&mono);
                if !out.is_empty() { on_chunk(&out); }
            }, err_fn, None)
        }
        other => return Err(format!("麦克风使用了暂不支持的采样格式：{other:?}")),
    }.map_err(|e| format!("无法打开麦克风：{e}"))?;
    stream.play().map_err(|e| format!("无法开始录音：{e}"))?;
    Ok((stream, rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_changes_length_proportionally() {
        let input: Vec<f32> = (0..48000).map(|i| (i as f32 / 48000.0 * 2.0 * std::f32::consts::PI * 440.0).sin()).collect();
        let out = resample_mono(&input, 48000, 16000);
        assert!((out.len() as i32 - 16000).abs() <= 1);
        assert!(out.iter().all(|v| v.abs() <= 1.01));
        assert_eq!(resample_mono(&input, 16000, 16000), input);
    }

    #[test]
    fn stream_resampler_matches_batch_length() {
        let mut rs = StreamResampler::new(44100, 16000);
        let input: Vec<f32> = (0..44100).map(|i| (i as f32 * 0.05).sin()).collect();
        let mut out = Vec::new();
        for chunk in input.chunks(1024) { out.extend(rs.process(chunk)); }
        let batch = resample_mono(&input, 44100, 16000);
        assert!((out.len() as i32 - batch.len() as i32).abs() <= 2, "{} vs {}", out.len(), batch.len());
        for (a, b) in out.iter().zip(batch.iter()).take(1000) { assert!((a - b).abs() < 0.05, "{a} vs {b}"); }
    }

    #[test]
    fn wav_roundtrip() {
        let samples: Vec<f32> = (0..1600).map(|i| (i as f32 / 1600.0 * 6.28).sin() * 0.5).collect();
        let wav = encode_wav(&samples, 16000);
        assert_eq!(&wav[0..4], b"RIFF");
        let (decoded, rate) = decode_wav(&wav).unwrap();
        assert_eq!(rate, 16000);
        assert_eq!(decoded.len(), samples.len());
        for (a, b) in decoded.iter().zip(samples.iter()) { assert!((a - b).abs() < 0.001); }
    }

    #[test]
    fn vad_detects_speech_then_silence_hangover() {
        let mut vad = Vad::new(0.02, 800);
        let loud = vec![0.2f32; 320]; // 20 ms
        let quiet = vec![0.0f32; 320];
        let mut started = false;
        for _ in 0..10 { if vad.push(&loud) == VadEvent::SpeechStart { started = true; } }
        assert!(started && vad.in_speech());
        let mut ended_at = None;
        for i in 0..60 { if vad.push(&quiet) == VadEvent::SpeechEnd { ended_at = Some(i); break; } }
        // 800 ms of silence at 20 ms chunks => after 40 chunks
        assert_eq!(ended_at, Some(39));
        assert_eq!(vad.push(&quiet), VadEvent::Silence);
        // A short click (less than 120 ms) is not speech.
        let mut vad2 = Vad::new(0.02, 800);
        assert_eq!(vad2.push(&loud), VadEvent::Silence);
        assert_eq!(vad2.push(&quiet), VadEvent::Silence);
        assert!(!vad2.in_speech());
    }
}
