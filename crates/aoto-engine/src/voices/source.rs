//! 音源の発音 1 つぶん。位相と包絡を状態として持ち、1 フレームずつ進む。ここにあるのは saw / kick / hat で、
//! サンプラーは [`super::sampler`]。
//!
//! 部品は [`crate::synth`] のもの (段差をならすノコギリ波のオシレーター、白色雑音、音程の式)。
//! 音の中身は [`super`] の「音」。

use std::f64::consts::TAU;

use aoto_core::{Bpm, Instrument, Pad, PadId, Project, SampleRate, Track, TICKS_PER_BEAT};
use aoto_pcm::Samples;

use super::analog::{self, Analog};
use super::fm::{self, Fm};
use super::kernel::Kernels;
use super::map::Lender;
use super::moving::Moves;
use super::reel::Reel;
use super::sampler::{PadStrike, Patch, Sampler};
use super::sway::{Heard, Sweep, Tide};
use super::wavetable::{self, Wave};
use crate::chain::{exit_of, Frame, Sides};
use crate::larder::Larder;
use crate::live::TAP_SECONDS;
use crate::plan::PlannedNote;
use crate::song::fade::Fading;
use crate::synth::noise::WhiteNoise;
use crate::synth::osc::{Oscillator, Waveform};
use crate::synth::pitch_to_hz;

pub(crate) const ATTACK_SECONDS: f64 = 0.002;
pub const RELEASE_SECONDS: f64 = 0.005;
/// ノート 1 つ (velocity 127) のピーク振幅。和音を重ねる前提で小さめ。
pub(crate) const SAW_AMP: f64 = 0.2;
pub(crate) const KICK_AMP: f64 = 0.8;
pub(crate) const HAT_AMP: f64 = 0.3;
/// キックの音程が落ちる速さと、音量が減る速さ (秒)。
pub(crate) const KICK_SWEEP_SECONDS: f64 = 0.025;
pub(crate) const KICK_DECAY_SECONDS: f64 = 0.18;
/// 叩いた瞬間は基音の何倍の高さから落ちてくるか (基音に足す分)。
pub(crate) const KICK_SWEEP_RATIO: f64 = 4.0;
/// ハットの金属音を作る矩形波の周波数 (Hz、ノート 60 のとき)。互いに倍音関係にない。
pub(crate) const HAT_PARTIALS: [f64; 6] = [2490.0, 3170.0, 4150.0, 5230.0, 6540.0, 8150.0];
/// ハットの音量が減る速さ (秒) の範囲。ノートの長さの 1/4 を、この範囲に寄せる。
pub(crate) const MIN_HAT_DECAY_SECONDS: f64 = 0.005;
pub(crate) const MAX_HAT_DECAY_SECONDS: f64 = 0.5;
/// 減っていく音 (kick / hat) は、音量の包絡がこれ (-120 dB) を下回ったフレームで鳴り終わる。
/// 指数の減り方は 0 に着かないので、ここで止める (止めた先は、ちょうど 0)。
pub const SILENCE: f64 = 1e-6;
/// ハットのノートのいちばん高い ID と発音の拍から、雑音の種を作るときの掛け数 (splitmix64 の増分)。
const SEED_STEP: u64 = 0x9E37_79B9_7F4A_7C15;

/// 矩形波の位相を整数で持つときの 1 周 (2^64)。
const TURN: f64 = 18_446_744_073_709_551_616.0;
/// 位相がこれより小さければ、矩形波は +1 (1 周の前半)。
const HALF_TURN: u64 = 1 << 63;

/// 発音を作るのに使う、サンプルレートとテンポで決まる値。[`crate::Engine::new`] が作る (表を確保する)。
#[derive(Debug, Clone)]
pub(crate) struct Tuning {
    rate: SampleRate,
    sample_rate: f64,
    /// ノート番号ごとの、1 フレームで進む位相 (周波数 / サンプルレート)。
    increments: Vec<f64>,
    attack_frames: u32,
    release_frames: u32,
    tap_frames: u32,
    /// 横取りされた発音を消すフレーム数 ([`super::STEAL_FADE_SECONDS`])。
    pub(super) fade_frames: u32,
    /// キックの、最初の 1 フレームの音程の上乗せ (基音の位相の進みの何倍か) と、その減り方、音量の減り方。
    kick_sweep: f64,
    kick_sweep_decay: f64,
    kick_amp_decay: f64,
    /// いまのテンポでの、1 tick の秒数。
    seconds_per_tick: f64,
    /// いまのテンポでの、1 フレームに進む拍。
    pace: f64,
    /// サンプルを読む補間の表 (制御側で作ったものへの参照)。
    kernels: &'static Kernels,
}

/// 発音したところのテンポでの、1 tick の秒数。途中でテンポの変わらない曲と、曲に置かれていない音では `None`: いまのテンポ。
///
/// いまのテンポで代えないのは、テンポの変化をまたいで鳴っているあいだに同じ計画が届いても、音を変えないため。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Paced(Option<f64>);

impl Paced {
    pub(crate) const NOW: Self = Self(None);

    pub(crate) fn at(bpm: Bpm) -> Self {
        Self(Some(seconds_per_tick(bpm.get())))
    }
}

/// いつ発音したか: 何フレーム前か (次に書くフレームで発音するなら `None`) と、そこのテンポ。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Onset {
    pub(crate) age: Option<u64>,
    /// そのあいだに進んだ拍。いまのテンポがずっと続いていた (か、次に書くフレームで発音する) なら `None`。
    pub(crate) gone: Option<f64>,
    pub(crate) paced: Paced,
}

