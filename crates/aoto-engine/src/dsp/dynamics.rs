//! 音量を追いかける部品と、それで音量を動かす部品 (コンプレッサー、リミッター)。

use aoto_core::SampleRate;

use super::{
    db_to_gain, flush, gain_to_db, hz, is_finite, one_pole_coefficient, param, seconds_to_frames,
    DelayLine, Frame, Processor, Smoother, Smoothing, PARAM_SMOOTH_SECONDS, SILENCE,
};

/// アタック・リリースの上限 (秒)。
pub const MAX_ENVELOPE_SECONDS: f64 = 10.0;
/// 検出に使う音量の上限。これより大きい入力は、検出のときだけこの値として扱う (2 乗してもあふれない)。
pub const MAX_DETECTOR_LEVEL: f64 = 1e150;
/// 無音として扱う音量 (dB)。
pub const MIN_LEVEL_DB: f64 = -200.0;

pub const MIN_THRESHOLD_DB: f64 = -80.0;
pub const MAX_THRESHOLD_DB: f64 = 0.0;
/// 比の下限 (1 は何もしない)。
pub const MIN_RATIO: f64 = 1.0;
pub const MAX_RATIO: f64 = 100.0;
pub const MAX_KNEE_DB: f64 = 24.0;
pub const MIN_MAKEUP_DB: f64 = -24.0;
pub const MAX_MAKEUP_DB: f64 = 36.0;
pub const MIN_CEILING_DB: f64 = -60.0;
pub const MAX_CEILING_DB: f64 = 0.0;
/// リミッターの先読みの上限 (秒)。
pub const MAX_LOOKAHEAD_SECONDS: f64 = 0.02;

/// リミッターのゲインを整数で平均するときの 1.0 (2^30)。
const GAIN_ONE: u64 = 1 << 30;

/// 音量の測り方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detector {
    /// 絶対値の大きいほうのチャンネル。
    Peak,
    /// 2 乗の平均の平方根。アタック・リリースは 2 乗した値 (パワー) にかかる。
    Rms,
}

/// 検出に使う音量。NaN は 0、大きすぎる値は [`MAX_DETECTOR_LEVEL`]。
fn detector_level(level: f64) -> f64 {
    if level.is_nan() {
        0.0
    } else {
        level.abs().min(MAX_DETECTOR_LEVEL)
    }
}

fn peak_level(frame: Frame) -> f64 {
    detector_level(frame[0]).max(detector_level(frame[1]))
}

/// 音量を追いかける。上がるときはアタック、下がるときはリリースの速さで動く
/// (どちらも、その時間で差の 63% が埋まる)。
#[derive(Debug, Clone)]
pub struct EnvelopeFollower {
    sample_rate: f64,
    detector: Detector,
    attack: f64,
    release: f64,
    attack_coefficient: f64,
    release_coefficient: f64,
    state: f64,
}

impl EnvelopeFollower {
    /// 時間は 0 以上 [`MAX_ENVELOPE_SECONDS`] 以下 (0 は即座)。
    #[must_use]
    pub fn new(
        sample_rate: SampleRate,
        detector: Detector,
        attack_seconds: f64,
        release_seconds: f64,
    ) -> Self {
        let mut follower = Self {
            sample_rate: hz(sample_rate),
            detector,
            attack: 0.0,
            release: 0.0,
            attack_coefficient: 1.0,
            release_coefficient: 1.0,
            state: 0.0,
        };
        follower.set_attack(attack_seconds);
        follower.set_release(release_seconds);
        follower
    }

    pub fn set_attack(&mut self, seconds: f64) {
        self.attack = param(seconds, 0.0, MAX_ENVELOPE_SECONDS, self.attack);
        self.attack_coefficient = one_pole_coefficient(self.attack, self.sample_rate);
    }

