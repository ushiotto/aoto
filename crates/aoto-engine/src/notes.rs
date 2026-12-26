//! 音源の前に並ぶ、ノートを加工するデバイス (スケール、コード、アルペジエーター) の、値と式。
//!
//! - **スケールとコード** には状態がない: 音の集まりを、別の音の集まりに変える ([`Maps`])。発音も消音も、もとの音と同じフレーム。
//! - **アルペジエーター** は、いま押さえている音から、ステップの頭ごとに鳴らす音を選ぶ ([`Arp`])。ステップの頭と、並びの何番めかは、
//!   曲の位置だけで決まる。何を押さえているかだけが状態で、[`crate::stream`] が持つ。
//!
//! バイパスしたデバイスは、計画に入れない。
//!
//! # 同じ高さ
//!
//! もとの音 1 つ (か、ステップ 1 つ) は、同じ高さの音を 2 つ作らない (強いほうを残す。同じ強さなら先のほう)。2 つのノートが
//! 同じ高さの音を作ったら、それぞれが自分の発音を持ち、自分のノートの消音で離れる: 片方を離しても、もう片方は鳴り続ける。
//!
//! # 値を変えたとき
//!
//! 鳴っている音は、鳴り始めたときのまま、もとのノートが離れるか、ステップの鳴る長さが終わるまで鳴る。新しい値は、次に鳴る音から効く。

use aoto_core::{
    ArpStyle, ArpeggiatorSettings, BandSwitch, ChordSettings, Device, DeviceId, DeviceSettings,
    ScaleOutside, ScaleSettings, MAX_CHORD_NOTES, TICKS_PER_BEAT,
};

use crate::plan::PlannedNote;

/// ノート番号の数。
const PITCHES: usize = 128;
/// 1 オクターブの半音の数。
const OCTAVE: usize = 12;

/// ノートの添字の集まり。消音 1 つにつき、押さえている音をすべて見なくて済むように、そのノートの音があるかもしれないかを覚える。
#[derive(Debug)]
pub(crate) struct Marks(Vec<u64>);

impl Marks {
    /// `count` 個までの添字のための、空の集まり。確保する。
    pub(crate) fn new(count: usize) -> Self {
        Self(vec![0; count.div_ceil(64)])
    }

    pub(crate) fn has(&self, index: usize) -> bool {
        let word = self.0.get(index / 64);
        word.is_some_and(|word| word >> (index % 64) & 1 == 1)
    }

    pub(crate) fn set(&mut self, index: usize, on: bool) {
        if let Some(word) = self.0.get_mut(index / 64) {
            *word = *word & !(1 << (index % 64)) | u64::from(on) << (index % 64);
        }
    }
}

/// 鳴らす音 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Tone {
    pub(crate) pitch: u8,
    pub(crate) velocity: u8,
    /// もとの音の番号 (もとの集まりの中の場所)。どう加工しても、もとの音のものを引き継ぐ。
    pub(crate) from: u8,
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

/// 音の集まり。同じ高さは 1 つだけで、並びは入れた順。確保しない。
#[derive(Debug, Clone)]
pub(crate) struct Tones {
    list: [Tone; PITCHES],
    count: usize,
    /// 高さごとの、`list` の中の場所 (`held` に旗があるものだけ)。
    places: [u8; PITCHES],
    /// 入っている高さの旗。
    held: u128,
}

impl Tones {
    pub(crate) const EMPTY: Self = Self {
        list: [Tone {
            pitch: 0,
            velocity: 0,
            from: 0,
        }; PITCHES],
        count: 0,
        places: [0; PITCHES],
        held: 0,
    };

    /// もとの音 1 つ。
    pub(crate) fn one(pitch: u8, velocity: u8) -> Self {
        let mut tones = Self::EMPTY;
        tones.add(i32::from(pitch), velocity, 0);
        tones
    }

    pub(crate) fn as_slice(&self) -> &[Tone] {
        self.list.get(..self.count).unwrap_or_default()
    }

