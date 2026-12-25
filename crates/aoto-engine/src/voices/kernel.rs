//! サンプルの、フレームとフレームのあいだを読む補間 (窓つきの sinc)。
//!
//! 読む速さが 1 倍までは [`ZEROS`] × 2 タップ。速く読む (音程を上げる) ときは、そのぶん窓を広げて、読んだあとのレートで
//! 表せない高さを先に落とす (広げ方は 1/4 オクターブ刻み、[`MAX_STRETCH`] 倍まで)。フレームちょうどを 1 倍で読むと、
//! 重みは 1 つだけが 1 で、ほかは 0: もとの値が、そのまま出る。
//!
//! 重みは、1 フレームを等分した位相ごとの表で、あいだは直線でつなぐ。表は制御側が 1 度だけ作る ([`Kernels::shared`])。
//! 選んだ理由の数値は `docs/architecture.md` の「サンプラー」、測っているのは、このファイルのテスト。

use std::f64::consts::PI;
use std::sync::LazyLock;

/// 窓の片側に入る、sinc の 0 の数。
const ZEROS: usize = 12;
/// 窓 (カイザー窓) の形。大きいほど雑音が小さく、いちばん高い音が落ちる。
const BETA: f64 = 8.0;
/// 広げていないときの、1 フレームあたりの位相の数。
const PHASES: usize = 256;
/// 窓を広げる倍率の上限。これより速く読むと (4 オクターブより上)、折り返しが残る。
pub(crate) const MAX_STRETCH: usize = 16;
/// 1 オクターブを、いくつに刻んで広げるか。
const PER_OCTAVE: usize = 4;
/// 表の数 (1 倍と、`MAX_STRETCH` 倍までの刻み)。
const TABLES: usize = PER_OCTAVE * MAX_STRETCH.ilog2() as usize + 1;
/// 1 度に足し込むタップの数。
const LANES: usize = 8;

// 窓の片側が、音の前後の無音に収まる。
const _: () = assert!(ZEROS * MAX_STRETCH <= aoto_pcm::PAD_FRAMES);

/// 1 つの広げ方の、重みの表。
#[derive(Debug)]
pub(crate) struct Kernel {
    /// この表で読んでよい、いちばん速い速さ (フレーム / フレーム)。
    fastest: f64,
    /// タップの数 (偶数で、[`LANES`] の倍数)。
    taps: usize,
    phases: u32,
    /// 位相ごとに、重み `taps` 個と、次の位相までの差 `taps` 個。
    rows: Vec<[f32; LANES]>,
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..64_i32 {
        term *= (x / 2.0 / f64::from(k)).powi(2);
        sum += term;
    }
    sum
}

/// `at` フレーム離れたところの重み (`stretch` 倍に広げた窓)。
fn weight(at: f64, stretch: f64) -> f64 {
    let half = ZEROS as f64;
    let t = at / stretch;
    if t.abs() >= half {
        return 0.0;
    }
    let sinc = if t == 0.0 {
        1.0
    } else if t.fract() == 0.0 {
        0.0
    } else {
        (PI * t).sin() / (PI * t)
    };
    let inside = (1.0 - (t / half).powi(2)).max(0.0).sqrt();
    sinc * bessel_i0(BETA * inside) / bessel_i0(BETA) / stretch
}