impl Onset {
    /// 次に書くフレームで、いまのテンポで。
    pub(crate) const NOW: Self = Self {
        age: None,
        gone: None,
        paced: Paced::NOW,
    };

    /// 次に書くフレームで、`paced` のテンポのところから。
    pub(crate) const fn at(paced: Paced) -> Self {
        Self { paced, ..Self::NOW }
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "1 拍の tick 数は 2^53 よりずっと小さい"
)]
fn seconds_per_tick(bpm: f64) -> f64 {
    60.0 / (bpm * TICKS_PER_BEAT as f64)
}

/// 音作りの済んだ音源。計画が、トラックごとに 1 つ持つ。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Source {
    Saw,
    Kick,
    Hat,
    Fm(fm::Patch),
    Wavetable(wavetable::Patch),
    Analog(analog::Patch),
    /// 音がまだなければ `None`: ノートは鳴らない (届いたあとのノートから鳴る)。
    Sampler(Option<Patch>),
    /// ドラム。音のあるパッドだけが、[`Pad`] の順 (ノート、同じノートなら弱いほうから) に並ぶ。
    Drums(Vec<Drum>),
    /// オーディオクリップの音。クリップが持つ ([`crate::plan::ClipPlan`])。音がまだなければ `None`: 届いたら、途中から鳴る。
    Reel(Option<Patch>),
}

/// 鳴らせるパッド 1 枚の、弾かれかた。鳴らないパッドは、ほかを止めない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Choke {
    note: u8,
    low: u8,
    high: u8,
    strike: PadStrike,
}

impl Choke {
    /// `note` を弾くと鳴るパッド。
    pub(crate) fn hit(chokes: &[Self], note: &PlannedNote) -> Option<PadStrike> {
        let hits =
            |own: &&Self| own.note == note.pitch && (own.low..=own.high).contains(&note.velocity);
        chokes.iter().find(hits).map(|own| own.strike)
    }
}

/// 鳴らせるパッド 1 枚。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drum {
    note: u8,
    low: u8,
    high: u8,
    patch: Patch,
}

/// `note` で鳴るパッド。強さの範囲は重ならないので、多くて 1 枚。二分探索なので、仕事はパッドの数にほとんどよらない。
fn hit<'a>(drums: &'a [Drum], note: &PlannedNote) -> Option<&'a Patch> {
    let struck = (note.pitch, note.velocity);
    let after = drums.partition_point(|drum| (drum.note, drum.low) <= struck);
    let drum = drums.get(after.checked_sub(1)?)?;
    (drum.note == note.pitch && note.velocity <= drum.high).then_some(&drum.patch)
}

/// 隣どうしのスライスを見つける: 終わりが、別のパッドの頭とちょうど同じで、鳴らし方も同じもの ([`Patch::leads_to`])。
fn look_onward(drums: &mut [Drum]) {
    for index in 0..drums.len() {
        let (before, rest) = drums.split_at_mut(index);
        if let Some((own, after)) = rest.split_first_mut() {
            let others = before.iter().chain(after.iter()).map(|drum| &drum.patch);
            own.patch.look_onward(others);
        }
    }
}

impl Source {
    /// ドラムのパッド `pad` の音作り。鳴らないパッド (ミュート、音がない) と、ドラムでない音源には、ない。
    pub(crate) fn pad(&self, pad: PadId) -> Option<&Patch> {
        let Self::Drums(drums) = self else {
            return None;
        };
        let patches = drums.iter().map(|drum| &drum.patch);
        patches
            .into_iter()
            .find(|patch| patch.pad().is_some_and(|own| own.is(pad)))
    }

    /// ドラムのパッド `pad` を鳴らすノート。
    pub(crate) fn pad_note(&self, pad: PadId) -> Option<u8> {
        let Self::Drums(drums) = self else {
            return None;
        };
        let own = |drum: &&Drum| drum.patch.pad().is_some_and(|own| own.is(pad));
        drums.iter().find(own).map(|drum| drum.note)
    }

    /// 弾くと、前の音を止めるもの: ドラムの、鳴らせるパッドすべて。ドラムでなければ、ない。
    pub(crate) fn chokes(&self) -> Vec<Choke> {
        let Self::Drums(drums) = self else {
            return Vec::new();
        };
        let choke = |drum: &Drum| {
            Some(Choke {
                note: drum.note,
                low: drum.low,
                high: drum.high,
                strike: drum.patch.pad()?,
            })
        };
        drums.iter().filter_map(choke).collect()
    }

    /// 弾いた音が、前の音を止めることがあるか。
    pub(crate) const fn has_chokes(&self) -> bool {
        matches!(self, Self::Drums(_))
    }

    /// 短いループの写しを借りる ([`Patch::prepare`])。
    pub(crate) fn prepare(&mut self, lender: &mut Lender) {
        match self {
            Self::Sampler(Some(patch)) => patch.prepare(lender),
            Self::Drums(drums) => (drums.iter_mut()).for_each(|drum| drum.patch.prepare(lender)),
            Self::Saw
            | Self::Kick
            | Self::Hat
            | Self::Fm(_)
            | Self::Wavetable(_)
            | Self::Analog(_)
            | Self::Sampler(None)
            | Self::Reel(_) => {}
        }
    }

