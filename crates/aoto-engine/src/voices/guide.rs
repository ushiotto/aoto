//! ワープの切れ端をつなぐ場所を選ぶ: いま鳴っているところと、波の形がいちばん似たところ ([`Guide::nearest`])。
//!
//! # 仕事の量は、いつも同じ
//!
//! 比べるのは、出力で見て 4 kHz ほどに粗くした波 (60 点) を、200 か所まで。そのあと、いちばん似たところのまわりだけを、細かく見る。
//! 読む速さ (高さ) がどれだけ速くても遅くても、読むフレーム数と比べる回数は、これを超えない。
//!
//! # 同じ音なら、どの OS でも同じ場所
//!
//! - 読むのは、補間していないフレームの値だけで、使う計算は、足し算・掛け算・割り算・平方根だけ (どれも、丸め方が決まっている)。
//! - 狙った場所に近いところから順に見て、**はっきり ([`CLEARLY`]) 似ているとき**だけ、遠いほうへ替える。同じ距離なら、手前が先。
//!   細かく見るときは、同じ山の頂上を探すだけなので、少しでも似ているほうを取る (低い音の山は、なだらかで、差が小さい)。
//!   だから、周期のある音では、同じくらい似た山のうちいちばん近いもの、無音では、狙った場所そのものになる。

use aoto_core::SampleRate;
use aoto_pcm::PAD_FRAMES;

use super::tape::Whole;

/// 位置の 1 フレーム。
const ONE: f64 = 4_294_967_296.0;
/// 粗く見るときの、出力で見たレート。
const COARSE_HZ: f64 = 4_000.0;
/// 粗く見る点の数と、見る場所の数 (片側) の上限。
const POINTS: usize = 64;
const REACH: usize = 104;
/// 細かく見る点の数の上限。
const DENSE: usize = 768;
/// 細かく見る場所の数 (片側) の上限。
const NEAR: usize = 16;
/// 粗い 1 点に読むフレーム数の上限。
const TAPS: usize = 4;
/// これより大きい差で似ているときだけ、狙った場所から遠いほうを選ぶ。粗い刻み (0.25 ms) が山の頂上を外して失うぶん (150 Hz で 0.006) より
/// 大きくする: 同じ高さの山のうち、たまたま刻みに合った遠いものへ飛ばない。
const CLEARLY: f32 = 0.01;
const LANES: usize = 8;

/// 選んだ場所。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Match {
    pub(super) at: i64,
    /// どれだけ似ているか (0 から 1)。
    pub(super) like: f64,
}

/// 探す場所。どれも、位置の単位。
#[derive(Debug, Clone, Copy)]
pub(super) struct Aim {
    /// いま鳴っているところ。
    pub(super) from: i64,
    /// 狙う場所と、選んでよい範囲。
    pub(super) to: i64,
    pub(super) range: (i64, i64),
    /// 比べる長さ。
    pub(super) over: i64,
    /// 選んだ場所から、さらに移っていく音。
    pub(super) then: Option<Then>,
}

/// 選んだ場所から `ahead` 進んだところで移っていく、`from` からの音。
#[derive(Debug, Clone, Copy)]
pub(super) struct Then {
    pub(super) from: i64,
    pub(super) ahead: i64,
}

/// 比べるために、左右を 1 本にまとめた波。右を半分にするのは、左右で逆さまの音が、打ち消し合って消えないように。
#[derive(Debug, Clone, Copy)]
pub(super) struct Guide<'a> {
    left: &'a [f32],
    right: Option<&'a [f32]>,
    /// 位置 0 の、列の添字。
    origin: i64,
}

const fn signed(count: usize) -> i64 {
    count.cast_signed() as i64
}

fn whole(at: f64) -> i64 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`as` は、大きすぎる数を上限に寄せる"
    )]
    let whole = at as i64;
    whole
}

/// 2 本の波の積の和。足す順は決まっている。
#[inline]
fn product(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0_f32; LANES];
    let (a, a_rest) = a.as_chunks::<LANES>();
    let (b, b_rest) = b.as_chunks::<LANES>();
    for (a, b) in a.iter().zip(b) {
        for ((sum, a), b) in sums.iter_mut().zip(a).zip(b) {
            *sum += a * b;
        }
    }
    let rest = a_rest.iter().zip(b_rest).map(|(a, b)| a * b);
    sums.iter().sum::<f32>() + rest.sum::<f32>()
}