impl Kernel {
    fn new(step: usize) -> Self {
        let stretch = (step as f64 / PER_OCTAVE as f64).exp2();
        let half = ZEROS as f64 * stretch;
        // 片側のタップの数を、`LANES` の半分の倍数に切り上げる。
        let half = (1..=ZEROS * MAX_STRETCH).find(|n| *n as f64 >= half && n % (LANES / 2) == 0);
        let half = half.unwrap_or(ZEROS * MAX_STRETCH);
        // 広げたぶん、重みはゆっくり変わる。位相は、そのぶん粗くてよい。
        let enough = |phases: &u32| f64::from(*phases) * stretch >= PHASES as f64;
        let phases = [16, 32, 64, 128].into_iter().find(enough).unwrap_or(256);
        let taps = half * 2;
        let row = |phase: u32| -> Vec<f64> {
            let fraction = f64::from(phase) / f64::from(phases);
            let at = |tap: usize| tap as f64 - (half as f64 - 1.0) - fraction;
            let raw: Vec<f64> = (0..taps).map(|tap| weight(at(tap), stretch)).collect();
            // どの位相でも、重みの和を 1 にする (直流が揺れない)。
            let sum: f64 = raw.iter().sum();
            raw.iter().map(|w| w / sum).collect()
        };
        let mut rows = Vec::new();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "重みは 32-bit float で持つ"
        )]
        let mut put = |weights: &[f64]| {
            for lane in weights.as_chunks::<LANES>().0 {
                rows.push(lane.map(|w| w as f32));
            }
        };
        for phase in 0..phases {
            let (this, next) = (row(phase), row(phase + 1));
            let slope: Vec<f64> = next.iter().zip(&this).map(|(b, a)| b - a).collect();
            put(&this);
            put(&slope);
        }
        Self {
            fastest: stretch,
            taps,
            phases,
            rows,
        }
    }

    /// タップの数の半分。位置 `x` は、`floor(x) - half + 1` から `floor(x) + half` までのフレームで決まる。
    pub(crate) const fn half(&self) -> usize {
        self.taps / 2
    }

    /// 位置の小数部分 (1 フレームを 2^32 とする) から、重みの行と差の行と、あいだの割合。
    #[inline]
    fn rows_at(&self, fraction: u32) -> (&[[f32; LANES]], &[[f32; LANES]], f32) {
        let scaled = u64::from(fraction) * u64::from(self.phases);
        // 位相の数 (256 まで) より小さい数。
        let phase = (scaled >> 32) as usize;
        #[expect(clippy::cast_possible_truncation, reason = "下の 32 bit だけを取る")]
        let between = scaled as u32 as f32 / 4_294_967_296.0;
        let lanes = self.taps / LANES;
        let row = self.rows.get(phase * 2 * lanes..).unwrap_or_default();
        let (weights, rest) = row.split_at_checked(lanes).unwrap_or_default();
        (weights, rest.get(..lanes).unwrap_or_default(), between)
    }

    /// 重み 1 つずつ (端をまたいで読むときの、ゆっくりした道)。タップの順。
    pub(crate) fn weights(&self, fraction: u32) -> impl Iterator<Item = f32> + '_ {
        let (weights, slopes, between) = self.rows_at(fraction);
        let pairs = weights.iter().flatten().zip(slopes.iter().flatten());
        pairs.map(move |(weight, slope)| weight + slope * between)
    }

    /// `samples` (タップの数だけの列) に重みを掛けて足す。
    ///
    /// ステレオは、左右を 1 つずつ読む: 1 度に両方を足すより速い (コンパイラーが、レーンにまとめられる)。
    #[inline]
    pub(crate) fn read(&self, fraction: u32, samples: &[f32]) -> f64 {
        let (weights, slopes, between) = self.rows_at(fraction);
        let mut sum = [0.0_f32; LANES];
        let taps = samples.as_chunks::<LANES>().0;
        for ((weight, slope), taps) in weights.iter().zip(slopes).zip(taps) {
            let mut weight = *weight;
            accumulate(&mut weight, slope, &[between; LANES]);
            accumulate(&mut sum, &weight, taps);
        }
        total(sum)
    }
}

/// `sum` に、`a × b` を足す (レーンごと)。
#[inline]
fn accumulate(sum: &mut [f32; LANES], a: &[f32; LANES], b: &[f32; LANES]) {
    let ([s0, s1, s2, s3, s4, s5, s6, s7], [a0, a1, a2, a3, a4, a5, a6, a7]) = (*sum, *a);
    let [b0, b1, b2, b3, b4, b5, b6, b7] = *b;
    *sum = [
        s0 + a0 * b0,
        s1 + a1 * b1,
        s2 + a2 * b2,
        s3 + a3 * b3,
        s4 + a4 * b4,
        s5 + a5 * b5,
        s6 + a6 * b6,
        s7 + a7 * b7,
    ];
}

/// レーンの和。足す順は決まっている (どの CPU でも同じ値になる)。
#[inline]
fn total([l0, l1, l2, l3, h0, h1, h2, h3]: [f32; LANES]) -> f64 {
    f64::from(((l0 + h0) + (l1 + h1)) + ((l2 + h2) + (l3 + h3)))
}

/// 広げ方ごとの表。
#[derive(Debug)]
pub(crate) struct Kernels(Vec<Kernel>);

static KERNELS: LazyLock<Kernels> =
    LazyLock::new(|| Kernels((0..TABLES).map(Kernel::new).collect()));

impl Kernels {
    /// アプリで 1 つの表。はじめて呼んだときに作る (確保する) ので、制御側で呼び、音声スレッドには参照を渡す。
    pub(crate) fn shared() -> &'static Self {
        &KERNELS
    }

    /// 1 フレームに `speed` フレーム進む読み方のための表。
    pub(crate) fn at(&self, speed: f64) -> Option<&Kernel> {
        // ちょうど 2 倍などで、丸めの違いのために 1 つ広い表を選ばないよう、わずかに余裕を見る。
        let fits = |kernel: &&Kernel| speed <= kernel.fastest * (1.0 + 1e-6);
        self.0.iter().find(fits).or(self.0.last())
    }
}