    /// `track` の音源を、`rate` のエンジンのために用意する。
    pub(crate) fn of(
        project: &Project,
        track: &Track,
        samples: &Samples,
        rate: SampleRate,
    ) -> Self {
        match track.instrument() {
            Instrument::Saw => Self::Saw,
            Instrument::Kick => Self::Kick,
            Instrument::Hat => Self::Hat,
            Instrument::Fm => track
                .source()
                .and_then(|device| fm::Patch::of(&device.settings, rate))
                .map_or(Self::Sampler(None), Self::Fm),
            Instrument::Wavetable => {
                let asset = track.table().and_then(|id| project.asset(id.into()).ok());
                let own = asset.and_then(|asset| samples.table(&asset.source));
                let patch = track
                    .source()
                    .and_then(|device| wavetable::Patch::of(&device.settings, own, rate));
                patch.map_or(Self::Sampler(None), Self::Wavetable)
            }
            Instrument::Analog => track
                .source()
                .and_then(|device| analog::Patch::of(&device.settings, rate))
                .map_or(Self::Sampler(None), Self::Analog),
            Instrument::Drums => {
                // ミュートしたパッドと、音のない (まだ届いていない) パッドは、並べない: 弾いても、発音を使わない。
                let pads = track.pads.iter();
                let heard = pads.filter(|pad| !pad.settings.pad_mute.is_on());
                let drums = heard.filter_map(|pad| {
                    let asset = project.asset(pad.sample?.into()).ok()?;
                    let patch = {
                        let exit = exit_of(track, pad);
                        Patch::of_pad(pad, exit, samples.get(&asset.source), rate)?
                    };
                    let &Pad {
                        note, low, high, ..
                    } = pad;
                    Some(Drum {
                        note,
                        low,
                        high,
                        patch,
                    })
                });
                let mut drums: Vec<Drum> = drums.collect();
                look_onward(&mut drums);
                Self::Drums(drums)
            }
            Instrument::Sampler => {
                let asset = track.sample().and_then(|id| project.asset(id.into()).ok());
                let sample = asset.and_then(|asset| samples.get(&asset.source));
                let settings = track.source().map(|device| &device.settings);
                Self::Sampler(Patch::of(settings, sample, rate))
            }
        }
    }
}

fn frames(seconds: f64, sample_rate: f64) -> u32 {
    let frames = (seconds * sample_rate)
        .round()
        .clamp(0.0, f64::from(u32::MAX));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "すぐ上で 0 以上 u32::MAX 以下に寄せてある"
    )]
    let frames = frames as u32;
    frames
}

impl Tuning {
    /// 聞くために鳴らしたパッドを、押さえておくフレーム数 ([`crate::live`])。
    pub(crate) fn tap_frames(&self) -> u64 {
        u64::from(self.tap_frames.max(1))
    }

    #[must_use]
    pub(crate) fn new(rate: SampleRate) -> Self {
        let sample_rate = f64::from(rate.hz());
        let frame = 1.0 / sample_rate;
        Self {
            rate,
            sample_rate,
            increments: (0..=u8::MAX)
                .map(|pitch| pitch_to_hz(f64::from(pitch)) / sample_rate)
                .collect(),
            attack_frames: frames(ATTACK_SECONDS, sample_rate),
            release_frames: frames(RELEASE_SECONDS, sample_rate),
            tap_frames: frames(TAP_SECONDS, sample_rate),
            fade_frames: frames(super::STEAL_FADE_SECONDS, sample_rate).max(1),
            // 周波数 base * (1 + R * exp(-t / S)) を 1 フレームぶん積分したものが、位相の進み。
            kick_sweep: KICK_SWEEP_RATIO
                * KICK_SWEEP_SECONDS
                * sample_rate
                * -(-frame / KICK_SWEEP_SECONDS).exp_m1(),
            kick_sweep_decay: (-frame / KICK_SWEEP_SECONDS).exp(),
            kick_amp_decay: (-frame / KICK_DECAY_SECONDS).exp(),
            seconds_per_tick: 0.0,
            pace: 0.0,
            kernels: Kernels::shared(),
        }
    }

    /// テンポを `bpm` にする (ノートの長さを秒にするのに使う)。
    pub(crate) fn set_tempo(&mut self, bpm: f64) {
        self.seconds_per_tick = seconds_per_tick(bpm);
        self.pace = bpm / 60.0 / self.sample_rate;
    }

    /// 横取りした発音と、鳴らし方を変えた発音が、消えるまでのフレーム数。
    pub(super) const fn fade_frames(&self) -> u32 {
        self.fade_frames
    }

    pub(super) const fn kernels(&self) -> &'static Kernels {
        self.kernels
    }

    pub(crate) const fn pace(&self) -> f64 {
        self.pace
    }

    pub(super) const fn rate(&self) -> SampleRate {
        self.rate
    }

    fn increment(&self, pitch: u8) -> f64 {
        self.increments
            .get(usize::from(pitch))
            .copied()
            .unwrap_or(0.0)
    }

    /// ハットの音量が減る速さ (1 フレームの倍率)。ノートの長さ (発音したところのテンポで) の 1/4 を時定数にする。
    fn hat_decay(&self, note: &PlannedNote, paced: Paced) -> f64 {
        #[expect(
            clippy::cast_precision_loss,
            reason = "ノートの長さ (tick) は、ループの長さ以下。秒にする精度には十分"
        )]
        let seconds = (note.end - note.start) as f64 * paced.0.unwrap_or(self.seconds_per_tick);
        let decay = (seconds / 4.0).clamp(MIN_HAT_DECAY_SECONDS, MAX_HAT_DECAY_SECONDS);
        (-1.0 / (self.sample_rate * decay)).exp()
    }
}

