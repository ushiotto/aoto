//! 検査と計測のプロジェクト ([`crate::projects`]) が鳴らすサンプル。どれも計算で作る (よそから持ってきた音声ファイルを、
//! リポジトリに置かない)。四則だけで作るので、どの環境でも同じビットになる。

use std::sync::LazyLock;

use aoto_core::{AssetSource, Identity, Project, SampleRate, Session, TABLE_CYCLE_FRAMES};
use aoto_engine::{render_blocks, Export, Play};
use aoto_pcm::{Cut, Loader, Samples, Shelf, SoundKey};

/// 作るサンプル。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// モノラル・44.1 kHz・1 秒。倍音の多い持続音 (中央のド、減衰しない)。
    Tone,
    /// ステレオ・48 kHz・0.5 秒。左右で違う、減衰する打撃と雑音。
    Hit,
}

impl Sound {
    pub const ALL: [Self; 2] = [Self::Tone, Self::Hit];

    /// 参照。中身の指紋は、実際のファイルのものではない (読むファイルがない)。
    #[must_use]
    pub fn source(self) -> AssetSource {
        let (name, mark, channels, sample_rate, frames) = match self {
            Self::Tone => ("tone.wav", 1, 1, 44_100, 44_100),
            Self::Hit => ("hit.wav", 2, 2, 48_000, 24_000),
        };
        AssetSource {
            name: name.to_owned(),
            content: Identity::from_digest(1 << 20, [mark; 32]),
            channels,
            sample_rate,
            frames,
        }
    }

    /// フレームごとの値 (左、右)。モノラルなら、右は使わない。
    fn frames(self) -> Vec<[f64; 2]> {
        let AssetSource {
            sample_rate,
            frames,
            ..
        } = self.source();
        let mut noise = 0x2545_F491_u32;
        let mut frame = 0.0;
        (0..frames)
            .map(|_| {
                let seconds = frame / f64::from(sample_rate);
                frame += 1.0;
                match self {
                    Self::Tone => {
                        // 三角波を 2 本 (少しずらす) と、のこぎり波。
                        let wave = |hz: f64| (seconds * hz).fract();
                        let triangle = |hz: f64| 4.0 * (wave(hz) - 0.5).abs() - 1.0;
                        let sum = triangle(261.6) + triangle(263.1) + wave(523.2) - 0.5;
                        [sum * 0.25; 2]
                    }
                    Self::Hit => {
                        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let hiss = f64::from(noise) / f64::from(u32::MAX) - 0.5;
                        let left = 1.0 - seconds * 2.0;
                        let body = 4.0 * ((seconds * 180.0).fract() - 0.5).abs() - 1.0;
                        let fall = left * left * left;
                        [
                            (body * 0.6 + hiss * 0.3) * fall,
                            (body * 0.6 - hiss * 0.5) * fall,
                        ]
                    }
                }
            })
            .collect()
    }
}

/// ウェーブテーブルの表にする音: 段差の位置が少しずつ動く波を 16 周期。aoto の表と同じ数。
#[must_use]
pub fn cycles() -> AssetSource {
    AssetSource {
        name: "cycles.wav".to_owned(),
        content: Identity::from_digest(1 << 20, [3; 32]),
        channels: 1,
        sample_rate: 44_100,
        frames: 16 * TABLE_CYCLE_FRAMES,
    }
}

/// [`cycles`] を切ったもの。
fn cut() -> Option<Cut> {
    let source = cycles();
    let rate = SampleRate::new(source.sample_rate).ok()?;
    let mut loader = Loader::new(source.frames, source.channels, rate)?;
    for frame in 0..source.frames {
        let (cycle, at) = (frame / TABLE_CYCLE_FRAMES, frame % TABLE_CYCLE_FRAMES);
        loader.push(&[if at < 128 + 56 * cycle { 0.5 } else { -0.5 }]);
    }
    Cut::of(source.content, &loader.finish()?).ok()
}

