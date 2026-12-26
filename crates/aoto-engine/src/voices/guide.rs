//! ワープの切れ端をつなぐ場所を選ぶ: いま鳴っているところと、波の形がいちばん似たところ ([`Guide::nearest`])。
//!
//! # 仕事の量は、いつも同じ
//!
//! 比べるのは、出力で見て 8 kHz ほどに粗くした波 (120 点まで) を、400 か所まで。そのあと、いちばん似たところのまわりだけを、細かく見る。
//! 読む速さ (高さ) がどれだけ速くても遅くても、読むフレーム数と比べる回数は、これを超えない。
//!
//! # 同じ音なら、どの OS でも同じ場所
//!
//! - 読むのは、補間していないフレームの値だけで、使う計算は、足し算・掛け算・割り算・平方根だけ (どれも、丸め方が決まっている)。
//! - 狙った場所に近いところから順に見て、**はっきり ([`CLEARLY`]) 似ているとき**だけ、遠いほうへ替える。同じ距離なら、手前が先。
//!   細かく見るときは、同じ山の頂上を探すだけなので、少しでも似ているほうを取る (低い音の山は、なだらかで、差が小さい)。
//!   だから、周期のある音では、同じくらい似た山のうちいちばん近いもの、無音では、狙った場所そのものになる。

use aoto_core::SampleRate;
use aoto_pcm::{Sample, PAD_FRAMES};

/// 位置の 1 フレーム。
const ONE: f64 = 4_294_967_296.0;
/// 粗く見るときの、出力で見たレート。
const COARSE_HZ: f64 = 8_000.0;
/// 粗く見る点の数と、見る場所の数 (片側) の上限。
const POINTS: usize = 128;
const REACH: usize = 208;
/// 細かく見る点の数の上限。
const DENSE: usize = 768;
/// 粗い 1 点に読むフレーム数の上限。
const TAPS: usize = 8;
/// これより大きい差で似ているときだけ、狙った場所から遠いほうを選ぶ。
const CLEARLY: f32 = 1e-3;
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
}

/// 比べるために、左右を 1 本にまとめた波。右を半分にするのは、左右で逆さまの音が、打ち消し合って消えないように。
#[derive(Debug, Clone, Copy)]
pub(super) struct Guide<'a> {
    left: &'a [f32],
    right: Option<&'a [f32]>,
    /// 位置 0 の、列の添字。
    origin: i64,
}

fn whole(at: f64) -> i64 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`as` は、大きすぎる数を上限に寄せる"
    )]
    let whole = at as i64;
    whole
}

/// 2 本の波の積の和と、`b` の 2 乗の和。足す順は決まっている。
#[inline]
fn products(a: &[f32], b: &[f32]) -> (f32, f32) {
    let (mut both, mut own) = ([0.0_f32; LANES], [0.0_f32; LANES]);
    let (a, a_rest) = a.as_chunks::<LANES>();
    let (b, b_rest) = b.as_chunks::<LANES>();
    for (a, b) in a.iter().zip(b) {
        for (((both, own), a), b) in both.iter_mut().zip(&mut own).zip(a).zip(b) {
            *both += a * b;
            *own += b * b;
        }
    }
    let (mut sum, mut power) = (both.iter().sum::<f32>(), own.iter().sum::<f32>());
    for (a, b) in a_rest.iter().zip(b_rest) {
        sum += a * b;
        power += b * b;
    }
    (sum, power)
}