    pub fn set_release(&mut self, seconds: f64) {
        self.release = param(seconds, 0.0, MAX_ENVELOPE_SECONDS, self.release);
        self.release_coefficient = one_pole_coefficient(self.release, self.sample_rate);
    }

    /// 測り方を変える。追いかけている値は消える (単位が違うので持ち越せない)。
    pub fn set_detector(&mut self, detector: Detector) {
        if detector != self.detector {
            self.detector = detector;
            self.state = 0.0;
        }
    }

    pub fn reset(&mut self) {
        self.state = 0.0;
    }

    /// ステレオの 1 フレームを測って、いまの音量 (0 以上) を返す。
    pub fn process(&mut self, frame: Frame) -> f64 {
        match self.detector {
            Detector::Peak => self.follow(peak_level(frame)),
            Detector::Rms => {
                let (left, right) = (detector_level(frame[0]), detector_level(frame[1]));
                self.follow(f64::midpoint(left * left, right * right));
            }
        }
        self.level()
    }

    /// すでに測ってある音量 (0 以上) を 1 フレームぶん追いかけて、いまの音量を返す。
    pub fn process_level(&mut self, level: f64) -> f64 {
        let level = detector_level(level);
        match self.detector {
            Detector::Peak => self.follow(level),
            Detector::Rms => self.follow(level * level),
        }
        self.level()
    }

    /// 最後に返した音量。
    #[must_use]
    pub fn level(&self) -> f64 {
        match self.detector {
            Detector::Peak => self.state,
            Detector::Rms => self.state.sqrt(),
        }
    }

    fn follow(&mut self, input: f64) {
        let coefficient = if input > self.state {
            self.attack_coefficient
        } else {
            self.release_coefficient
        };
        self.state = flush(self.state + coefficient * (input - self.state));
    }
}

/// コンプレッサーの静特性。入力の音量 (dB) に対して、音量を何 dB 動かすか (0 以下) を返す。
///
/// しきい値より `knee_db / 2` 以上小さい音はそのまま。大きい音は、しきい値を超えた分が
/// `1 / ratio` になる。その間 (ニー) は 2 次式でなめらかにつなぐ。
#[must_use]
pub fn gain_computer_db(input_db: f64, threshold_db: f64, ratio: f64, knee_db: f64) -> f64 {
    let over = input_db - threshold_db;
    let slope = 1.0 / ratio - 1.0;
    if 2.0 * over <= -knee_db {
        0.0
    } else if 2.0 * over < knee_db {
        let into_knee = over + knee_db / 2.0;
        slope * into_knee * into_knee / (2.0 * knee_db)
    } else {
        slope * over
    }
}

/// コンプレッサー。チャンネルの大きいほうで検出し、両チャンネルに同じゲインをかける。
///
/// 検出は dB で行う: 入力のピーク → 静特性 ([`gain_computer_db`]) → アタック・リリースでならす。
/// 先読みを使うと、音だけが `lookahead_frames` 遅れ、ゲインは音より先に動きはじめる。
#[derive(Debug, Clone)]
pub struct Compressor {
    sample_rate: f64,
    threshold_db: f64,
    ratio: f64,
    knee_db: f64,
    attack: f64,
    release: f64,
    attack_coefficient: f64,
    release_coefficient: f64,
    makeup_db: Smoother,
    reduction_db: f64,
    lookahead: [DelayLine; 2],
}

impl Compressor {
    /// 先読み `lookahead_frames` (0 でなし) を決めて作る。作りたては、しきい値 -18 dB、比 4、
    /// ニー 6 dB、アタック 10 ms、リリース 100 ms、メイクアップ 0 dB。
    #[must_use]
    pub fn new(sample_rate: SampleRate, lookahead_frames: usize) -> Self {
        let line = DelayLine::new(lookahead_frames);
        let mut compressor = Self {
            sample_rate: hz(sample_rate),
            threshold_db: -18.0,
            ratio: 4.0,
            knee_db: 6.0,
            attack: 0.0,
            release: 0.0,
            attack_coefficient: 1.0,
            release_coefficient: 1.0,
            makeup_db: Smoother::new(sample_rate, Smoothing::Linear, PARAM_SMOOTH_SECONDS, 0.0),
            reduction_db: 0.0,
            lookahead: [line.clone(), line],
        };
        compressor.set_attack(0.01);
        compressor.set_release(0.1);
        compressor
    }

