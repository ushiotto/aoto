//! サンプラーの発音 1 つぶん: 読み込んだ音 ([`Sample`]) を、ノートの高さに合わせた速さで読む。
//!
//! # 位置
//!
//! 位置は、鳴らす区間の頭からのフレーム数を、整数 (1 フレーム = 2^32) で持つ。1 フレームに進む量も整数なので、`n` フレームめの
//! 位置は `n × 進み` ちょうどで、途中から鳴らしても ([`Sampler::resume`])、頭から鳴らし続けたのと同じところを読む。
//! 逆再生は、同じ位置を、区間の終わりから数える。
//!
//! # つなぎめ
//!
//! - **始まり**: 鳴らす区間が、ファイルの頭から始まるなら、そのまま (録音されたアタックを削らない)。途中から (逆再生なら終わりから)
//!   始まるなら、[`EDGE_SECONDS`] かけて立ち上げる。
//! - **終わり**: いつも、[`EDGE_SECONDS`] かけて消す。
//! - **ループ**: [`Seam`]。

use aoto_core::{DeviceSettings, SampleMode, SampleRate, SamplerSettings};
use aoto_pcm::{Sample, PAD_FRAMES};

use super::kernel::{Kernel, Kernels};
use super::source::Fade;
use crate::chain::Frame;

/// 音の途中から鳴らし始めるときと、鳴らす区間の終わりで、音量を動かす時間 (秒)。区間が短ければ、その 1/4 まで。
pub const EDGE_SECONDS: f64 = 0.001;
/// つなぎに使う音がファイルにないとき、これより長いループ (秒) は、折り返す手前で消す。短いもの (波形 1 周のループなど) は、
/// そのままつなぐ。
pub const LONG_LOOP_SECONDS: f64 = 0.05;

/// 減り方の曲がり具合。指数で -60 dB まで落ちる形を、終わりでちょうど目標に着くように伸ばす。
const CURVE_END: f64 = 0.001;
/// 位置の 1 フレーム。
const ONE: u64 = 1 << 32;

/// ループの折り返しのつなぎ方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seam {
    /// 折り返す手前のこの長さ (位置の単位) で、ループの頭の手前の音へ、直線で移る。折り返したところで、ちょうど続く。
    Cross(u64),
    /// ループの終わりの次が、頭のフレーム: 補間も、折り返して読む (波形 1 周のループが、途切れずに回る)。
    Exact,
    /// 折り返す手前で消す (つなぎに使う音が、ファイルにない)。
    Dip,
}

/// ループの区間 (鳴らす区間の頭からの位置)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cycle {
    start: u64,
    end: u64,
    seam: Seam,
}

/// サンプラーの音作り 1 組: 音と、このレートのエンジンのために求めた値。計画が持ち、発音は、鳴り始めたときの写しを使う
/// (鳴っている途中で設定を変えても、鳴っている音は変わらない。次のノートから効く)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Patch {
    sample: Sample,
    /// 鳴らす区間の頭 (逆再生なら、最後) のファイルのフレームと、長さ (位置の単位)。
    origin: i64,
    length: u64,
    reverse: bool,
    one_shot: bool,
    cycle: Option<Cycle>,
    /// ノート番号 0 の、1 フレームに進むフレーム数。
    speed: f64,
    /// 立ち上げる始まりと、消す終わり (エンジンのフレーム)。立ち上げないなら 0。
    head: f64,
    tail: f64,
    attack: u32,
    decay: u32,
    release: u32,
    sustain: f64,
    gain: f64,
}

fn count(value: f64) -> u64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`as` は、負の数と NaN を 0 に、大きすぎる数を上限に寄せる"
    )]
    let whole = value.round() as u64;
    whole
}

/// フレーム数 (2^63 よりずっと小さい) を、引き算のできる数に。
const fn signed(frames: usize) -> i64 {
    (frames as u64).cast_signed()
}

fn frames(ms: f32, rate: SampleRate) -> u32 {
    u32::try_from(count(f64::from(ms) / 1_000.0 * f64::from(rate.hz()))).unwrap_or(u32::MAX)
}