/// 鍵を押しているあいだ開いている包絡。直線で立ち上がり、開いているあいだは 1、閉じると直線で 0 へ。
#[derive(Debug, Clone, Copy)]
struct Gate {
    level: f64,
    /// 1 フレームで進む量。
    step: f64,
    /// いまの傾きで進む残りのフレーム数。0 なら、着いている (開いていれば 1、閉じていれば 0)。
    left: u32,
    closed: bool,
}

impl Gate {
    /// `attack` フレームかけて、0 から 1 へ。0 フレームなら、最初から 1。
    fn open(attack: u32) -> Self {
        if attack == 0 {
            return Self {
                level: 1.0,
                step: 0.0,
                left: 0,
                closed: false,
            };
        }
        Self {
            level: 0.0,
            step: 1.0 / f64::from(attack),
            left: attack,
            closed: false,
        }
    }

    /// [`open`](Self::open) してから `age` フレーム進んだもの (式で求める)。
    fn opened(attack: u32, age: u64) -> Self {
        let mut gate = Self::open(attack);
        match u32::try_from(age) {
            Ok(age) if age < attack => {
                gate.level = f64::from(age) * gate.step;
                gate.left = attack - age;
            }
            Ok(_) | Err(_) => {
                gate.level = 1.0;
                gate.left = 0;
            }
        }
        gate
    }

    /// いまの値から、`release` フレームかけて 0 へ。もう閉じていれば、何も変えない。
    fn close(&mut self, release: u32) {
        if self.closed {
            return;
        }
        self.closed = true;
        if release == 0 || self.level <= 0.0 {
            self.level = 0.0;
            self.left = 0;
        } else {
            self.step = -self.level / f64::from(release);
            self.left = release;
        }
    }

    /// 閉じて、0 に着いたか。
    const fn done(&self) -> bool {
        self.closed && self.left == 0
    }

    /// いまの値を返してから 1 フレーム進む。着いたフレームでは、ちょうど 1 か 0 になる (足し込んだ誤差を残さない)。
    fn tick(&mut self) -> f64 {
        let out = self.level;
        if self.left > 0 {
            self.left -= 1;
            self.level = if self.left > 0 {
                out + self.step
            } else if self.closed {
                0.0
            } else {
                1.0
            };
        }
        out
    }
}

/// ノコギリ波。段差を `PolyBLEP` でならして、折り返し雑音 (エイリアシング) を抑える。
#[derive(Debug, Clone, Copy)]
pub(super) struct Saw {
    oscillator: Oscillator,
    increment: f64,
    gate: Gate,
    amp: f64,
}

impl Saw {
    fn tick(&mut self) -> f64 {
        self.oscillator.tick(Waveform::Saw, self.increment, 0.5) * self.gate.tick() * self.amp
    }

    const fn done(&self) -> bool {
        self.gate.done()
    }
}

/// キック。高いところから基音 (ノートの高さ) まで一気に落ちるサイン波。
#[derive(Debug, Clone, Copy)]
pub(super) struct Kick {
    /// 位相 (周期)。
    phase: f64,
    /// 基音ぶんの、1 フレームの位相の進み。
    increment: f64,
    /// 音程の上乗せぶんの、次の 1 フレームの位相の進み。毎フレーム `sweep_decay` 倍に減る。
    sweep: f64,
    sweep_decay: f64,
    /// 音量の包絡。毎フレーム `decay` 倍に減る。
    level: f64,
    decay: f64,
    gate: Gate,
    amp: f64,
}

impl Kick {
    fn tick(&mut self) -> f64 {
        let out = (TAU * self.phase).sin() * self.level * self.gate.tick() * self.amp;
        self.phase = (self.phase + self.increment + self.sweep).fract();
        self.sweep *= self.sweep_decay;
        self.level *= self.decay;
        out
    }

    fn done(&self) -> bool {
        self.gate.done() || self.level < SILENCE
    }
}

/// ハイハット。倍音関係にない矩形波 6 本 (金属音) と高域の雑音を混ぜる。
///
/// 矩形波の位相は整数 (1 周が 2^64) で持つ: `n` フレームめの位相は `n × 進み` を 2^64 で割った余りちょうどで、
/// 符号は「位相が半周より小さいか」という整数の比較で決まる (丸めの向きに依らない)。段差はならさない (折り返し雑音も音色のうち)。
#[derive(Debug, Clone, Copy)]
pub(super) struct Hat {
    phases: [u64; 6],
    increments: [u64; 6],
    noise: WhiteNoise,
    /// 1 つ前のフレームの白色雑音。
    previous: f64,
    /// 音量の包絡。毎フレーム `decay` 倍に減る。
    level: f64,
    decay: f64,
    /// 発音したところのテンポ。ループを折り返すと、曲の位置からは引けなくなる。
    paced: Paced,
    gate: Gate,
    amp: f64,
}

impl Hat {
    fn tick(&mut self) -> f64 {
        let mut metal = 0.0;
        for (phase, increment) in self.phases.iter_mut().zip(&self.increments) {
            metal += if *phase < HALF_TURN { 1.0 } else { -1.0 };
            *phase = phase.wrapping_add(*increment);
        }
        // 隣り合うサンプルの差を取ると低域が消える。
        let white = self.noise.tick();
        let hiss = (white - self.previous) * 0.5;
        self.previous = white;
        let out = (metal / 6.0 * 0.5 + hiss * 0.5) * self.level * self.gate.tick() * self.amp;
        self.level *= self.decay;
        out
    }

