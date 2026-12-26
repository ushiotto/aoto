//! 音源の前に並ぶ、ノートを加工するデバイス (スケール、コード、アルペジエーター)。
//!
//! # 鳴る音は、式で決まる
//!
//! チェーンには状態がない: どの音がいつ鳴るかは、もとのノートと、その時刻と、デバイスの値だけで決まる。だから、ブロックの
//! 切り方、計画の取り替え、頭出し、ループで、同じところの音は変わらない。
//!
//! - **アルペジエーターがないチェーン** は、もとのノート 1 つを、いくつかの音に変える ([`NoteChain::spread`])。発音も消音も、
//!   もとのノートと同じフレーム。
//! - **アルペジエーターのあるチェーン** は、ステップの頭ごとに、そのとき押さえているノートから鳴らす音を選ぶ
//!   ([`NoteChain::step`])。ステップの頭は、クリップの頭 (弾いた音では曲の頭) から数えて、長さの整数倍。最後の
//!   アルペジエーターのステップが、鳴る音のステップになる。前にあるアルペジエーターは、いまのステップの音を次に渡す。
//!   後ろのスケールとコードは、選んだ音に効く。バイパスしたデバイスは、計画に入れない。
//!
//! # 同じ高さ
//!
//! もとのノート 1 つ (か、ステップ 1 つ) は、同じ高さの音を 2 つ作らない (強いほうを残す)。2 つのノートが同じ高さの音を作ったら、
//! それぞれが自分の発音を持ち、自分のノートの消音で離れる: 片方を離しても、もう片方は鳴り続ける。
//!
//! # 値を変えたとき
//!
//! 鳴っている音は、鳴り始めたときのまま、もとのノートが離れるか、ステップの鳴る長さが終わるまで鳴る。新しい値は、次に鳴る音から効く。

use aoto_core::{
    ArpStyle, ArpeggiatorSettings, BandSwitch, ChordSettings, Device, DeviceSettings, ScaleOutside,
    ScaleSettings, MAX_CHORD_NOTES, TICKS_PER_BEAT,
};

use crate::plan::PlannedNote;

/// ノート番号の数。
const PITCHES: usize = 128;
/// 1 オクターブの半音の数。
const OCTAVE: usize = 12;

/// 鳴らす音 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Tone {
    pub(crate) pitch: u8,
    pub(crate) velocity: u8,
}

impl Tone {
    /// ノート `note` の、高さと強さだけをこの音にしたもの。
    pub(crate) const fn of(self, note: &PlannedNote) -> PlannedNote {
        PlannedNote {
            pitch: self.pitch,
            velocity: self.velocity,
            ..*note
        }
    }
}

impl From<&PlannedNote> for Tone {
    fn from(note: &PlannedNote) -> Self {
        Self {
            pitch: note.pitch,
            velocity: note.velocity,
        }
    }
}

/// 音の集まり。同じ高さは 1 つだけで、並びは入れた順。確保しない。
#[derive(Debug, Clone)]
pub(crate) struct Tones {
    list: [Tone; PITCHES],
    count: usize,
    /// 入っている高さの旗。
    held: u128,
}

impl Tones {
    pub(crate) const EMPTY: Self = Self {
        list: [Tone {
            pitch: 0,
            velocity: 0,
        }; PITCHES],
        count: 0,
        held: 0,
    };

    pub(crate) fn as_slice(&self) -> &[Tone] {
        self.list.get(..self.count).unwrap_or_default()
    }

    const fn clear(&mut self) {
        self.count = 0;
        self.held = 0;
    }

    /// `pitch` の音を足す。ノート番号の外なら足さない。もうあれば、強いほうにする。
    pub(crate) fn add(&mut self, pitch: i32, velocity: u8) {
        let Some(pitch) = u8::try_from(pitch).ok().filter(|pitch| *pitch < 128) else {
            return;
        };
        let flag = 1 << pitch;
        if self.held & flag != 0 {
            let own = self.list.iter_mut().take(self.count);
            if let Some(own) = own.into_iter().find(|own| own.pitch == pitch) {
                own.velocity = own.velocity.max(velocity);
            }
            return;
        }
        if let Some(place) = self.list.get_mut(self.count) {
            *place = Tone { pitch, velocity };
            self.count += 1;
            self.held |= flag;
        }
    }
}

