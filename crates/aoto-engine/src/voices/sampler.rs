//! サンプラーの発音 1 つぶん: 読み込んだ音 ([`Sample`]) を、ノートの高さに合わせた速さで読む。
//!
//! # 位置
//!
//! 位置は、鳴らす区間の頭からのフレーム数を、整数 (1 フレーム = 2^32) で持つ。1 フレームに進む量も整数なので、`n` フレームめの
//! 位置は `n × 進み` ちょうどで、途中から鳴らしても ([`Sampler::resume`])、頭から鳴らし続けたのと同じところを読む。
//! 位置は、鳴らす区間の終わりを越えない (読み終わったら、そこに止まる)。いちばん長いファイルでも、位置と、位置どうしの差は、
//! 符号つきの 64 bit に収まる ([`ONE`] の下の検査)。いくら速く、いくら長く鳴らしても、あふれない。
//! 逆再生は、同じ位置を、区間の終わりから数える。オーディオクリップ ([`super::reel`]) は、区間の途中 ([`Patch::skip`]) から始められる。
//!
//! # つなぎめ
//!
//! - **始まり**: 鳴らす区間が、ファイルの頭から始まるなら、そのまま (録音されたアタックを削らない)。途中から (逆再生なら終わりから)
//!   始まるなら、[`EDGE_SECONDS`] かけて立ち上げる。
//! - **終わり**: いつも、[`EDGE_SECONDS`] かけて消す。
//! - **ループ**: [`Seam`]。
//!
//! 鳴るのは、選んだ区間の中だけ。つなぎに使う音も、端の近くの補間が読むタップも、区間の外は無音として読む ([`Patch::line_up`])。

use aoto_core::{
    AudioClip, DeviceSettings, FrameSpan, Pad, PadId, RackChainId, SampleMode, SampleRate,
    SamplerSettings, MAX_ASSET_FRAMES,
};
use aoto_pcm::{Sample, PAD_FRAMES};

use super::kernel::{Kernel, Kernels};
use super::map::Map;
use super::source::{Fade, RELEASE_SECONDS};
use crate::chain::Frame;
use crate::strip::balance;

/// どのパッドの音か。同じパッドか、同じチョークの組のパッドが鳴ると、止まる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PadStrike {
    pad: PadId,
    /// チョークの組 (1 から)。0 なら、どの組にも入らない。
    group: u8,
}

impl PadStrike {
    fn of(pad: &Pad) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "パラメータの表が、0 から 8 までの整数に限っている"
        )]
        let group = pad.settings.pad_choke as u8;
        Self { pad: pad.id, group }
    }

    /// この音が、前の音 `earlier` を止めるか。
    pub(super) fn cuts(self, earlier: Self) -> bool {
        self.pad == earlier.pad || (self.group > 0 && self.group == earlier.group)
    }

    pub(super) fn is(self, pad: PadId) -> bool {
        self.pad == pad
    }

    /// 止めあうもののまとまり: 組か、組がなければ、そのパッドだけ。
    pub(crate) fn circle(self) -> (u8, Option<PadId>) {
        (self.group, (self.group == 0).then_some(self.pad))
    }
}

/// 音の途中から鳴らし始めるときと、鳴らす区間の終わりで、音量を動かす時間 (秒)。区間が短ければ、その 1/4 まで。
pub const EDGE_SECONDS: f64 = 0.001;
/// つなぎに使う音が区間の中にないとき、これより長いループ (秒) は、折り返しの前後で音量を 0 まで動かす。短いもの (波形 1 周のループなど) は、
/// そのままつなぐ。
pub const LONG_LOOP_SECONDS: f64 = 0.05;

/// ドラムのパッドを、どのノートで弾いても読む高さ (ノート番号)。`smp_root` の既定値と同じなので、足したままのパッドは、もとの速さで鳴る。
const PAD_KEY: u8 = 60;
/// 減り方の曲がり具合。指数で -60 dB まで落ちる形を、終わりでちょうど目標に着くように伸ばす。
const CURVE_END: f64 = 0.001;
/// 位置の 1 フレーム。
pub(super) const ONE: u64 = 1 << 32;

const _: () = assert!(
    MAX_ASSET_FRAMES <= (i64::MAX as u64) / ONE / 2,
    "いちばん長いファイルの位置の差が、64 bit に収まりません。位置の持ち方を変えてください"
);

/// ループの折り返しのつなぎ方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Seam {
    /// 折り返す手前のこの長さ (位置の単位) で、ループの頭の手前の音へ、直線で移る。折り返したところで、ちょうど続く。
    Cross(u64),
    /// ループの終わりの次が、頭のフレーム: 補間も、折り返して読む (波形 1 周のループが、途切れずに回る)。
    Exact,
    /// 折り返す手前のこの長さ (位置の単位) で消し、折り返したあとの同じ長さで立ち上げる (つなぎに使う音が、区間の中にない)。
    /// 周の長さは変わらない。
    Dip,
}