/// `a` と `b` がどれだけ似ているか (-1 から 1。どちらかが無音なら 0)。
fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let (sum, power) = products(a, b);
    let (_, own) = products(a, a);
    let scale = (power * own).sqrt();
    if scale > f32::MIN_POSITIVE {
        sum / scale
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
    pub(super) fn new(sample: &'a Sample, origin: i64) -> Self {
        let (left, right) = sample.padded();
        let origin = origin + PAD_FRAMES.cast_signed() as i64;
        Self {
            left,
            right,
            origin,
        }
    }

    /// `frame` から `step` おきに、`out` の数だけ。ファイルの外は 0。
    fn read(&self, frame: i64, step: i64, out: &mut [f32]) {
        for (column, scale) in [(Some(self.left), 1.0), (self.right, 0.5)] {
            let Some(column) = column else { continue };
            let mut at = self.origin + frame;
            for out in out.iter_mut() {
                let index = usize::try_from(at).unwrap_or(usize::MAX);
                *out += column.get(index).copied().unwrap_or(0.0) * scale;
                at += step;
            }
        }
    }

    /// `frame` から、`step` フレームごとの平均 (読むのは、1 つにつき [`TAPS`] まで)。
    fn coarse(&self, frame: i64, step: i64, out: &mut [f32]) {
        let taps = step.clamp(1, TAPS as i64);
        for tap in 0..taps {
            self.read(frame + tap * step / taps, step, out);
        }
    }

    /// `aim.range` の中の、`aim.from` からの音といちばん似た場所。エンジンの 1 フレームに `speed` フレーム読む。
    pub(super) fn nearest(&self, aim: &Aim, speed: f64, rate: SampleRate) -> Match {
        let frame = |at: i64| at >> 32;
        let (from, centre) = (frame(aim.from), frame(aim.to));
        // 端のフレームは、範囲の中にあるものだけ。小数の部分は、いまの位置のものを引き継ぐ。
        let (low, high) = (frame(aim.range.0) + 1, frame(aim.range.1) - 1);
        let step = whole((speed * f64::from(rate.hz()) / COARSE_HZ).ceil()).max(1);
        let over = frame(aim.over);
        let points = usize::try_from(over / step).unwrap_or(0).clamp(1, POINTS);

        let mut own = [0.0; POINTS];
        let own = own.get_mut(..points).unwrap_or_default();
        self.coarse(from, step, own);
        let reach = REACH as i64;
        let mut near = [0.0; POINTS + 2 * REACH];
        self.coarse(centre - reach * step, step, &mut near);
        let (_, power) = products(own, own);
        let mut best = Best {
            at: centre,
            like: 0.0,
        };
        for distance in 0..=reach {
            let sides = [-distance, distance];
            let sides = sides.get(usize::from(distance == 0)..).unwrap_or_default();
            for side in sides {
                let at = centre + side * step;
                if !(low..=high).contains(&at) {
                    continue;
                }
                let index = usize::try_from(reach + side).unwrap_or(0);
                let there = near.get(index..index + points).unwrap_or_default();
                let (sum, there) = products(own, there);
                let scale = (there * power).sqrt();
                if scale > f32::MIN_POSITIVE {
                    best.see(at, sum / scale, CLEARLY);
                }
            }
        }
        if best.like <= 0.0 {
            return Match {
                at: aim.to,
                like: 0.0,
            };
        }
        self.refine(aim, best, (step, speed), (low, high))
    }

    /// 粗く選んだ場所 `best` のまわりを、細かく見る。
    fn refine(
        &self,
        aim: &Aim,
        best: Best,
        (coarse, speed): (i64, f64),
        (low, high): (i64, i64),
    ) -> Match {
        let from = aim.from >> 32;
        let over = aim.over >> 32;
        let look = |centre: i64, points: usize, (step, apart): (i64, i64), reach: i64| {
            let mut own = [0.0; DENSE];
            let own = own.get_mut(..points).unwrap_or_default();
            self.read(from, step, own);
            let like = |at: i64| {
                let mut there = [0.0; DENSE];
                let there = there.get_mut(..points).unwrap_or_default();
                self.read(at, step, there);
                likeness(own, there)
            };
            let mut best = Best {
                at: centre,
                like: like(centre),
            };
            for distance in 1..=reach {
                for at in [centre - distance * apart, centre + distance * apart] {
                    if (low..=high).contains(&at) {
                        best.see(at, like(at), 0.0);
                    }
                }
            }
            (best, [-apart, apart].map(|side| like(centre + side)))
        };
        // 粗い 1 つぶんの中を、1/8 ずつ。
        let points = usize::try_from(over / coarse).unwrap_or(0).clamp(1, POINTS);
        let apart = (coarse / 8).max(1);
        let (middle, _) = look(best.at, points, (coarse, apart), coarse / apart);
        // 出力の 1 フレームずつ。ここからは、重なる音を、できるだけ余さず見る。
        let dense = over.max(1).div_euclid(DENSE as i64) + 1;
        let points = usize::try_from(over / dense).unwrap_or(0).clamp(1, DENSE);
        let apart = whole(speed).max(1);
        let (fine, _) = look(middle.at, points, (dense, apart), 2);
        // 1 フレームの中は、両隣を通る放物線の頂上。
        let (top, [before, after]) = look(fine.at, points, (dense, apart), 0);
        let bend = before - 2.0 * top.like + after;
        let within = if bend < 0.0 {
            f64::from((0.5 * (before - after) / bend).clamp(-0.5, 0.5)) * apart as f64
        } else {
            0.0
        };
        let fraction = (aim.from & 0xFFFF_FFFF) + whole(within * ONE);
        Match {
            at: (top.at << 32) + fraction,
            like: f64::from(top.like.clamp(0.0, 1.0)),
        }
    }
}