    /// しきい値 ([`MIN_THRESHOLD_DB`] 以上 [`MAX_THRESHOLD_DB`] 以下)。
    pub fn set_threshold_db(&mut self, db: f64) {
        self.threshold_db = param(db, MIN_THRESHOLD_DB, MAX_THRESHOLD_DB, self.threshold_db);
    }

    /// 比 ([`MIN_RATIO`] 以上 [`MAX_RATIO`] 以下)。
    pub fn set_ratio(&mut self, ratio: f64) {
        self.ratio = param(ratio, MIN_RATIO, MAX_RATIO, self.ratio);
    }

    /// ニーの幅 (0 以上 [`MAX_KNEE_DB`] 以下)。
    pub fn set_knee_db(&mut self, db: f64) {
        self.knee_db = param(db, 0.0, MAX_KNEE_DB, self.knee_db);
    }

    /// 圧縮したあとに足すゲイン ([`MIN_MAKEUP_DB`] 以上 [`MAX_MAKEUP_DB`] 以下)。
    pub fn set_makeup_db(&mut self, db: f64) {
        self.makeup_db.set_target(param(
            db,
            MIN_MAKEUP_DB,
            MAX_MAKEUP_DB,
            self.makeup_db.target(),
        ));
    }

    /// 音量を下げていく速さ (0 以上 [`MAX_ENVELOPE_SECONDS`] 以下)。
    pub fn set_attack(&mut self, seconds: f64) {
        self.attack = param(seconds, 0.0, MAX_ENVELOPE_SECONDS, self.attack);
        self.attack_coefficient = one_pole_coefficient(self.attack, self.sample_rate);
    }

    /// 音量を戻していく速さ (0 以上 [`MAX_ENVELOPE_SECONDS`] 以下)。
    pub fn set_release(&mut self, seconds: f64) {
        self.release = param(seconds, 0.0, MAX_ENVELOPE_SECONDS, self.release);
        self.release_coefficient = one_pole_coefficient(self.release, self.sample_rate);
    }

    /// いまの設定での静特性 (メイクアップを除く)。
    #[must_use]
    pub fn static_gain_db(&self, input_db: f64) -> f64 {
        gain_computer_db(input_db, self.threshold_db, self.ratio, self.knee_db)
    }

    /// いま音量を何 dB 下げているか (0 以下。メーター用)。
    #[must_use]
    pub fn gain_reduction_db(&self) -> f64 {
        self.reduction_db
    }

    /// `key` (サイドチェイン) の音量で `input` を圧縮する。
    pub fn process_keyed(&mut self, input: Frame, key: Frame) -> Frame {
        let level_db = gain_to_db(peak_level(key)).max(MIN_LEVEL_DB);
        let target = self.static_gain_db(level_db);
        let coefficient = if target < self.reduction_db {
            self.attack_coefficient
        } else {
            self.release_coefficient
        };
        self.reduction_db = flush(self.reduction_db + coefficient * (target - self.reduction_db));
        let gain = db_to_gain(self.reduction_db + self.makeup_db.tick());
        let mut output = SILENCE;
        for ((x, y), line) in input.iter().zip(&mut output).zip(&mut self.lookahead) {
            line.write(*x);
            *y = line.tap(line.max_delay()) * gain;
        }
        if is_finite(output) {
            output
        } else {
            self.clear();
            SILENCE
        }
    }

    fn clear(&mut self) {
        self.reduction_db = 0.0;
        for line in &mut self.lookahead {
            line.reset();
        }
    }
}