/// スケール 1 つ。どのノート番号がどこへ行くかを、作るときに表にする。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Scale {
    /// ノート番号ごとの行き先。鳴らさないなら `None`。
    to: [Option<u8>; PITCHES],
}

impl Scale {
    fn of(settings: ScaleSettings) -> Self {
        let root = i32::from(settings.scale_root.semitones());
        let degrees = settings.scale_type.degrees();
        let inside = |pitch: i32| {
            let degree = (pitch - root).rem_euclid(12);
            (0..128).contains(&pitch) && degrees.iter().any(|own| i32::from(*own) == degree)
        };
        let shift = whole(settings.scale_transpose);
        let mut to = [None; PITCHES];
        for (pitch, place) in (0..).zip(&mut to) {
            let moved = pitch + shift;
            if !(0..128).contains(&moved) {
                continue;
            }
            // 近い順に、同じ近さなら低いほうから。
            let reach = match settings.scale_outside {
                ScaleOutside::Nearest => 12,
                ScaleOutside::Drop => 0,
            };
            let near = (0..=reach).flat_map(|away| [moved - away, moved + away]);
            *place = near
                .into_iter()
                .find(|pitch| inside(*pitch))
                .and_then(|pitch| u8::try_from(pitch).ok());
        }
        Self { to }
    }

    fn apply(&self, tones: &Tones, out: &mut Tones) {
        for tone in tones.as_slice() {
            if let Some(pitch) = self.to.get(usize::from(tone.pitch)).copied().flatten() {
                out.add(i32::from(pitch), tone.velocity);
            }
        }
    }
}

/// コード 1 つ。
#[derive(Debug, Clone, PartialEq)]
struct Chord {
    /// 足す音の、半音の数と、強さに掛ける割合 (使わない場所は `None`)。
    added: [Option<(i32, f64)>; MAX_CHORD_NOTES],
}

impl Chord {
    fn of(settings: &ChordSettings) -> Self {
        Self {
            added: settings.added().map(|(semitones, velocity)| {
                let semitones = whole(semitones);
                (semitones != 0 && velocity > 0.0).then_some((semitones, f64::from(velocity)))
            }),
        }
    }

    /// もとの音の次に、足した音を並べる (音 1 つごとに)。
    fn apply(&self, tones: &Tones, out: &mut Tones) {
        for tone in tones.as_slice() {
            out.add(i32::from(tone.pitch), tone.velocity);
            for (semitones, factor) in self.added.iter().flatten() {
                out.add(
                    i32::from(tone.pitch) + semitones,
                    scaled(tone.velocity, *factor),
                );
            }
        }
    }
}

/// アルペジエーター 1 つ。
#[derive(Debug, Clone, PartialEq)]
struct Arp {
    /// 1 ステップの長さ (tick)。
    step: u64,
    /// ステップの頭から、消音まで (tick。1 以上 `step` 以下)。
    gate: u64,
    style: ArpStyle,
    octaves: usize,
    hold: bool,
    retrigger: bool,
    seed: u64,
}

impl Arp {
    fn of(settings: &ArpeggiatorSettings) -> Self {
        let step = ticks(settings.arp_rate.beats().unwrap_or(1.0)).max(1);
        Self {
            step,
            gate: portion(step, settings.arp_gate).clamp(1, step),
            style: settings.arp_style,
            octaves: usize::try_from(whole(settings.arp_octaves)).map_or(1, |own| own.max(1)),
            hold: settings.arp_hold == BandSwitch::Enabled,
            retrigger: settings.arp_retrigger == BandSwitch::Enabled,
            seed: u64::from(whole(settings.arp_seed).unsigned_abs()),
        }
    }

    /// 時刻 `at` までの、いちばん新しいステップの頭。
    fn head(&self, at: i64) -> i64 {
        let step = signed(self.step);
        at.div_euclid(step).saturating_mul(step)
    }

    /// 頭が `head` のステップが、並びの何番めか。`last` は、いちばん新しいノートの発音。
    fn place(&self, head: i64, last: i64) -> u64 {
        let step = signed(self.step);
        let first = if self.retrigger {
            // 発音以降の、最初のステップの頭から数える。
            self.head(last.saturating_add(step - 1))
        } else {
            0
        };
        // 弾いた音の時計は、ループで戻る。負の番号は、0 より前のステップ。
        let place = head.saturating_sub(first).div_euclid(step);
        place.cast_unsigned()
    }