impl Patch {
    /// 音源のデバイスの設定から作る。音がまだなければ `None`。
    pub(crate) fn of(
        settings: Option<&DeviceSettings>,
        sample: Option<&Sample>,
        rate: SampleRate,
    ) -> Option<Self> {
        match settings? {
            DeviceSettings::Instrument { sampler, .. } => Self::new(sampler, sample?, rate),
            _ => None,
        }
    }

    /// `settings` と `sample` から、`rate` のエンジンのための 1 組を作る。鳴らす区間が空なら `None`。
    fn new(settings: &SamplerSettings, sample: &Sample, rate: SampleRate) -> Option<Self> {
        let total = sample.frames() as f64;
        let place = |fraction: f32| count(f64::from(fraction) * total);
        let (start, end) = (place(settings.smp_start), place(settings.smp_end));
        let length = end.checked_sub(start).filter(|length| *length > 0)?;
        let reverse = settings.smp_reverse.is_on();
        let one_shot = settings.smp_mode == SampleMode::OneShot;
        let whole = |frames: u64| i64::try_from(frames).ok();
        // 位置 0 より手前に、続きの音がどれだけあるか。
        let (origin, before) = if reverse {
            (whole(end - 1)?, sample.frames() as u64 - end)
        } else {
            (whole(start)?, start)
        };
        let source_rate = f64::from(sample.rate().hz());
        let looped = settings.smp_loop.is_on() && !one_shot;
        let cycle = looped.then(|| {
            let inside = |fraction: f32| place(fraction).clamp(start, end);
            let (from, to) = (
                inside(settings.smp_loop_start),
                inside(settings.smp_loop_end),
            );
            let (from, to) = if reverse {
                (end - to, end - from)
            } else {
                (from - start, to - start)
            };
            let around = to.checked_sub(from).filter(|around| *around > 0)?;
            let wanted = count(f64::from(settings.smp_loop_fade_ms) / 1_000.0 * source_rate);
            let fade = wanted.min(around).min(before + from);
            let long = around as f64 >= LONG_LOOP_SECONDS * source_rate;
            let seam = if wanted == 0 {
                Seam::Exact
            } else if long && (fade as f64) < EDGE_SECONDS * source_rate {
                Seam::Dip
            } else if fade == 0 {
                Seam::Exact
            } else {
                Seam::Cross(fade * ONE)
            };
            Some(Cycle {
                start: from * ONE,
                end: to * ONE,
                seam,
            })
        });
        let semitones = f64::from(settings.smp_fine) / 100.0 - f64::from(settings.smp_root);
        let edge = EDGE_SECONDS * f64::from(rate.hz());
        Some(Self {
            sample: sample.clone(),
            origin,
            length: length * ONE,
            reverse,
            one_shot,
            cycle: cycle.flatten(),
            speed: source_rate / f64::from(rate.hz()) * (semitones / 12.0).exp2(),
            head: if before == 0 { 0.0 } else { edge },
            tail: edge,
            attack: frames(settings.smp_attack_ms, rate),
            decay: frames(settings.smp_decay_ms, rate),
            release: frames(settings.smp_release_ms, rate).max(1),
            sustain: f64::from(settings.smp_sustain),
            gain: (f64::from(settings.smp_gain_db) / 20.0 * std::f64::consts::LOG2_10).exp2(),
        })
    }

    /// 位置 `at` の、ファイルの中の位置。
    fn in_file(&self, at: i64) -> i64 {
        let origin = self.origin << 32;
        if self.reverse {
            origin - at
        } else {
            origin + at
        }
    }

    /// 鳴らす区間の頭から数えて `frame` 番めのフレームの値。区間の外でも、ファイルにあれば読む。
    fn frame(&self, frame: i64) -> [f32; 2] {
        let index = if self.reverse {
            self.origin - frame
        } else {
            self.origin + frame
        };
        usize::try_from(index).map_or([0.0; 2], |index| self.sample.frame(index))
    }
}

/// 音量の包絡のどの区間か。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Attack,
    Decay,
    Sustain,
    Release,
    Done,
}

/// 音量の包絡。アタックは直線、ディケイとリリースは指数の形。1 フレームごとに `level × ratio + offset` で進む。
#[derive(Debug, Clone, Copy)]
struct Envelope {
    stage: Stage,
    level: f64,
    ratio: f64,
    offset: f64,
    /// いまの区間の残りのフレーム数。
    left: u32,
}

