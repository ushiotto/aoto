//! 音声エンジン。[`Engine::render`] は音声スレッドから呼ばれるので、
//! メモリ確保・ロック・I/O をしてはいけない (tests/realtime.rs が検査する)。
//!
//! 内部は 32-bit float で、0 dBFS を超えても止めない。リミッターは入れていない。

use aoto_core::{Clip, Project, Track};
use serde::Serialize;

const ATTACK_SECONDS: f64 = 0.002;
const RELEASE_SECONDS: f64 = 0.005;
/// ノート 1 つ (velocity 127) のピーク振幅。
const VOICE_AMP: f64 = 0.2;

pub struct Engine {
    sample_rate: f64,
    /// 再生開始からの位置 (拍)。
    beat: f64,
}

impl Engine {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate),
            beat: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.beat = 0.0;
    }

    /// `out` (ステレオ interleaved) を次のブロックで上書きする。
    /// 同じ入力ならブロックの切り方によらず同じ出力になる。
    pub fn render(&mut self, project: &Project, out: &mut [f32]) {
        out.fill(0.0);
        let beats_per_sample = project.tempo / 60.0 / self.sample_rate;
        let seconds_per_beat = 60.0 / project.tempo;

        for track in &project.tracks {
            let Some(clip) = playing_clip(track) else {
                continue;
            };
            let drive = db_to_gain(track.drive_db);
            let gain = db_to_gain(track.gain_db);
            let mut beat = self.beat;
            for frame in out.as_chunks_mut::<2>().0 {
                let mut x = voice_sum(clip, beat, seconds_per_beat);
                if track.drive_db > 0.0 {
                    x = fold(x * drive);
                }
                let s = (x * gain) as f32;
                frame[0] += s;
                frame[1] += s;
                beat += beats_per_sample;
            }
        }

        for _ in 0..out.len() / 2 {
            self.beat += beats_per_sample;
        }
    }
}

fn playing_clip(track: &Track) -> Option<&Clip> {
    let scene = track.playing?;
    track.clips.get(scene.checked_sub(1)?)?.as_ref()
}

fn db_to_gain(db: f32) -> f64 {
    10f64.powf(f64::from(db) / 20.0)
}

/// [-1, 1] をはみ出した分を折り返す。|x| <= 1 では何もしない。
fn fold(x: f64) -> f64 {
    1.0 - 4.0 * ((x + 1.0).rem_euclid(4.0) / 4.0 - 0.5).abs()
}

/// クリップ内の、いま鳴っているノートすべての合計 (ノコギリ波)。
/// 位相をノート先頭からの経過時間だけで決めるので、状態を持たない。
fn voice_sum(clip: &Clip, beat: f64, seconds_per_beat: f64) -> f64 {
    let pos = beat.rem_euclid(clip.length_beats);
    let mut sum = 0.0;
    for note in &clip.notes {
        let end = (note.start + note.length).min(clip.length_beats);
        if pos < note.start || pos >= end {
            continue;
        }
        let t = (pos - note.start) * seconds_per_beat;
        let remaining = (end - pos) * seconds_per_beat;
        let freq = 440.0 * 2f64.powf((f64::from(note.pitch) - 69.0) / 12.0);
        let saw = 2.0 * (t * freq).fract() - 1.0;
        let envelope = (t / ATTACK_SECONDS).min(1.0) * (remaining / RELEASE_SECONDS).min(1.0);
        sum += saw * envelope * VOICE_AMP * f64::from(note.velocity) / 127.0;
    }
    sum
}

/// 書き出した音の要約。AI が音を「数値で」確認するために使う。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stats {
    pub frames: usize,
    pub seconds: f64,
    /// ピーク (dBFS)。0 を超えていれば割れている。無音は null。
    pub peak_db: Option<f64>,
    /// RMS (dBFS)。無音は null。
    pub rms_db: Option<f64>,
    /// 0 dBFS を超えたサンプル数。
    pub samples_over_0db: usize,
}

pub fn analyze(samples: &[f32], sample_rate: u32) -> Stats {
    let mut peak = 0f64;
    let mut sum_sq = 0f64;
    let mut over = 0usize;
    for s in samples {
        let a = f64::from(s.abs());
        peak = peak.max(a);
        sum_sq += a * a;
        over += usize::from(a > 1.0);
    }
    let to_db = |v: f64| (v > 0.0).then(|| 20.0 * v.log10());
    let rms = if samples.is_empty() {
        0.0
    } else {
        (sum_sq / samples.len() as f64).sqrt()
    };
    let frames = samples.len() / 2;
    Stats {
        frames,
        seconds: frames as f64 / f64::from(sample_rate),
        peak_db: to_db(peak),
        rms_db: to_db(rms),
        samples_over_0db: over,
    }
}

/// プロジェクトを先頭から `frames` フレームぶん書き出す (オフライン)。
pub fn render_offline(project: &Project, sample_rate: u32, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    Engine::new(sample_rate).render(project, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn fold_is_identity_inside_and_bounded_outside() {
        for i in -100..=100 {
            let x = f64::from(i) / 100.0;
            assert!((fold(x) - x).abs() < 1e-12);
        }
        for i in -1000..=1000 {
            assert!(fold(f64::from(i) / 50.0).abs() <= 1.0 + 1e-12);
        }
        assert!((fold(1.5) - 0.5).abs() < 1e-12);
    }
}
