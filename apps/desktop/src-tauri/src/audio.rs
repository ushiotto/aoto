//! 既定の出力デバイスへのリアルタイム再生。

use std::sync::Arc;

use aoto_engine::Engine;
use arc_swap::ArcSwap;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// 1 回の render に渡す最大フレーム数 (作業用バッファの大きさ)。
const MAX_BLOCK_FRAMES: usize = 4096;

/// 音声用スレッドを起こす。失敗してもアプリは音なしで動き続ける。
pub fn start(live: Arc<ArcSwap<crate::Live>>) {
    std::thread::spawn(move || {
        if let Err(e) = run(live) {
            crate::report(format_args!("audio disabled: {e}"));
        }
    });
}

fn run(live: Arc<ArcSwap<crate::Live>>) -> Result<(), Box<dyn std::error::Error>> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no output device")?;
    let supported = device.default_output_config()?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        return Err("output device does not take 32-bit float".into());
    }
    let config = supported.config();
    let channels = usize::from(config.channels);
    let mut engine = Engine::new(config.sample_rate);
    let mut stereo = vec![0.0f32; MAX_BLOCK_FRAMES * 2];

    let stream = device.build_output_stream(
        config,
        move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
            // TODO: 差し替え直後は古い Project の解放がこのスレッドで起きうる。
            // 解放を別スレッドへ送る仕組みに替える。
            let live = live.load();
            for block in data.chunks_mut(MAX_BLOCK_FRAMES * channels) {
                let frames = block.len() / channels;
                // block は MAX_BLOCK_FRAMES 以下に切ってあるので、必ず取れる。
                let Some(buf) = stereo.get_mut(..frames * 2) else {
                    block.fill(0.0);
                    continue;
                };
                engine.render(live.generation, &live.project, &live.runtime, buf);
                for (src, dst) in buf
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .zip(block.chunks_exact_mut(channels))
                {
                    for (c, sample) in dst.iter_mut().enumerate() {
                        *sample = if channels == 1 {
                            f32::midpoint(src[0], src[1])
                        } else {
                            src.get(c).copied().unwrap_or(0.0)
                        };
                    }
                }
            }
        },
        |e| crate::report(format_args!("audio stream error: {e}")),
        None,
    )?;
    stream.play()?;
    // Stream は drop すると止まるので、このスレッドで持ち続ける。
    loop {
        std::thread::park();
    }
}