    /// 並びの `place` 番めの音を、`tones` から選ぶ。
    fn pick(&self, tones: &mut Tones, place: u64, out: &mut Tones) {
        let sorted = !matches!(self.style, ArpStyle::Played | ArpStyle::Chord);
        if sorted {
            let count = tones.count;
            let list = tones.list.get_mut(..count).unwrap_or_default();
            list.sort_unstable_by_key(|tone| tone.pitch);
        }
        let tones = tones.as_slice();
        if self.style == ArpStyle::Chord {
            let octave = nth(place, self.octaves);
            for tone in tones {
                out.add(raised(*tone, octave), tone.velocity);
            }
            return;
        }
        // 並びは、押さえた音を 1 オクターブずつ上げてつないだもの。ノート番号の外は入らない。
        let audible = |octave: usize| {
            let raised = move |tone: &&Tone| raised(**tone, octave) < 128;
            tones.iter().filter(raised)
        };
        let count: usize = (0..self.octaves)
            .map(|octave| audible(octave).count())
            .sum();
        if count == 0 {
            return;
        }
        let last = count - 1;
        let mut place = match self.style {
            ArpStyle::Up | ArpStyle::Played | ArpStyle::Chord => nth(place, count),
            ArpStyle::Down => last - nth(place, count),
            ArpStyle::UpDown => {
                let turn = nth(place, (last * 2).max(1));
                turn.min((last * 2).saturating_sub(turn))
            }
            ArpStyle::Random => nth(scatter(self.seed, place), count),
        };
        for octave in 0..self.octaves {
            let here = audible(octave).count();
            if place < here {
                if let Some(tone) = audible(octave).nth(place) {
                    out.add(raised(*tone, octave), tone.velocity);
                }
                return;
            }
            place -= here;
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum NoteDevice {
    Scale(Box<Scale>),
    Chord(Chord),
    Arp(Arp),
}

/// トラックのチェーンの、音源の前の部分 (バイパスしていないもの。チェーンの順)。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct NoteChain {
    devices: Vec<NoteDevice>,
}

/// ステップのあるチェーンが、もとのノートを読むところ: いちばん前のアルペジエーターの、いまのステップ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reading {
    /// 読む時刻 (そのステップの頭)。
    pub(crate) at: i64,
    /// ステップの長さ。前の頭のあとで鳴り始めたノートは、もう離れていても読む (どのノートも、1 度は鳴る)。
    pub(crate) step: u64,
    /// 離したノートも、次に弾き始めるまで読むか。
    pub(crate) hold: bool,
}

/// 最後のアルペジエーターの、ステップの長さと、そのうち鳴る長さ (tick)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pace {
    pub(crate) step: u64,
    pub(crate) gate: u64,
}

impl NoteChain {
    /// `devices` (音源の前に並ぶもの。チェーンの順) の、鳴らすときの形。
    pub(crate) fn of(devices: &[Device]) -> Self {
        let heard = devices.iter().filter(|device| !device.bypassed);
        Self {
            devices: heard
                .filter_map(|device| match &device.settings {
                    DeviceSettings::Scale(own) => {
                        Some(NoteDevice::Scale(Box::new(Scale::of(*own))))
                    }
                    DeviceSettings::Chord(own) => Some(NoteDevice::Chord(Chord::of(own))),
                    DeviceSettings::Arpeggiator(own) => Some(NoteDevice::Arp(Arp::of(own))),
                    _ => None,
                })
                .collect(),
        }
    }

    /// 何もしないチェーンか (もとのノートが、そのまま鳴る)。
    pub(crate) const fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    fn arps(&self) -> impl DoubleEndedIterator<Item = &Arp> {
        self.devices.iter().filter_map(|device| match device {
            NoteDevice::Arp(arp) => Some(arp),
            NoteDevice::Scale(_) | NoteDevice::Chord(_) => None,
        })
    }

    /// アルペジエーターがあれば、鳴る音のステップ。
    pub(crate) fn pace(&self) -> Option<Pace> {
        let last = self.arps().next_back()?;
        Some(Pace {
            step: last.step,
            gate: last.gate,
        })
    }

    /// どれかのアルペジエーターが、離したノートを持ち続けるか。
    pub(crate) fn holds(&self) -> bool {
        self.arps().any(|arp| arp.hold)
    }

