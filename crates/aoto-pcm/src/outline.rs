//! 波形の絵。音を頭から渡しながら作るので、音の長さによらず、持つのは点だけ。
//!
//! プロジェクトの音 ([`crate::Loader`]) も、まだ取り込んでいない利用者の音も、同じものを通る: 取り込む前とあとで、絵は変わらない。

use crate::in_batches;

/// 点の数の上限。どれだけ長い音でも、これより細かくはしない。
pub const OUTLINE_POINTS: usize = 1024;

/// 絵の値で、フルスケール (1.0) にあたる数。
pub const OUTLINE_UNIT: i16 = 1000;

/// 長さの決まった音を受け取って、絵を作る。
#[derive(Debug)]
pub struct Outliner {
    channels: usize,
    /// 音の長さと、受け取った長さ (フレーム)。
    frames: u64,
    done: u64,
    /// 点の数。
    points: u64,
    /// 作り終えた点と、いま作っている点の、最小と最大。
    outline: Vec<[i16; 2]>,
    now: [f32; 2],
}

/// まだ何も受け取っていない点。
const NOTHING: [f32; 2] = [f32::INFINITY, f32::NEG_INFINITY];

impl Outliner {
    /// `frames` フレーム、`channels` チャンネル (1 か 2) の音の絵を作り始める。
    #[must_use]
    pub fn new(frames: u64, channels: u16) -> Option<Self> {
        matches!(channels, 1 | 2).then(|| Self {
            channels: usize::from(channels),
            frames,
            done: 0,
            points: frames.min(OUTLINE_POINTS as u64),
            outline: Vec::new(),
            now: NOTHING,
        })
    }

    /// チャンネル交互の `samples` を足す。鳴らすときと同じく、数でない値と無限大は 0 とみなす。
    pub fn push(&mut self, samples: &[f64]) {
        in_batches(samples, &mut 0, |samples| self.push_clean(samples));
    }

    /// 0 にするものはもう 0 にしてある `samples` を足す。決めた長さを超えるぶんは、捨てる。
    pub(crate) fn push_clean(&mut self, samples: &[f32]) {
        let mut rest = samples;
        while self.done < self.frames && rest.len() >= self.channels {
            let left = usize::try_from(self.edge() - self.done).unwrap_or(usize::MAX);
            let frames = left.min(rest.len() / self.channels);
            let (now, after) = rest.split_at(frames * self.channels);
            self.now = now.iter().fold(self.now, |[low, high], sample| {
                [low.min(*sample), high.max(*sample)]
            });
            self.done += frames as u64;
            if self.done == self.edge() {
                self.outline.push(rounded(self.now));
                self.now = NOTHING;
            }
            rest = after;
        }
    }

    /// いま作っている点の、終わり (フレーム)。点は、長さを等分する。
    fn edge(&self) -> u64 {
        let whole = u128::from(self.frames) * (self.outline.len() as u128 + 1);
        u64::try_from(whole / u128::from(self.points.max(1))).unwrap_or(self.frames)
    }

    /// 仕上げる。決めた長さに足りなければ `None`。
    #[must_use]
    pub fn finish(self) -> Option<Vec<[i16; 2]>> {
        (self.done == self.frames && self.frames > 0).then_some(self.outline)
    }
}

/// 外側へ丸める: 0 でない音は、0 に見えない。
pub(crate) fn rounded([low, high]: [f32; 2]) -> [i16; 2] {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`as` は、i16 からはみ出した値を端に寄せる"
    )]
    let fitted = |value: f32| value as i16;
    let unit = f32::from(OUTLINE_UNIT);
    [fitted((low * unit).floor()), fitted((high * unit).ceil())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// 渡し方の切れ目によらず、長さを等分した区間ごとの最小と最大になる。
        #[test]
        fn an_outline_does_not_depend_on_how_the_sound_was_cut(
            // 8 分の 1 きざみなら、絵の値は、ちょうど整数になる。
            eighths in prop::collection::vec(-16_i16..16, 1..9_000),
            stereo: bool,
            cut in 1_usize..3_000,
        ) {
            let channels = if stereo { 2 } else { 1 };
            let eighths = &eighths[..eighths.len() / channels * channels];
            let frames = eighths.len() / channels;
            prop_assume!(frames > 0);
            let mut outliner = Outliner::new(frames as u64, if stereo { 2 } else { 1 }).expect("channels");
            let samples: Vec<f64> = eighths.iter().map(|it| f64::from(*it) / 8.0).collect();
            for part in samples.chunks(cut * channels) {
                outliner.push(part);
            }
            let points = frames.min(OUTLINE_POINTS);
            let naive: Vec<[i16; 2]> = (0..points)
                .map(|at| {
                    let (from, to) = (at * frames / points, (at + 1) * frames / points);
                    let of = &eighths[from * channels..to * channels];
                    let (low, high) = (of.iter().min(), of.iter().max());
                    [low.expect("a frame") * 125, high.expect("a frame") * 125]
                })
                .collect();
            prop_assert_eq!(outliner.finish().expect("whole"), naive);
        }
    }

    /// 小さすぎて値にならない音も、無音には見えない。
    #[test]
    fn a_very_quiet_sound_does_not_look_silent() {
        let mut quiet = Outliner::new(3, 1).expect("mono");
        quiet.push(&[1e-6, -1e-6, 0.0]);
        assert_eq!(quiet.finish(), Some(vec![[0, 1], [-1, 0], [0, 0]]));
    }

    #[test]
    fn a_short_sound_and_one_without_a_shape_have_no_outline() {
        assert!(Outliner::new(4, 0).is_none());
        assert!(Outliner::new(4, 3).is_none());
        assert!(Outliner::new(0, 1).expect("mono").finish().is_none());
        let mut short = Outliner::new(4, 1).expect("mono");
        short.push(&[0.5; 3]);
        assert!(short.finish().is_none());
        let mut long = Outliner::new(1, 2).expect("stereo");
        long.push(&[0.5, f64::NAN, 9.0, 9.0]);
        assert_eq!(long.finish(), Some(vec![[0, 500]]));
    }
}