impl Envelope {
    /// 発音から `age` フレームめ。
    fn at(patch: &Patch, age: u64) -> Self {
        let mut envelope = Self {
            stage: Stage::Attack,
            level: 0.0,
            ratio: 1.0,
            offset: 0.0,
            left: patch.attack,
        };
        let attack = u64::from(patch.attack);
        if age < attack {
            envelope.offset = 1.0 / attack as f64;
            envelope.level = age as f64 * envelope.offset;
            envelope.left = u32::try_from(attack - age).unwrap_or(0);
            return envelope;
        }
        envelope.arrive(patch);
        let age = age - attack;
        let decay = u64::from(patch.decay);
        if age < decay && envelope.stage == Stage::Decay {
            envelope.left = u32::try_from(decay - age).unwrap_or(0);
            let end = envelope.offset / (1.0 - envelope.ratio);
            let shrunk = (CURVE_END.ln() * (age as f64 / decay as f64)).exp();
            envelope.level = end + (envelope.level - end) * shrunk;
        } else if age >= decay && envelope.stage == Stage::Decay {
            envelope.arrive(patch);
        }
        envelope
    }

    /// `level` から `to` まで、`frames` フレームかけて向かう。
    fn curve(&mut self, stage: Stage, frames: u32, to: f64) {
        self.stage = stage;
        self.left = frames;
        self.ratio = (CURVE_END.ln() / f64::from(frames)).exp();
        // 指数の行き先は `to` の少し先: ちょうど `frames` フレームで `to` を通る。
        let end = to - (self.level - to) * CURVE_END / (1.0 - CURVE_END);
        self.offset = end * (1.0 - self.ratio);
    }

    /// いまの区間の終わりに着いた。
    fn arrive(&mut self, patch: &Patch) {
        match self.stage {
            Stage::Attack => {
                self.level = 1.0;
                if patch.decay > 0 && patch.sustain < 1.0 {
                    self.curve(Stage::Decay, patch.decay, patch.sustain);
                } else {
                    self.hold(patch.sustain);
                }
            }
            Stage::Decay => self.hold(patch.sustain),
            Stage::Release => self.hold(0.0),
            Stage::Sustain | Stage::Done => {}
        }
    }

    /// `level` にとどまる。0 なら、鳴り終わる。
    fn hold(&mut self, level: f64) {
        self.level = level;
        self.left = 0;
        self.stage = if level > 0.0 {
            Stage::Sustain
        } else {
            Stage::Done
        };
    }

    /// いまの値から、`frames` フレームかけて 0 へ。もう離してあれば、何も変えない。
    fn release(&mut self, frames: u32) {
        match self.stage {
            Stage::Release | Stage::Done => {}
            Stage::Attack | Stage::Decay | Stage::Sustain if self.level <= 0.0 => self.hold(0.0),
            Stage::Attack | Stage::Decay | Stage::Sustain => {
                self.curve(Stage::Release, frames, 0.0);
            }
        }
    }

    /// いまの値を返してから 1 フレーム進む。
    #[inline]
    fn tick(&mut self, patch: &Patch) -> f64 {
        let out = self.level;
        if self.left > 0 {
            self.left -= 1;
            if self.left == 0 {
                self.arrive(patch);
            } else {
                self.level = out * self.ratio + self.offset;
            }
        }
        out
    }
}

/// サンプルを読む位置。
#[derive(Debug, Clone, Copy)]
struct Head {
    at: u64,
    /// 1 フレームに進む量。
    step: u64,
    /// ループを 1 度でも折り返したか。
    wrapped: bool,
    /// 区間の終わりまで読んだ。
    ended: bool,
    /// 立ち上げる始まりと、消す終わりの長さ (位置の単位)。
    rise: u64,
    fall: u64,
    /// 補間するだけでよい範囲 (位置)。外では、つなぎめの面倒を見る。
    calm: (u64, u64),
}