    fn done(&self) -> bool {
        self.gate.done() || self.level < SILENCE
    }

    /// 雑音の種。ノートの ID だけで決まる。
    fn seed(note: &PlannedNote) -> u64 {
        note.id.get().wrapping_mul(SEED_STEP)
    }

    /// 高さを、1 フレームで進む位相が `increment` のノートに合わせる。
    fn tune(&mut self, increment: f64, tuning: &Tuning) {
        // ノート 60 の周波数に対する比 (2^((pitch - 60) / 12))。
        let scale = increment / tuning.increment(60);
        for (increment, partial) in self.increments.iter_mut().zip(HAT_PARTIALS) {
            let turns = (partial * scale / tuning.sample_rate).fract();
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "0 以上 1 未満の周回数に 2^64 を掛けた値。2^64 ちょうどに丸まったら、いちばん大きい値に寄せる"
            )]
            let fixed = (turns * TURN) as u64;
            *increment = fixed;
        }
    }
}

/// 発音 1 つ。
#[derive(Debug, Clone)]
pub(super) enum Voice {
    Saw(Saw),
    Kick(Kick),
    Hat(Hat),
    Fm(Fm),
    Wavetable(Wave),
    Analog(Analog),
    Sampler(Sampler),
    /// トラックに 1 つの、オーディオクリップの発音。ほかの発音よりずっと大きいので、置き場には指すものだけを置く。中身を確保するのも
    /// 解放するのも、プールと一緒 (`Pool::reel`)。
    Reel(Box<Reel>),
}

/// 発音の大きさを見張る: 1 トラックに [`super::VOICES_PER_TRACK`] 個あり、鳴り始めと横取りのたびに書く。知らないうちに大きくなって、
/// 短いノートの続く曲が 4 倍重くなったことがある (#423)。増やすなら、`scripts/bench-compare.sh` の `short_notes_crossing` で確かめる。
const _: () = assert!(size_of::<Voice>() <= 368, "発音の置き場が大きくなりました");

/// 発音が足す先: モノラルの音源の和と、ステレオの音源 (サンプラー) の和。同じ長さ。
pub(crate) struct Bus<'a> {
    pub(crate) mono: &'a mut [f64],
    pub(crate) stereo: &'a mut [Frame],
    /// `stereo` に足したか。
    pub(crate) sampled: bool,
    /// 名指ししたチェーンに向かう音の置き場と、`stereo` の頭が、その何フレームめか。
    sides: (&'a mut Sides, usize),
    /// トラックの音源の値が動いていれば、そのフレームごとの値 (`mono` と同じ長さ)。
    pub(super) moves: Option<Moves<'a>>,
    /// ノートの頭から始まる LFO。動く値のない音源では `None`。
    pub(crate) tide: Option<Tide<'a>>,
    /// 鳴らしている曲の配置のフェード。
    pub(crate) fade: Option<Fading<'a>>,
    /// 少しずつ読む音の、借りている塊。
    pub(crate) larder: Option<&'a Larder>,
}

impl<'a> Bus<'a> {
    pub(crate) const fn new(
        mono: &'a mut [f64],
        stereo: &'a mut [Frame],
        sides: (&'a mut Sides, usize),
        (moves, tide): Heard<'a>,
    ) -> Self {
        Self {
            mono,
            stereo,
            sampled: false,
            sides,
            moves,
            tide,
            fade: None,
            larder: None,
        }
    }

    /// `sampler` が足すところ。
    fn of(&mut self, sampler: &Sampler) -> &mut [Frame] {
        self.sampled = true;
        let (sides, from) = &mut self.sides;
        let side = sampler
            .exit()
            .and_then(|exit| sides.bus(exit, *from, self.stereo.len()));
        side.unwrap_or(self.stereo)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.mono.is_empty()
    }
}

/// 1 フレームずつ進む発音。
trait Ticking {
    fn tick(&mut self) -> f64;
    fn done(&self) -> bool;
}

macro_rules! ticking {
    ($($name:ident),*) => {$(
        impl Ticking for $name {
            fn tick(&mut self) -> f64 {
                Self::tick(self)
            }
            fn done(&self) -> bool {
                Self::done(self)
            }
        }
    )*};
}

ticking!(Saw, Kick, Hat);

/// `voice` の次の `out.len()` フレームを `out` に足す。鳴り終わったら、そこでやめる。足したフレーム数を返す。
fn add(voice: &mut impl Ticking, out: &mut [f64]) -> usize {
    for (count, sample) in out.iter_mut().enumerate() {
        if voice.done() {
            return count;
        }
        *sample += voice.tick();
    }
    out.len()
}

/// [`add`] と同じだが、`fade` の倍率を掛ける。消えきったら、そこでやめる。
fn add_fading(voice: &mut impl Ticking, fade: &mut Fade, out: &mut [f64]) -> usize {
    for (count, sample) in out.iter_mut().enumerate() {
        if voice.done() {
            fade.finish();
        }
        let Some(gain) = fade.tick() else {
            return count;
        };
        *sample += voice.tick() * gain;
    }
    out.len()
}

/// 横取りされた発音を、直線で 0 まで消す倍率。
#[derive(Debug, Clone, Copy)]
pub(super) struct Fade {
    gain: f64,
    step: f64,
    /// 残りのフレーム数。0 なら、消えきっている。
    left: u32,
}

impl Fade {
    /// 1 から、`frames` フレームかけて 0 へ。
    pub(super) fn over(frames: u32) -> Self {
        Self {
            gain: 1.0,
            step: 1.0 / f64::from(frames.max(1)),
            left: frames.max(1),
        }
    }