/// 積の和 `both` と、それぞれの 2 乗の和から、どれだけ似ているか (-1 から 1。どちらかが無音なら 0)。
fn likeness(both: f32, powers: (f32, f32)) -> f32 {
    let scale = (powers.0 * powers.1).sqrt();
    if scale > f32::MIN_POSITIVE {
        both / scale
    } else {
        0.0
    }
}

/// いちばん似ている場所。`places` は、狙った場所に近い順に見る。
struct Best {
    at: i64,
    like: f32,
}

impl Best {
    /// `margin` より大きい差で似ていれば、替える。
    fn see(&mut self, at: i64, like: f32, margin: f32) {
        if like > self.like + margin {
            *self = Self { at, like };
        }
    }
}

impl<'a> Guide<'a> {
    /// `origin` は、位置 0 のファイルのフレーム。
    pub(super) fn new(Whole { left, right }: Whole<'a>, origin: i64) -> Self {
        let origin = origin + PAD_FRAMES.cast_signed() as i64;
        Self {
            left,
            right,
            origin,
        }
    }

    /// `frame` から `step` おきに、`out` の数だけ足す。ファイルの外は 0。
    fn read(&self, frame: i64, step: i64, out: &mut [f32]) {
        let stride = usize::try_from(step).unwrap_or(1).max(1);
        let start = self.origin + frame;
        for (column, scale) in [(Some(self.left), 1.0), (self.right, 0.5)] {
            let Some(column) = column else { continue };
            let first = usize::try_from(start).ok();
            let inside =
                first.and_then(|first| column.get(first..first + (out.len() - 1) * stride + 1));
            match inside {
                Some(run) if stride == 1 => {
                    for (out, x) in out.iter_mut().zip(run) {
                        *out += x * scale;
                    }
                }
                Some(run) => {
                    for (out, x) in out.iter_mut().zip(run.iter().step_by(stride)) {
                        *out += x * scale;
                    }
                }
                None => {
                    let mut at = start;
                    for out in out.iter_mut() {
                        let index = usize::try_from(at).unwrap_or(usize::MAX);
                        *out += column.get(index).copied().unwrap_or(0.0) * scale;
                        at += step;
                    }
                }
            }
        }
    }

    /// `frame` から、`step` フレームごとの和 (読むのは、1 つにつき [`TAPS`] まで)。
    fn coarse(&self, frame: i64, step: i64, out: &mut [f32]) {
        let taps = step.clamp(1, signed(TAPS));
        for tap in 0..taps {
            self.read(frame + tap * step / taps, step, out);
        }
    }

    /// `aim.range` の中の、`aim.from` からの音といちばん似た場所。エンジンの 1 フレームに `speed` フレーム読む。
    ///
    /// `aim.then` があれば、その音にもあとで移るので、**どちらにも**似たところ (似ていないほうの似かたが、いちばんよいところ) を選ぶ。
    /// 位相が逆の 2 つの音のあいだなら、どちらからも 1/4 周期のところになり、2 度に分けて移れば、途中で打ち消し合わない。
    pub(super) fn nearest(&self, aim: &Aim, speed: f64, rate: SampleRate) -> Match {
        let frame = |at: i64| at >> 32;
        let centre = frame(aim.to);
        // 端のフレームは、範囲の中にあるものだけ。小数の部分は、いまの位置のものを引き継ぐ。
        let (low, high) = (frame(aim.range.0) + 1, frame(aim.range.1) - 1);
        let step = whole((speed * f64::from(rate.hz()) / COARSE_HZ).ceil()).max(1);
        let points = usize::try_from(frame(aim.over) / step)
            .unwrap_or(0)
            .clamp(1, POINTS);
        let mut best = Best {
            at: centre,
            like: if aim.then.is_some() { -2.0 } else { 0.0 },
        };
        self.scan(aim, centre, (step, points), (low, high), &mut best);
        // 周期が刻みのちょうど 2 倍か 3 倍の音では、どこを見ても同じ 2 つか 3 つの位相にしか当たらず、どれも逆向きのことがある。
        // 逆向きでないところは、どんな 2 つの位相のあいだにも必ずあるので、刻みの半分だけずらして、もう 1 度見る。
        if aim.then.is_some() && best.like < 0.0 {
            self.scan(
                aim,
                centre + step / 2,
                (step, points),
                (low, high),
                &mut best,
            );
        }
        if best.like <= if aim.then.is_some() { -1.5 } else { 0.0 } {
            return Match {
                at: aim.to,
                like: 0.0,
            };
        }
        self.refine(aim, &best, (step, speed), (low, high))
    }