impl Processor for Compressor {
    fn reset(&mut self) {
        self.clear();
        self.makeup_db.reset();
    }

    fn process(&mut self, input: Frame) -> Frame {
        self.process_keyed(input, input)
    }

    fn latency_frames(&self) -> usize {
        self.lookahead
            .iter()
            .map(DelayLine::max_delay)
            .min()
            .unwrap_or(0)
    }
}

/// 直近 `window` 個の最小値。1 個あたりの手間は、ならすと一定 (単調な両端キュー)。
#[derive(Debug, Clone)]
struct SlidingMin {
    /// (何番めに入れたか, 値)。前から後ろへ、値が大きくなる順に並ぶ。
    ring: Vec<(u64, f64)>,
    mask: usize,
    head: usize,
    len: usize,
    window: u64,
    count: u64,
}

impl SlidingMin {
    fn new(window: usize) -> Self {
        let capacity = (window + 1).next_power_of_two();
        Self {
            ring: vec![(0, 1.0); capacity],
            mask: capacity - 1,
            head: 0,
            len: 0,
            window: window as u64,
            count: 0,
        }
    }

    fn reset(&mut self) {
        self.head = 0;
        self.len = 0;
        self.count = 0;
    }

    fn slot(&self, offset: usize) -> Option<(u64, f64)> {
        self.ring.get((self.head + offset) & self.mask).copied()
    }

    fn push(&mut self, value: f64) -> f64 {
        while self.len > 0
            && self
                .slot(self.len - 1)
                .is_some_and(|(_, back)| back >= value)
        {
            self.len -= 1;
        }
        if let Some(slot) = self.ring.get_mut((self.head + self.len) & self.mask) {
            *slot = (self.count, value);
        }
        self.len += 1;
        while self.len > 1
            && self
                .slot(0)
                .is_some_and(|(index, _)| index + self.window <= self.count)
        {
            self.head = (self.head + 1) & self.mask;
            self.len -= 1;
        }
        self.count += 1;
        self.slot(0).map_or(value, |(_, min)| min)
    }
}

/// 直近 `window` 個のゲイン (0 以上 1 以下) の平均。整数で足し引きするので、長く動かしても誤差がたまらない。
/// 切り捨てて整数にするので、返す値は本当の平均を超えない。
#[derive(Debug, Clone)]
struct GainAverage {
    ring: Vec<u64>,
    position: usize,
    sum: u64,
}

impl GainAverage {
    fn new(window: usize) -> Self {
        let window = window.max(1);
        Self {
            ring: vec![GAIN_ONE; window],
            position: 0,
            sum: GAIN_ONE * window as u64,
        }
    }

    fn reset(&mut self) {
        self.ring.fill(GAIN_ONE);
        self.position = 0;
        self.sum = GAIN_ONE * self.ring.len() as u64;
    }

    fn push(&mut self, gain: f64) -> f64 {
        let quantized = quantize_gain(gain);
        if let Some(slot) = self.ring.get_mut(self.position) {
            self.sum = self.sum - *slot + quantized;
            *slot = quantized;
        }
        self.position = (self.position + 1) % self.ring.len();
        self.sum as f64 / (GAIN_ONE as f64 * self.ring.len() as f64)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 以上 1 以下に寄せたゲインに 2^30 を掛けた値は u64 に収まる"
)]
fn quantize_gain(gain: f64) -> u64 {
    (gain.clamp(0.0, 1.0) * GAIN_ONE as f64) as u64
}

