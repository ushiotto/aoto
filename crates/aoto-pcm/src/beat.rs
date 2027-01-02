//! 音のテンポと 1 拍めを推定する。**候補を言うだけ**で、何も決めない: 使うかどうかは人が決める。
//!
//! 1. 音を頭から 1 度読み、3 つの帯 (低・中・高) の強さを 5 ms ごとに書く ([`curve`])。強さが増えたところが、拍の手がかり。
//! 2. 増え方を、自分自身とずらして比べ (自己相関)、くり返しの長さから、テンポの候補を比べる ([`period`])。
//! 3. どの読みがもっともらしいかを、小節の中の埋まり方で決める ([`bar`])。
//! 4. 小節を 1 つずつたどり、テンポと拍の場所を細かく合わせる ([`grid`])。正確な場所は、打音の頭 ([`crate::HitFinder`]) から決める。
//! 5. はっきりしなければ、わけを付けて「分からない」と言う ([`NoBeat`])。
//!
//! 使う計算は、四則と平方根と比較だけ: どの OS でも同じ答えになる。

mod bar;
mod curve;
mod grid;
mod period;

use std::ops::Range;

use aoto_core::SampleRate;

use crate::{HitFinder, Piece, PAD_FRAMES};
use curve::{Bands, Curve, PER_SECOND};

/// 推定するテンポの範囲 (BPM)。外のテンポの音は、半分か倍として読む。
pub const BEAT_TEMPOS: (f64, f64) = (60.0, 220.0);

/// 半分でも倍でもない次の候補より、もっともらしさがこれだけ上なら、はっきりしている。小節の頭に打音のない音 (伸びる音) には、
/// 大きいほう: うなりの周期を、拍と取り違えない。
const LEAD: f64 = 0.3;
const SOFT_LEAD: f64 = 2.5;
/// くり返しがこれより強いか、打音が 1 秒にこれより多ければ、打音の裏づけがあるのと同じに扱う。うなりは、0.7 と 0.1 まで。
const STRONG: f64 = 0.8;
const BUSY: f64 = 1.0;
/// 裏づけのない音は、ふつうの増え方 1 つが平均のこの倍より大きく (うなりは 6 ほど、和音は 10 ほど)、増え方が拍のこれより狭い幅に
/// 収まり ([`bar::spread`])、くり返しがこれより強いときだけ、テンポを言う。
const RISE: f64 = 8.5;
const SOFT: f64 = 0.31;
const FAINT: f64 = 0.2;
/// 打音のない音の増え方が、これより広ければ、テンポは言えても、1 拍めの場所は言えない。
const PLACED: f64 = 0.17;
/// 拍のところの 1 度の増え方が、これより長くかかるときも (点の数。25 ms にならしたあとで 60 ms)。
const SHARP: usize = 12;

/// 推定した、テンポと 1 拍め。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beat {
    /// もとのテンポ。ゆれる音 (`steady` が `false`) では、平均。
    pub bpm: f64,
    /// 小節の頭とみなした、はじめの拍のフレーム。ゆっくりふくらむ音では、テンポは分かっても、場所は分からない (`None`)。
    pub first: Option<u64>,
    /// 終わりまで、同じテンポの拍に合っている。
    pub steady: bool,
}

/// 推定できないわけ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoBeat {
    /// 比べられるだけの長さがない。
    TooShort,
    /// くり返しが、偶然と見分けられない。
    NoPulse,
    /// 打音がなく、ゆっくりふくらむだけなので、拍がどこにあるか (あるかどうかも) 言えない。
    Soft,
    /// 半分でも倍でもない 2 つのテンポが、同じくらい合う。
    Torn { one: f64, other: f64 },
    /// テンポが動きすぎて、1 つの数では言えない。
    Wandering,
}

/// 音を頭から順に受け取って、拍を推定する。持つのは、1 秒に 200 組の強さと、打音の頭だけ。
#[derive(Debug)]
pub struct BeatFinder {
    bands: Bands,
    hits: HitFinder,
    rate: SampleRate,
}