    /// アルペジエーターのないチェーンで、もとの音 1 つから鳴る音。
    pub(crate) fn spread(&self, tone: Tone) -> Tones {
        let mut tones = Tones::EMPTY;
        tones.add(i32::from(tone.pitch), tone.velocity);
        let mut next = Tones::EMPTY;
        for device in &self.devices {
            match device {
                NoteDevice::Scale(scale) => scale.apply(&tones, &mut next),
                NoteDevice::Chord(chord) => chord.apply(&tones, &mut next),
                NoteDevice::Arp(_) => continue,
            }
            std::mem::swap(&mut tones, &mut next);
            next.clear();
        }
        tones
    }

    /// 頭が `head` のステップで、もとのノートをどこで読むか。
    pub(crate) fn reading(&self, head: i64) -> Option<Reading> {
        let first = self.arps().next()?;
        Some(Reading {
            at: self.arps().rev().fold(head, |at, arp| arp.head(at)),
            step: first.step,
            hold: self.holds(),
        })
    }

    /// 頭が `head` のステップで鳴る音。`tones` は、[`reading`](Self::reading) のとおりに読んだもとのノート (弾いた順)、
    /// `last` は、その中でいちばん新しい発音。
    pub(crate) fn step(&self, head: i64, mut tones: Tones, last: i64) -> Tones {
        let mut next = Tones::EMPTY;
        // 直前のアルペジエーターの、いまのステップの頭と、その音が離れるところ。まだ通っていなければ `None`。
        let mut before: Option<(i64, i64)> = None;
        for (index, device) in self.devices.iter().enumerate() {
            match device {
                NoteDevice::Scale(scale) => scale.apply(&tones, &mut next),
                NoteDevice::Chord(chord) => chord.apply(&tones, &mut next),
                NoteDevice::Arp(arp) => {
                    // このアルペジエーターのいまの頭: 後ろのアルペジエーターの頭から、順にさかのぼる。
                    let behind = self.devices.get(index..).unwrap_or_default().iter().rev();
                    let at = behind.fold(head, |at, device| match device {
                        NoteDevice::Arp(arp) => arp.head(at),
                        NoteDevice::Scale(_) | NoteDevice::Chord(_) => at,
                    });
                    let last = before.map_or(last, |(on, _)| on);
                    // 前のアルペジエーターの音は、まだ鳴っているか、このステップのあいだに鳴り始めたときだけ読む。
                    let audible = before.is_none_or(|(on, off)| {
                        off > at || on > at.saturating_sub(signed(arp.step)) || arp.hold
                    });
                    if audible {
                        arp.pick(&mut tones, arp.place(at, last), &mut next);
                    }
                    before = Some((at, at.saturating_add(signed(arp.gate))));
                }
            }
            std::mem::swap(&mut tones, &mut next);
            next.clear();
        }
        tones
    }
}

/// `tone` を `octave` オクターブ上げた高さ。
fn raised(tone: Tone, octave: usize) -> i32 {
    i32::from(tone.pitch) + i32::try_from(octave * OCTAVE).unwrap_or(i32::MAX / 2)
}

/// `place` を `count` 個の並びに巻きつけた番号。
fn nth(place: u64, count: usize) -> usize {
    let count = u64::try_from(count).unwrap_or(u64::MAX).max(1);
    usize::try_from(place % count).unwrap_or(0)
}

/// 種と番号で決まる、よく散った数 (`SplitMix64` の仕上げ)。
const fn scatter(seed: u64, place: u64) -> u64 {
    let mut x = (seed << 32) ^ place;
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

const fn signed(ticks: u64) -> i64 {
    0i64.saturating_add_unsigned(ticks)
}

/// 整数のパラメータの値。
#[expect(
    clippy::cast_possible_truncation,
    reason = "表 (ParamId::descriptor) が、小さい整数だけを通す"
)]
const fn whole(value: f32) -> i32 {
    value as i32
}

/// `beats` 拍の tick 数。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "音符の長さは 4 拍以下で、どれも tick の整数倍"
)]
fn ticks(beats: f64) -> u64 {
    (beats * TICKS_PER_BEAT as f64).round() as u64
}

/// `step` の `share` 倍。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "4 拍以下の長さの、1 以下の割合"
)]
fn portion(step: u64, share: f32) -> u64 {
    (step as f64 * f64::from(share)).round() as u64
}

/// 強さ `velocity` の `factor` 倍 (1〜127)。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "1 以上 127 以下に抑えてある"
)]
fn scaled(velocity: u8, factor: f64) -> u8 {
    (f64::from(velocity) * factor).round().clamp(1.0, 127.0) as u8
}