    pub(super) const fn is_over(&self) -> bool {
        self.left == 0
    }

    /// もう消えきったものとする (発音のほうが先に終わった)。
    pub(super) const fn finish(&mut self) {
        self.left = 0;
    }

    /// いまの倍率を返してから 1 フレーム進む。消えきっていれば `None`。
    #[inline]
    pub(super) fn tick(&mut self) -> Option<f64> {
        let gain = self.gain;
        self.left = self.left.checked_sub(1)?;
        self.gain -= self.step;
        Some(gain)
    }
}

impl Voice {
    /// `note` を `source` で鳴らし始める。鳴らすものがなければ (サンプルがまだない) `None`。
    #[expect(
        clippy::inline_always,
        reason = "発音は大きいので、作ったものを置き場まで値で渡すと、そのたびに丸ごと写す (短いノートの洪水で、手間の 2 割)"
    )]
    #[inline(always)]
    pub(super) fn start(
        source: &Source,
        note: &PlannedNote,
        tuning: &Tuning,
        paced: Paced,
    ) -> Option<Self> {
        let velocity = f64::from(note.velocity) / 127.0;
        let increment = tuning.increment(note.pitch);
        Some(match source {
            Source::Saw => Self::Saw(Saw {
                oscillator: Oscillator::new(),
                increment,
                gate: Gate::open(tuning.attack_frames),
                amp: velocity * SAW_AMP,
            }),
            Source::Kick => Self::Kick(Kick {
                phase: 0.0,
                increment,
                sweep: increment * tuning.kick_sweep,
                sweep_decay: tuning.kick_sweep_decay,
                level: 1.0,
                decay: tuning.kick_amp_decay,
                gate: Gate::open(0),
                amp: velocity * KICK_AMP,
            }),
            Source::Hat => {
                // 種は、ノートの ID だけで決まる: 同じノートは、どの回でも同じ音で (再生位置によらない)、
                // ほかのノートを足しても消しても変わらない。
                let mut noise = WhiteNoise::new(Hat::seed(note));
                let previous = noise.tick();
                let mut hat = Hat {
                    phases: [0; 6],
                    increments: [0; 6],
                    noise,
                    previous,
                    level: 1.0,
                    decay: tuning.hat_decay(note, paced),
                    paced,
                    gate: Gate::open(0),
                    amp: velocity * HAT_AMP,
                };
                hat.tune(increment, tuning);
                Self::Hat(hat)
            }
            Source::Fm(patch) => Self::Fm(Fm::at(patch, increment, velocity, 0)),
            Source::Wavetable(patch) => Self::Wavetable(Wave::at(patch, increment, velocity, 0)),
            Source::Analog(patch) => {
                Self::Analog(Analog::at(patch, (increment, Hat::seed(note)), velocity, 0))
            }
            Source::Sampler(patch) => Self::sampler(patch.as_ref(), note, tuning, 0)?,
            Source::Drums(drums) => Self::sampler(hit(drums, note), note, tuning, 0)?,
            // オーディオクリップの発音は、作らずに、プールが持っているものを使い回す (`Pool::enter`)。
            Source::Reel(_) => return None,
        })
    }

    /// ドラムのパッド `patch` を、`note` の強さで鳴らし始める。
    pub(super) fn tapped(patch: &Patch, note: &PlannedNote, tuning: &Tuning) -> Option<Self> {
        Self::sampler(Some(patch), note, tuning, 0)
    }

    fn sampler(
        patch: Option<&Patch>,
        note: &PlannedNote,
        tuning: &Tuning,
        age: u64,
    ) -> Option<Self> {
        let velocity = f64::from(note.velocity) / 127.0;
        Sampler::at(patch?, tuning.kernels, note.pitch, velocity, age).map(Self::Sampler)
    }

    /// `note` を、発音から `age` フレームたったところから鳴らし始める (途中から鳴らす)。状態は、発音からの経過の式で
    /// 求める (1 フレームずつ進めない): [`start`](Self::start) してから `age` フレーム書いたあとと、丸めの違いを除いて同じ。
    /// もう鳴り終わっている (kick と hat が減りきった) なら `None`。
    ///
    /// - saw: 位相は `age × 進み` の小数部分、立ち上がりは `age` フレームめの値。
    /// - kick: 位相は音程の落ち方を `age` フレームぶん積分した式、音程の上乗せと音量は指数の式。
    /// - hat: 矩形波の位相は整数の掛け算 (ちょうど同じ値)、雑音は `age` 個めから (ちょうど同じ列)、音量は指数の式。
    /// - FM とウェーブテーブル: 位相は saw と同じ式 (変調は、位相に足すだけ)、音量と、深さや表の位置は包絡の式。
    /// - アナログ: 位相と包絡は FM と同じ式、雑音は hat と同じ。フィルターは、前の音を覚えていない状態から始まる
    ///   (式では求まらない。チェーンのフィルターと同じ)。
    /// - サンプラー: 読む位置は整数の掛け算 (ちょうど同じ位置)、音量は指数の式。
    pub(super) fn resume(
        source: &Source,
        note: &PlannedNote,
        tuning: &Tuning,
        (age, paced): (u64, Paced),
    ) -> Option<Self> {
        match source {
            Source::Sampler(patch) => return Self::sampler(patch.as_ref(), note, tuning, age),
            Source::Drums(drums) => return Self::sampler(hit(drums, note), note, tuning, age),
            Source::Fm(patch) => {
                let velocity = f64::from(note.velocity) / 127.0;
                let voice = Fm::at(patch, tuning.increment(note.pitch), velocity, age);
                return (!voice.is_done()).then_some(Self::Fm(voice));
            }
            Source::Wavetable(patch) => {
                let velocity = f64::from(note.velocity) / 127.0;
                let voice = Wave::at(patch, tuning.increment(note.pitch), velocity, age);
                return (!voice.is_done()).then_some(Self::Wavetable(voice));
            }
            Source::Analog(patch) => {
                let velocity = f64::from(note.velocity) / 127.0;
                let own = (tuning.increment(note.pitch), Hat::seed(note));
                let voice = Analog::at(patch, own, velocity, age);
                return (!voice.is_done()).then_some(Self::Analog(voice));
            }
            Source::Saw | Source::Kick | Source::Hat | Source::Reel(_) => {}
        }
        let mut voice = Self::start(source, note, tuning, paced)?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "経過フレーム数は、2^53 (48 kHz で 5900 年) よりずっと小さい"
        )]
        let frames = age as f64;
        match &mut voice {
            Self::Saw(saw) => {
                saw.oscillator.set_phase(frames * saw.increment);
                saw.gate = Gate::opened(tuning.attack_frames, age);
            }
            Self::Kick(kick) => {
                let seconds = frames / tuning.sample_rate;
                let swept = (-seconds / KICK_SWEEP_SECONDS).exp();
                // 1 フレームめからの上乗せの和: sweep × (1 - d^age) / (1 - d)。
                let sweep =
                    KICK_SWEEP_RATIO * KICK_SWEEP_SECONDS * tuning.sample_rate * (1.0 - swept);
                kick.phase = (kick.increment * (frames + sweep)).fract();
                kick.sweep *= swept;
                kick.level = (-seconds / KICK_DECAY_SECONDS).exp();
            }
            Self::Hat(hat) => {
                for (phase, increment) in hat.phases.iter_mut().zip(&hat.increments) {
                    *phase = increment.wrapping_mul(age);
                }
                hat.noise = WhiteNoise::at(Hat::seed(note), age);
                hat.previous = hat.noise.tick();
                hat.level = (hat.decay.ln() * frames).exp();
            }
            Self::Fm(_)
            | Self::Wavetable(_)
            | Self::Analog(_)
            | Self::Sampler(_)
            | Self::Reel(_) => {}
        }
        (!voice.done()).then_some(voice)
    }

    /// 鳴っている途中で、ノートの高さや長さか、テンポが変わった。`paced` は、発音したところのテンポが変わったなら、それ。位相と音量は途切れない (進み方だけが変わる)。
    /// 強さは、発音したときのまま。
    pub(super) fn retune(&mut self, note: &PlannedNote, tuning: &Tuning, paced: Option<Paced>) {
        self.bend(note.pitch, 1.0, tuning);
        if let Self::Hat(hat) = self {
            hat.paced = paced.unwrap_or(hat.paced);
            hat.decay = tuning.hat_decay(note, hat.paced);
        }
    }

    /// 鳴っている途中で、高さをノート番号 `pitch` の周波数の `ratio` 倍にする。位相と音量は途切れない。
    pub(super) fn bend(&mut self, pitch: u8, ratio: f64, tuning: &Tuning) {
        let increment = tuning.increment(pitch) * ratio;
        match self {
            Self::Saw(saw) => saw.increment = increment,
            Self::Kick(kick) => {
                if kick.increment > 0.0 {
                    kick.sweep *= increment / kick.increment;
                }
                kick.increment = increment;
            }
            Self::Hat(hat) => hat.tune(increment, tuning),
            Self::Fm(fm) => fm.tune(increment),
            Self::Wavetable(wave) => wave.tune(increment),
            Self::Analog(analog) => analog.tune(increment),
            Self::Sampler(sampler) => sampler.retune(pitch, ratio),
            // 高さは、ノートではなくクリップが決める ([`Reel::recut`])。
            Self::Reel(_) => {}
        }
    }

    /// 鍵を離す。いまの音量から [`RELEASE_SECONDS`] かけて消える。サンプラーは、設定のリリースの長さで消える
    /// (ワンショットは、離しても鳴り続ける)。
    pub(super) fn release(&mut self, tuning: &Tuning) {
        let gate = match self {
            Self::Saw(saw) => &mut saw.gate,
            Self::Kick(kick) => &mut kick.gate,
            Self::Hat(hat) => &mut hat.gate,
            Self::Fm(fm) => return fm.release(),
            Self::Wavetable(wave) => return wave.release(),
            Self::Analog(analog) => return analog.release(),
            Self::Sampler(sampler) => return sampler.release(),
            Self::Reel(reel) => return reel.release(),
        };
        gate.close(tuning.release_frames);
    }

    /// 止める (クリップを止めた・替えた、再生位置を移した)。離しても鳴り続けるワンショットも、ここで消える。
    /// もう離してあるほかの発音には、何もしない。
    pub(super) fn stop(&mut self, tuning: &Tuning) {
        match self {
            Self::Saw(_)
            | Self::Kick(_)
            | Self::Hat(_)
            | Self::Fm(_)
            | Self::Wavetable(_)
            | Self::Analog(_)
            | Self::Reel(_) => {
                self.release(tuning);
            }
            Self::Sampler(sampler) => sampler.stop(),
        }
    }

    /// ドラムのパッドの音なら、どのパッドか。
    pub(super) const fn pad(&self) -> Option<PadStrike> {
        match self {
            Self::Sampler(sampler) => sampler.pad(),
            Self::Saw(_)
            | Self::Kick(_)
            | Self::Hat(_)
            | Self::Fm(_)
            | Self::Wavetable(_)
            | Self::Analog(_)
            | Self::Reel(_) => None,
        }
    }

    /// 同じパッドか、同じ組のパッドが鳴ったので、[`RELEASE_SECONDS`] 以内に消える。
    pub(super) fn hush(&mut self, tuning: &Tuning) {
        if let Self::Sampler(sampler) = self {
            sampler.hush(tuning.release_frames);
        }
    }

    /// 音の途中から始まるパッドか。頭から始まるものは、どの音の続きでもない。
    pub(super) fn starts_inside(&self) -> bool {
        matches!(self, Self::Sampler(sampler) if sampler.starts_inside())
    }

    /// これから鳴り始めるこの音が、鳴っている `before` の続きなら、引き継ぐ ([`Sampler::follow`])。引き継いだかを返す。
    pub(super) fn follow(&mut self, before: &Self) -> bool {
        match (self, before) {
            (Self::Sampler(own), Self::Sampler(before)) => own.follow(before),
            _ => false,
        }
    }

    /// 横に並べて鳴らす発音なら、それ ([`analog::choir`])。
    pub(super) const fn analog(&mut self) -> Option<&mut Analog> {
        match self {
            Self::Analog(own) => Some(own),
            _ => None,
        }
    }

    pub(super) const fn is_analog(&self) -> bool {
        matches!(self, Self::Analog(_))
    }

    /// 鳴り終わったか。
    pub(super) fn done(&self) -> bool {
        match self {
            Self::Saw(saw) => saw.done(),
            Self::Kick(kick) => kick.done(),
            Self::Hat(hat) => hat.done(),
            Self::Fm(fm) => fm.is_done(),
            Self::Wavetable(wave) => wave.is_done(),
            Self::Analog(analog) => analog.is_done(),
            Self::Sampler(sampler) => sampler.done(),
            Self::Reel(reel) => reel.done(),
        }
    }

    /// もう 1 フレームでも鳴らしたか。新しい発音なら、まだ。オーディオクリップの発音は、替わっても、前の音から続く。
    pub(super) const fn has_begun(&self) -> bool {
        match self {
            Self::Saw(_)
            | Self::Kick(_)
            | Self::Hat(_)
            | Self::Fm(_)
            | Self::Wavetable(_)
            | Self::Analog(_)
            | Self::Sampler(_) => false,
            Self::Reel(reel) => reel.has_begun(),
        }
    }

    /// 自分のほかに計算している、消えていく音の数 (オーディオクリップの交代の途中だけ)。
    pub(super) fn fading(&self) -> u64 {
        match self {
            Self::Saw(_)
            | Self::Kick(_)
            | Self::Hat(_)
            | Self::Fm(_)
            | Self::Wavetable(_)
            | Self::Analog(_)
            | Self::Sampler(_) => 0,
            Self::Reel(reel) => reel.fading(),
        }
    }

    /// `out` の長さだけのフレームを足す。`sweep` は、この発音だけの揺れ。足したフレーム数 (鳴り終わるまで) を返す。
    pub(super) fn render(&mut self, out: &mut Bus<'_>, sweep: Option<Sweep<'_>>) -> usize {
        let waving = out.moves.and_then(Moves::wavetable);
        match self {
            Self::Saw(saw) => add(saw, out.mono),
            Self::Kick(kick) => add(kick, out.mono),
            Self::Hat(hat) => add(hat, out.mono),
            Self::Fm(fm) => fm.render(None, (out.moves.and_then(Moves::fm), sweep), out.mono),
            Self::Wavetable(wave) => wave.render(None, (waving, sweep), out.mono),
            // 並べて鳴らす ([`Pool::render`])。
            Self::Analog(_) => 0,
            Self::Sampler(sampler) => {
                let out = out.of(sampler);
                sampler.render(None, out)
            }
            Self::Reel(reel) => {
                out.sampled = true;
                reel.render(out.stereo, out.fade, out.larder)
            }
        }
    }

    /// [`render`](Self::render) と同じだが、`fade` で消しながら足す。
    pub(super) fn render_fading(
        &mut self,
        (fade, sweep): (&mut Fade, Option<Sweep<'_>>),
        out: &mut Bus<'_>,
    ) -> usize {
        let waving = out.moves.and_then(Moves::wavetable);
        match self {
            Self::Saw(saw) => add_fading(saw, fade, out.mono),
            Self::Kick(kick) => add_fading(kick, fade, out.mono),
            Self::Hat(hat) => add_fading(hat, fade, out.mono),
            Self::Fm(fm) => fm.render(Some(fade), (out.moves.and_then(Moves::fm), sweep), out.mono),
            Self::Wavetable(wave) => wave.render(Some(fade), (waving, sweep), out.mono),
            Self::Analog(_) => 0,
            Self::Sampler(sampler) => {
                let out = out.of(sampler);
                sampler.render(Some(fade), out)
            }
            // オーディオクリップの発音はトラックに 1 つで、横取りされない。交代は、自分の中で混ぜる。
            Self::Reel(_) => {
                fade.finish();
                0
            }
        }
    }
}