impl BeatFinder {
    /// `channels` チャンネル (1 か 2) の音のもの。
    #[must_use]
    pub fn new(channels: u16, rate: SampleRate) -> Option<Self> {
        Some(Self {
            bands: Bands::new(channels, rate),
            hits: HitFinder::new(channels, rate)?,
            rate,
        })
    }

    /// チャンネル交互の、次の `samples`。1 フレームの途中では切らない。
    pub fn push(&mut self, samples: &[f64]) {
        self.hits.push(samples);
        let bands = &mut self.bands;
        crate::in_batches(samples, &mut 0, |samples| bands.push(samples));
    }

    /// 塊 `piece` の、フレーム `part` (塊の頭から) を、次の音として足す。[`crate::Pcm::beat`] が、まるごと置いた音から足すものと同じ。
    pub fn push_piece(&mut self, piece: &Piece, part: &Range<usize>) {
        let (left, right) = piece.padded();
        let within = PAD_FRAMES + part.start..PAD_FRAMES + part.end;
        let cut = |column: &[f32]| column.get(within.clone()).unwrap_or_default().to_vec();
        let (left, right) = (cut(left), right.map(cut));
        let samples: Vec<f64> = match right {
            None => left.into_iter().map(f64::from).collect(),
            Some(right) => {
                let frames = left.into_iter().zip(right);
                frames.flat_map(|(l, r)| [l, r]).map(f64::from).collect()
            }
        };
        self.push(&samples);
    }

    /// 推定する。
    ///
    /// # Errors
    ///
    /// はっきりしないとき。わけは [`NoBeat`]。
    pub fn finish(self) -> Result<Beat, NoBeat> {
        let Self { bands, hits, rate } = self;
        let frames = bands.frames();
        let curve = Curve::new(&bands.finish());
        let length = curve.whole.len();
        let span = 0..length.min(PER_SECOND * 20);
        let pulses = period::pulses(curve.whole.get(span.clone()).unwrap_or_default(), length);
        let Some(pulse) = pulses.first() else {
            return Err(NoBeat::TooShort);
        };
        if pulse.strength < 0.15 {
            return Err(NoBeat::NoPulse);
        }
        let readings = bar::readings(&curve, span.clone(), &pulses);
        let reading = readings.first().ok_or(NoBeat::NoPulse)?;
        let hits = hits.finish();
        let fit = grid::fit(&curve, (span.start, reading), &hits, (frames, rate))?;
        let mut beat = fit.beat;
        let heard = curve.whole.get(span).unwrap_or_default();
        // 小節の頭に打音が見つからなくても、くり返しがとても強いか (つぶれて切れ目のないキック)、打音がたくさんあれば、拍のある音。
        let seconds = frames as f64 / f64::from(rate.hz());
        let busy = hits.len() as f64 > seconds * BUSY;
        let struck = fit.confirmed || busy;
        let backed = struck || pulse.strength > STRONG;
        let spread = bar::spread(heard, reading.beat);
        let swells = curve::usual_hit(heard) > RISE && spread < SOFT && pulse.strength > FAINT;
        if !backed && !swells {
            return Err(NoBeat::Soft);
        }
        // 強いくり返しが裏づけるのは、テンポだけ。
        if !struck && (spread > PLACED || fit.width > SHARP) {
            beat.first = None;
        }
        // 半分と倍と、ゆれの中の隣のテンポは、別の答えに数えない。
        let rival = readings.iter().find(|it| {
            let times = it.beat / reading.beat;
            [0.25, 0.5, 1.0, 2.0, 4.0]
                .iter()
                .all(|octave| (times / octave - 1.0).abs() > 0.05)
        });
        let least = if backed { LEAD } else { SOFT_LEAD };
        match rival.filter(|it| reading.score - it.score < least) {
            Some(rival) => Err(NoBeat::Torn {
                one: period::tempo(reading.beat),
                other: period::tempo(rival.beat),
            }),
            None => Ok(beat),
        }
    }
}