/// 先読みつきのブリックウォールリミッター。出力の絶対値は、どんな入力でも天井を超えない。
///
/// ユーザーが挿したときだけ使う部品で、マスターには既定で入れない (aoto は 0 dB を超える音を勝手に止めない)。
///
/// 仕組み: フレームごとに「天井に収めるのに要るゲイン」を求め、先読みの窓の最小値を取り、
/// それを窓の長さで平均する。音は先読みのぶん遅らせるので、大きな音が届く前に、ゲインが直線で下がり終わる。
/// 戻るときはリリースの速さで 1 へ戻る。最後に天井で切るが、これは丸め誤差と、天井を動かした直後のための保険。
#[derive(Debug, Clone)]
pub struct Limiter {
    sample_rate: f64,
    ceiling_db: f64,
    ceiling: f64,
    release: f64,
    release_coefficient: f64,
    lookahead: [DelayLine; 2],
    minimum: SlidingMin,
    average: GainAverage,
    gain: f64,
}

impl Limiter {
    /// 先読み `lookahead_seconds` (0 以上 [`MAX_LOOKAHEAD_SECONDS`] 以下) を決めて作る。
    /// 作りたては、天井 0 dB、リリース 100 ms。
    #[must_use]
    pub fn new(sample_rate: SampleRate, lookahead_seconds: f64) -> Self {
        let seconds = param(lookahead_seconds, 0.0, MAX_LOOKAHEAD_SECONDS, 0.0);
        let frames = seconds_to_frames(seconds, hz(sample_rate));
        let line = DelayLine::new(frames);
        let mut limiter = Self {
            sample_rate: hz(sample_rate),
            ceiling_db: 0.0,
            ceiling: 1.0,
            release: 0.0,
            release_coefficient: 1.0,
            lookahead: [line.clone(), line],
            minimum: SlidingMin::new(frames + 1),
            average: GainAverage::new(frames + 1),
            gain: 1.0,
        };
        limiter.set_release(0.1);
        limiter
    }

    /// 天井 ([`MIN_CEILING_DB`] 以上 [`MAX_CEILING_DB`] 以下)。
    pub fn set_ceiling_db(&mut self, db: f64) {
        self.ceiling_db = param(db, MIN_CEILING_DB, MAX_CEILING_DB, self.ceiling_db);
        self.ceiling = db_to_gain(self.ceiling_db);
    }

    /// ゲインが 1 へ戻る速さ (0 以上 [`MAX_ENVELOPE_SECONDS`] 以下)。
    pub fn set_release(&mut self, seconds: f64) {
        self.release = param(seconds, 0.0, MAX_ENVELOPE_SECONDS, self.release);
        self.release_coefficient = one_pole_coefficient(self.release, self.sample_rate);
    }

    /// 天井 (倍率)。
    #[must_use]
    pub fn ceiling(&self) -> f64 {
        self.ceiling
    }

    /// いま音量を何 dB 下げているか (0 以下。メーター用)。
    #[must_use]
    pub fn gain_reduction_db(&self) -> f64 {
        gain_to_db(self.gain).max(MIN_LEVEL_DB)
    }
}

impl Processor for Limiter {
    fn reset(&mut self) {
        for line in &mut self.lookahead {
            line.reset();
        }
        self.minimum.reset();
        self.average.reset();
        self.gain = 1.0;
    }

    fn process(&mut self, input: Frame) -> Frame {
        let input = if is_finite(input) { input } else { SILENCE };
        let level = peak_level(input);
        let needed = if level > self.ceiling {
            self.ceiling / level
        } else {
            1.0
        };
        let ramped = self.average.push(self.minimum.push(needed));
        let released = self.gain + (1.0 - self.gain) * self.release_coefficient;
        self.gain = ramped.min(released);
        let mut output = SILENCE;
        for ((x, y), line) in input.iter().zip(&mut output).zip(&mut self.lookahead) {
            line.write(*x);
            *y = (line.tap(line.max_delay()) * self.gain).clamp(-self.ceiling, self.ceiling);
        }
        output
    }

    fn latency_frames(&self) -> usize {
        self.lookahead
            .iter()
            .map(DelayLine::max_delay)
            .min()
            .unwrap_or(0)
    }
}