impl Head {
    /// 補間するだけでよい範囲を求め直す。
    fn settle(&mut self, patch: &Patch, kernel: &Kernel) {
        let reach = kernel.half() as u64 * ONE;
        let from = if self.wrapped { 0 } else { self.rise };
        self.calm = match patch.cycle {
            None => (from, patch.length.saturating_sub(self.fall)),
            Some(Cycle { start, end, seam }) => {
                let until = match seam {
                    Seam::Cross(fade) => end - fade,
                    Seam::Exact => end.saturating_sub(reach),
                    Seam::Dip => end.saturating_sub(self.fall),
                };
                let from = match seam {
                    Seam::Exact if self.wrapped => start + reach,
                    Seam::Exact | Seam::Cross(_) | Seam::Dip => from,
                };
                (from, until)
            }
        };
    }

    /// 1 フレーム進む。
    #[inline]
    fn advance(&mut self, patch: &Patch, kernel: &Kernel) {
        self.at = self.at.saturating_add(self.step);
        match patch.cycle {
            Some(Cycle { start, end, .. }) if self.at >= end => {
                self.at = start + (self.at - start) % (end - start);
                if !self.wrapped {
                    self.wrapped = true;
                    self.settle(patch, kernel);
                }
            }
            None if self.at >= patch.length => self.ended = true,
            Some(_) | None => {}
        }
    }
}

/// サンプラーの発音。
#[derive(Debug, Clone)]
pub(super) struct Sampler {
    patch: Patch,
    kernels: &'static Kernels,
    kernel: &'static Kernel,
    head: Head,
    envelope: Envelope,
    amp: f64,
}

/// 1 フレームに `speed` フレーム進む量を、位置の単位で。
fn step_of(speed: f64) -> u64 {
    count(speed * ONE as f64).max(1)
}

impl Sampler {
    /// 高さ `key` のノートを、発音から `age` フレームめのところから鳴らす。もう鳴り終わっているはずなら `None`。
    pub(super) fn at(
        patch: &Patch,
        kernels: &'static Kernels,
        key: u8,
        velocity: f64,
        age: u64,
    ) -> Option<Self> {
        let speed = patch.speed * (f64::from(key) / 12.0).exp2();
        let step = step_of(speed);
        let kernel = kernels.at(speed)?;
        let far = u128::from(step) * u128::from(age);
        let (at, wrapped) = match patch.cycle {
            Some(Cycle { start, end, .. }) if far >= u128::from(end) => {
                let around = u128::from(end - start);
                let into = (far - u128::from(start)) % around;
                (start + u64::try_from(into).ok()?, true)
            }
            Some(_) | None => (u64::try_from(far).ok()?, false),
        };
        if patch.cycle.is_none() && at >= patch.length {
            return None;
        }
        let edge = |frames: f64| count(frames * step as f64).min(patch.length / 4);
        let mut head = Head {
            at,
            step,
            wrapped,
            ended: false,
            rise: edge(patch.head),
            fall: edge(patch.tail),
            calm: (0, 0),
        };
        head.settle(patch, kernel);
        let voice = Self {
            patch: patch.clone(),
            kernels,
            kernel,
            head,
            envelope: Envelope::at(patch, age),
            amp: velocity * patch.gain,
        };
        (!voice.done()).then_some(voice)
    }

    /// 高さが変わった。位置は途切れない (進み方だけが変わる)。
    pub(super) fn retune(&mut self, key: u8) {
        let speed = self.patch.speed * (f64::from(key) / 12.0).exp2();
        let step = step_of(speed);
        if step == self.head.step {
            return;
        }
        self.head.step = step;
        if let Some(kernel) = self.kernels.at(speed) {
            self.kernel = kernel;
        }
        self.head.settle(&self.patch, self.kernel);
    }

    /// 鍵を離す。ワンショットは、離しても区間の終わりまで鳴る。
    pub(super) fn release(&mut self) {
        if !self.patch.one_shot {
            self.stop();
        }
    }

    /// 止める (クリップを止めた、再生位置を移した)。ワンショットも、リリースの長さで消える。
    pub(super) fn stop(&mut self) {
        self.envelope.release(self.patch.release);
    }

    pub(super) fn done(&self) -> bool {
        self.head.ended || self.envelope.stage == Stage::Done
    }