    /// `centre` のまわりを `step` フレームおきに見て、`best` より似たところがあれば、それにする ([`Self::nearest`])。
    fn scan(
        &self,
        aim: &Aim,
        centre: i64,
        (step, points): (i64, usize),
        (low, high): (i64, i64),
        best: &mut Best,
    ) {
        let own = Coarse::new(self, aim.from >> 32, centre, (step, points));
        let then = aim.then.map(|Then { from, ahead }| {
            Coarse::new(self, from >> 32, centre + (ahead >> 32), (step, points))
        });
        for distance in 0..=signed(REACH) {
            let sides = [-distance, distance];
            let sides = sides.get(usize::from(distance == 0)..).unwrap_or_default();
            for side in sides {
                let at = centre + side * step;
                if !(low..=high).contains(&at) {
                    continue;
                }
                let like = own.like(*side);
                let like = then
                    .as_ref()
                    .map_or(like, |then| like.min(then.like(*side)));
                best.see(at, like, CLEARLY);
            }
        }
    }

    /// 位置 `a` からと `b` からの、長さ `over` の音が、どれだけ似ているか (-1 から 1)。
    pub(super) fn likeness(&self, a: i64, b: i64, over: i64, speed: f64) -> f64 {
        let (step, points) = dense(over, speed);
        let mut waves = [[0.0; DENSE]; 2];
        for (wave, at) in waves.iter_mut().zip([a, b]) {
            self.read(at >> 32, step, wave.get_mut(..points).unwrap_or_default());
        }
        let [a, b] = &waves;
        f64::from(likeness(product(a, b), (product(a, a), product(b, b))))
    }

    /// 粗く選んだ場所 `best` のまわりを、出力の 1 フレームずつ見る。
    fn refine(
        &self,
        aim: &Aim,
        best: &Best,
        (coarse, speed): (i64, f64),
        (low, high): (i64, i64),
    ) -> Match {
        let (step, points) = dense(aim.over, speed);
        let reach = (coarse / step).clamp(1, signed(NEAR));
        let own = Dense::new(self, aim.from >> 32, best.at, (step, points, reach));
        let then = aim.then.map(|Then { from, ahead }| {
            let near = best.at + (ahead >> 32);
            Dense::new(self, from >> 32, near, (step, points, reach))
        });
        let like = |side: i64| {
            let like = own.like(side);
            then.as_ref().map_or(like, |then| like.min(then.like(side)))
        };
        let mut top = Best {
            at: 0,
            like: like(0),
        };
        for distance in 1..=reach {
            for side in [-distance, distance] {
                if (low..=high).contains(&(best.at + side * step)) {
                    top.see(side, like(side), 0.0);
                }
            }
        }
        // 1 フレームの中は、両隣を通る放物線の頂上。
        let (before, after) = (like(top.at - 1), like(top.at + 1));
        let bend = before - 2.0 * top.like + after;
        let within = if bend < 0.0 {
            f64::from((0.5 * (before - after) / bend).clamp(-0.5, 0.5)) * step as f64
        } else {
            0.0
        };
        // 1 フレームに満たないぶんは、いまの位置のものを引き継ぐ (比べたのは、どちらもフレームちょうどの値)。
        let fraction = (aim.from & 0xFFFF_FFFF) + whole(within * ONE);
        Match {
            at: ((best.at + top.at * step) << 32) + fraction,
            like: f64::from(own.like(top.at).clamp(0.0, 1.0)),
        }
    }
}

