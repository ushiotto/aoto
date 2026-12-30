//! 音のどこを鳴らし、どこをくり返すか: サンプラーの設定か、オーディオクリップから。

use aoto_core::{AudioClip, FrameSpan, SampleMode, SampleRate, SamplerSettings};

use super::sampler::{count, Seam, EDGE_SECONDS, LONG_LOOP_SECONDS, ONE};

/// 鳴らす区間と、くり返し方。どれも、ファイルのフレーム。
///
/// 画面の波形は、ここと同じ答えを描く: 答えの表を `aoto-harness` の `engine_tables` が書き出し、画面のテストが突き合わせる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Regions {
    /// 鳴らす区間 (`start..end`)。空ではない。
    pub start: u64,
    pub end: u64,
    /// くり返す区間。ループが切・ワンショット・空なら `None`。
    pub repeated: Option<Repeated>,
}

/// くり返す区間 (`from..to`) と、そのつなぎ方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repeated {
    pub from: u64,
    pub to: u64,
    pub join: Join,
}

/// ループの折り返しのつなぎ方 (中身は [`Seam`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// この長さ (フレーム) を重ねる。
    Cross(u64),
    /// そのままつなぐ。
    Exact,
    /// 重ねずに、前後で音量を 0 まで動かす。
    Dip,
}

impl Join {
    /// 長さ `around` フレームのループを、`fade_ms` かけてつなぐ。`before` は、つなぎに使える、ループの頭より手前の音のフレーム数。
    fn of(fade_ms: f32, around: u64, before: u64, rate: SampleRate) -> Self {
        let source_rate = f64::from(rate.hz());
        let wanted = count(f64::from(fade_ms) / 1_000.0 * source_rate);
        let fade = wanted.min(around).min(before);
        let long = around as f64 >= LONG_LOOP_SECONDS * source_rate;
        if wanted == 0 {
            Self::Exact
        } else if long && (fade as f64) < EDGE_SECONDS * source_rate {
            Self::Dip
        } else if fade == 0 {
            Self::Exact
        } else {
            Self::Cross(fade)
        }
    }

    pub(super) fn seam(self) -> Seam {
        match self {
            Self::Cross(fade) => Seam::Cross(fade * ONE),
            Self::Exact => Seam::Exact,
            Self::Dip => Seam::Dip,
        }
    }
}

impl Regions {
    /// `frames` フレーム、レート `rate` の音を `settings` で鳴らすときの区間。鳴らす区間が空なら `None`。
    #[must_use]
    pub fn of(settings: &SamplerSettings, frames: u64, rate: SampleRate) -> Option<Self> {
        let total = frames as f64;
        let place = |fraction: f32| count(f64::from(fraction) * total);
        let (start, end) = (place(settings.smp_start), place(settings.smp_end));
        if end <= start {
            return None;
        }
        let looped = settings.smp_loop.is_on() && settings.smp_mode != SampleMode::OneShot;
        let repeated = looped.then(|| {
            let inside = |fraction: f32| place(fraction).clamp(start, end);
            let (from, to) = (
                inside(settings.smp_loop_start),
                inside(settings.smp_loop_end),
            );
            let around = to.checked_sub(from).filter(|around| *around > 0)?;
            // つなぎに使えるのは、鳴る向きに見て、ループの頭より手前の、区間の中の音。
            let before = if settings.smp_reverse.is_on() {
                end - to
            } else {
                from - start
            };
            let join = Join::of(settings.smp_loop_fade_ms, around, before, rate);
            Some(Repeated { from, to, join })
        });
        Some(Self {
            start,
            end,
            repeated: repeated.flatten(),
        })
    }

    /// `frames` フレーム、レート `rate` の音を、オーディオクリップ `audio` として鳴らすときの、鳴り始めるフレームと区間。
    /// 区間がファイルの外なら `None`。
    #[must_use]
    pub fn of_clip(audio: &AudioClip, frames: u64, rate: SampleRate) -> Option<(u64, Self)> {
        let spans = audio.spans(frames)?;
        let FrameSpan { start, end } = spans.region;
        let repeated = spans.repeated.map(|span| Repeated {
            from: span.start,
            to: span.end,
            join: Join::of(
                audio.loop_fade_ms,
                span.end - span.start,
                span.start - start,
                rate,
            ),
        });
        let regions = Self {
            start,
            end,
            repeated,
        };
        Some((spans.start, regions))
    }
}