    const fn clear(&mut self) {
        self.count = 0;
        self.held = 0;
    }

    /// `pitch` の音を足す。ノート番号の外なら足さない。もうあれば、強いほうを残す (場所は変えない)。
    pub(crate) fn add(&mut self, pitch: i32, velocity: u8, from: u8) {
        let Some(pitch) = u8::try_from(pitch).ok().filter(|pitch| *pitch < 128) else {
            return;
        };
        let tone = Tone {
            pitch,
            velocity,
            from,
        };
        let Some(place) = self.places.get_mut(usize::from(pitch)) else {
            return;
        };
        if self.held >> pitch & 1 == 1 {
            if let Some(own) = self.list.get_mut(usize::from(*place)) {
                if own.velocity < velocity {
                    *own = tone;
                }
            }
            return;
        }
        if let (Some(own), Ok(at)) = (self.list.get_mut(self.count), u8::try_from(self.count)) {
            *own = tone;
            *place = at;
            self.count += 1;
            self.held |= 1 << pitch;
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
                out.add(i32::from(pitch), tone.velocity, tone.from);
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
            out.add(i32::from(tone.pitch), tone.velocity, tone.from);
            for (semitones, factor) in self.added.iter().flatten() {
                out.add(
                    i32::from(tone.pitch) + semitones,
                    scaled(tone.velocity, *factor),
                    tone.from,
                );
            }
        }
    }
}

/// アルペジエーター 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Arp {
    /// 1 ステップの長さ (tick。1 以上)。
    pub(crate) step: i64,
    /// ステップの頭から、消音まで (tick。1 以上 `step` 以下)。
    pub(crate) gate: i64,
    style: ArpStyle,
    octaves: usize,
    pub(crate) hold: bool,
    retrigger: bool,
    seed: u64,
}

impl Arp {
    fn of(settings: &ArpeggiatorSettings) -> Self {
        let step = ticks(settings.arp_rate.beats().unwrap_or(1.0)).max(1);
        Self {
            step: signed(step),
            gate: signed(portion(step, settings.arp_gate).clamp(1, step)),
            style: settings.arp_style,
            octaves: usize::try_from(whole(settings.arp_octaves)).map_or(1, |own| own.max(1)),
            hold: settings.arp_hold == BandSwitch::Enabled,
            retrigger: settings.arp_retrigger == BandSwitch::Enabled,
            seed: u64::from(whole(settings.arp_seed).unsigned_abs()),
        }
    }

    /// 時刻 `at` までの、いちばん新しいステップの頭 (曲の頭から数えて、長さの整数倍)。
    pub(crate) const fn head(&self, at: i64) -> i64 {
        at.div_euclid(self.step).saturating_mul(self.step)
    }

    /// 時刻 `at` からの、最初のステップの頭。
    pub(crate) const fn next_head(&self, at: i64) -> i64 {
        self.head(at.saturating_add(self.step - 1))
    }

    /// 頭が `head` のステップが、並びの何番めか。`last` は、いちばん新しい音が来た時刻。
    fn place(&self, head: i64, last: i64) -> u64 {
        // 音が来てから最初のステップの頭から数えるか、曲の頭から数える。
        let first = if self.retrigger {
            self.next_head(last)
        } else {
            0
        };
        // 時計は、ループで戻る。負の番号は、0 より前のステップ。
        let place = head.saturating_sub(first).div_euclid(self.step);
        place.cast_unsigned()
    }

    /// 頭が `head` のステップで鳴らす音を、押さえている音 `tones` (弾いた順) から選ぶ。
    pub(crate) fn choose(&self, mut tones: Tones, head: i64, last: i64) -> Tones {
        let mut out = Tones::EMPTY;
        self.pick(&mut tones, self.place(head, last), &mut out);
        out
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
                out.add(raised(*tone, octave), tone.velocity, tone.from);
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
                    out.add(raised(*tone, octave), tone.velocity, tone.from);
                }
                return;
            }
            place -= here;
        }
    }
}