/// 細かく比べるときの、点の間隔と数。
fn dense(over: i64, speed: f64) -> (i64, usize) {
    let over = (over >> 32).max(1);
    let step = whole(speed).max(over.div_euclid(signed(DENSE)) + 1);
    let points = usize::try_from(over / step).unwrap_or(0);
    (step, points.clamp(1, DENSE))
}

/// 粗く比べる 2 つの波: 相手の音と、探す場所のまわり。
struct Coarse {
    own: [f32; POINTS],
    near: [f32; POINTS + 2 * REACH],
    power: f32,
    /// 探す場所のまわりの、2 乗の頭からの和。どこからの和も、2 つの引き算で求められるように。
    powers: [f64; POINTS + 2 * REACH + 1],
    points: usize,
}

impl Coarse {
    fn new(guide: &Guide, from: i64, centre: i64, (step, points): (i64, usize)) -> Self {
        let mut own = [0.0; POINTS];
        let used = own.get_mut(..points).unwrap_or_default();
        guide.coarse(from, step, used);
        let power = product(used, used);
        let mut near = [0.0; POINTS + 2 * REACH];
        guide.coarse(centre - signed(REACH) * step, step, &mut near);
        let mut powers = [0.0; POINTS + 2 * REACH + 1];
        let mut sum = 0.0;
        for (total, x) in powers.iter_mut().skip(1).zip(&near) {
            sum += f64::from(*x) * f64::from(*x);
            *total = sum;
        }
        Self {
            own,
            near,
            power,
            powers,
            points,
        }
    }

    /// まん中から `side` 点ずれたところと、どれだけ似ているか。
    fn like(&self, side: i64) -> f32 {
        let index = usize::try_from(signed(REACH) + side).unwrap_or(0);
        let own = self.own.get(..self.points).unwrap_or_default();
        let there = self.near.get(index..index + self.points);
        let there = there.unwrap_or_default();
        let edge = |at: usize| self.powers.get(at).copied().unwrap_or(0.0);
        #[expect(clippy::cast_possible_truncation, reason = "比べるのは 32-bit float")]
        let power = (edge(index + self.points) - edge(index)) as f32;
        likeness(product(own, there), (self.power, power))
    }
}

/// 細かく比べる 2 つの波。
struct Dense {
    own: [f32; DENSE],
    near: [f32; DENSE + 2 * NEAR + 2],
    power: f32,
    points: usize,
    reach: i64,
}

impl Dense {
    fn new(
        guide: &Guide,
        from: i64,
        near_to: i64,
        (step, points, reach): (i64, usize, i64),
    ) -> Self {
        let mut own = [0.0; DENSE];
        let used = own.get_mut(..points).unwrap_or_default();
        guide.read(from, step, used);
        let power = product(used, used);
        // 両隣も見るので、選べるところより 1 つ外まで読む。
        let mut near = [0.0; DENSE + 2 * NEAR + 2];
        guide.read(near_to - (reach + 1) * step, step, &mut near);
        Self {
            own,
            near,
            power,
            points,
            reach,
        }
    }

