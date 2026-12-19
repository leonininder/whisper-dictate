//! 麥克風錄音：用 cpal 收預設輸入裝置的聲音，轉成單聲道，需要時再重取樣成 16 kHz。

use anyhow::{Context, Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample};
use std::sync::{Arc, Mutex};

pub const WHISPER_RATE: u32 = 16_000;

/// 錄音中的串流。Drop 時自動關閉麥克風（選單列的橘色麥克風燈號也會熄滅）。
pub struct Recorder {
    _stream: Option<cpal::Stream>,
    buf: Arc<Mutex<Vec<f32>>>,
    rate: u32,
    /// 示範模式：用音檔代替麥克風，依真實時間逐步「錄到」（16 kHz、開始時間）
    file: Option<(Vec<f32>, std::time::Instant)>,
}

impl Recorder {
    pub fn start() -> Result<Self> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| anyhow!("找不到麥克風（預設輸入裝置）"))?;
        let supported = device.default_input_config().context("讀取麥克風設定失敗")?;
        let channels = supported.channels() as usize;
        let rate = supported.sample_rate();
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();

        let buf = Arc::new(Mutex::new(Vec::<f32>::with_capacity(rate as usize * 60)));
        let err_fn = |e: cpal::Error| eprintln!("[audio] 串流錯誤：{e}");

        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config, channels, buf.clone(), err_fn)?,
            SampleFormat::I16 => build::<i16>(&device, config, channels, buf.clone(), err_fn)?,
            SampleFormat::I32 => build::<i32>(&device, config, channels, buf.clone(), err_fn)?,
            f => return Err(anyhow!("不支援的取樣格式：{f}")),
        };
        stream.play().context("啟動聽寫失敗（請確認麥克風權限）")?;
        Ok(Self { _stream: Some(stream), buf, rate, file: None })
    }

    /// 示範模式：不開麥克風，把音檔照真實速度當成錄音內容（截圖、展示用）。
    pub fn from_file(pcm16k: Vec<f32>) -> Self {
        Self {
            _stream: None,
            buf: Arc::new(Mutex::new(Vec::new())),
            rate: WHISPER_RATE,
            file: Some((pcm16k, std::time::Instant::now())),
        }
    }

    /// 目前錄到的全部聲音，已轉成 16 kHz 單聲道。
    pub fn snapshot_16k(&self) -> Vec<f32> {
        if let Some((pcm, t0)) = &self.file {
            let n = (t0.elapsed().as_secs_f32() * WHISPER_RATE as f32) as usize;
            return pcm[..n.min(pcm.len())].to_vec();
        }
        let raw = self.buf.lock().unwrap().clone();
        resample(&raw, self.rate, WHISPER_RATE)
    }
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    buf: Arc<Mutex<Vec<f32>>>,
    err_fn: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream>
where
    T: SizedSample + Send + 'static,
    f32: cpal::FromSample<T>,
{
    let stream = device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _: &_| {
            let mut out = buf.lock().unwrap();
            for frame in data.chunks(channels) {
                let sum: f32 = frame.iter().map(|&s| f32::from_sample_(s)).sum();
                out.push(sum / channels as f32);
            }
        },
        err_fn,
        None,
    )?;
    Ok(stream)
}

use cpal::FromSample;

/// 線性內插重取樣（語音用途已足夠）。
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (input.len() as f64 / ratio) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos as usize;
        let frac = (pos - idx as f64) as f32;
        let a = input[idx];
        let b = *input.get(idx + 1).unwrap_or(&a);
        out.push(a + (b - a) * frac);
    }
    out
}

/// 均方根音量，用來判斷是不是只有靜音（避免 Whisper 對靜音亂猜出「謝謝觀看」之類的幻覺）。
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// 讀 WAV 檔，轉成 16 kHz 單聲道（模擬模式和示範模式共用）。
pub fn load_wav_16k(path: &str) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path).with_context(|| format!("Cannot read {path}"))?;
    let spec = reader.spec();
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => {
            let max = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader.samples::<i32>().map(|s| s.map(|v| v as f32 / max)).collect::<Result<_, _>>()?
        }
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
    };
    let ch = spec.channels as usize;
    let mono: Vec<f32> = raw.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect();
    Ok(resample(&mono, spec.sample_rate, WHISPER_RATE))
}