/// すべてのサンプルを読み込んだもの。置き場ごと、プロセスが終わるまで持つ。
static LOADED: LazyLock<(Shelf, Samples)> = LazyLock::new(|| {
    let mut shelf = Shelf::new(1 << 24);
    for sound in Sound::ALL {
        let source = sound.source();
        let pcm = SampleRate::new(source.sample_rate).ok().and_then(|rate| {
            let mut loader = Loader::new(source.frames, source.channels, rate)?;
            for frame in sound.frames() {
                let channels = frame.get(..usize::from(source.channels));
                loader.push(channels.unwrap_or_default());
            }
            loader.finish()
        });
        // 読めなければ、そのサンプルは無音になる (下のテストが見る)。
        if let Some(pcm) = pcm {
            if let Ok(room) = shelf.reserve(pcm.bytes()) {
                let _ = shelf.insert(room, source.content, pcm);
            }
        }
    }
    let samples = shelf.lend(Sound::ALL.map(|sound| SoundKey::from(&sound.source())));
    (shelf, samples)
});

/// [`cycles`] の表だけを読み込んだもの。
static TABLE: LazyLock<(Shelf, Samples)> = LazyLock::new(|| {
    let mut shelf = Shelf::new(1 << 24);
    // 作れなければ、無音になる (下のテストが見る)。
    if let (Some(cut), Ok(room)) = (cut(), shelf.reserve(0)) {
        let _ = shelf.insert_table(room, cut);
    }
    let samples = shelf.lend(SoundKey::table(&cycles()));
    (shelf, samples)
});

/// `project` に要るもの: [`cycles`] を使うなら、その表だけ。長い音 ([`crate::streamed`]) なら、その記録だけ。ほかは [`samples`]。表を作る手間は大きいので、使わないものの計測には入れない。
#[must_use]
pub fn samples_for(project: &Project) -> &'static Samples {
    if let Some(long) = crate::streamed::samples_for(project) {
        return long;
    }
    let own = cycles();
    if project.assets.iter().any(|asset| asset.source == own) {
        &TABLE.1
    } else {
        samples()
    }
}

/// 計画に渡す、読み込んだサンプル。
#[must_use]
pub fn samples() -> &'static Samples {
    &LOADED.1
}

/// `session` が鳴らしているものを、サンプルつきで、曲の頭から `frames` フレーム書き出す。
#[must_use]
pub fn render(session: &Session, sample_rate: u32, frames: usize) -> Vec<f32> {
    render_as(Play::Launched, session, sample_rate, frames)
}

/// [`render`] と同じだが、鳴らすもの (起動したクリップか、曲か) を選べる。
#[must_use]
pub fn render_as(play: Play, session: &Session, sample_rate: u32, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * 2);
    let export = Export {
        samples: samples(),
        play,
        ..Export::PLAIN
    };
    let (project, runtime) = (session.project(), session.runtime());
    let Ok(_) = render_blocks(project, runtime, sample_rate, frames, export, |block| {
        out.extend_from_slice(block);
        Ok::<_, std::convert::Infallible>(())
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cycles_are_loaded_as_a_table() {
        let table = TABLE.1.table(&cycles()).expect("loaded");
        assert_eq!(table.frames(), 16);
    }

    #[test]
    fn every_sound_is_loaded_as_its_source_says_and_is_not_silent() {
        for sound in Sound::ALL {
            let source = sound.source();
            let pcm = samples().get(&source).expect("loaded");
            assert_eq!(pcm.frames() as u64, source.frames);
            assert_eq!(pcm.is_stereo(), source.channels == 2);
            assert_eq!(pcm.rate().hz(), source.sample_rate);
            assert_eq!(pcm.broken_samples(), 0);
            let peak = pcm
                .padded()
                .0
                .iter()
                .fold(0.0f32, |peak, x| peak.max(x.abs()));
            assert!((0.3..=1.0).contains(&peak), "{sound:?}: {peak}");
        }
    }
}