    fn like(&self, side: i64) -> f32 {
        let index = usize::try_from(side + self.reach + 1).unwrap_or(0);
        let own = self.own.get(..self.points).unwrap_or_default();
        let there = self.near.get(index..index + self.points);
        let there = there.unwrap_or_default();
        likeness(product(own, there), (self.power, product(there, there)))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use aoto_core::{AssetSource, Identity};
    use aoto_pcm::{Loader, Sample, Shelf, SoundKey};

    use super::super::tape::Sound;
    use super::*;

    const LONG: usize = 20_000;

    fn rate() -> SampleRate {
        SampleRate::new(48_000).expect("rate")
    }

    pub(in crate::voices) fn sample(left: &[f64], right: Option<&[f64]>) -> Sample {
        let channels = if right.is_some() { 2 } else { 1 };
        let mut loader = Loader::new(left.len() as u64, channels, rate()).expect("memory");
        let right = right.unwrap_or_default();
        let frames = left.iter().enumerate();
        let samples: Vec<f64> = frames
            .flat_map(|(n, x)| [Some(*x), right.get(n).copied()])
            .flatten()
            .collect();
        loader.push(&samples);
        let pcm = loader.finish().expect("sound");
        let source = AssetSource {
            name: "x.wav".to_owned(),
            content: Identity::from_digest(1 << 20, [1; 32]),
            channels,
            sample_rate: 48_000,
            frames: left.len() as u64,
        };
        let mut shelf = Shelf::new(1 << 24);
        let room = shelf.reserve(pcm.bytes()).expect("room");
        shelf.insert(room, source.content, pcm).expect("its room");
        let samples = shelf.lend([SoundKey::from(&source)]);
        samples.get(&source).expect("lent").clone()
    }

    /// 位置 `from` の続きに似たところを、`to` のまわり `reach` フレームで探す。
    fn find(sample: &Sample, from: i64, to: i64, reach: i64) -> (f64, f64) {
        let sound = Sound::Whole(sample.clone());
        let aim = Aim {
            from: from << 32,
            to: to << 32,
            range: ((to - reach) << 32, (to + reach) << 32),
            over: 720 << 32,
            then: None,
        };
        let Match { at, like } = Guide::new(sound.whole(), 0).nearest(&aim, 1.0, rate());
        (at as f64 / ONE, like)
    }

    fn tone(period: f64) -> Vec<f64> {
        let wave = |n: usize| 0.5 * (std::f64::consts::TAU * n as f64 / period).sin();
        (0..LONG).map(wave).collect()
    }

    /// 同じくらい似た山がいくつもあれば、狙った場所にいちばん近いもの。
    #[test]
    fn a_periodic_sound_joins_at_the_nearest_equal_place() {
        for period in [96.0, 240.0, 333.3, 500.0] {
            let sample = sample(&tone(period), None);
            for to in [6_000, 6_011, 6_050, 6_100] {
                let (at, like) = find(&sample, 5_000, to, 1_200);
                let turns = (at - 5_000.0) / period;
                assert!(
                    (turns - turns.round()).abs() * period < 0.01,
                    "{period} {to}"
                );
                // もっと高い音では、粗い刻みが頂上を外すぶんが大きく、いくつか先の山のことがある。
                let far = (at - to as f64).abs();
                assert!(
                    period < 300.0 || far <= period / 2.0 + 12.0,
                    "{period} {to}: {at}"
                );
                assert!(like > 0.999);
            }
        }
    }

    /// 無音では、狙った場所そのもの。片側だけが無音でも。
    #[test]
    fn silence_joins_exactly_where_it_was_aimed() {
        let silent = sample(&vec![0.0; LONG], None);
        assert_eq!(find(&silent, 5_000, 7_001, 1_200), (7_001.0, 0.0));
        let mut half = tone(100.0);
        half[4_000..].fill(0.0);
        assert_eq!(
            find(&sample(&half, None), 1_000, 9_000, 1_200),
            (9_000.0, 0.0)
        );
    }

    /// 左右で逆さまの音でも、似た場所が見つかる。
    #[test]
    fn a_sound_that_cancels_in_mono_still_has_a_shape() {
        let left = tone(240.0);
        let right: Vec<f64> = left.iter().map(|x| -x).collect();
        let (at, like) = find(&sample(&left, Some(&right)), 5_000, 6_200, 1_200);
        assert!((at - 6_200.0).abs() < 0.01 && like > 0.999, "{at} {like}");
    }

    /// 選んでよい範囲の外は、いくら似ていても選ばない。ファイルの外を狙っても、答えは有限。
    #[test]
    fn the_place_stays_inside_the_range() {
        let sample = sample(&tone(400.0), None);
        for (from, to, reach) in [(5_000, 6_180, 50), (5_000, 6_180, 3), (100, -900, 700)] {
            let (at, like) = find(&sample, from, to, reach);
            assert!((at - to as f64).abs() <= reach as f64, "{to}: {at}");
            assert!((0.0..=1.0).contains(&like));
        }
        let (at, _) = find(&sample, signed(LONG) + 5_000, signed(LONG) + 9_000, 1_000);
        assert_eq!(at, LONG as f64 + 9_000.0);
    }
}