/// 鳴らす区間の終わりの消し方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Close {
    /// 区間の中で消す。
    Inside,
    /// 区間の終わりのフレームから、同じ鳴らし方の別のパッドが始まる ([`Patch::leads_to`])。区間の**あと**の音で消す。
    After,
}

/// ループの区間 (鳴らす区間の頭からの位置)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cycle {
    pub(super) start: u64,
    pub(super) end: u64,
    pub(super) seam: Seam,
}

/// サンプラーの音作り 1 組: 音と、このレートのエンジンのために求めた値。計画が持ち、発音は、鳴り始めたときの写しを使う
/// (鳴っている途中で設定を変えても、鳴っている音は変わらない。次のノートから効く)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Patch {
    sample: Sample,
    /// 鳴らす区間の頭 (逆再生なら、最後) のファイルのフレームと、長さ (位置の単位)。
    origin: i64,
    pub(super) length: u64,
    /// 鳴り始める位置。サンプラーでは、いつも 0 (区間の頭)。
    pub(super) skip: u64,
    reverse: bool,
    one_shot: bool,
    /// 始まりの立ち上がりが、ループを折り返しても続くか。オーディオクリップだけ (サンプラーは、折り返したところで開ききる)。
    long_rise: bool,
    pub(super) cycle: Option<Cycle>,
    /// ノート番号 0 の、1 フレームに進むフレーム数。
    pub(super) speed: f64,
    /// 立ち上げる始まりと、消す終わり (エンジンのフレーム)。立ち上げないなら 0。
    pub(super) head: f64,
    pub(super) tail: f64,
    /// 選んだフェード (エンジンのフレーム)。サンプラーでは、いつも 0。
    pub(super) fade_in: f64,
    pub(super) fade_out: f64,
    attack: u32,
    decay: u32,
    pub(super) release: u32,
    sustain: f64,
    pub(super) gain: f64,
    /// 左右の音量 (パン)。ドラムのパッドだけ (ほかは、いつも 1)。
    sides: Frame,
    /// どのノートも、このノート番号として読むか。ドラムのパッドだけ: ノートはパッドを選ぶだけで、音の高さは変えない。
    key: Option<u8>,
    /// ドラムのパッドの音なら、どのパッドか。
    strike: Option<PadStrike>,
    /// 名指ししたチェーン。ドラムのパッドだけ。鳴り終わるまで、ここへ足す。
    exit: Option<RackChainId>,
    close: Close,
    /// 音を伸び縮みさせるなら、その写し。オーディオクリップだけ。
    pub(super) map: Option<Map>,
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

    fn seam(self) -> Seam {
        match self {
            Self::Cross(fade) => Seam::Cross(fade * ONE),
            Self::Exact => Seam::Exact,
            Self::Dip => Seam::Dip,
        }
    }
}