    /// 次の `out.len()` フレームを `out` に足す。`fade` があれば、その倍率で消しながら。鳴り終わったら、そこでやめる。
    /// 足したフレーム数を返す。
    pub(super) fn render(&mut self, mut fade: Option<&mut Fade>, out: &mut [Frame]) -> usize {
        for (count, frame) in out.iter_mut().enumerate() {
            if self.done() {
                if let Some(fade) = fade {
                    fade.finish();
                }
                return count;
            }
            let mut gain = self.amp;
            if let Some(fade) = fade.as_deref_mut() {
                let Some(scale) = fade.tick() else {
                    return count;
                };
                gain *= scale;
            }
            let [left, right] = self.tick();
            let [l, r] = frame;
            *l += left * gain;
            *r += right * gain;
        }
        out.len()
    }

    #[inline]
    fn tick(&mut self) -> Frame {
        let level = self.envelope.tick(&self.patch);
        let at = self.head.at;
        let (from, until) = self.head.calm;
        let [left, right] = if (from..until).contains(&at) {
            self.read(at.cast_signed())
        } else {
            self.near_an_edge(at)
        };
        self.head.advance(&self.patch, self.kernel);
        [left * level, right * level]
    }

    /// 位置 `at` を補間して読む。
    #[inline]
    fn read(&self, at: i64) -> Frame {
        let at = self.patch.in_file(at);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "下の 32 bit (1 フレームの中の位置) だけを取る"
        )]
        let fraction = at as u32;
        let half = self.kernel.half();
        let Ok(first) = usize::try_from((at >> 32) + 1 + signed(PAD_FRAMES) - signed(half)) else {
            return [0.0; 2];
        };
        let taps = |samples: &[f32]| {
            let taps = samples.get(first..first + 2 * half);
            taps.map_or(0.0, |taps| self.kernel.read(fraction, taps))
        };
        let (left, right) = self.patch.sample.padded();
        let left = taps(left);
        [left, right.map_or(left, taps)]
    }

    /// 始まり・終わり・ループの折り返しの近くを読む。
    #[inline(never)]
    fn near_an_edge(&self, at: u64) -> Frame {
        let Head {
            wrapped,
            rise,
            fall,
            ..
        } = self.head;
        let mut gain = 1.0;
        if !wrapped && at < rise {
            gain *= at as f64 / rise as f64;
        }
        // 終わりまでの残りで、消していく。
        let sink = |end: u64| {
            let left = end.saturating_sub(at);
            if left < fall {
                left as f64 / fall as f64
            } else {
                1.0
            }
        };
        let signed = at.cast_signed();
        let [left, right] = match self.patch.cycle {
            None => {
                gain *= sink(self.patch.length);
                self.read(signed)
            }
            Some(Cycle {
                end,
                seam: Seam::Dip,
                ..
            }) => {
                gain *= sink(end);
                self.read(signed)
            }
            Some(Cycle {
                start,
                end,
                seam: Seam::Cross(fade),
            }) => {
                let here = self.read(signed);
                let left = end.saturating_sub(at);
                if left < fade {
                    let there = self.read(signed - (end - start).cast_signed());
                    let keep = left as f64 / fade as f64;
                    let mix = |a: f64, b: f64| b + (a - b) * keep;
                    let ([a, b], [c, d]) = (here, there);
                    [mix(a, c), mix(b, d)]
                } else {
                    here
                }
            }
            Some(
                cycle @ Cycle {
                    seam: Seam::Exact, ..
                },
            ) => self.read_around(at, cycle),
        };
        [left * gain, right * gain]
    }

    /// 位置 `at` を、ループの終わりの次が頭のフレームだとして、補間して読む。
    fn read_around(&self, at: u64, cycle: Cycle) -> Frame {
        #[expect(clippy::cast_possible_truncation, reason = "下の 32 bit だけを取る")]
        let fraction = at as u32;
        let (start, end) = (
            (cycle.start >> 32).cast_signed(),
            (cycle.end >> 32).cast_signed(),
        );
        let first = (at >> 32).cast_signed() + 1 - signed(self.kernel.half());
        let (mut left, mut right) = (0.0, 0.0);
        for (tap, weight) in (first..).zip(self.kernel.weights(fraction)) {
            let tap = if tap >= end || (self.head.wrapped && tap < start) {
                start + (tap - start).rem_euclid(end - start)
            } else {
                tap
            };
            let [l, r] = self.patch.frame(tap);
            left += f64::from(weight * l);
            right += f64::from(weight * r);
        }
        [left, right]
    }
}