/// 状態のないデバイス 1 つ。
#[derive(Debug, Clone, PartialEq)]
enum Map {
    Scale(Box<Scale>),
    Chord(Chord),
}

/// 続けて並ぶ、状態のないデバイス (チェーンの順)。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Maps(Vec<Map>);

impl Maps {
    /// 音の集まり `tones` を、順に加工したもの。
    pub(crate) fn apply(&self, mut tones: Tones) -> Tones {
        let mut next = Tones::EMPTY;
        for map in &self.0 {
            match map {
                Map::Scale(scale) => scale.apply(&tones, &mut next),
                Map::Chord(chord) => chord.apply(&tones, &mut next),
            }
            std::mem::swap(&mut tones, &mut next);
            next.clear();
        }
        tones
    }

    /// 1 つでも音を作るもとの高さの旗。
    fn heard(&self) -> u128 {
        let sounds = |pitch: &u8| !self.apply(Tones::one(*pitch, 127)).as_slice().is_empty();
        let pitches = (0..=127u8).filter(sounds);
        pitches.fold(0, |all, pitch| all | 1 << pitch)
    }
}

/// アルペジエーター 1 つと、その後ろの、次のアルペジエーター (なければ音源) までのデバイス。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ArpPart {
    pub(crate) id: DeviceId,
    pub(crate) arp: Arp,
    pub(crate) after: Maps,
}

/// トラックのチェーンの、音源の前の部分 (バイパスしていないもの。チェーンの順)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NoteChain {
    /// はじめのアルペジエーター (なければ音源) までのデバイス。
    pub(crate) head: Maps,
    pub(crate) arps: Vec<ArpPart>,
    /// `head` を通って、1 つでも音になる高さの旗。
    heard: u128,
    /// ノート 1 つが、`head` でいくつの音になるか (まんなかのド、いちばん強い音で数えた目安)。
    width: usize,
}

impl NoteChain {
    /// `devices` (音源の前に並ぶもの。チェーンの順) の、鳴らすときの形。
    pub(crate) fn of(devices: &[Device]) -> Self {
        let mut head = Maps::default();
        let mut arps: Vec<ArpPart> = Vec::new();
        for device in devices.iter().filter(|device| !device.bypassed) {
            let map = match &device.settings {
                DeviceSettings::Scale(own) => Map::Scale(Box::new(Scale::of(*own))),
                DeviceSettings::Chord(own) => Map::Chord(Chord::of(own)),
                DeviceSettings::Arpeggiator(own) => {
                    arps.push(ArpPart {
                        id: device.id,
                        arp: Arp::of(own),
                        after: Maps::default(),
                    });
                    continue;
                }
                _ => continue,
            };
            let part = arps.last_mut().map_or(&mut head, |part| &mut part.after);
            part.0.push(map);
        }
        Self {
            heard: if head.0.is_empty() {
                u128::MAX
            } else {
                head.heard()
            },
            width: head.apply(Tones::one(60, 127)).as_slice().len().max(1),
            head,
            arps,
        }
    }

    /// 何もしないチェーンか (もとのノートが、そのまま鳴る)。
    pub(crate) const fn is_empty(&self) -> bool {
        self.head.0.is_empty() && self.arps.is_empty()
    }

    /// 加工する前に断ったノート 1 つを、いくつの音として数えるか ([`crate::voices::Census::rejected`] は、加工したあとの数)。
    pub(crate) const fn width(&self) -> usize {
        self.width
    }

    /// 1 つでも音になる高さの旗。クリップの索引は、ほかの高さのノートを入れない ([`crate::plan::ClipPlan`]): 鳴らないノートは、
    /// 1 フレームに鳴らせる数を使わず、音声スレッドの仕事にもならない。
    pub(crate) const fn heard(&self) -> u128 {
        self.heard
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