/// `gain_db` の倍率。
fn gain_of(gain_db: f32) -> f64 {
    (f64::from(gain_db) / 20.0 * std::f64::consts::LOG2_10).exp2()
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

    /// ドラムのパッドから作る。音がまだなければ `None`。
    pub(super) fn of_pad(
        pad: &Pad,
        exit: Option<RackChainId>,
        sample: Option<&Sample>,
        rate: SampleRate,
    ) -> Option<Self> {
        Some(Self {
            sides: balance(f64::from(pad.settings.pad_pan)),
            key: Some(PAD_KEY),
            strike: Some(PadStrike::of(pad)),
            exit,
            ..Self::new(&pad.sampler, sample?, rate)?
        })
    }

    /// 終わりのフレームのすぐ次から、`next` が、同じ音を同じ鳴らし方で始めるか (スライスの隣どうし)。どの音量も 1 のままで、
    /// 終わりまで鳴りきるもの (ワンショット、アタックもディケイもなし、順再生) だけ。違うのは、区間とパッドだけ。
    fn leads_to(&self, next: &Self) -> bool {
        let steady = self.one_shot
            && !self.reverse
            && self.attack == 0
            && (self.decay == 0 || self.sustain >= 1.0)
            && self.sustain > 0.0;
        let group = |patch: &Self| patch.strike.map(|strike| strike.group);
        steady
            && self.origin + (self.length >> 32).cast_signed() == next.origin
            && self.sample == next.sample
            && group(self) == group(next)
            && self.exit == next.exit
            && [self.one_shot, self.reverse] == [next.one_shot, next.reverse]
            && [self.attack, self.decay, self.release] == [next.attack, next.decay, next.release]
            && [self.speed, self.sustain, self.gain].map(f64::to_bits)
                == [next.speed, next.sustain, next.gain].map(f64::to_bits)
            && self.sides.map(f64::to_bits) == next.sides.map(f64::to_bits)
    }

    /// `next` へ続くパッドなら、そう覚える。計画を作るときに 1 度だけ。
    pub(super) fn look_onward<'a>(&mut self, mut others: impl Iterator<Item = &'a Self>) {
        if others.any(|next| self.leads_to(next)) {
            self.close = Close::After;
        }
    }

    fn is_onward(&self) -> bool {
        self.close == Close::After
    }

    /// 読み終わる位置。隣へ続くパッドは、区間のあとの [`EDGE_SECONDS`] ぶんまで。
    fn last(&self, fall: u64) -> u64 {
        if self.is_onward() {
            self.length.saturating_add(fall)
        } else {
            self.length
        }
    }

    /// ノート番号 `key` を弾いたときの、読む速さ。
    fn speed_at(&self, key: u8) -> f64 {
        self.speed * (f64::from(self.key.unwrap_or(key)) / 12.0).exp2()
    }

    /// `settings` と `sample` から、`rate` のエンジンのための 1 組を作る。鳴らす区間が空なら `None`。
    fn new(settings: &SamplerSettings, sample: &Sample, rate: SampleRate) -> Option<Self> {
        let Regions {
            start,
            end,
            repeated,
        } = Regions::of(settings, sample.frames() as u64, sample.rate())?;
        let reverse = settings.smp_reverse.is_on();
        let whole = |frames: u64| i64::try_from(frames).ok();
        // 位置 0 より手前に、続きの音がどれだけあるか。
        let (origin, before) = if reverse {
            (whole(end - 1)?, sample.frames() as u64 - end)
        } else {
            (whole(start)?, start)
        };
        // 鳴る向きに、区間の頭から数える。
        let cycle = repeated.map(|Repeated { from, to, join }| {
            let (from, to) = if reverse {
                (end - to, end - from)
            } else {
                (from - start, to - start)
            };
            Cycle {
                start: from * ONE,
                end: to * ONE,
                seam: join.seam(),
            }
        });
        let semitones = f64::from(settings.smp_fine) / 100.0 - f64::from(settings.smp_root);
        let edge = EDGE_SECONDS * f64::from(rate.hz());
        Some(Self {
            sample: sample.clone(),
            origin,
            length: (end - start) * ONE,
            skip: 0,
            reverse,
            one_shot: settings.smp_mode == SampleMode::OneShot,
            long_rise: false,
            cycle,
            speed: f64::from(sample.rate().hz()) / f64::from(rate.hz()) * (semitones / 12.0).exp2(),
            head: if before == 0 { 0.0 } else { edge },
            tail: edge,
            fade_in: 0.0,
            fade_out: 0.0,
            attack: frames(settings.smp_attack_ms, rate),
            decay: frames(settings.smp_decay_ms, rate),
            release: frames(settings.smp_release_ms, rate).max(1),
            sustain: f64::from(settings.smp_sustain),
            gain: gain_of(settings.smp_gain_db),
            sides: [1.0; 2],
            key: None,
            strike: None,
            exit: None,
            close: Close::Inside,
            map: None,
        })
    }

    /// `sample` の区間 `start..end` を、もとの速さで 1 度鳴らす。離すと [`RELEASE_SECONDS`] で消える。
    pub(super) fn tape(
        sample: &Sample,
        (start, end): (u64, u64),
        rate: SampleRate,
    ) -> Option<Self> {
        let edge = EDGE_SECONDS * f64::from(rate.hz());
        Some(Self {
            sample: sample.clone(),
            origin: i64::try_from(start).ok()?,
            length: end.checked_sub(start)? * ONE,
            skip: 0,
            reverse: false,
            one_shot: false,
            long_rise: true,
            cycle: None,
            speed: f64::from(sample.rate().hz()) / f64::from(rate.hz()),
            head: if start == 0 { 0.0 } else { edge },
            tail: edge,
            fade_in: 0.0,
            fade_out: 0.0,
            attack: 0,
            decay: 0,
            release: u32::try_from(count(RELEASE_SECONDS * f64::from(rate.hz())))
                .unwrap_or(u32::MAX)
                .max(1),
            sustain: 1.0,
            gain: 1.0,
            sides: [1.0; 2],
            key: None,
            strike: None,
            exit: None,
            close: Close::Inside,
            map: None,
        })
    }

    /// ファイルの `start` フレームめ (区間の中) から鳴り始める。
    pub(super) fn begin(&mut self, start: u64) {
        self.skip = start.saturating_sub(self.origin.unsigned_abs()) * ONE;
        if start != 0 {
            self.head = self.tail;
        }
    }

    pub(super) fn fade(&mut self, in_ms: f32, out_ms: f32, rate: SampleRate) {
        self.fade_in = f64::from(frames(in_ms, rate));
        self.fade_out = f64::from(frames(out_ms, rate));
    }

    /// ファイルの `from..to` フレーム (区間の中) をくり返す。
    pub(super) fn repeat(&mut self, Repeated { from, to, join }: Repeated) {
        let start = self.origin.unsigned_abs();
        self.cycle = Some(Cycle {
            start: (from - start) * ONE,
            end: (to - start) * ONE,
            seam: join.seam(),
        });
    }

    pub(super) fn pitch(&mut self, semitones: f64) {
        self.speed *= (semitones / 12.0).exp2();
    }

    pub(super) fn level(&mut self, gain_db: f32) {
        self.gain = gain_of(gain_db);
    }

    pub(super) const fn pad(&self) -> Option<PadStrike> {
        self.strike
    }

    pub(super) const fn sample(&self) -> &Sample {
        &self.sample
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

    /// 鳴らす区間の頭から数えて `frame` 番めのフレームからの、`samples` (前後に無音のついた列) の値を、`out` に写す。
    fn copy(&self, samples: &[f32], frame: i64, out: &mut [f32]) {
        let origin = self.origin + signed(PAD_FRAMES);
        let place = |index: i64| usize::try_from(index).ok();
        let run = if self.reverse {
            // 逆再生では、いちばん先のフレームが、ファイルでは手前にある。
            place(origin - frame - signed(out.len()) + 1)
        } else {
            place(origin + frame)
        };
        let run = run.and_then(|first| samples.get(first..first + out.len()));
        match run {
            None => out.fill(0.0),
            Some(run) if self.reverse => {
                for (out, sample) in out.iter_mut().zip(run.iter().rev()) {
                    *out = *sample;
                }
            }
            Some(run) => out.copy_from_slice(run),
        }
    }

    /// 位置 `at` の、ファイルのフレーム (逆再生のないクリップだけ)。
    pub(super) fn frame_of(&self, at: i64) -> f64 {
        self.origin as f64 + at as f64 / ONE as f64
    }

    /// ファイルのフレーム `frame` の位置 (区間の頭より手前なら負)。
    pub(super) fn place(&self, frame: u32) -> i64 {
        (i64::from(frame) - self.origin) << 32
    }

    /// もとの速さで読んでいて、位置 `at` に来るまでのフレーム数。
    pub(super) fn age_at(&self, at: i64) -> u64 {
        let far = at.saturating_sub_unsigned(self.skip).max(0);
        far.unsigned_abs() / step_of(self.speed)
    }

    /// 1 フレームに読むフレーム数。
    pub(super) const fn pace(&self) -> f64 {
        self.speed
    }

    pub(super) const fn origin(&self) -> i64 {
        self.origin
    }

    /// 位置 `at` を補間して読む。
    #[inline]
    pub(super) fn read(&self, kernel: &Kernel, at: i64) -> Frame {
        let at = self.in_file(at);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "下の 32 bit (1 フレームの中の位置) だけを取る"
        )]
        let fraction = at as u32;
        let half = kernel.half();
        let Ok(first) = usize::try_from((at >> 32) + 1 + signed(PAD_FRAMES) - signed(half)) else {
            return [0.0; 2];
        };
        let taps = |samples: &[f32]| {
            let taps = samples.get(first..first + 2 * half);
            taps.map_or(0.0, |taps| kernel.read(fraction, taps))
        };
        let (left, right) = self.sample.padded();
        let left = taps(left);
        [left, right.map_or(left, taps)]
    }

    /// 位置 `at` を、区間の `low` 番めから `high` 番めの手前までのほかは無音だとして、補間して読む (逆再生のないクリップだけ)。
    pub(super) fn read_between(&self, kernel: &Kernel, at: i64, (low, high): (i64, i64)) -> Frame {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "下の 32 bit (1 フレームの中の位置) だけを取る"
        )]
        let fraction = at as u32;
        let count = 2 * kernel.half();
        let first = (at >> 32) + 1 - signed(kernel.half());
        let place = |frame: i64| usize::try_from(frame - first).unwrap_or(0).min(count);
        let read = |samples: &[f32]| {
            let mut taps = [0.0; 2 * PAD_FRAMES];
            if let Some(inside) = taps.get_mut(place(low)..place(high)) {
                self.copy(samples, low.max(first), inside);
            }
            kernel.read(fraction, taps.get(..count).unwrap_or_default())
        };
        let (left, right) = self.sample.padded();
        let left = read(left);
        [left, right.map_or(left, read)]
    }

    /// 位置 `at` を、鳴らす区間の外は無音だとして、補間して読む。
    pub(super) fn read_inside(&self, kernel: &Kernel, at: i64) -> Frame {
        self.read_through(kernel, at, None)
    }

    /// タップを、いちど並べ直してから読む ([`Patch::read`] と同じ値になる。違うのは、端の先に何があるか)。
    /// `cycle` は、折り返すループの頭と終わりのフレームと、もう折り返したか。
    fn read_through(&self, kernel: &Kernel, at: i64, cycle: Option<(i64, i64, bool)>) -> Frame {
        // 位置の下の 32 bit は、1 フレームの中の位置。逆再生では、ファイルの中の向きに直さず、タップのほうを逆に並べる。
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "下の 32 bit (1 フレームの中の位置) だけを取る"
        )]
        let fraction = at as u32;
        let half = kernel.half();
        let first = (at >> 32) + 1 - signed(half);
        let read = |samples: &[f32]| {
            let mut taps = [0.0; 2 * PAD_FRAMES];
            let taps = taps.get_mut(..2 * half).unwrap_or_default();
            self.line_up(samples, first, cycle, taps);
            kernel.read(fraction, taps)
        };
        let (left, right) = self.sample.padded();
        let left = read(left);
        [left, right.map_or(left, read)]
    }

    /// 鳴らす区間の `tap` 番めのフレームから先を、`out` に並べる。区間の外は 0 (ファイルに音があっても、選んでいない)。
    /// 続いているところは、まとめて写す: 短いループを速く読むとタップが何周もするので、1 つずつ折り返すと重い。
    fn line_up(
        &self,
        samples: &[f32],
        mut tap: i64,
        cycle: Option<(i64, i64, bool)>,
        mut out: &mut [f32],
    ) {
        let length = (self.length >> 32).cast_signed();
        let end = cycle.map_or(length, |(_, end, _)| end);
        if let Some((start, end, wrapped)) = cycle {
            if tap >= end || (wrapped && tap < start) {
                tap = start + (tap - start).rem_euclid(end - start);
            }
        }
        while !out.is_empty() {
            let (run, inside) = match tap {
                ..0 => (-tap, false),
                _ if tap < end => (end - tap, true),
                _ => (i64::MAX, false),
            };
            let run = usize::try_from(run).unwrap_or(usize::MAX).min(out.len());
            let (now, later) = std::mem::take(&mut out)
                .split_at_mut_checked(run)
                .unwrap_or_default();
            if inside {
                self.copy(samples, tap, now);
            } else {
                now.fill(0.0);
            }
            out = later;
            tap += signed(run);
            if let Some((start, ..)) = cycle.filter(|_| tap == end) {
                tap = start;
            }
        }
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
pub(super) struct Envelope {
    stage: Stage,
    level: f64,
    ratio: f64,
    offset: f64,
    /// いまの区間の残りのフレーム数。
    left: u32,
}

impl Envelope {
    /// 発音から `age` フレームめ。
    pub(super) fn at(patch: &Patch, age: u64) -> Self {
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
    pub(super) fn release(&mut self, frames: u32) {
        match self.stage {
            Stage::Release | Stage::Done => {}
            Stage::Attack | Stage::Decay | Stage::Sustain if self.level <= 0.0 => self.hold(0.0),
            Stage::Attack | Stage::Decay | Stage::Sustain => {
                self.curve(Stage::Release, frames, 0.0);
            }
        }
    }

    /// `frames` フレーム以内に 0 へ。もう離してあっても、残りが長ければ、縮める。
    fn hush(&mut self, frames: u32) {
        if self.stage != Stage::Release {
            self.release(frames);
        } else if self.left > frames {
            self.curve(Stage::Release, frames, 0.0);
        }
    }

    pub(super) fn is_done(&self) -> bool {
        self.stage == Stage::Done
    }

    /// 1 にとどまっていないか。
    pub(super) fn is_moving(&self) -> bool {
        self.stage != Stage::Sustain
    }

    /// 離してあれば、消えきるまでのフレーム数。
    pub(super) fn frames_left(&self) -> Option<u32> {
        (self.stage == Stage::Release).then_some(self.left)
    }

    /// いまの値を返してから 1 フレーム進む。
    #[inline]
    pub(super) fn tick(&mut self, patch: &Patch) -> f64 {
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
    /// 鳴らす区間の頭からの位置。区間の長さ (ループがあれば、その終わり) を越えない。
    at: u64,
    /// 鳴り始めてから進んだ量 (折り返しても戻らない)。立ち上がりは、これで決まる。
    gone: u64,
    /// 1 フレームに進む量。
    step: u64,
    /// ループを 1 度でも折り返したか。
    wrapped: bool,
    /// 隣のパッドの音から引き継いだか ([`Sampler::follow`])。頭より手前にも、音の続きがある。
    joined: bool,
    /// 区間の終わりまで読んだ。
    ended: bool,
    /// 立ち上げる始まりと、消す終わりの長さ (位置の単位)。
    rise: u64,
    fall: u64,
    /// [`EDGE_SECONDS`] の長さ (位置の単位)。
    edge: u64,
    /// 補間するだけでよい範囲 (位置)。外では、つなぎめの面倒を見る。
    calm: (u64, u64),
}

impl Head {
    /// ループを折り返さずに読み進めたら `far` に来る位置。1 フレームに `step` 進む。
    fn at(patch: &Patch, kernel: &Kernel, step: u64, far: u128) -> Self {
        let (at, wrapped) = match patch.cycle {
            Some(Cycle { start, end, .. }) if far >= u128::from(end) => {
                let into = (far - u128::from(start)) % u128::from(end - start);
                (u128::from(start) + into, true)
            }
            Some(_) | None => (far, false),
        };
        let gone = far.saturating_sub(u128::from(patch.skip));
        let span = patch.length - patch.skip;
        let long = |frames: f64| count(frames * step as f64);
        let edge = |frames: f64| long(frames).min(span / 4);
        let fall = if patch.is_onward() {
            long(patch.tail)
        } else {
            edge(patch.tail).max(long(patch.fade_out).min(span))
        };
        let last = patch.last(fall);
        let at = u64::try_from(at).unwrap_or(u64::MAX).min(last);
        // 折り返しても続くフェードは、区間より長くてよい。
        let widest = match patch.cycle {
            Some(_) if patch.long_rise => u64::MAX,
            Some(_) | None => span,
        };
        let mut head = Self {
            at,
            gone: u64::try_from(gone).unwrap_or(u64::MAX),
            step,
            wrapped,
            joined: false,
            ended: patch.cycle.is_none() && at >= last,
            // 隣へ続く区間は、終わりで消えないので、立ち上がりに、区間をみな使える。
            rise: (if patch.is_onward() {
                long(patch.head).min(span)
            } else {
                edge(patch.head)
            })
            .max(long(patch.fade_in).min(widest)),
            fall,
            edge: edge(patch.tail),
            calm: (0, 0),
        };
        head.settle(patch, kernel);
        head
    }

    /// 補間するだけでよい範囲を求め直す。
    fn settle(&mut self, patch: &Patch, kernel: &Kernel) {
        // 補間のタップが、鳴らす区間からはみ出さないところまで。
        let reach = kernel.half() as u64 * ONE;
        let (inner, outer) = (reach, patch.length.saturating_sub(reach));
        let rise = if self.rise == 0 || (self.wrapped && !self.is_rising(patch)) {
            0
        } else if self.wrapped {
            // 折り返したあとも立ち上がっている途中: どこも、補間するだけではすまない。
            u64::MAX
        } else {
            patch.skip.saturating_add(self.rise)
        };
        let (from, until) = match patch.cycle {
            None if patch.is_onward() => (rise, patch.length),
            None => (rise, patch.length.saturating_sub(self.fall)),
            Some(Cycle { start, end, seam }) => match seam {
                Seam::Cross(fade) => (rise, end - fade),
                Seam::Exact if self.wrapped => (rise.max(start + reach), end.saturating_sub(reach)),
                Seam::Exact => (rise, end.saturating_sub(reach)),
                Seam::Dip => {
                    let dip = self.dip(start, end);
                    let from = if self.wrapped {
                        rise.max(start + dip)
                    } else {
                        rise
                    };
                    (from, end - dip)
                }
            },
        };
        self.calm = (from.max(inner), until.min(outer));
    }

    /// 始まりから立ち上がっている途中か。
    const fn is_rising(&self, patch: &Patch) -> bool {
        self.gone < self.rise && (patch.long_rise || !self.wrapped)
    }

    /// [`Seam::Dip`] の、片側の長さ。
    fn dip(&self, start: u64, end: u64) -> u64 {
        self.edge.min((end - start) / 4)
    }

    /// 1 フレーム進む。
    #[inline]
    fn advance(&mut self, patch: &Patch, kernel: &Kernel) {
        let rising = self.wrapped && self.is_rising(patch);
        self.at = self.at.saturating_add(self.step);
        self.gone = self.gone.saturating_add(self.step);
        match patch.cycle {
            Some(Cycle { start, end, .. }) if self.at >= end => {
                self.at = start + (self.at - start) % (end - start);
                if !self.wrapped {
                    self.wrapped = true;
                    self.settle(patch, kernel);
                }
            }
            None if self.at >= patch.last(self.fall) => {
                self.at = patch.last(self.fall);
                self.ended = true;
            }
            Some(_) | None => {}
        }
        if rising && !self.is_rising(patch) {
            self.settle(patch, kernel);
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
pub(super) fn step_of(speed: f64) -> u64 {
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
        let speed = patch.speed_at(key);
        let step = step_of(speed);
        let kernel = kernels.at(speed)?;
        let far = u128::from(step) * u128::from(age);
        let head = Head::at(patch, kernel, step, far);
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

    /// オーディオクリップの発音を、鳴り始めてから `age` フレームめのところから鳴らす。もう鳴り終わっているはずでも、作る
    /// ([`super::reel`])。`edge` でなければ、選んだフェードのほかに、ひとりでには立ち上げない。
    pub(super) fn reel(
        patch: &Patch,
        kernels: &'static Kernels,
        age: u64,
        edge: bool,
    ) -> Option<Self> {
        let step = step_of(patch.speed);
        let far = u128::from(patch.skip) + u128::from(step) * u128::from(age);
        let mut patch = patch.clone();
        if !edge {
            patch.head = 0.0;
        }
        Self::on(&patch, kernels, |kernel| {
            Head::at(&patch, kernel, step, far)
        })
    }

    /// ワープの写しを持つか (テンポが音とぴったり同じで、伸び縮みさせずに鳴らしている)。
    pub(super) const fn is_mapped(&self) -> bool {
        self.patch.map.is_some()
    }

    /// 次の打音が鳴るまでのフレーム数 (いま鳴るなら 0)。逆再生は見ない。
    pub(super) fn until_hit(&self) -> i64 {
        let onsets = self.patch.sample.onsets();
        let at = self.head.at.cast_signed();
        let after = |at: i64| {
            let next = onsets.partition_point(|onset| self.patch.place(*onset) < at);
            onsets.get(next).map(|onset| self.patch.place(*onset))
        };
        let ends = self.patch.cycle.map(|cycle| {
            let [start, end] = [cycle.start, cycle.end].map(u64::cast_signed);
            (start, end)
        });
        let end = ends.map_or(self.patch.length.cast_signed(), |(_, end)| end);
        let next = after(at).filter(|to| *to < end).map(|to| to - at);
        // この周になければ、折り返した先。
        let again = ends.and_then(|(start, end)| {
            let to = after(start).filter(|to| *to < end)?;
            Some(end - at + to - start)
        });
        let next = next.or(again);
        let step = self.head.step.cast_signed();
        next.map_or(i64::MAX, |far| (far + step - 1) / step)
    }

    /// 次の打音を鳴らさずに、その手前までで消える。
    pub(super) fn give_up(&mut self) {
        let left = u32::try_from(self.until_hit()).unwrap_or(u32::MAX);
        self.envelope
            .release(left.clamp(1, self.patch.release.max(1)));
    }

    /// 鳴り始めてからのフレーム数 (速さは、変わっていないとして)。
    pub(super) const fn age(&self) -> u64 {
        self.head.gone / self.head.step
    }

    /// 立ち上がりと、終わりの消える部分の長さ (ファイルのフレーム)。
    pub(super) fn slopes(&self) -> [f64; 2] {
        [self.head.rise, self.head.fall].map(|slope| slope as f64 / ONE as f64)
    }

    /// あと何フレーム鳴るか (ループしていれば、いちばん大きい数)。
    pub(super) fn frames_left(&self) -> u32 {
        let read = if self.patch.cycle.is_some() {
            u32::MAX
        } else {
            let left = self.patch.length.saturating_sub(self.head.at);
            u32::try_from(left.div_ceil(self.head.step)).unwrap_or(u32::MAX)
        };
        match self.envelope.stage {
            Stage::Release => read.min(self.envelope.left),
            Stage::Done => 0,
            Stage::Attack | Stage::Decay | Stage::Sustain => read,
        }
    }

    /// 同じ音を、ファイルの同じところから、`patch` の鳴らし方で続ける発音。鳴り終わっていれば、鳴り終わったまま。
    /// 新しい区間の頭より手前にいたら、区間の頭から。ループの終わりより先にいたら、折り返したところから。
    pub(super) fn recut(&self, patch: &Patch) -> Option<Self> {
        debug_assert!(
            self.head.at <= self.patch.length,
            "位置は、区間の終わりで止まる"
        );
        let moved = (self.patch.origin - patch.origin) << 32;
        let far = u64::try_from(self.head.at.cast_signed() + moved).unwrap_or(0);
        let step = step_of(patch.speed);
        Self::on(patch, self.kernels, |kernel| {
            let mut head = Head::at(patch, kernel, step, u128::from(far));
            // もう折り返しているなら、ループの頭の近くでも、鳴り始めではない。
            head.wrapped |= self.head.wrapped && patch.cycle.is_some_and(|own| far >= own.start);
            // 立ち上がりは、鳴り始めてからのフレーム数で決まる: 始まりを動かしても、折り返していても、続きから。
            let gone = u128::from(self.head.gone) * u128::from(step) / u128::from(self.head.step);
            head.gone = u64::try_from(gone).unwrap_or(u64::MAX);
            head.ended |= self.head.ended;
            head.settle(patch, kernel);
            head
        })
    }

    fn on(
        patch: &Patch,
        kernels: &'static Kernels,
        head: impl FnOnce(&Kernel) -> Head,
    ) -> Option<Self> {
        let kernel = kernels.at(patch.speed)?;
        Some(Self {
            head: head(kernel),
            envelope: Envelope::at(patch, 0),
            amp: patch.gain,
            patch: patch.clone(),
            kernels,
            kernel,
        })
    }

    /// 高さが、ノート番号 `key` の `ratio` 倍に変わった。位置は途切れない (進み方だけが変わる)。
    pub(super) fn retune(&mut self, key: u8, ratio: f64) {
        let speed = self.patch.speed_at(key) * ratio;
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

    /// ドラムのパッドの音なら、どのパッドか。
    pub(super) const fn pad(&self) -> Option<PadStrike> {
        self.patch.strike
    }

    /// 名指ししたチェーン。
    pub(super) const fn exit(&self) -> Option<RackChainId> {
        self.patch.exit
    }

    /// 鳴らす区間が、ファイルの途中から始まるか。
    pub(super) const fn starts_inside(&self) -> bool {
        self.patch.origin > 0
    }

    /// これから鳴り始めるこの音が、鳴っている `before` の、ちょうど続きなら、読む位置ごと引き継いで、立ち上げずに鳴る。引き継いだかを
    /// 返す: `before` は、もう要らない。
    ///
    /// 続きとは、読む位置がこの区間の頭から 1 フレームに読む長さより近く、速さも大きさも、1 ビットも違わないこと。フレームの端数も引き継ぐので、
    /// ファイルのレートが出力と違っても、分けていない音と同じところを読み続ける。
    pub(super) fn follow(&mut self, before: &Self) -> bool {
        let flat = |own: &Self| own.envelope.stage == Stage::Sustain;
        let apart = before.head.at.cast_signed() - before.patch.length.cast_signed();
        let continues = before.patch.is_onward()
            && before.patch.leads_to(&self.patch)
            && flat(before)
            && flat(self)
            && self.amp.to_bits() == before.amp.to_bits()
            && self.head.step == before.head.step
            && self.head.at == 0
            && apart.unsigned_abs() < self.head.step;
        if !continues {
            return false;
        }
        // まだ頭に着いていなければ、着いていないぶんだけ、区間を手前へ広げる。
        let early = apart.min(0).unsigned_abs().div_ceil(ONE);
        self.patch.origin -= early.cast_signed();
        self.patch.length += early * ONE;
        self.head.at = (early * ONE).saturating_add_signed(apart);
        self.head.rise = 0;
        if !self.patch.is_onward() {
            // 立ち上がらないので、終わりのフェードに、区間をみな使える。
            let whole = count(self.patch.tail * self.head.step as f64);
            self.head.fall = whole.min(self.patch.length);
        }
        self.head.joined = true;
        self.head.settle(&self.patch, self.kernel);
        true
    }

    /// 同じパッドか、同じ組のパッドが鳴った: ワンショットも、長いリリースの途中でも、`frames` フレーム以内に消える。
    pub(super) fn hush(&mut self, frames: u32) {
        self.envelope.hush(frames);
    }

    pub(super) fn done(&self) -> bool {
        self.head.ended || self.envelope.stage == Stage::Done
    }

    /// 次の `out.len()` フレームを `out` に足す。`fade` があれば、その倍率で消しながら。鳴り終わったら、そこでやめる。
    /// 足したフレーム数を返す。
    pub(super) fn render(&mut self, mut fade: Option<&mut Fade>, out: &mut [Frame]) -> usize {
        // 1 フレームごとの掛け算を増やさない: パンは、ここで音量に掛けておく。
        let sides = self.patch.sides.map(|side| self.amp * side);
        for (count, frame) in out.iter_mut().enumerate() {
            if self.done() {
                if let Some(fade) = fade {
                    fade.finish();
                }
                return count;
            }
            let [mut to_left, mut to_right] = sides;
            if let Some(fade) = fade.as_deref_mut() {
                let Some(scale) = fade.tick() else {
                    return count;
                };
                to_left *= scale;
                to_right *= scale;
            }
            let [left, right] = self.tick();
            let [l, r] = frame;
            *l += left * to_left;
            *r += right * to_right;
        }
        out.len()
    }

    #[inline]
    fn tick(&mut self) -> Frame {
        let level = self.envelope.tick(&self.patch);
        let at = self.head.at;
        let (from, until) = self.head.calm;
        let [left, right] = if (from..until).contains(&at) {
            self.patch.read(self.kernel, at.cast_signed())
        } else {
            self.near_an_edge(at)
        };
        self.head.advance(&self.patch, self.kernel);
        [left * level, right * level]
    }

    /// 始まり・終わり・ループの折り返しの近くを読む。
    #[inline(never)]
    fn near_an_edge(&self, at: u64) -> Frame {
        let Head {
            wrapped,
            gone,
            rise,
            fall,
            ..
        } = self.head;
        // つなぎめから `far` 離れたところの音量。`over` の長さで、0 から 1 まで動く。
        let ramp = |far: u64, over: u64| {
            if far < over {
                far as f64 / over as f64
            } else {
                1.0
            }
        };
        let mut gain = if self.head.is_rising(&self.patch) {
            ramp(gone, rise)
        } else {
            1.0
        };
        let signed = at.cast_signed();
        let [left, right] = match self.patch.cycle {
            None => {
                gain *= ramp(self.patch.last(fall).saturating_sub(at), fall);
                // 隣と続いているほうの端では、区間の外の音も読む。
                let further = at >= self.patch.length / 2;
                if (self.patch.is_onward() && further) || (self.head.joined && !further) {
                    self.patch.read(self.kernel, signed)
                } else {
                    self.patch.read_inside(self.kernel, signed)
                }
            }
            Some(Cycle {
                start,
                end,
                seam: Seam::Dip,
            }) => {
                let dip = self.head.dip(start, end);
                gain *= ramp(end.saturating_sub(at), dip);
                if wrapped {
                    gain *= ramp(at.saturating_sub(start), dip);
                }
                self.patch.read_inside(self.kernel, signed)
            }
            Some(Cycle {
                start,
                end,
                seam: Seam::Cross(fade),
            }) => {
                let here = self.patch.read_inside(self.kernel, signed);
                let left = end.saturating_sub(at);
                if left < fade {
                    let there = self
                        .patch
                        .read_inside(self.kernel, signed - (end - start).cast_signed());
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
        let frame = |at: u64| (at >> 32).cast_signed();
        let around = (frame(cycle.start), frame(cycle.end), self.head.wrapped);
        self.patch
            .read_through(self.kernel, at.cast_signed(), Some(around))
    }
}
