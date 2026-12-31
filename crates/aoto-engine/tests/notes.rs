//! ノートを加工するデバイス (スケール、コード、アルペジエーター) が鳴らす音を、定義から書いた遅い計算と、フレームごとに比べる。
//!
//! 期待値 ([`Reference`]) は、エンジンの部品を使わない。1 フレームずつ進み、そのフレームで起きた「鳴り始めた・離れた」の並びを、
//! チェーンのデバイスに前から 1 つずつ通す。どのデバイスも、前のデバイスが出した並びだけを見る。tick とフレームの対応は整数の式。
//!
//! # 契約 (ここの式が、その定義)
//!
//! - スケール: 移調してから、いちばん近いスケールの音 (同じ近さなら低いほう) に動かすか、外の音を捨てる。
//! - コード: もとの音のあとに、足す音を並べる。同じ高さは 1 つ (強いほう)。ノート番号の外は捨てる。
//! - アルペジエーター ([`Stage::pass`]): 前のデバイスの音を、鳴り始めてから離れるまで持つ。ステップの頭 (曲の頭から数えて、長さの整数倍) で、
//!   持っている音から選んで鳴らす。鳴るのは頭から、ステップの長さ × ゲート。
//!   - 1 度も読まれていない音は、離れても、次の頭で読むまで (長くても 1 ステップの長さ) 持つ。同じフレームで離れた音は、なかったことになる。
//!   - ホールドなら、離れた音も持つ。何も押さえていないところで次の音が来るか、同じ高さが来るまで。
//!   - 持つのは 32 個まで。離れた音、古い音から捨てる。
//! - クリップのノートも弾いた鍵も、同じ並びに入る。音はもとの入力を持ち続け、入力がなくなったら、そこから来た音だけが消える。
//! - 途中から: 頭出し・開始・起動では、前のクリップから来た音を捨て、そこで鳴っているノートを、過ぎた時刻つきで並びに入れる。
//!   何も鳴らしていないアルペジエーターは、いまのステップの途中から鳴らす。アルペジエーターの並びが変わったら、変わったところから後ろを
//!   同じように作り直す。
//!   並びの頭は、鳴っている音のうち、いちばん新しいものから数える。離れて、ホールドもされていない鍵は、入り直したフレームで離れたものも、数えない。
//! - 1 フレームの順は、離れる音が先、鳴り始める音が後。同じフレームで押して離した鍵は、なかったことになる。
//! - 古さは、鳴り始めたフレーム、弾いた鍵 (弾いた順)、クリップのノート (拍、並び順) の順。途中から入っても、同じ順で数える。
//! - 鳴らし始めるのは、クリップと鍵の合計で、加工したあとの数で 1 フレームに 32 個、128 フレームの区切りごとに 64 個まで。はじめの
//!   アルペジエーターに入るのも、別に数えて、同じ数まで (途中から入れ直すときは数えない)。超えたら、同じフレームの新しいほうが入る。
//! - 別の文書になったら、数えたものも、持っているものも、はじめから。踏んでいるペダルだけが残る。
//!
//! 落ちたら: 契約を意図して変えたなら、ここの式と docs/architecture.md も合わせる。

#![cfg(test)]

use aoto_core::{
    ArpStyle, BandSwitch, ChainPart, Clip, ClipId, Command, DelaySync, Device, DeviceId,
    DeviceKind, DeviceSettings, Filter, FollowDeed, FollowUnit, Generation, HostRef, Instrument,
    LaunchQuantize, MidiMessage, NoteId, ParamId, ParamValue, Range, SampleFrame, ScaleOutside,
    ScaleRoot, ScaleType, Session, SongPosition, TICKS_PER_BEAT,
};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::{Engine, Input};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use std::cell::Cell;

/// 低いレートにして、少ないフレームで、たくさんのステップとループの回を通る (999 BPM のいちばん速いステップは 40 フレーム)。
const RATE: u32 = 8_000;
/// トラック 1 本の、クリップの音と弾いた音のそれぞれが、同時に鳴らせる数。アルペジエーターが持てる数と、1 フレームに鳴らし始める数も同じ。
const VOICES: usize = 32;

// ---- 期待値 ----

/// 音 1 つ: 高さと強さ。
type Pair = (u8, u8);

/// 音の、もとの入力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// クリップのノートの、発音の拍 (クリップの頭からの tick)。
    Note(NoteId, i64),
    /// 何番めに押した鍵か。
    Key(usize),
}

impl Origin {
    const fn is_note(self) -> bool {
        matches!(self, Self::Note(..))
    }
}

/// 並びを通る音 1 つ。
#[derive(Debug, Clone, Copy)]
struct Tone {
    pitch: i32,
    velocity: u8,
    origin: Origin,
}

/// ステップの音は、作った順だけで数える。
const STEP: Place = (false, 0, 0, 0);

/// 高さが同じ音は、強いほうを残す。ノート番号の外は捨てる。
fn add(out: &mut Vec<Tone>, tone: Tone) {
    if !(0..=127).contains(&tone.pitch) {
        return;
    }
    match out.iter_mut().find(|own| own.pitch == tone.pitch) {
        Some(own) if own.velocity >= tone.velocity => {}
        Some(own) => *own = tone,
        None => out.push(tone),
    }
}

fn number(device: &Device, param: ParamId) -> f64 {
    let value = device.settings.get(param).and_then(ParamValue::number);
    f64::from(value.expect("a number"))
}

/// 整数の値。
#[expect(
    clippy::cast_possible_truncation,
    reason = "ここで使う値は、小さな数か、数十拍までの tick だけ"
)]
const fn integer(x: f64) -> i64 {
    x as i64
}

fn whole(x: f64) -> u64 {
    u64::try_from(integer(x)).expect("not negative")
}

fn small(x: f64) -> i32 {
    i32::try_from(integer(x)).expect("a small number")
}

fn semitones(device: &Device, param: ParamId) -> i32 {
    small(number(device, param))
}

fn scale(device: &Device, tones: &[Tone]) -> Vec<Tone> {
    let DeviceSettings::Scale(own) = device.settings else {
        panic!("a scale");
    };
    let inside = |pitch: i32| {
        let from_root = (pitch + 120 - i32::from(own.scale_root.semitones())) % 12;
        let degrees = own.scale_type.degrees();
        degrees.iter().any(|degree| i32::from(*degree) == from_root)
    };
    let mut out = Vec::new();
    for tone in tones {
        let moved = tone.pitch + semitones(device, ParamId::ScaleTranspose);
        if !(0..=127).contains(&moved) {
            continue;
        }
        let target = match own.scale_outside {
            ScaleOutside::Drop => Some(moved).filter(|pitch| inside(*pitch)),
            ScaleOutside::Nearest => (0..=127)
                .filter(|pitch| inside(*pitch))
                .min_by_key(|pitch| ((pitch - moved).abs(), *pitch)),
        };
        if let Some(pitch) = target {
            add(&mut out, Tone { pitch, ..*tone });
        }
    }
    out
}

fn chord(device: &Device, tones: &[Tone]) -> Vec<Tone> {
    let params = DeviceKind::Chord.params();
    let mut out = Vec::new();
    for tone in tones {
        add(&mut out, *tone);
        for pair in params.chunks(2) {
            let (up, factor) = (semitones(device, pair[0]), number(device, pair[1]));
            if up != 0 && factor > 0.0 {
                let velocity = f64::from(tone.velocity) * factor;
                let velocity = whole(velocity.round().clamp(1.0, 127.0));
                let added = Tone {
                    pitch: tone.pitch + up,
                    velocity: u8::try_from(velocity).expect("1 to 127"),
                    ..*tone
                };
                add(&mut out, added);
            }
        }
    }
    out
}

fn arp_of(device: &Device) -> aoto_core::ArpeggiatorSettings {
    let DeviceSettings::Arpeggiator(own) = device.settings else {
        panic!("an arpeggiator");
    };
    own
}

fn holds(device: &Device) -> bool {
    arp_of(device).arp_hold == BandSwitch::Enabled
}

fn step_ticks(device: &Device) -> i64 {
    let beats = arp_of(device).arp_rate.beats().expect("a length");
    integer((beats * TICKS_PER_BEAT as f64).round())
}

fn gate_ticks(device: &Device) -> i64 {
    let step = step_ticks(device) as f64;
    integer((step * number(device, ParamId::ArpGate)).round()).max(1)
}

/// 並びの `place` 番めの音。並びを、実際に並べて作る。
fn picked(device: &Device, tones: &[Tone], place: u64) -> Vec<Tone> {
    let own = arp_of(device);
    let octaves = semitones(device, ParamId::ArpOctaves);
    let mut tones = tones.to_vec();
    let up = |octave: i32, tones: &[Tone]| -> Vec<Tone> {
        let raised = tones.iter().map(|tone| Tone {
            pitch: tone.pitch + 12 * octave,
            ..*tone
        });
        raised.filter(|tone| tone.pitch <= 127).collect()
    };
    if own.arp_style == ArpStyle::Chord {
        let octave = place % u64::try_from(octaves).expect("octaves");
        return up(i32::try_from(octave).expect("small"), &tones);
    }
    if own.arp_style != ArpStyle::Played {
        tones.sort_by_key(|tone| tone.pitch);
    }
    let mut line: Vec<Tone> = (0..octaves).flat_map(|octave| up(octave, &tones)).collect();
    match own.arp_style {
        ArpStyle::Down => line.reverse(),
        ArpStyle::UpDown => {
            let back: Vec<_> = line.iter().rev().skip(1).copied().collect();
            // 端の音は 1 度ずつ。
            line.extend(back.iter().take(back.len().saturating_sub(1)));
        }
        _ => {}
    }
    if line.is_empty() {
        return Vec::new();
    }
    let place = match own.arp_style {
        ArpStyle::Random => aoto_test_scatter(whole(number(device, ParamId::ArpSeed)), place),
        _ => place,
    };
    vec![line[usize::try_from(place % line.len() as u64).expect("in the line")]]
}

/// `SplitMix64` (公開されている式) に、種と番号を 1 つの数にして入れたもの。
fn aoto_test_scatter(seed: u64, place: u64) -> u64 {
    let mut z = ((seed * (1 << 32)) ^ place).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// 何が終わったら離れるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    Origin(Origin),
    /// このアルペジエーターの、このステップ。
    Step(DeviceId, u64),
}

/// 並びを通る出来事。`on` は、鳴り始めた時刻 (そのフレームの頭)。
#[derive(Debug, Clone)]
enum Event {
    On(Cause, i64, Vec<Tone>, Place),
    Off(Cause),
}

/// 同じフレームに鳴り始めた音の、古い順: クリップのノートか、弾いた番号か拍、並び順、作った音の順。
type Place = (bool, i64, usize, usize);

#[expect(
    clippy::struct_excessive_bools,
    reason = "定義に出てくる条件を、そのまま並べる"
)]
#[derive(Debug, Clone, Copy)]
struct Held {
    cause: Cause,
    on: i64,
    place: Place,
    tone: Tone,
    down: bool,
    read: bool,
    latched: bool,
    fresh: bool,
}

impl Held {
    /// 捨てる順。離れたものが先、同じなら古いものが先。
    const fn rank(&self) -> (bool, i64, Place) {
        (self.down, self.on, self.place)
    }
}

fn renew(last: &mut [Option<i64>; 2], own: &Held) {
    let last = &mut last[usize::from(!own.tone.origin.is_note())];
    *last = (*last).max(Some(own.on));
}

impl Event {
    /// 状態のないデバイスを通す。
    fn map(&mut self, device: &Device) {
        if let Self::On(_, _, tones, _) = self {
            *tones = match device.kind() {
                DeviceKind::Scale => scale(device, tones),
                _ => chord(device, tones),
            };
        }
    }
}

/// アルペジエーター 1 つ。
#[derive(Debug, Clone)]
struct Stage {
    id: DeviceId,
    held: Vec<Held>,
    /// クリップと鍵のそれぞれから、いちばん新しい音が来た時刻。
    last: [Option<i64>; 2],
    /// 鳴らしている音: 頭、離れる時刻、音。
    sounding: Option<(i64, i64, Vec<Tone>)>,
    steps: u64,
}

impl Stage {
    const fn new(id: DeviceId) -> Self {
        Self {
            id,
            held: Vec::new(),
            last: [None; 2],
            sounding: None,
            steps: 0,
        }
    }

    fn take(&mut self, event: &Event, hold: bool) {
        match event {
            Event::On(cause, on, tones, place) => {
                for (nth, tone) in tones.iter().enumerate() {
                    self.held.push(Held {
                        cause: *cause,
                        on: *on,
                        place: (place.0, place.1, place.2, nth),
                        tone: *tone,
                        down: true,
                        read: false,
                        latched: false,
                        fresh: true,
                    });
                    // 1 つ多くなったら、いちばん先に捨てるものを。
                    if self.held.len() > VOICES {
                        let ranks = self.held.iter().map(Held::rank).enumerate();
                        let (first, _) = ranks.min_by_key(|(_, rank)| *rank).expect("some");
                        self.held.remove(first);
                    }
                }
            }
            Event::Off(cause) => {
                for own in &mut self.held {
                    if own.cause == *cause && own.down {
                        (own.down, own.latched) = (false, hold);
                    }
                }
                self.held.retain(|own| own.down || own.latched || !own.read);
            }
        }
    }

    /// このフレームで来た音を、押さえている音に加える。
    fn settle(&mut self) {
        let (new, mut old): (Vec<Held>, Vec<Held>) = self.held.iter().partition(|own| own.fresh);
        if new.is_empty() {
            return;
        }
        if !old.iter().any(|own| own.down) {
            // 何も押さえていないところで弾いた: ホールドしていた音は、ここまで。まだ読んでいなければ、1 度は読む。
            old.retain(|own| !own.read);
            for own in &mut old {
                own.latched = false;
            }
            self.last = [None; 2];
            for own in &old {
                renew(&mut self.last, own);
            }
        }
        old.retain(|own| !(own.latched && new.iter().any(|new| new.tone.pitch == own.tone.pitch)));
        for own in &new {
            renew(&mut self.last, own);
        }
        old.extend(new.into_iter().map(|own| Held {
            fresh: false,
            ..own
        }));
        old.sort_by_key(|own| (own.on, own.tone.pitch, own.place));
        self.held = old;
    }

    /// `head` のステップで鳴らす音。
    fn chosen(&self, device: &Device, head: i64, last: [Option<i64>; 2]) -> Vec<Tone> {
        let mut tones = Vec::new();
        let mut started: Vec<&Held> = self.held.iter().filter(|own| own.on <= head).collect();
        started.sort_by_key(|own| (own.on, own.tone.pitch, own.place));
        for own in started {
            add(&mut tones, own.tone);
        }
        let step = step_ticks(device);
        let from = match arp_of(device).arp_retrigger {
            BandSwitch::Enabled => last[0].max(last[1]).map_or(0, |last| up_to(last, step)),
            BandSwitch::Disabled => 0,
        };
        let place = (head - from) / step;
        // 0 より前のステップは、大きな番号 (2 の補数) で数える。
        picked(device, &tones, place.cast_unsigned())
    }

    fn drop(&mut self, whose: impl Fn(Origin) -> bool) {
        self.held.retain(|own| !whose(own.tone.origin));
        if let Some((_, _, tones)) = &mut self.sounding {
            tones.retain(|tone| !whose(tone.origin));
            if tones.is_empty() {
                self.sounding = None;
            }
        }
    }

    fn end(&mut self, out: &mut Vec<Event>) {
        if self.sounding.take().is_some() {
            out.push(Event::Off(Cause::Step(self.id, self.steps)));
        }
    }

    /// ステップの長さのあいだ頭が来なかった、離れた音を捨てる。
    fn expire(&mut self, step: i64, now: i64) {
        self.held
            .retain(|own| own.down || own.read || own.latched || own.on + step > now);
    }

    /// 頭が `now` 以上 `next` 未満の時刻のフレーム 1 つ。`events` を受け取って、次に渡す出来事を返す。
    fn pass(&mut self, device: &Device, events: &[Event], now: i64, next: i64) -> Vec<Event> {
        for event in events {
            self.take(event, holds(device));
        }
        self.settle();
        let mut out = Vec::new();
        if self
            .sounding
            .as_ref()
            .is_some_and(|(_, off, _)| *off < next)
        {
            self.end(&mut out);
        }
        let step = step_ticks(device);
        let first = up_to(now, step);
        for head in (first..next).step_by(usize::try_from(step).expect("ticks")) {
            self.expire(step, head);
            if self.held.is_empty() {
                continue;
            }
            self.end(&mut out);
            let off = head + gate_ticks(device);
            if off >= next {
                let tones = self.chosen(device, head, self.last);
                if !tones.is_empty() {
                    self.steps += 1;
                    let cause = Cause::Step(self.id, self.steps);
                    out.push(Event::On(cause, now, tones.clone(), STEP));
                    self.sounding = Some((head, off, tones));
                }
            }
            self.held.iter_mut().for_each(|own| own.read = true);
            self.held.retain(|own| own.down || own.latched);
        }
        self.expire(step, next - 1);
        out
    }
}

/// `at` 以上の、最初の `step` の整数倍。
const fn up_to(at: i64, step: i64) -> i64 {
    (at + step - 1).div_euclid(step) * step
}

/// もとのノートの、ある回の発音 1 つ。時刻はクリップの頭からの tick。
#[derive(Debug, Clone, Copy)]
struct Occurrence {
    on: i64,
    off: i64,
    id: NoteId,
    index: usize,
    pitch: u8,
    velocity: u8,
}

fn round(beats: f64) -> i64 {
    integer((beats * TICKS_PER_BEAT as f64).round())
}

fn length_of(clip: &Clip) -> i64 {
    round(clip.length_beats).max(i64::try_from(TICKS_PER_BEAT / 480).expect("ticks"))
}

/// `from` 以上 `until` 未満にかかる回の、すべての発音。起きる順。
fn occurrences(clip: &Clip, from: i64, until: i64) -> Vec<Occurrence> {
    let length = length_of(clip);
    let mut all = Vec::new();
    for pass in (from / length - 1).max(0)..=until / length {
        let base = pass * length;
        let mut here = Vec::new();
        for (index, note) in clip.notes().iter().enumerate() {
            let start = round(note.start);
            let end = (start + round(note.length).max(1)).min(length);
            if start < length {
                here.push(Occurrence {
                    on: base + start,
                    off: base + end,
                    id: note.id,
                    index,
                    pitch: note.pitch,
                    velocity: note.velocity,
                });
            }
        }
        here.sort_by_key(|own| own.on);
        all.extend(here);
    }
    all
}

/// 鳴っている発音 1 つ。
#[derive(Debug, Clone, Copy)]
struct Voice {
    cause: Cause,
    /// 加工のないチェーンで鳴った音は、ノートそのもの: ノートの高さを変えると、ついていく。
    plain: bool,
    tone: Tone,
}

impl Voice {
    /// 高さと強さ、もとの入力。
    fn heard(&self) -> (Pair, Input) {
        let pitch = u8::try_from(self.tone.pitch).expect("a pitch");
        let from = match self.tone.origin {
            Origin::Note(id, _) => Input::Note(id),
            Origin::Key(id) => Input::Key(id as u64 + 1),
        };
        ((pitch, self.tone.velocity), from)
    }
}

/// `counted` のフレームに鳴り始めた音があるとき、フレーム `frame` にあといくつ入るか。
fn room(counted: &mut Vec<u64>, frame: u64) -> usize {
    counted.retain(|own| own / 128 == frame / 128 || own + 128 > frame);
    let here = counted.iter().filter(|own| **own == frame).count();
    let window = counted.iter().filter(|own| **own / 128 == frame / 128);
    (32 - here).min(64 - window.count())
}

/// 押さえている鍵 1 つ。
#[derive(Debug, Clone, Copy)]
struct Key {
    id: usize,
    source: LiveSource,
    channel: u8,
    number: u8,
    velocity: u8,
    /// 指で押さえているか (偽なら、ペダルだけ)。
    down: bool,
    on: i64,
    /// アームしたトラックに届いたか。
    heard: bool,
}

/// 位置の分母: 1 tick は、これだけの大きさ。
const SCALE: i64 = 60 * RATE as i64;

/// フレームを 1 つずつ進む、遅い計算。
struct Reference {
    /// 曲の位置 (tick × [`SCALE`]) と、最後に位置かテンポが変わったところの時刻 (それより前のフレームには、いまの時計を伸ばさない)。
    song: i64,
    anchor: i64,
    /// 止まっているあいだの、弾いた音の時計。
    free: i64,
    rolling: bool,
    bpm: i64,
    clips: Vec<Clip>,
    /// 鳴っているクリップ (シーンの番号) と、その頭がある曲の位置。
    playing: Option<(ClipId, i64)>,
    /// 次のフレームで起動するか (シーンの番号)、止める (`None`) か。
    pending: Vec<Option<ClipId>>,
    looped: Option<(i64, i64)>,
    armed: bool,
    chain: Vec<Device>,
    stages: Vec<Stage>,
    keys: Vec<Key>,
    pedals: [Option<LiveSource>; 16],
    struck: Vec<(LiveSource, u8)>,
    /// クリップから来た音と、鍵から来た音の発音。
    voices: [Vec<Voice>; 2],
    /// 音源に届いた音のフレーム。すべてと、上限が数えるもの (ノートのデバイスを通った音)。
    started: Vec<u64>,
    counted: Vec<u64>,
    /// はじめのアルペジエーターに入った音のフレーム。
    taken: Vec<u64>,
    /// 横取りされた音と、そのフレーム。
    stolen: Vec<(u64, (Pair, Input))>,
    /// 次に書くフレームで鳴り始める鍵。
    pressed: Vec<usize>,
    /// 途中から入れ直して、次に書くフレームで鳴る音 (アルペジエーターのないチェーン)。
    returning: Vec<Event>,
    /// 上限を超えて、鳴らさなかったことがあるか。
    crowded: bool,
    /// クリップに入り直したフレーム。
    entered: Option<u64>,
    frame: u64,
}

fn chain_of(session: &Session) -> Vec<Device> {
    let track = &session.project().tracks[0];
    let devices = track.part(ChainPart::Notes).iter();
    devices.filter(|own| !own.bypassed).copied().collect()
}

impl Reference {
    fn new(session: &Session) -> Self {
        let mut own = Self {
            song: 0,
            anchor: 0,
            free: 0,
            rolling: false,
            bpm: 0,
            clips: Vec::new(),
            playing: None,
            pending: Vec::new(),
            looped: None,
            armed: false,
            chain: Vec::new(),
            stages: Vec::new(),
            keys: Vec::new(),
            pedals: [None; 16],
            struck: Vec::new(),
            voices: [Vec::new(), Vec::new()],
            started: Vec::new(),
            counted: Vec::new(),
            taken: Vec::new(),
            stolen: Vec::new(),
            pressed: Vec::new(),
            returning: Vec::new(),
            crowded: false,
            entered: None,
            frame: 0,
        };
        own.read(session);
        let arps = own.chain.iter().filter(|own| is_arp(own));
        own.stages = arps.map(|device| Stage::new(device.id)).collect();
        own.playing = started(session).map(|clip| (clip, 0));
        own.rolling = own.playing.is_some();
        own
    }

    fn read(&mut self, session: &Session) {
        let project = session.project();
        self.bpm = integer(project.tempo_at_start());
        self.clips = project.tracks[0].clips.iter().flatten().cloned().collect();
        // トラックから出たクリップは、消したのと同じに止まり、待っている起動も取り消される。戻ってきても、ひとりでには鳴らない。
        // トラックの中で移っても、同じクリップ。
        let here = |clip: ClipId| self.clips.iter().any(|own| own.id == clip);
        self.playing = self.playing.filter(|(clip, _)| here(*clip));
        self.pending.retain(|own| own.is_none_or(here));
        self.chain = chain_of(session);
        self.armed = project.tracks[0].strip.armed;
        let range = project.transport.loop_range.active();
        self.looped = range.map(|range| {
            let tick = |at: aoto_core::Beats| i64::try_from(at.ticks()).expect("ticks");
            (tick(range.start()), tick(range.end()))
        });
    }

    const fn clock(&self) -> i64 {
        if self.rolling {
            self.song
        } else {
            self.free
        }
    }

    /// 流れの時計の、いまのフレームの頭から `ahead` フレームあとの時刻。
    fn tick(&self, ahead: i64) -> i64 {
        let at = (self.clock() + ahead * self.pace()).div_euclid(SCALE);
        if self.rolling {
            at.max(self.anchor)
        } else {
            at
        }
    }

    fn pace(&self) -> i64 {
        self.bpm * i64::try_from(TICKS_PER_BEAT).expect("ticks")
    }

    /// 曲の時刻 `at` を含むフレームの頭の時刻。
    fn floor(&self, at: i64) -> i64 {
        if at < self.anchor {
            return at;
        }
        // 近くまで飛んでから、1 フレームずつ。
        let far = (self.tick(0) - at) * SCALE / self.pace();
        let mut back = (far - 2).max(0);
        while self.tick(-back) > at {
            back += 1;
        }
        self.tick(-back)
    }

    fn shift(&mut self, by: i64) {
        self.keys.iter_mut().for_each(|key| key.on += by);
        for stage in &mut self.stages {
            stage.held.iter_mut().for_each(|own| own.on += by);
            stage.last = stage.last.map(|last| Some(last? + by));
            if let Some((head, off, _)) = &mut stage.sounding {
                (*head, *off) = (*head + by, *off + by);
            }
        }
    }

    /// 鳴っているクリップと、その時計の、いまと次のフレームの頭。
    fn clip(&self) -> Option<(&Clip, i64, i64, i64)> {
        let (clip, origin) = self.playing.filter(|_| self.rolling)?;
        let at = |ahead: i64| {
            (self.song + ahead * self.pace() - origin)
                .div_euclid(SCALE)
                .max(0)
        };
        let clip = self.clips.iter().find(|own| own.id == clip)?;
        Some((clip, origin, at(0), at(1)))
    }

    /// `events` を、`from` 番めのアルペジエーターの後ろから (`None` なら頭から) 音源まで、いまのフレームで通す。
    /// `midway` なら、途中から入れる: アルペジエーターは、何も鳴らしていなければ、いまのステップの途中から鳴らす。
    fn flow(&mut self, from: Option<usize>, mut events: Vec<Event>, midway: bool) {
        let (now, next) = (self.tick(0), self.tick(1));
        let chain = self.chain.clone();
        let mut arps = 0;
        for device in &chain {
            if device.kind() == DeviceKind::Arpeggiator {
                arps += 1;
                if from.is_some_and(|from| arps <= from + 1) {
                    continue;
                }
                let mut stage = self.stages[arps - 1].clone();
                events = if midway {
                    self.enter(&mut stage, device, &events, (now, next))
                } else {
                    stage.pass(device, &events, now, next)
                };
                self.stages[arps - 1] = stage;
                continue;
            }
            // 頭のデバイスは、上限を数えるときに通してある ([`Reference::intake`])。
            if arps <= from.unwrap_or(0) {
                continue;
            }
            for event in &mut events {
                event.map(device);
            }
        }
        self.sound(&events);
    }

    /// 途中から入れた `events` を持ち、何も鳴らしていなければ、いまのステップの途中から鳴らす。
    fn enter(
        &self,
        stage: &mut Stage,
        device: &Device,
        events: &[Event],
        (now, next): (i64, i64),
    ) -> Vec<Event> {
        let mut any = false;
        for event in events {
            any |= matches!(event, Event::On(_, _, tones, _) if !tones.is_empty());
            stage.take(event, holds(device));
        }
        let head = now.div_euclid(step_ticks(device)) * step_ticks(device);
        if !any || head == now {
            return Vec::new();
        }
        let mut last = stage.last;
        for own in stage.held.iter_mut().filter(|own| own.on <= head) {
            renew(&mut last, own);
            own.read |= own.fresh;
        }
        let off = head + gate_ticks(device);
        if stage.sounding.is_some() || off < next {
            return Vec::new();
        }
        let tones = stage.chosen(device, head, last);
        if tones.is_empty() {
            return Vec::new();
        }
        stage.steps += 1;
        stage.sounding = Some((head, off, tones.clone()));
        let cause = Cause::Step(stage.id, stage.steps);
        vec![Event::On(cause, self.floor(head), tones, STEP)]
    }

    /// 音源に届いた出来事を、発音にする。
    fn sound(&mut self, events: &[Event]) {
        let plain = self.chain.is_empty();
        // 見るのは、`hurried` の 1 ms だけ。
        self.started.retain(|own| own + 128 > self.frame);
        for event in events {
            match event {
                Event::Off(cause) => {
                    let voices = self.voices.iter_mut();
                    voices.for_each(|own| own.retain(|voice| voice.cause != *cause));
                }
                Event::On(cause, _, tones, _) => {
                    let kept = if plain {
                        tones.len()
                    } else {
                        room(&mut self.counted, self.frame).min(tones.len())
                    };
                    self.crowded |= kept < tones.len();
                    for tone in &tones[tones.len() - kept..] {
                        self.started.push(self.frame);
                        if !plain {
                            self.counted.push(self.frame);
                        }
                        let voices = &mut self.voices[usize::from(!tone.origin.is_note())];
                        voices.push(Voice {
                            cause: *cause,
                            plain,
                            tone: *tone,
                        });
                        // 横取りされるのは、いちばん古いもの。
                        if voices.len() > VOICES {
                            self.stolen.push((self.frame, voices.remove(0).heard()));
                        }
                    }
                }
            }
        }
    }

    /// 1 ms のあいだに 32 個を超えて鳴らし始めたか。横取りで消えていく音の置き場がなくなると、鳴らせない音が出る
    /// (`tests/voices.rs` が見る)。それがどれかは、余韻の長さで決まり、ここでは数えない。
    fn hurried(&self) -> bool {
        let just = self.started.iter().filter(|own| **own + 9 >= self.frame);
        just.count() > VOICES
    }

    /// 音 1 つを、はじめのアルペジエーター (なければ音源) まで通す。
    fn headed(&self, mut event: Event) -> Event {
        for device in self.chain.iter().take_while(|own| !is_arp(own)) {
            event.map(device);
        }
        event
    }

    /// このフレームで鳴り始める `events` のうち、上限に入るもの。新しいほうから入れ、入りきらない音は、古いほうの音から捨てる。
    fn intake(&mut self, events: Vec<Event>) -> Vec<Event> {
        let mut events: Vec<Event> = events.into_iter().map(|own| self.headed(own)).collect();
        events.sort_by_key(|own| match own {
            Event::On(_, on, _, place) => (*on, *place),
            Event::Off(_) => panic!("離れる音は、先に通す"),
        });
        if self.chain.is_empty() {
            return events;
        }
        let stepped = !self.stages.is_empty();
        let counted = if stepped {
            &mut self.taken
        } else {
            &mut self.counted
        };
        let mut left = room(counted, self.frame);
        for event in events.iter_mut().rev() {
            let Event::On(_, _, tones, _) = event else {
                continue;
            };
            let kept = left.min(tones.len());
            self.crowded |= kept < tones.len();
            tones.drain(..tones.len() - kept);
            left -= kept;
            if stepped {
                self.taken.extend(std::iter::repeat_n(self.frame, kept));
            }
        }
        events
    }

    /// `whose` の入力から来た音を、すべて捨てる。
    fn drop(&mut self, whose: impl Fn(Origin) -> bool) {
        self.stages.iter_mut().for_each(|stage| stage.drop(&whose));
        for voices in &mut self.voices {
            voices.retain(|voice| !whose(voice.tone.origin));
        }
    }

    /// クリップに入り直す: 前のクリップから来た音を捨てる。
    fn leave(&mut self) {
        self.drop(Origin::is_note);
        self.returning
            .retain(|own| matches!(own, Event::On(Cause::Origin(Origin::Key(_)), ..)));
        self.stages
            .iter_mut()
            .for_each(|stage| stage.last[0] = None);
        self.entered = self.clip().map(|_| self.frame);
        self.recount();
    }

    /// クリップに入り直したフレームなら、並びの頭を決めるのは、いまも持っている鍵だけ。そのフレームで離れた鍵は、もう持っていない。
    fn recount(&mut self) {
        if self.entered == Some(self.frame) {
            for stage in &mut self.stages {
                let keys = stage.held.iter().filter(|own| !own.tone.origin.is_note());
                stage.last[1] = keys.map(|own| own.on).max();
            }
        }
    }

    /// 鳴っている途中のクリップのノート。
    fn under_way(&self) -> Vec<Event> {
        let Some((clip, origin, at, next)) = self.clip() else {
            return Vec::new();
        };
        let mut all = occurrences(clip, at, next);
        all.retain(|own| own.on < at && own.off >= next);
        let song = |on: i64| self.floor((on * SCALE + origin).div_euclid(SCALE));
        all.iter().map(|own| own.starts(song(own.on))).collect()
    }

    /// 別の文書 `session` になった。フレームの番号、弾いた数、踏んでいるペダルは続く。
    fn swap(&mut self, session: &Session) {
        *self = Self {
            pedals: self.pedals,
            struck: std::mem::take(&mut self.struck),
            frame: self.frame,
            crowded: self.crowded,
            ..Self::new(session)
        };
    }

    /// 編集したあとの `session` に合わせる。
    fn edit(&mut self, session: &Session, act: &Act) {
        let (before, was) = (self.tick(0), (self.armed, self.bpm));
        let arps = |chain: &[Device]| -> Vec<DeviceId> {
            chain
                .iter()
                .filter(|own| is_arp(own))
                .map(|own| own.id)
                .collect()
        };
        let old = arps(&self.chain);
        self.read(session);
        let mut again = false;
        match act {
            Act::Edit(Command::TransportSeek {
                position: SongPosition::Beats(beats),
            }) => {
                self.song = round(*beats) * SCALE;
                self.anchor = round(*beats);
                again = true;
            }
            Act::Edit(Command::TransportStart) => {
                again = true;
                if !self.rolling {
                    self.anchor = self.song.div_euclid(SCALE);
                }
                self.rolling = true;
            }
            Act::Edit(Command::TransportStop) if self.rolling => {
                self.free = before * SCALE;
                self.rolling = false;
            }
            // 止まっているところで止めると、頭に戻る。
            Act::Edit(Command::TransportStop) => {
                (self.song, self.anchor) = (0, 0);
                again = true;
            }
            Act::Launch(scene) => {
                let slots = &session.project().tracks[0].clips;
                let clip = |scene: usize| slots[scene].as_ref().expect("a clip").id;
                self.pending = vec![scene.map(clip)];
            }
            _ => {}
        }
        if was.1 != self.bpm && self.rolling {
            self.anchor = self.tick(0);
        }
        self.shift(self.tick(0) - before);
        if was.0 && !self.armed {
            self.drop(|own| !own.is_note());
            self.keys.iter_mut().for_each(|key| key.heard = false);
            self.pressed.clear();
        }
        let same = !again && self.clip().is_some();
        if !same {
            self.leave();
        }
        self.adopt(&old, &arps(&self.chain), same);
    }

    /// アルペジエーターの並びが `old` から `new` になった。クリップは、`same` なら続けて鳴っている。
    fn adopt(&mut self, old: &[DeviceId], new: &[DeviceId], same: bool) {
        let kept = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let changed = old != new;
        if changed {
            self.voices = [Vec::new(), Vec::new()];
            self.stages.truncate(kept);
            self.stages
                .extend(new[kept..].iter().map(|id| Stage::new(*id)));
        }
        // ホールドを切った。
        let held: Vec<bool> = self
            .chain
            .iter()
            .filter(|own| is_arp(own))
            .map(holds)
            .collect();
        for (stage, hold) in self.stages.iter_mut().zip(held) {
            if !hold {
                stage
                    .held
                    .retain(|own| own.down || !own.latched || !own.read);
                stage.held.iter_mut().for_each(|own| own.latched = false);
            }
        }
        if same {
            self.follow_notes();
        }
        let mut entering = Vec::new();
        if !same || (changed && kept == 0) {
            entering = self.under_way();
        }
        if changed && kept == 0 {
            for key in self.keys.iter().filter(|key| key.heard) {
                entering.push(key.strikes());
            }
        }
        if self.stages.is_empty() {
            self.returning.extend(entering);
        } else {
            // 古い順に入れる: 持てる数を超えたら、新しいほうが残る。
            let mut entering: Vec<Event> =
                entering.into_iter().map(|own| self.headed(own)).collect();
            entering.sort_by_key(|own| match own {
                Event::On(_, on, _, place) => (*on, *place),
                Event::Off(_) => panic!("鳴り始める音だけ"),
            });
            self.flow(None, entering, true);
        }
        if changed && kept > 0 {
            let stage = &self.stages[kept - 1];
            if let Some((head, _, tones)) = &stage.sounding {
                let cause = Cause::Step(stage.id, stage.steps);
                // いまのステップを途中から鳴らしたばかりなら、もう渡してある。
                let on = self.floor(*head);
                let event = Event::On(cause, on, tones.clone(), STEP);
                if !self.passed(kept, cause) {
                    self.flow(Some(kept - 1), vec![event], true);
                }
            }
        }
    }

    /// 作り直した `kept` 番めから後ろに、`cause` の音がもう届いているか。
    fn passed(&self, kept: usize, cause: Cause) -> bool {
        match self.stages.get(kept) {
            Some(stage) => stage.held.iter().any(|own| own.cause == cause),
            None => self.voices.iter().flatten().any(|own| own.cause == cause),
        }
    }

    /// 続けて鳴らしているクリップのノートが変わった: 消えたか、いまは鳴っていないはずのノートは離れる。
    fn follow_notes(&mut self) {
        let Some((clip, _, at, next)) = self.clip() else {
            return;
        };
        let all = occurrences(clip, at, next);
        let find = |id| {
            let mut own = all.iter().filter(|own| own.id == id);
            own.find(|own| own.on < at && at <= own.off).copied()
        };
        let mut gone = Vec::new();
        let moved = |cause: &mut Cause| -> bool {
            let Cause::Origin(Origin::Note(id, on)) = cause else {
                return true;
            };
            if let Some(new) = find(*id) {
                *on = new.on;
            }
            find(*id).is_some()
        };
        if let Some(stage) = self.stages.first_mut() {
            for own in stage.held.iter_mut().filter(|own| own.down) {
                // 並ぶ順は、鳴り始めたときのまま: 添字は文書ごとに変わり、もう消えたノートの添字とは比べられない。
                let still = moved(&mut own.cause);
                if !still {
                    gone.push(Event::Off(own.cause));
                }
            }
        }
        self.voices[0].retain_mut(|own| {
            let still = moved(&mut own.cause);
            if let (true, Cause::Origin(Origin::Note(id, _))) = (own.plain, own.cause) {
                own.tone.pitch = find(id).map_or(0, |new| new.pitch.into());
            }
            still
        });
        let hold = self.chain.iter().find(|own| is_arp(own)).is_some_and(holds);
        for event in gone {
            self.stages[0].take(&event, hold);
        }
    }

    /// 1 フレーム進む。`deeds` は、その頭で弾いたもの。
    fn advance(&mut self, deeds: &[LiveDeed]) {
        for deed in deeds {
            self.play(*deed);
        }
        self.recount();
        if let Some((start, end)) = self.looped.filter(|_| self.rolling) {
            if self.tick(0) <= end && end < self.tick(1) {
                let by = end - start;
                self.song -= by * SCALE;
                self.anchor = start;
                self.playing = self
                    .playing
                    .map(|(scene, origin)| (scene, origin - by * SCALE));
                self.shift(-by);
            }
        }
        if let Some(next) = self.pending.pop_if(|_| self.rolling) {
            // 折り返したフレームの頭は、本当はループの始まりより少し手前。待たない起動は、そこから数える。
            let head = self.song.div_euclid(SCALE);
            self.playing = next.map(|clip| (clip, head * SCALE));
            self.leave();
        }
        let mut events = Vec::new();
        let mut begun = std::mem::take(&mut self.returning);
        if let Some((clip, _, at, next)) = self.clip() {
            let all = occurrences(clip, at, next);
            let ends = |own: &Occurrence| at <= own.off && own.off < next && own.on < at;
            for own in all.iter().filter(|own| ends(own)) {
                events.push(Event::Off(Cause::Origin(Origin::Note(own.id, own.on))));
            }
            let now = self.tick(0);
            for own in &all {
                if at <= own.on && own.on < next && own.off >= next {
                    begun.push(own.starts(now));
                }
            }
        }
        let pressed = std::mem::take(&mut self.pressed);
        let pressed = self.keys.iter().filter(|key| pressed.contains(&key.id));
        begun.extend(pressed.map(Key::strikes));
        events.extend(self.intake(begun));
        self.flow(None, events, false);
        self.frame += 1;
        if self.rolling {
            self.song += self.pace();
        } else {
            self.free += self.pace();
        }
    }

    fn play(&mut self, deed: LiveDeed) {
        let mut lifted = Vec::new();
        match deed {
            LiveDeed::Release(source) => {
                lifted = self.lift(|key| key.source == source);
                for channel in 0..16u8 {
                    if self.pedals[usize::from(channel)] == Some(source) {
                        self.pedals[usize::from(channel)] = None;
                        lifted.extend(self.lift(|key| key.channel == channel && !key.down));
                    }
                }
                let struck = self.struck.clone();
                let gone = |id: usize| struck[id].0 == source;
                self.drop(|own| matches!(own, Origin::Key(id) if gone(id)));
            }
            LiveDeed::ReleaseAll | LiveDeed::Pad { .. } => panic!("使わない"),
            LiveDeed::Message { source, message } => match message {
                MidiMessage::NoteOn {
                    channel,
                    key,
                    velocity,
                } => {
                    let held = self.keys.iter().any(|own| own.heard)
                        || self.stages.iter().any(|own| !own.held.is_empty());
                    lifted = self.lift(|own| {
                        (own.source, own.channel, own.number) == (source, channel, key)
                    });
                    if self.keys.len() == VOICES {
                        // 鍵の表がいっぱい: ペダルだけで伸びている鍵、古い鍵の順に離す。
                        let first = self.keys.iter().min_by_key(|own| (own.down, own.id));
                        let first = first.expect("a key").id;
                        lifted.extend(self.lift(|own| own.id == first));
                    }
                    for id in lifted.drain(..) {
                        self.let_go(id);
                    }
                    if !self.rolling && !held {
                        let by = -self.tick(0);
                        self.free = 0;
                        self.shift(by);
                    }
                    let own = Key {
                        id: self.struck.len(),
                        source,
                        channel,
                        number: key,
                        velocity,
                        down: true,
                        on: self.tick(0),
                        heard: self.armed,
                    };
                    self.struck.push((source, channel));
                    self.keys.push(own);
                    // ノートのデバイスのないトラックでは、弾いたときに鳴る: 同じフレームのうちに離しても、置き場は取ったあと。
                    if self.armed && self.chain.is_empty() {
                        self.sound(&[own.strikes()]);
                    } else if self.armed {
                        self.pressed.push(own.id);
                    }
                }
                MidiMessage::NoteOff { channel, key } => {
                    let same =
                        |own: &Key| (own.source, own.channel, own.number) == (source, channel, key);
                    if self.pedals[usize::from(channel)].is_some() {
                        let keys = self.keys.iter_mut().filter(|own| same(own));
                        keys.for_each(|own| own.down = false);
                    } else {
                        lifted = self.lift(same);
                    }
                }
                MidiMessage::Control { channel, value, .. } => {
                    self.pedals[usize::from(channel)] = (value >= 64).then_some(source);
                    if value < 64 {
                        lifted = self.lift(|key| key.channel == channel && !key.down);
                    }
                }
                MidiMessage::Bend { .. } => {}
            },
        }
        for id in lifted {
            self.let_go(id);
        }
    }

    /// 鍵 `id` が離れた。鳴り始める前なら、なかったことになる。
    fn let_go(&mut self, id: usize) {
        let cause = Cause::Origin(Origin::Key(id));
        self.pressed.retain(|own| *own != id);
        self.returning
            .retain(|own| !matches!(own, Event::On(own, ..) if *own == cause));
        let hold = self.chain.iter().find(|own| is_arp(own)).is_some_and(holds);
        match self.stages.first_mut() {
            Some(stage) => stage.take(&Event::Off(cause), hold),
            None => self.sound(&[Event::Off(cause)]),
        }
    }

    fn lift(&mut self, whose: impl Fn(&Key) -> bool) -> Vec<usize> {
        let gone = self.keys.iter().filter(|key| whose(key));
        let gone = gone.map(|key| key.id).collect();
        self.keys.retain(|key| !whose(key));
        gone
    }

    /// 鳴っている音と、もとの入力。
    fn tones(&self) -> Vec<(Pair, Input)> {
        let voices = self.voices.iter().flatten();
        let mut tones: Vec<_> = voices.map(Voice::heard).collect();
        tones.sort_unstable();
        tones
    }
}

fn is_arp(device: &Device) -> bool {
    device.kind() == DeviceKind::Arpeggiator
}

impl Occurrence {
    fn starts(&self, on: i64) -> Event {
        let origin = Origin::Note(self.id, self.on);
        let tone = Tone {
            pitch: self.pitch.into(),
            velocity: self.velocity,
            origin,
        };
        let place = (true, self.on, self.index, 0);
        Event::On(Cause::Origin(origin), on, vec![tone], place)
    }
}

impl Key {
    fn strikes(&self) -> Event {
        let origin = Origin::Key(self.id);
        let tone = Tone {
            pitch: self.number.into(),
            velocity: self.velocity,
            origin,
        };
        let order = i64::try_from(self.id).expect("a small number");
        Event::On(
            Cause::Origin(origin),
            self.on,
            vec![tone],
            (false, order, 0, 0),
        )
    }
}

// ---- 例 ----

fn run(session: &mut Session, command: &Command) {
    session
        .dispatch(command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn insert(position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: 1.into(),
        position,
        kind,
        chain: None,
    }
}

fn set(device: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: device.into(),
        param,
        value: value.into(),
    }
}

fn note(pitch: u8, start: f64, length: f64, velocity: u8) -> Command {
    Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch,
        start,
        length,
        velocity,
    }
}

/// 1 トラックと、空のクリップ 1 つ。鳴り続ける音源で、曲の頭から起動してある。
fn song(bpm: u32, beats: f64) -> Session {
    let mut session = Session::default();
    let name = || "x".to_owned();
    for command in [
        Command::TrackAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: name(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats,
        },
        Command::tune(1, ParamId::Instrument, Instrument::Saw),
        Command::tune(1, ParamId::DriveDb, 0.0),
        Command::tune(1, ParamId::Filter, Filter::Off),
        Command::TempoSet {
            bpm: f64::from(bpm),
        },
    ] {
        run(&mut session, &command);
    }
    session
}

fn launch(session: &mut Session) {
    let launch = Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    };
    run(session, &launch);
}

fn planned(session: &Session) -> RenderPlan {
    planned_as(Generation::FIRST, session)
}

fn planned_as(generation: Generation, session: &Session) -> RenderPlan {
    RenderPlan::new(generation, session.project(), session.runtime(), RATE)
}

fn sounding(engine: &Engine) -> Vec<Pair> {
    let mut tones: Vec<Pair> = engine.sounding().map(|(_, p, v)| (p, v)).collect();
    tones.sort_unstable();
    tones
}

fn value_of(param: ParamId) -> BoxedStrategy<ParamValue> {
    match param {
        ParamId::ArpRate => prop::sample::select(vec![
            DelaySync::ThirtySecondTriplet,
            DelaySync::ThirtySecond,
            DelaySync::SixteenthTriplet,
            DelaySync::Sixteenth,
            DelaySync::EighthDotted,
            DelaySync::Quarter,
        ])
        .prop_map(ParamValue::from)
        .boxed(),
        ParamId::ScaleTranspose => (-14i8..14)
            .prop_map(|value| ParamValue::Number(f32::from(value)))
            .boxed(),
        _ => match param.descriptor().range {
            Range::Choice { choices } => prop::sample::select(choices).boxed(),
            Range::Number {
                min,
                max,
                integer: true,
                ..
            } => (small(min.into())..=small(max.into()))
                .prop_map(|value| ParamValue::Number(value as f32))
                .boxed(),
            Range::Number { min, max, .. } => (min..=max).prop_map(ParamValue::Number).boxed(),
        },
    }
}

/// `kinds` のデバイスのパラメータと値。
fn note_param(kinds: &[DeviceKind]) -> impl Strategy<Value = (ParamId, ParamValue)> + use<> {
    let params = kinds.iter().flat_map(|kind| kind.params());
    let params: Vec<ParamId> = params.copied().collect();
    prop::sample::select(params).prop_flat_map(|param| (Just(param), value_of(param)))
}

const NOTE_KINDS: [DeviceKind; 3] = [
    DeviceKind::Scale,
    DeviceKind::Chord,
    DeviceKind::Arpeggiator,
];

/// 48 分の 1 拍の格子の上か、少し外れたところ。
fn beats(range: std::ops::Range<u32>) -> impl Strategy<Value = f64> {
    (range, prop_oneof![3 => Just(0.0), 1 => 0.0..0.02f64])
        .prop_map(|(grid, off)| f64::from(grid) / 48.0 + off)
}

fn some_note() -> impl Strategy<Value = Command> {
    (1usize..=2, 30u8..100, beats(0..90), beats(1..70), 1u8..=127).prop_map(
        |(scene, pitch, start, length, velocity)| Command::NoteAdd {
            track: 1.into(),
            scene: scene.into(),
            pitch,
            start,
            length,
            velocity,
        },
    )
}

/// 起きること 1 つ。
#[derive(Debug, Clone)]
enum Act {
    Edit(Command),
    /// クリップ (シーンの番号、0 始まり) を起動するか、止める。
    Launch(Option<usize>),
    /// 別の文書にする (はじめの曲を、頭から)。トラックの ID は同じ。
    Swap,
    Play(LiveDeed),
}

fn command_of(act: &Act) -> Option<Command> {
    match act {
        Act::Edit(command) => Some(command.clone()),
        Act::Launch(Some(scene)) => Some(Command::ClipLaunch {
            track: 1.into(),
            scene: (scene + 1).into(),
        }),
        Act::Launch(None) => Some(Command::TrackStop { track: 1.into() }),
        Act::Play(_) | Act::Swap => None,
    }
}

/// 比べた結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// 終わりまで比べた。`crowded` なら、上限を超えたところも。
    Whole { crowded: bool },
    /// 横取りで消えていく音の置き場がなくなって、鳴らない音が出た ([`Reference::hurried`])。そこまでは、比べた。
    Hurried,
}

/// 起きることの並び (フレームの順。編集は、1 フレームに 1 つまで)。できない編集は、起きない。
fn compare(
    first: &Session,
    frames: usize,
    acts: &[(usize, Act)],
) -> Result<Outcome, TestCaseError> {
    let mut session = first.clone();
    let depth = session.undo_depth();
    let mut generation = Generation::FIRST;
    let mut engine = Engine::new(RATE);
    let mut reference = Reference::new(&session);
    let mut plan = planned(&session);
    let mut acts = acts.iter().peekable();
    let mut moved = false;
    for frame in 0..frames {
        let mut deeds = Vec::new();
        while let Some((_, act)) = acts.next_if(|(at, _)| *at <= frame) {
            if let Act::Play(deed) = act {
                deeds.push(*deed);
                continue;
            }
            if let Act::Swap = act {
                session = first.clone();
                generation = generation.next();
                plan = planned_as(generation, &session);
                engine.render(&plan, &mut []);
                reference.swap(&session);
                moved = false;
                continue;
            }
            // 起動は、曲が動いているあいだだけ。頭出しは、クリップの頭が曲の頭にあるあいだだけ。はじめの曲より前には戻さない。
            let skip = match act {
                Act::Launch(_) => !reference.rolling,
                Act::Edit(Command::TransportSeek { .. }) => moved || reference.looped.is_some(),
                Act::Edit(Command::TransportStop) if !reference.rolling => {
                    moved || reference.looped.is_some()
                }
                Act::Edit(Command::Undo) => session.undo_depth() <= depth,
                _ => false,
            };
            let command = command_of(act).filter(|_| !skip);
            if command.is_none_or(|command| session.dispatch(&command).is_err()) {
                continue;
            }
            moved |= matches!(act, Act::Launch(_)) || reference.looped.is_some();
            // エンジンが受け取るのは、ブロックの頭で 1 つだけなので、編集ごとに 0 フレーム書く。
            plan = planned_as(generation, &session);
            engine.render(&plan, &mut []);
            reference.edit(&session, act);
        }
        moved |= reference.looped.is_some();
        play_all(&mut engine, &plan, &deeds);
        let hurried = reference.hurried();
        reference.advance(&deeds);
        let expected = reference.tones();
        let mut heard: Vec<(Pair, Input)> = engine
            .sounding_from()
            .map(|((_, pitch, velocity), from)| ((pitch, velocity), from))
            .collect();
        heard.sort_unstable();
        if heard != expected && (hurried || reference.hurried()) {
            // 足りない音と、横取りできずに残った音だけ。ほかの余分な音はない。
            let mut rest = expected.clone();
            let recent = reference.stolen.iter();
            let recent = recent.filter(|(at, _)| *at + 9 >= reference.frame);
            rest.extend(recent.map(|(_, own)| *own));
            let extra = heard.iter().find(|own| {
                let place = rest.iter().position(|rest| rest == *own);
                place.map(|place| rest.remove(place)).is_none()
            });
            prop_assert_eq!(extra, None, "フレーム {}", frame);
            return Ok(Outcome::Hurried);
        }
        prop_assert_eq!(
            heard,
            expected,
            "フレーム {} (tick {})\n{:?}\n{:#?}",
            frame,
            reference.tick(0),
            reference.chain,
            reference.stages
        );
    }
    Ok(Outcome::Whole {
        crowded: reference.crowded,
    })
}

/// 1 フレームを、その頭で `deeds` を弾いて鳴らす。
fn play_all(engine: &mut Engine, plan: &RenderPlan, deeds: &[LiveDeed]) {
    let events = deeds.iter().map(|deed| LiveEvent {
        offset: 0,
        deed: *deed,
    });
    let events: Vec<LiveEvent> = events.collect();
    engine.render_live(plan, &events, &mut [0.0; 2]);
}

/// 同じことを、`cuts` の長さのブロックで鳴らした音。`fresh` なら、ブロックごとに、中身の同じ計画を作り直して渡す。
fn cut(
    first: &Session,
    frames: usize,
    acts: &[(usize, Act)],
    (cuts, fresh): (&[usize], bool),
) -> Vec<f32> {
    let mut session = first.clone();
    let depth = session.undo_depth();
    let mut generation = Generation::FIRST;
    let mut engine = Engine::new(RATE);
    let mut plan = planned(&session);
    let mut out = Vec::new();
    let mut cuts = cuts.iter().cycle();
    let mut at = 0;
    while at < frames {
        for (_, act) in acts.iter().filter(|(own, _)| *own == at) {
            let undo = matches!(act, Act::Edit(Command::Undo)) && session.undo_depth() <= depth;
            if let Some(command) = command_of(act).filter(|_| !undo) {
                let _ = session.dispatch(&command);
                plan = planned_as(generation, &session);
            }
            if let Act::Swap = act {
                session = first.clone();
                generation = generation.next();
                plan = planned_as(generation, &session);
            }
        }
        let edits = acts.iter().filter(|(_, act)| !matches!(act, Act::Play(_)));
        let next = edits.map(|(own, _)| *own).filter(|own| *own > at).min();
        let end = (at + cuts.next().expect("a size"))
            .min(next.unwrap_or(frames))
            .min(frames);
        let events = acts.iter().filter(|(own, _)| (at..end).contains(own));
        let events = events.filter_map(|(own, act)| match act {
            Act::Play(deed) => Some(LiveEvent {
                offset: own - at,
                deed: *deed,
            }),
            _ => None,
        });
        let events: Vec<LiveEvent> = events.collect();
        if fresh {
            plan = planned_as(generation, &session);
        }
        let mut block = vec![0.0; (end - at) * 2];
        engine.render_live(&plan, &events, &mut block);
        out.extend(block);
        at = end;
    }
    out
}

/// 音を遅らせるデバイスを、マスターかトラックに足す・抜く・つなぐ: 計画の遅れが、鳴っているあいだに変わる。
fn a_late_device() -> impl Strategy<Value = Command> {
    let kinds = prop::sample::select(vec![DeviceKind::Compressor, DeviceKind::Limiter]);
    // トラックでは、音源の後ろのどこか (そうでない位置は、断られる)。
    let host = prop_oneof![
        2 => Just((HostRef::Master, 1usize)),
        1 => (2usize..9).prop_map(|at| (HostRef::from(1usize), at)),
    ];
    (host, kinds, 0u8..4).prop_map(|((track, at), kind, deed)| match deed {
        0 | 1 => Command::DeviceInsert {
            track,
            position: at,
            kind,
            chain: None,
        },
        2 => Command::DeviceSetKey {
            track,
            device: at.into(),
            source: Some(1.into()),
        },
        _ => Command::DeviceRemove {
            track,
            device: at.into(),
        },
    })
}

fn an_edit() -> impl Strategy<Value = Command> {
    let device = || (1usize..6).prop_map(Into::into);
    let own = || (1usize..6).prop_map(Into::into);
    prop_oneof![
        6 => (1usize..6, note_param(&NOTE_KINDS)).prop_map(|(device, (param, value))| set(device, param, value)),
        2 => (1usize..6, prop::sample::select(NOTE_KINDS.to_vec()))
            .prop_map(|(position, kind)| insert(position, kind)),
        2 => device().prop_map(|device| Command::DeviceRemove { track: 1.into(), device }),
        3 => (device(), 1usize..6)
            .prop_map(|(device, position)| Command::DeviceMove { track: 1.into(), device, position, chain: None }),
        2 => (device(), any::<bool>()).prop_map(|(device, bypassed)| Command::DeviceSetBypass {
            track: 1.into(), device, bypassed,
        }),
        2 => some_note(),
        1 => own().prop_map(|note| Command::NoteRemove { track: 1.into(), scene: 1.into(), note }),
        1 => (own(), 30u8..100, beats(0..90)).prop_map(|(note, pitch, start)| Command::NoteMove {
            track: 1.into(), scene: 1.into(), note, pitch, start,
        }),
        1 => (own(), beats(1..70)).prop_map(|(note, length)| Command::NoteSetLength {
            track: 1.into(), scene: 1.into(), note, length,
        }),
        1 => beats(6..96).prop_map(|beats| Command::ClipSetLength {
            track: 1.into(), scene: 1.into(), beats,
        }),
        1 => (200u32..999).prop_map(|bpm| Command::TempoSet { bpm: f64::from(bpm) }),
        2 => (0u32..4).prop_map(|beats| Command::TransportSeek {
            position: SongPosition::Beats(f64::from(beats)),
        }),
        3 => Just(Command::Undo),
        1 => Just(Command::Redo),
        2 => Just(Command::TransportStart),
        2 => Just(Command::TransportStop),
        1 => any::<bool>().prop_map(arm),
        1 => any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
        3 => a_late_device(),
        4 => a_clip_going_elsewhere(),
    ]
}

/// クリップを、同じトラックの別の行か、別のトラックへ移す・写す。トラックは、どちらもノートのデバイスがある。
fn a_clip_going_elsewhere() -> impl Strategy<Value = Command> {
    let slot = || (1usize..=2, 1usize..=3);
    (slot(), slot(), 0u8..6).prop_map(|((track, scene), (to_track, to_scene), kind)| match kind {
        0 => Command::ClipDuplicate {
            track: track.into(),
            scene: scene.into(),
        },
        1 => Command::ClipCopy {
            track: track.into(),
            scene: scene.into(),
            to_track: to_track.into(),
            to_scene: to_scene.into(),
        },
        _ => Command::ClipMove {
            track: track.into(),
            scene: scene.into(),
            to_track: to_track.into(),
            to_scene: to_scene.into(),
        },
    })
}

/// 2 つの入力の、2 つのチャンネルで弾く鍵・ペダルと、入力がなくなること。
fn a_deed() -> impl Strategy<Value = LiveDeed> {
    let source = || (1u32..3).prop_map(LiveSource);
    let message = (0u8..2, 58u8..64, 1u8..=127, 0u8..12).prop_map(
        |(channel, key, velocity, kind)| match kind {
            0..=4 => MidiMessage::NoteOn {
                channel,
                key,
                velocity,
            },
            5..=9 => MidiMessage::NoteOff { channel, key },
            kind => MidiMessage::Control {
                channel,
                controller: 64,
                value: if kind == 10 { 127 } else { 0 },
            },
        },
    );
    prop_oneof![
        20 => (source(), message).prop_map(|(source, message)| LiveDeed::Message { source, message }),
        1 => source().prop_map(LiveDeed::Release),
    ]
}

/// 鍵の表を超える数の鍵を、同じフレームか、続くフレームで。ところどころは、押したフレームで離す。
fn a_flat_hand(frames: usize) -> impl Strategy<Value = Vec<(usize, Act)>> {
    (0..frames, 20u8..60, 0usize..4, 2usize..9).prop_map(move |(at, count, apart, brief)| {
        let deed = |key: u8, down: bool| {
            let (channel, key) = (0, key + 30);
            let message = if down {
                MidiMessage::NoteOn {
                    channel,
                    key,
                    velocity: 90,
                }
            } else {
                MidiMessage::NoteOff { channel, key }
            };
            LiveDeed::Message {
                source: LiveSource(1),
                message,
            }
        };
        let mut acts = Vec::new();
        for key in 0..count {
            let on = (at + usize::from(key) * apart).min(frames - 1);
            acts.push((on, Act::Play(deed(key, true))));
            let off = if usize::from(key) % brief == 0 {
                on
            } else {
                on + 300
            };
            acts.push((off, Act::Play(deed(key, false))));
        }
        acts
    })
}

/// 持てる数を超える数のノートを、同じ拍か、少しずつ遅らせて (最後の 1 つは、どちらかのクリップの中の位置)。
fn a_crowd() -> impl Strategy<Value = Vec<Command>> {
    let apart = prop_oneof![1 => Just(0.0), 1 => 0.0001f64..0.01];
    let shape = (
        1usize..=2,
        0u8..60,
        20u8..50,
        beats(0..60),
        apart,
        beats(4..60),
    );
    shape.prop_map(|(scene, lowest, count, start, apart, length)| {
        let notes = 0..count;
        let notes = notes.map(|nth| Command::NoteAdd {
            track: 1.into(),
            scene: scene.into(),
            pitch: lowest + nth,
            start: start + f64::from(nth) * apart,
            length,
            velocity: 100,
        });
        notes.collect()
    })
}

/// `frames` フレームのうちに起きること。
fn some_acts(frames: usize) -> impl Strategy<Value = Vec<(usize, Act)>> {
    let edits = prop::collection::vec((0..frames, an_edit()), 0..7);
    let launches = prop::collection::vec((0..frames, prop::option::weighted(0.8, 0usize..3)), 0..5);
    let deeds = prop::collection::vec((0..frames, a_deed(), 0usize..3), 0..30);
    let swap = prop::option::weighted(0.15, 0..frames);
    let hands = prop::collection::vec(a_flat_hand(frames), 0..2);
    (edits, launches, deeds, swap, hands).prop_map(move |(edits, launches, deeds, swap, hands)| {
        let edits = edits.into_iter().map(|(at, edit)| (at, Act::Edit(edit)));
        let launches = launches
            .into_iter()
            .map(|(at, scene)| (at, Act::Launch(scene)));
        let swap = swap.map(|at| (at, Act::Swap));
        let mut acts: Vec<_> = edits.chain(launches).chain(swap).collect();
        acts.sort_by_key(|(at, _)| *at);
        acts.dedup_by_key(|(at, _)| *at);
        let mut last = 0;
        for (at, deed, near) in deeds {
            // ときどき、前と同じフレームか、次のフレームで。
            last = if near == 0 {
                at
            } else {
                (last + near - 1).min(frames - 1)
            };
            acts.push((last, Act::Play(deed)));
        }
        acts.extend(hands.into_iter().flatten());
        acts.sort_by_key(|(at, _)| *at);
        acts
    })
}

fn a_song() -> impl Strategy<Value = Session> {
    let devices = prop::collection::vec(
        (
            prop_oneof![
                1 => Just(DeviceKind::Scale),
                1 => Just(DeviceKind::Chord),
                2 => Just(DeviceKind::Arpeggiator),
            ]
            .prop_flat_map(|kind| (Just(kind), prop::collection::vec(note_param(&[kind]), 0..6))),
            prop::bool::weighted(0.1),
        ),
        0..6,
    );
    let notes = prop::collection::vec(some_note(), 0..12);
    let crowd = prop::option::weighted(0.25, a_crowd());
    let notes = (notes, crowd).prop_map(|(mut notes, crowd)| {
        notes.extend(crowd.into_iter().flatten());
        notes
    });
    let looped = prop::option::weighted(0.3, (0u32..3, 5u32..40));
    let begins = prop::option::weighted(0.8, 0usize..2);
    (200u32..999, beats(6..96), notes, devices, looped, begins).prop_map(
        |(bpm, length, notes, devices, looped, begins)| {
            // ノートは 2 拍の中に置き、そのあとで縮める (外に出たノートは鳴らない)。
            let mut session = song(bpm, 2.0);
            for command in [
                Command::SceneAdd {
                    name: "y".to_owned(),
                },
                Command::ClipSet {
                    track: 1.into(),
                    scene: 2.into(),
                    name: "y".to_owned(),
                },
                Command::ClipSetLength {
                    track: 1.into(),
                    scene: 2.into(),
                    beats: 2.0,
                },
                Command::LaunchSetQuantize {
                    quantize: LaunchQuantize::None,
                },
                arm(true),
                // 起動しない 2 本めのトラックと、そのクリップ。行き来するのは [`a_clip_going_elsewhere`]。
                Command::SceneAdd {
                    name: "z".to_owned(),
                },
                Command::TrackAdd {
                    name: "y".to_owned(),
                },
                Command::DeviceInsert {
                    track: 2.into(),
                    position: 1,
                    kind: DeviceKind::Chord,
                    chain: None,
                },
                Command::DeviceInsert {
                    track: 2.into(),
                    position: 2,
                    kind: DeviceKind::Arpeggiator,
                    chain: None,
                },
                Command::ClipSet {
                    track: 2.into(),
                    scene: 1.into(),
                    name: "z".to_owned(),
                },
                Command::NoteAdd {
                    track: 2.into(),
                    scene: 1.into(),
                    pitch: 61,
                    start: 0.0,
                    length: 1.5,
                    velocity: 90,
                },
                Command::NoteAdd {
                    track: 2.into(),
                    scene: 1.into(),
                    pitch: 66,
                    start: 0.3,
                    length: 0.4,
                    velocity: 70,
                },
            ] {
                run(&mut session, &command);
            }
            for note in &notes {
                run(&mut session, note);
            }
            let shorten = Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: length,
            };
            run(&mut session, &shorten);
            for (at, ((kind, params), bypassed)) in devices.into_iter().enumerate() {
                run(&mut session, &insert(at + 1, kind));
                for (param, value) in params {
                    run(&mut session, &set(at + 1, param, value));
                }
                let bypass = Command::DeviceSetBypass {
                    track: 1.into(),
                    device: (at + 1).into(),
                    bypassed,
                };
                run(&mut session, &bypass);
            }
            if let Some((start, length)) = looped {
                // ステップの長さの整数倍でない、短いループも。
                let start = f64::from(start) * 0.25;
                let range = Command::LoopSet {
                    start: SongPosition::Beats(start),
                    end: SongPosition::Beats(start + f64::from(length) / 16.0),
                };
                run(&mut session, &range);
                run(&mut session, &Command::LoopSetEnabled { enabled: true });
            }
            if let Some(scene) = begins {
                let launch = command_of(&Act::Launch(Some(scene))).expect("a command");
                run(&mut session, &launch);
            }
            session
        },
    )
}

/// 期待値に、はじめから鳴っているクリップを伝える。
fn started(session: &Session) -> Option<ClipId> {
    let track = &session.project().tracks[0];
    let clip = session.runtime().clip_of(track.id)?;
    track
        .clips
        .iter()
        .flatten()
        .find(|own| own.id == clip)
        .map(|own| own.id)
}

/// 2 つの音が、はじめて違うフレーム。
fn first_change(a: &[f32], b: &[f32]) -> Option<usize> {
    let same = |(a, b): (&f32, &f32)| a.to_bits() == b.to_bits();
    a.iter()
        .zip(b)
        .position(|pair| !same(pair))
        .map(|at| at / 2)
}

/// どのクリップ・チェーン (アルペジエーター 3 台以上も)・値・編集・取り消し・ループ・テンポ・起動・停止・別の文書でも、2 つの入力から鍵と
/// ペダルで弾いても、押さえている音と、そのもとの入力は、どのフレームでも定義どおり。1 フレームに鳴らせる数や、持てる数を超えても。
///
/// 終わりまで比べられなかった例は数え、多ければ落ちる。上限を超えた例が少なすぎても落ちる。
#[test]
fn the_sounding_notes_are_the_ones_the_definition_gives() {
    let config = ProptestConfig {
        source_file: Some(file!()),
        test_name: Some("the_sounding_notes_are_the_ones_the_definition_gives"),
        ..aoto_cases::usual(600)
    };
    let (hurried, crowded, all) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let result = TestRunner::new(config).run(&(a_song(), some_acts(2_500)), |(session, acts)| {
        let outcome = compare(&session, 2_500, &acts)?;
        all.set(all.get() + 1);
        match outcome {
            Outcome::Hurried => hurried.set(hurried.get() + 1),
            Outcome::Whole { crowded: true } => crowded.set(crowded.get() + 1),
            Outcome::Whole { crowded: false } => {}
        }
        Ok(())
    });
    if let Err(error) = result {
        panic!("{error}");
    }
    let (hurried, crowded, all) = (hurried.get(), crowded.get(), all.get());
    println!("{all} 例: 上限を超えた {crowded}、途中まで {hurried}");
    assert!(
        hurried * 50 <= all,
        "途中までしか比べなかった例が {hurried} / {all}"
    );
    assert!(
        crowded * 40 >= all,
        "上限を超えた例が {crowded} / {all} しかない"
    );
}

proptest! {
    #![proptest_config(aoto_cases::usual(600))]

    /// 同じことは、ブロックの切り方でも、中身の同じ計画への取り替えでも、1 ビットも変わらない。
    #[test]
    fn the_sound_never_depends_on_blocks_or_on_equal_plans(
        session in a_song(),
        acts in some_acts(4_000),
        cuts in prop::collection::vec(1usize..500, 1..12),
    ) {
        let whole = cut(&session, 4_000, &acts, (&[4_000], false));
        let parts = cut(&session, 4_000, &acts, (&cuts, false));
        prop_assert_eq!(first_change(&whole, &parts), None, "切り方 {:?} で変わったフレーム", cuts);
        let fresh = cut(&session, 4_000, &acts, (&cuts, true));
        prop_assert_eq!(first_change(&whole, &fresh), None, "計画の取り替えで変わったフレーム ({:?})", cuts);
    }

    /// 何をしても、すべての入力がなくなり、クリップを止めれば、押さえている音はその場でなくなる。
    #[test]
    fn nothing_stays_after_every_input_is_gone(session in a_song(), acts in some_acts(1_500)) {
        let mut session = session;
        let mut engine = Engine::new(RATE);
        let mut plan = planned(&session);
        let depth = session.undo_depth();
        for (at, act) in &acts {
            engine.render(&plan, &mut vec![0.0; (at % 50) * 2]);
            if let Act::Play(deed) = act {
                play_all(&mut engine, &plan, &[*deed]);
            } else if let Act::Swap = act {
                engine.reset();
            } else if !matches!(act, Act::Edit(Command::Undo)) || session.undo_depth() > depth {
                let _ = session.dispatch(&command_of(act).expect("a command"));
                plan = planned(&session);
            }
        }
        run(&mut session, &Command::TransportStop);
        plan = planned(&session);
        play_all(&mut engine, &plan, &[LiveDeed::Release(LiveSource(1)), LiveDeed::Release(LiveSource(2))]);
        prop_assert_eq!(sounding(&engine), vec![]);
        engine.render(&plan, &mut vec![0.0; 2 * 3_000]);
        prop_assert_eq!(sounding(&engine), vec![]);
        prop_assert_eq!(engine.census().sounding, 0);
    }
}

// ---- 弾いた音 ----

const PORT: LiveSource = LiveSource(1);

const fn from(message: MidiMessage) -> LiveDeed {
    LiveDeed::Message {
        source: PORT,
        message,
    }
}

const fn on(key: u8, velocity: u8) -> LiveDeed {
    from(MidiMessage::NoteOn {
        channel: 0,
        key,
        velocity,
    })
}

const fn off(key: u8) -> LiveDeed {
    from(MidiMessage::NoteOff { channel: 0, key })
}

/// フレーム `at` から `frames` フレームを、`events` のうちそこに入るものと一緒に鳴らす。
fn play(
    engine: &mut Engine,
    plan: &RenderPlan,
    events: &[(usize, LiveDeed)],
    at: usize,
    frames: usize,
) -> Vec<f32> {
    let here = events
        .iter()
        .filter(|(on, _)| (at..at + frames).contains(on));
    let here: Vec<LiveEvent> = here
        .map(|(on, deed)| LiveEvent {
            offset: on - at,
            deed: *deed,
        })
        .collect();
    let mut out = vec![0.0; frames * 2];
    engine.render_live(plan, &here, &mut out);
    out
}

fn arm(armed: bool) -> Command {
    Command::TrackSetArm {
        track: 1.into(),
        armed,
    }
}

fn arpeggio(params: &[(ParamId, ParamValue)]) -> Session {
    let mut session = song(120, 4.0);
    run(&mut session, &insert(1, DeviceKind::Arpeggiator));
    for (param, value) in params {
        run(&mut session, &set(1, *param, *value));
    }
    session
}

/// 止まっている曲では、何も押さえていないところで弾いた鍵が、弾いたフレームで鳴る。そこから、いまのテンポのステップで続く。
#[test]
fn a_key_starts_a_step_at_once_while_the_song_is_stopped() {
    let mut session = arpeggio(&[(ParamId::ArpGate, 0.5.into())]);
    run(&mut session, &arm(true));
    let plan = planned(&session);
    let mut engine = Engine::new(RATE);
    // 120 BPM の 16 分音符は 1,000 フレーム。
    let keys = [
        (777, on(60, 100)),
        (777, on(64, 90)),
        (3_300, off(60)),
        (3_300, off(64)),
    ];
    let mut heard = Vec::new();
    for at in 0..5_000 {
        play(&mut engine, &plan, &keys, at, 1);
        let now = sounding(&engine);
        if heard.last().map(|(_, tones)| tones) != Some(&now) {
            heard.push((at, now));
        }
    }
    let expected = [
        (0, vec![]),
        (777, vec![(60, 100)]),
        (1_277, vec![]),
        (1_777, vec![(64, 90)]),
        (2_277, vec![]),
        (2_777, vec![(60, 100)]),
        (3_277, vec![]),
    ];
    assert_eq!(heard, expected);
}

/// 1 ステップのあいだに、弾いて離し、また弾いて離した 2 つの鍵は、どちらも 1 度は鳴る。ホールドが持ち続けるのは、あとのほうだけ。
#[test]
fn a_hold_keeps_only_the_newest_phrase_even_when_two_fall_in_one_step() {
    let mut session = arpeggio(&[(ParamId::ArpHold, BandSwitch::Enabled.into())]);
    run(&mut session, &arm(true));
    run(&mut session, &Command::TransportStart);
    let plan = planned(&session);
    let mut engine = Engine::new(RATE);
    let keys = [
        (100, on(60, 100)),
        (200, off(60)),
        (300, on(64, 90)),
        (400, off(64)),
    ];
    let mut heard = Vec::new();
    for step in 0..5 {
        // ステップの頭の 10 フレームあとで見る。
        play(&mut engine, &plan, &keys, step * 1_000, 10);
        heard.push(sounding(&engine));
        play(&mut engine, &plan, &keys, step * 1_000 + 10, 990);
    }
    assert_eq!(heard[0], []);
    let first: Vec<_> = heard[1].clone();
    assert!(first == [(60, 100)] || first == [(64, 90)], "{first:?}");
    assert_eq!(heard[2..], [[(64, 90)], [(64, 90)], [(64, 90)]]);
}

/// ホールドした鍵も、入力がなくなる・すべて止める・アームを外す・文書を替えると、その場で消える。指を離しただけでは残る。
#[test]
fn everything_that_must_silence_keys_also_ends_a_held_arpeggio() {
    let mut session = arpeggio(&[
        (ParamId::ArpHold, BandSwitch::Enabled.into()),
        (ParamId::ArpGate, 1.0.into()),
    ]);
    run(&mut session, &arm(true));
    let all_off = MidiMessage::Control {
        channel: 0,
        controller: 123,
        value: 0,
    };
    let sound_off = MidiMessage::Control {
        channel: 0,
        controller: 120,
        value: 0,
    };
    let start = |session: &Session| {
        let mut engine = Engine::new(RATE);
        let plan = planned(session);
        play(
            &mut engine,
            &plan,
            &[(0, on(60, 100)), (5, off(60))],
            0,
            3_100,
        );
        assert_eq!(sounding(&engine), [(60, 100)], "ホールド");
        play(&mut engine, &plan, &[(0, from(all_off))], 0, 2_000);
        assert_eq!(sounding(&engine), [(60, 100)], "指を離しただけ");
        (engine, plan)
    };
    for deed in [
        LiveDeed::Release(PORT),
        LiveDeed::ReleaseAll,
        from(sound_off),
    ] {
        let (mut engine, plan) = start(&session);
        play(&mut engine, &plan, &[(0, deed)], 0, 1);
        assert_eq!(sounding(&engine), [], "{deed:?}");
        play(&mut engine, &plan, &[], 0, 5_000);
        assert_eq!(sounding(&engine), [], "{deed:?}");
    }
    // アームを外して、次の計画までに入れ直しても。
    let (mut engine, _) = start(&session);
    let mut again = session.clone();
    run(&mut again, &arm(false));
    run(&mut again, &arm(true));
    play(&mut engine, &planned(&again), &[], 0, 3_000);
    assert_eq!(sounding(&engine), []);
    // 別の文書。
    let (mut engine, _) = start(&session);
    let other = Generation::FIRST.next();
    let plan = RenderPlan::new(other, session.project(), session.runtime(), RATE);
    play(&mut engine, &plan, &[], 0, 3_000);
    assert_eq!(sounding(&engine), []);
}

/// アルペジエーターを外す (バイパスする) と、押さえている鍵が、そのまま鳴る。戻せば、次のステップから。
#[test]
fn a_bypass_hands_the_held_keys_over_to_the_instrument_and_back() {
    let mut session = arpeggio(&[(ParamId::ArpStyle, ArpStyle::Down.into())]);
    run(&mut session, &arm(true));
    let bypass = |bypassed| Command::DeviceSetBypass {
        track: 1.into(),
        device: 1.into(),
        bypassed,
    };
    let mut engine = Engine::new(RATE);
    let keys = [(0, on(60, 100)), (0, on(64, 90))];
    play(&mut engine, &planned(&session), &keys, 0, 100);
    assert_eq!(sounding(&engine), [(64, 90)]);
    run(&mut session, &bypass(true));
    play(&mut engine, &planned(&session), &[], 0, 100);
    assert_eq!(sounding(&engine), [(60, 100), (64, 90)]);
    run(&mut session, &bypass(false));
    let plan = planned(&session);
    // いまのステップの途中から、ゲートの終わり (500 フレームめ) まで。
    play(&mut engine, &plan, &[], 0, 100);
    assert_eq!(sounding(&engine), [(64, 90)]);
    play(&mut engine, &plan, &[], 0, 250);
    assert_eq!(sounding(&engine), []);
    play(&mut engine, &plan, &[], 0, 500);
    // 次のステップ (1,000 フレームめ) から。並びは時刻で決まるので、はじめからやり直しにはならない。
    assert_eq!(sounding(&engine), [(60, 100)]);
    play(&mut engine, &plan, &[(0, off(60)), (0, off(64))], 0, 2_000);
    assert_eq!(sounding(&engine), []);
}

// ---- 知っている例 ----

/// `session` を頭から鳴らしたときの、音が変わるフレームと、押さえている高さ。
fn heard(session: &Session, frames: usize) -> Vec<(usize, Vec<u8>)> {
    let plan = planned(session);
    let mut engine = Engine::new(RATE);
    let mut heard: Vec<(usize, Vec<u8>)> = Vec::new();
    for at in 0..frames {
        engine.render(&plan, &mut [0.0; 2]);
        let now: Vec<u8> = sounding(&engine).iter().map(|own| own.0).collect();
        if heard.last().map(|(_, tones)| tones) != Some(&now) {
            heard.push((at, now));
        }
    }
    heard
}

/// 期待値の式とは別に、手で書いた答え: C メジャーの三和音を、16 分で上る・上って下りる・2 オクターブ・和音。
#[test]
fn a_held_triad_is_played_in_the_written_order() {
    let line = |params: &[(ParamId, ParamValue)]| -> Vec<Vec<u8>> {
        let mut session = arpeggio(&[(ParamId::ArpGate, 1.0.into())]);
        for (param, value) in params {
            run(&mut session, &set(1, *param, *value));
        }
        for pitch in [64, 60, 67] {
            run(&mut session, &note(pitch, 0.0, 4.0, 100));
        }
        launch(&mut session);
        // 1 ステップは 1,000 フレーム。
        let plan = planned(&session);
        let mut engine = Engine::new(RATE);
        (0..8)
            .map(|_| {
                engine.render(&plan, &mut [0.0; 2_000]);
                sounding(&engine).iter().map(|own| own.0).collect()
            })
            .collect()
    };
    let single = |pitches: [u8; 8]| pitches.map(|pitch| vec![pitch]).to_vec();
    let style = |style: ArpStyle| (ParamId::ArpStyle, ParamValue::from(style));
    let two = (ParamId::ArpOctaves, ParamValue::Number(2.0));
    assert_eq!(line(&[]), single([60, 64, 67, 60, 64, 67, 60, 64]));
    assert_eq!(
        line(&[style(ArpStyle::Down)]),
        single([67, 64, 60, 67, 64, 60, 67, 64])
    );
    assert_eq!(
        line(&[style(ArpStyle::UpDown)]),
        single([60, 64, 67, 64, 60, 64, 67, 64])
    );
    assert_eq!(
        line(&[style(ArpStyle::Up), two]),
        single([60, 64, 67, 72, 76, 79, 60, 64])
    );
    assert_eq!(
        line(&[style(ArpStyle::Chord), two])[..3],
        [vec![60, 64, 67], vec![72, 76, 79], vec![60, 64, 67]]
    );
    // くじは、種で決まる。同じ種なら同じ、違う種なら違う並び。
    let random = |seed: f32| {
        line(&[
            style(ArpStyle::Random),
            (ParamId::ArpSeed, ParamValue::Number(seed)),
        ])
    };
    assert_eq!(random(3.0), random(3.0));
    assert_ne!(random(3.0), random(4.0));
}

/// 順番で変わる: コードのあとにスケールを置けば、足した音もスケールに入る。前に置けば、足した音は外に出る。
#[test]
fn the_order_of_a_chord_and_a_scale_decides_the_notes() {
    let build = |kinds: [DeviceKind; 2]| {
        let mut session = song(120, 4.0);
        for (at, kind) in kinds.into_iter().enumerate() {
            run(&mut session, &insert(at + 1, kind));
            let params: &[(ParamId, ParamValue)] = match kind {
                DeviceKind::Chord => &[
                    (ParamId::Chord1, ParamValue::Number(4.0)),
                    (ParamId::Chord2, ParamValue::Number(7.0)),
                ],
                _ => &[
                    (ParamId::ScaleRoot, ParamValue::ScaleRoot(ScaleRoot::C)),
                    (ParamId::ScaleType, ParamValue::ScaleType(ScaleType::Major)),
                ],
            };
            for (param, value) in params {
                run(&mut session, &set(at + 1, *param, *value));
            }
        }
        run(&mut session, &note(62, 0.0, 1.0, 100));
        launch(&mut session);
        heard(&session, 10)
    };
    // D に長三和音: D F# A。スケールがあとなら、F# は近いほう (同じ近さなら低い) の F。
    assert_eq!(
        build([DeviceKind::Chord, DeviceKind::Scale]),
        [(0, vec![62, 65, 69])]
    );
    assert_eq!(
        build([DeviceKind::Scale, DeviceKind::Chord]),
        [(0, vec![62, 66, 69])]
    );
}

/// 2 つのノートが同じ高さの音を作っても、それぞれの発音は、自分のノートと一緒に離れる。
#[test]
fn two_notes_that_make_the_same_pitch_each_end_with_their_own_note() {
    let mut session = song(120, 4.0);
    run(&mut session, &insert(1, DeviceKind::Chord));
    run(&mut session, &set(1, ParamId::Chord1, 4.0));
    // C が E を足し、E が G# を足す。E は 2 つ。
    run(&mut session, &note(60, 0.0, 1.0, 100));
    run(&mut session, &note(64, 0.25, 0.25, 100));
    launch(&mut session);
    assert_eq!(
        heard(&session, 5_000),
        [
            (0, vec![60, 64]),
            (1_000, vec![60, 64, 64, 68]),
            (2_000, vec![60, 64]),
            (4_000, vec![])
        ]
    );
}

/// アルペジエーターの音は、同じノートを手で書いたクリップと、同じ音になる (高さ・強さ・長さ・途中から鳴らすところまで)。
#[test]
fn an_arpeggio_sounds_like_the_same_notes_written_by_hand() {
    let mut made = arpeggio(&[(ParamId::ArpGate, 0.25.into())]);
    for (pitch, velocity) in [(45, 100), (52, 60)] {
        run(&mut made, &note(pitch, 0.0, 4.0, velocity));
    }
    let mut written = song(120, 4.0);
    for step in 0..16u8 {
        let (pitch, velocity) = if step % 2 == 0 { (45, 100) } else { (52, 60) };
        let start = f64::from(step) * 0.25;
        run(&mut written, &note(pitch, start, 0.0625, velocity));
    }
    for instrument in [Instrument::Saw, Instrument::Kick] {
        let render = |session: &Session, home: usize| {
            let mut session = session.clone();
            run(&mut session, &set(home, ParamId::Instrument, instrument));
            launch(&mut session);
            let mut engine = Engine::new(RATE);
            let mut out = vec![0.0; 40_000];
            engine.render(&planned(&session), &mut out);
            // 途中 (ステップの中) へ頭出し。
            let seek = Command::TransportSeek {
                position: SongPosition::Beats(1.03),
            };
            run(&mut session, &seek);
            let mut more = vec![0.0; 20_000];
            engine.render(&planned(&session), &mut more);
            out.extend(more);
            out
        };
        let (made, written) = (render(&made, 2), render(&written, 1));
        assert!(written.iter().any(|x| x.abs() > 0.1));
        let apart = made.iter().zip(&written).map(|(a, b)| (a - b).abs());
        let apart = apart.fold(0.0, f32::max);
        assert!(apart < 1e-6, "{instrument:?}: {apart}");
    }
}

/// 1 フレームに鳴らし始める音は、トラックごとに 32 個まで。新しいノートから鳴らし、残りは数えて捨てる。離すほうは、落とさない。
#[test]
fn the_notes_of_one_frame_are_bounded_and_every_one_of_them_ends() {
    let mut session = song(120, 4.0);
    for at in 1..=15 - 4 {
        run(&mut session, &insert(at, DeviceKind::Chord));
        for (param, up) in [
            (ParamId::Chord1, 1.0),
            (ParamId::Chord2, 2.0),
            (ParamId::Chord3, 5.0),
            (ParamId::Chord4, 7.0),
            (ParamId::Chord5, 11.0),
            (ParamId::Chord6, 13.0),
        ] {
            run(&mut session, &set(at, param, up));
        }
    }
    for pitch in 0..100 {
        run(&mut session, &note(pitch, 0.5, 0.5, 100));
    }
    launch(&mut session);
    let plan = planned(&session);
    let mut engine = Engine::new(RATE);
    engine.render(&plan, &mut [0.0; 2 * 2_010]);
    assert_eq!(engine.sounding().count(), VOICES);
    let census = engine.census();
    assert_eq!(census.started, 32);
    assert!(census.rejected >= 99, "{census:?}");
    engine.render(&plan, &mut [0.0; 2 * 2_000]);
    assert_eq!(engine.sounding().count(), 0);
    assert_eq!(engine.census().released, 32);
}

/// ホールドで残すのは、いちばん新しいひと続き。前のノートが離れたちょうどその時に始まるノートは、新しいひと続き。
#[test]
fn a_note_that_starts_as_the_last_one_ends_begins_a_new_phrase() {
    let mut session = arpeggio(&[
        (ParamId::ArpHold, BandSwitch::Enabled.into()),
        (ParamId::ArpGate, 1.0.into()),
    ]);
    run(&mut session, &note(60, 0.0, 0.5, 100));
    run(&mut session, &note(64, 0.5, 0.25, 100));
    launch(&mut session);
    assert_eq!(heard(&session, 8_000), [(0, vec![60]), (2_000, vec![64])]);
}

/// 1 ステップで読むのは、新しいほうの 32 個。ループの折り返しでは、前の回の終わりに弾いたものから捨てる。
#[test]
fn a_step_reads_the_newest_notes_across_the_end_of_the_loop() {
    let mut session = arpeggio(&[(ParamId::ArpStyle, ArpStyle::Chord.into())]);
    for up in 0..30 {
        run(&mut session, &note(up, 3.9, 0.05, 100));
        run(&mut session, &note(40 + up, 0.0, 0.1, 100));
    }
    launch(&mut session);
    let plan = planned(&session);
    let mut engine = Engine::new(RATE);
    // 2 周めの頭の 10 フレームあと。
    engine.render(&plan, &mut vec![0.0; 2 * 16_010]);
    let now: Vec<u8> = sounding(&engine).iter().map(|own| own.0).collect();
    assert_eq!(now.len(), VOICES);
    assert_eq!(now.iter().filter(|pitch| **pitch < 40).count(), 2);
}

/// 上限より多くのノートが同じフレームで終わっても、あとから弾いたノートが作った音まで、すべて離れる。
#[test]
fn a_burst_of_note_offs_ends_every_made_note() {
    let mut session = song(120, 4.0);
    run(&mut session, &insert(1, DeviceKind::Chord));
    run(&mut session, &set(1, ParamId::Chord1, 7.0));
    for pitch in 0..50 {
        run(&mut session, &note(pitch, 0.0, 1.0, 100));
    }
    for pitch in 60..65 {
        run(&mut session, &note(pitch, 0.25, 0.75, 100));
    }
    launch(&mut session);
    let plan = planned(&session);
    let mut engine = Engine::new(RATE);
    engine.render(&plan, &mut vec![0.0; 2 * 3_900]);
    let late = sounding(&engine).iter().filter(|own| own.0 >= 60).count();
    assert_eq!(late, 10);
    engine.render(&plan, &mut [0.0; 2 * 200]);
    assert_eq!(sounding(&engine), []);
}

/// 曲を動かしながら弾いているときに頭出しをしても、押さえている鍵は次のステップから続き、鳴っている音の残りの長さは変わらない。
#[test]
fn a_seek_moves_the_held_keys_and_the_sounding_step_with_the_song() {
    let mut session = arpeggio(&[(ParamId::ArpGate, 0.25.into())]);
    run(&mut session, &arm(true));
    run(&mut session, &Command::TransportStart);
    let mut engine = Engine::new(RATE);
    let keys = [(8_005, on(60, 100))];
    // 9,000 フレームのステップが 250 フレーム鳴る。その途中の 9,100 フレームで、曲の頭の近く (80 フレーム) へ。
    play(&mut engine, &planned(&session), &keys, 0, 9_100);
    assert_eq!(sounding(&engine), [(60, 100)]);
    let seek = Command::TransportSeek {
        position: SongPosition::Beats(0.02),
    };
    run(&mut session, &seek);
    let plan = planned(&session);
    let mut turns = Vec::new();
    let mut before = true;
    for at in 0..2_000 {
        play(&mut engine, &plan, &[], at, 1);
        let now = !sounding(&engine).is_empty();
        if now != before {
            turns.push(at);
            before = now;
        }
    }
    assert_eq!(turns, [150, 920, 1_170, 1_920]);
}

/// 止まっている曲で押さえているあいだにテンポを変えると、次のステップから新しい速さになる。
#[test]
fn a_new_tempo_paces_the_held_keys_while_the_song_is_stopped() {
    let mut session = arpeggio(&[(ParamId::ArpGate, 0.5.into())]);
    run(&mut session, &arm(true));
    let mut engine = Engine::new(RATE);
    // 120 BPM の 1 ステップは 1,000 フレーム、240 BPM なら 500 フレーム。
    play(
        &mut engine,
        &planned(&session),
        &[(0, on(60, 100))],
        0,
        1_000,
    );
    run(&mut session, &Command::TempoSet { bpm: 240.0 });
    let plan = planned(&session);
    let mut starts = Vec::new();
    let mut before = false;
    for at in 0..1_600 {
        play(&mut engine, &plan, &[], at, 1);
        let now = !sounding(&engine).is_empty();
        if now && !before {
            starts.push(at);
        }
        before = now;
    }
    assert_eq!(starts, [0, 500, 1_000, 1_500]);
}

/// オクターブを上げてノート番号の外 (128 以上) に出る音は、並びに入らない。無音のステップにもならない。
#[test]
fn an_octave_past_the_highest_key_takes_no_step() {
    let mut session = arpeggio(&[
        (ParamId::ArpOctaves, 2.0.into()),
        (ParamId::ArpGate, 1.0.into()),
    ]);
    run(&mut session, &note(115, 0.0, 4.0, 100));
    run(&mut session, &note(116, 0.0, 4.0, 100));
    launch(&mut session);
    assert_eq!(
        heard(&session, 4_000),
        [
            (0, vec![115]),
            (1_000, vec![116]),
            (2_000, vec![127]),
            (3_000, vec![115])
        ]
    );
}

// ---- 1 本の流れ (前のデバイスが出したものだけを見る、音はもとの入力を持ち続ける) ----

type Params<'a> = &'a [(ParamId, ParamValue)];

/// 120 BPM (4 分音符は 4,000 フレーム、16 分は 1,000 フレーム) の空のクリップと、ノートのデバイスの並び。
fn chained(devices: &[(DeviceKind, Params<'_>)]) -> Session {
    let mut session = song(120, 4.0);
    for (at, (kind, params)) in devices.iter().enumerate() {
        run(&mut session, &insert(at + 1, *kind));
        for (param, value) in *params {
            run(&mut session, &set(at + 1, *param, *value));
        }
    }
    run(&mut session, &arm(true));
    session
}

const ARP: DeviceKind = DeviceKind::Arpeggiator;

fn rate(rate: DelaySync) -> (ParamId, ParamValue) {
    (ParamId::ArpRate, rate.into())
}

fn full() -> (ParamId, ParamValue) {
    (ParamId::ArpGate, 1.0.into())
}

fn hold() -> (ParamId, ParamValue) {
    (ParamId::ArpHold, BandSwitch::Enabled.into())
}

/// C メジャーの外の音を捨てるスケール。
fn only_c_major() -> [(ParamId, ParamValue); 3] {
    [
        (ParamId::ScaleRoot, ScaleRoot::C.into()),
        (ParamId::ScaleType, ScaleType::Major.into()),
        (ParamId::ScaleOutside, ScaleOutside::Drop.into()),
    ]
}

/// 入力 `source` のチャンネル `channel` (0 始まり) から。
const fn by(source: u32, message: MidiMessage) -> LiveDeed {
    LiveDeed::Message {
        source: LiveSource(source),
        message,
    }
}

const fn press(source: u32, channel: u8, key: u8) -> LiveDeed {
    by(
        source,
        MidiMessage::NoteOn {
            channel,
            key,
            velocity: 100,
        },
    )
}

const fn bend(source: u32, channel: u8, value: i16) -> LiveDeed {
    by(source, MidiMessage::Bend { channel, value })
}

/// 押さえている高さが変わるフレームと、その高さ。`deeds` は、フレームの順。
fn traced(session: &Session, deeds: &[(usize, LiveDeed)], frames: usize) -> Vec<(usize, Vec<u8>)> {
    let plan = planned(session);
    let mut engine = Engine::new(RATE);
    let mut traced: Vec<(usize, Vec<u8>)> = vec![(0, Vec::new())];
    for at in 0..frames {
        play(&mut engine, &plan, deeds, at, 1);
        let now: Vec<u8> = sounding(&engine).iter().map(|own| own.0).collect();
        if traced.last().map(|(_, tones)| tones) != Some(&now) {
            traced.push((at, now));
        }
    }
    traced
}

/// 入力を 1 つ抜いて消えるのは、その入力の鍵から来た音だけ。残った入力の鍵は、次のステップからも鳴る。
#[test]
fn unplugging_one_input_never_ends_the_notes_of_another() {
    let session = chained(&[(ARP, &[full()])]);
    let keys = [(0, press(1, 0, 60)), (0, press(2, 1, 70))];
    let gone = |source: u32| (10, LiveDeed::Release(LiveSource(source)));
    let one = |source: u32| traced(&session, &[keys[0], keys[1], gone(source)], 2_500);
    assert_eq!(one(2), [(0, vec![]), (0, vec![60])]);
    assert_eq!(
        one(1),
        [(0, vec![]), (0, vec![60]), (10, vec![]), (1_000, vec![70])]
    );
}

/// ベンドが曲げるのは、そのチャンネルの鍵から来た音だけ。鳴っている音も、これから鳴るステップも。
#[test]
fn a_bend_moves_only_the_notes_of_its_own_channel() {
    let session = chained(&[(ARP, &[full()])]);
    let heard = |bends: &[(usize, LiveDeed)]| {
        let mut deeds = vec![(0, press(1, 0, 60)), (0, press(2, 1, 70))];
        deeds.extend(bends);
        deeds.sort_by_key(|(at, _)| *at);
        let mut engine = Engine::new(RATE);
        // 60 が 1,000 フレームまで、70 が 2,000 フレームまで鳴る。
        play(&mut engine, &planned(&session), &deeds, 0, 2_000)
    };
    let plain = heard(&[]);
    let changes = |bends: &[(usize, LiveDeed)]| first_change(&heard(bends), &plain);
    // 70 のチャンネル: 60 には効かず、70 が鳴り始めたところから。
    let other = changes(&[(5, bend(2, 1, 8_191))]).expect("a change");
    assert!((1_000..1_010).contains(&other), "{other}");
    // 60 のチャンネル: 鳴っているところで、すぐ。
    let own = changes(&[(500, bend(1, 0, 8_191))]).expect("a change");
    assert!((500..510).contains(&own), "{own}");
    // 70 のチャンネルを曲げてから、70 を消す: 残った 60 の、このあとのステップは、曲げなかったときと 1 ビットも違わない。
    let silence = by(
        2,
        MidiMessage::Control {
            channel: 1,
            controller: 120,
            value: 0,
        },
    );
    let alone = heard(&[(6, silence)]);
    assert!(first_change(&alone, &plain).is_some(), "70 は消えている");
    let bent = heard(&[(5, bend(2, 1, 8_191)), (6, silence)]);
    assert_eq!(first_change(&bent, &alone), None);
}

/// 2 台並んだアルペジエーターの後ろは、前が実際に鳴らした音を読む: 前のステップで鳴って、もう離れた音も、次の頭で 1 度は鳴る。
#[test]
fn a_later_arpeggiator_hears_what_the_earlier_one_really_played() {
    let mut session = chained(&[
        (ARP, &[rate(DelaySync::Sixteenth)]),
        (ARP, &[rate(DelaySync::Quarter)]),
    ]);
    run(&mut session, &note(60, 0.2, 0.1, 100));
    launch(&mut session);
    // 前が 0.25 拍 (1,000 フレーム) で鳴らし、後ろが 1 拍めで。
    assert_eq!(
        traced(&session, &[], 8_000),
        [(0, vec![]), (4_000, vec![60]), (6_000, vec![])]
    );
}

/// ホールドするのは、そのデバイスが受け取った音。後ろだけがホールドなら、前が鳴らさなかった音は、持たない。
#[test]
fn a_later_hold_keeps_only_what_reached_it() {
    let mut session = chained(&[(ARP, &[full()]), (ARP, &[full(), hold()])]);
    run(&mut session, &note(60, 0.0, 0.01, 100));
    run(&mut session, &note(64, 0.0, 0.01, 100));
    launch(&mut session);
    assert_eq!(traced(&session, &[], 8_000), [(0, vec![]), (0, vec![60])]);
}

/// 弾いた鍵と、同じノートのクリップは、アルペジエーターが 2 台でも同じ音になる。
#[test]
fn a_short_key_goes_through_two_arpeggiators_like_the_same_note_in_a_clip() {
    let devices: [(DeviceKind, Params<'_>); 2] = [
        (ARP, &[rate(DelaySync::Quarter), full()]),
        (ARP, &[rate(DelaySync::Sixteenth)]),
    ];
    let mut clip = chained(&devices);
    run(&mut clip, &note(60, 0.0, 0.025, 100));
    launch(&mut clip);
    let mut live = chained(&devices);
    run(&mut live, &Command::TransportStart);
    let deeds = [(0, on(60, 100)), (100, off(60))];
    let played = traced(&live, &deeds, 6_000);
    assert_eq!(played, traced(&clip, &[], 6_000));
    let steps = [
        (0, vec![60]),
        (500, vec![]),
        (1_000, vec![60]),
        (1_500, vec![]),
    ];
    assert_eq!(played[1..5], steps);
    assert_eq!(played.len(), 9);
}

/// 前のスケールが捨てた音は、後ろのホールドを解かない。
#[test]
fn a_note_the_scale_drops_never_ends_a_hold() {
    let mut session = chained(&[
        (DeviceKind::Scale, &only_c_major()),
        (ARP, &[full(), hold()]),
    ]);
    run(&mut session, &note(60, 0.0, 0.02, 100));
    run(&mut session, &note(61, 0.3, 0.02, 100));
    launch(&mut session);
    assert_eq!(traced(&session, &[], 8_000), [(0, vec![]), (0, vec![60])]);
}

/// 鳴らないノートは、1 フレームに鳴らせる数を使わない: 同時の 96 個のうち、41 個めだけが音になるなら、それが鳴る。
#[test]
fn notes_the_scale_drops_never_use_up_the_limit() {
    for arp in [false, true] {
        let scale = only_c_major();
        let devices: [(DeviceKind, Params<'_>); 2] =
            [(DeviceKind::Scale, &scale), (ARP, &[full()])];
        let mut session = chained(&devices[..=usize::from(arp)]);
        for at in 0..96 {
            let pitch = if at == 40 { 60 } else { 61 };
            run(&mut session, &note(pitch, 0.0, 1.0, 100));
        }
        launch(&mut session);
        assert_eq!(
            traced(&session, &[], 4_100),
            [(0, vec![]), (0, vec![60]), (4_000, vec![])]
        );
    }
}

/// スケールを変えて、鳴っている高さが音にならなくなっても、鳴っている音は自分のノートの終わりで離れる。
#[test]
fn a_sounding_note_still_ends_after_its_pitch_stops_making_notes() {
    let mut session = chained(&[(DeviceKind::Scale, &[])]);
    run(&mut session, &note(60, 0.0, 1.0, 100));
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), &[], 0, 100);
    for (param, value) in only_c_major() {
        run(&mut session, &set(1, param, value));
    }
    run(&mut session, &set(1, ParamId::ScaleTranspose, 1.0));
    let plan = planned(&session);
    play(&mut engine, &plan, &[], 0, 3_900);
    assert_eq!(sounding(&engine), [(60, 100)]);
    play(&mut engine, &plan, &[], 0, 1);
    assert_eq!(sounding(&engine), []);
}

/// 1 フレームに鳴らし始める音は、弾いた鍵でも、加工したあとの数で 32 個まで。クリップの音とも分け合う。離すほうは、いつも通る。
#[test]
fn one_limit_covers_played_keys_and_clips_after_the_chord() {
    let fifth = (ParamId::Chord1, ParamValue::Number(7.0));
    let mut session = chained(&[(DeviceKind::Chord, &[fifth])]);
    let keys = |at: usize| (40..=71).map(move |key| (at, on(key, 100)));
    let all: Vec<_> = keys(0).chain((40..72).map(|key| (50, off(key)))).collect();
    let mut engine = Engine::new(RATE);
    let plan = planned(&session);
    play(&mut engine, &plan, &all, 0, 10);
    let census = engine.census();
    assert_eq!(
        (census.started, census.rejected, census.stolen),
        (32, 32, 0)
    );
    // 新しい鍵から鳴る: 56〜71 と、その 7 半音上。
    let heard: Vec<u8> = sounding(&engine).iter().map(|own| own.0).collect();
    assert_eq!((heard[0], heard[31]), (56, 78));
    play(&mut engine, &plan, &all, 10, 100);
    assert_eq!(sounding(&engine), []);

    // 弾いた 10 個 (20 音) と、同じフレームのクリップの 10 個 (20 音): 合わせて 32 音。
    for pitch in 80..90 {
        run(&mut session, &note(pitch, 0.0, 1.0, 100));
    }
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    let ten: Vec<_> = keys(0).take(10).collect();
    play(&mut engine, &planned(&session), &ten, 0, 1);
    let census = engine.census();
    assert_eq!((census.started, census.rejected), (32, 8));
    // 同じフレームでは、クリップのノートが新しい。
    assert_eq!(engine.sounding().filter(|own| own.1 >= 80).count(), 20);
}

/// 続けて鳴らし始める音は、128 フレームの区切りごとに 64 個まで。ブロックの切り方にも、計画の取り替えにもよらない。
#[test]
fn a_run_of_onsets_is_bounded_whatever_the_blocks() {
    let mut session = chained(&[(DeviceKind::Chord, &[(ParamId::Chord1, 7.0.into())])]);
    // 20 フレームごとに 16 個 (32 音)。
    for at in 0..5 {
        for pitch in 0..16 {
            let start = f64::from(at) * 0.005;
            run(&mut session, &note(40 + pitch, start, 0.004, 100));
        }
    }
    launch(&mut session);
    for blocks in [&[128][..], &[1], &[7, 50]] {
        let mut engine = Engine::new(RATE);
        let mut at = 0;
        for frames in blocks.iter().cycle() {
            if at == 128 {
                break;
            }
            let frames = (*frames).min(128 - at);
            engine.render(&planned(&session), &mut vec![0.0; frames * 2]);
            at += frames;
        }
        let census = engine.census();
        assert_eq!(census.started, 64, "{blocks:?}");
        assert_eq!(census.released, 64, "{blocks:?}");
        assert_eq!(sounding(&engine), []);
    }
}

/// 止まっている曲で、何も押さえていないところで弾いた鍵は、前に弾いた鍵のステップを待たず、すぐ鳴る。
#[test]
fn a_new_key_sounds_at_once_after_the_last_one_was_let_go() {
    let session = chained(&[(ARP, &[])]);
    let deeds = [(0, on(60, 100)), (10, off(60)), (700, on(62, 100))];
    assert_eq!(
        traced(&session, &deeds, 1_750),
        [
            (0, vec![]),
            (0, vec![60]),
            (500, vec![]),
            (700, vec![62]),
            (1_200, vec![]),
            (1_700, vec![62])
        ]
    );
}

/// 1 フレームも押さえていない鍵は、ステップを待っていても、鳴らない。ほかの鍵のホールドも解かない。
#[test]
fn a_key_let_go_in_its_own_frame_never_sounds() {
    let mut session = chained(&[(ARP, &[])]);
    run(&mut session, &Command::TransportStart);
    let deeds = [(100, on(60, 100)), (100, off(60))];
    assert_eq!(traced(&session, &deeds, 3_000), [(0, vec![])]);
    let session = chained(&[(ARP, &[full(), hold()])]);
    let deeds = [
        (0, on(64, 100)),
        (10, off(64)),
        (100, on(60, 100)),
        (100, off(60)),
    ];
    assert_eq!(
        traced(&session, &deeds, 3_000),
        [(0, vec![]), (0, vec![64])]
    );
}

/// ステップの頭を含まないループで弾いて離した鍵は、1 ステップのあいだ待って、鳴らずに終わる。ループを切っても、あとから鳴らない。
#[test]
fn a_key_whose_step_never_comes_is_let_go_after_one_step() {
    let mut session = chained(&[(ARP, &[rate(DelaySync::Quarter)])]);
    let range = Command::LoopSet {
        start: SongPosition::Beats(0.25),
        end: SongPosition::Beats(0.75),
    };
    run(&mut session, &range);
    run(&mut session, &Command::LoopSetEnabled { enabled: true });
    run(&mut session, &Command::TransportStart);
    let mut soon = session.clone();
    run(&mut soon, &Command::LoopSetEnabled { enabled: false });
    let deeds = [(1_100, on(60, 100)), (1_200, off(60))];
    // 弾いてから 1 ステップ (4,000 フレーム) たったあとで、ループを切る。
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), &deeds, 0, 5_101);
    let plan = planned(&soon);
    for at in 0..8_000 {
        play(&mut engine, &plan, &[], at, 1);
        assert_eq!(sounding(&engine), [], "{at}");
    }
    // 待っているうちにループを切れば、次の頭で 1 度鳴る。
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), &deeds, 0, 2_000);
    play(&mut engine, &planned(&soon), &[], 0, 2_010);
    assert_eq!(sounding(&engine), [(60, 100)]);
}

/// 値を変えても、もう鳴り終わった音は戻らない: ステップを長くしても、ホールドを切って入れ直しても。
#[test]
fn a_change_of_rate_or_hold_never_brings_old_notes_back() {
    let mut session = chained(&[(ARP, &[])]);
    run(&mut session, &note(60, 0.3, 0.01, 100));
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    // 0.5 拍 (2,000 フレーム) で 1 度鳴る。
    play(&mut engine, &planned(&session), &[], 0, 2_010);
    assert_eq!(sounding(&engine), [(60, 100)]);
    let (param, value) = rate(DelaySync::Quarter);
    run(&mut session, &set(1, param, value));
    let plan = planned(&session);
    play(&mut engine, &plan, &[], 0, 1_000);
    for at in 0..8_000 {
        play(&mut engine, &plan, &[], at, 1);
        assert_eq!(sounding(&engine), [], "{at}");
    }

    let mut session = chained(&[(ARP, &[hold(), full()])]);
    let mut engine = Engine::new(RATE);
    let deeds = [(0, on(60, 100)), (10, off(60))];
    play(&mut engine, &planned(&session), &deeds, 0, 2_500);
    assert_eq!(sounding(&engine), [(60, 100)]);
    for (on, frames) in [(BandSwitch::Disabled, 1_500), (BandSwitch::Enabled, 2_000)] {
        run(&mut session, &set(1, ParamId::ArpHold, on));
        play(&mut engine, &planned(&session), &[], 0, frames);
        assert_eq!(sounding(&engine), []);
    }
}

/// 足す音は 6 つとも鳴る。
#[test]
fn a_chord_adds_all_six_notes() {
    let ups = [3.0, 7.0, 10.0, 14.0, 17.0, 21.0];
    let params = DeviceKind::Chord.params().iter().step_by(2);
    let params: Vec<_> = params.copied().zip(ups.map(ParamValue::Number)).collect();
    let session = chained(&[(DeviceKind::Chord, &params)]);
    let heard = traced(&session, &[(0, on(50, 100))], 1);
    assert_eq!(heard[1].1, [50, 53, 57, 60, 64, 67, 71]);
}

/// 前のアルペジエーターより後ろだけが変わったら、前が持っている音 (ホールドしている、もう離れた鍵も) は続く。
#[test]
fn a_new_arpeggiator_behind_leaves_the_earlier_one_holding() {
    let mut session = chained(&[(ARP, &[hold(), full()])]);
    let mut engine = Engine::new(RATE);
    let deeds = [(0, on(60, 100)), (10, off(60))];
    play(&mut engine, &planned(&session), &deeds, 0, 1_300);
    run(&mut session, &insert(2, ARP));
    let plan = planned(&session);
    // 後ろの 1 台は、いまのステップの途中 (300 フレームめ) から、500 フレームめまで鳴らす。
    let mut heard = Vec::new();
    for at in 0..1_000 {
        play(&mut engine, &plan, &[], at, 1);
        heard.push(sounding(&engine).len());
    }
    assert!(heard[..200].iter().all(|own| *own == 1), "いまのステップ");
    assert!(heard[200..700].iter().all(|own| *own == 0), "ゲートのあと");
    assert!(heard[700..].iter().all(|own| *own == 1), "次のステップ");
    // 抜けば、前の 1 台の音が、そのまま鳴る。
    let remove = |device: usize| Command::DeviceRemove {
        track: 1.into(),
        device: device.into(),
    };
    run(&mut session, &remove(2));
    play(&mut engine, &planned(&session), &[], 0, 5_000);
    assert_eq!(sounding(&engine), [(60, 100)]);
    // 前のほうを抜けば、離れた鍵は、もう分からない。
    run(&mut session, &remove(1));
    play(&mut engine, &planned(&session), &[], 0, 5_000);
    assert_eq!(sounding(&engine), []);
}

/// フォローアクションで別のクリップに移ったら、前のクリップのノートは、ホールドしていても残らない。弾いて押さえている鍵は残る。
#[test]
fn a_follow_action_takes_the_held_notes_of_the_old_clip_away() {
    let style = (ParamId::ArpStyle, ArpStyle::Chord.into());
    let mut session = chained(&[(ARP, &[full(), hold(), style])]);
    let name = "y".to_owned();
    let follow = Command::ClipSetFollow {
        track: 1.into(),
        scene: 1.into(),
        count: 4,
        unit: FollowUnit::Beats,
        a: FollowDeed::Next,
        chance_a: 1,
        b: FollowDeed::Nothing,
        chance_b: 0,
    };
    let other = Command::NoteAdd {
        track: 1.into(),
        scene: 2.into(),
        pitch: 67,
        start: 1.0,
        length: 0.5,
        velocity: 100,
    };
    for command in [
        Command::SceneAdd { name: name.clone() },
        Command::ClipSet {
            track: 1.into(),
            scene: 2.into(),
            name,
        },
        follow,
        note(60, 0.0, 0.5, 100),
        other,
    ] {
        run(&mut session, &command);
    }
    launch(&mut session);
    assert_eq!(
        traced(&session, &[], 24_000),
        [
            (0, vec![]),
            (0, vec![60]),
            (16_000, vec![]),
            (20_000, vec![67])
        ]
    );
    assert_eq!(
        traced(&session, &[(100, on(48, 100))], 24_000),
        [
            (0, vec![]),
            (0, vec![60]),
            (1_000, vec![48, 60]),
            (16_000, vec![48]),
            (20_000, vec![48, 67])
        ]
    );
}

/// 途中から作り直したアルペジエーターも、同じ時刻に押した鍵を、低いほうから並べる (押したイベントの順ではない)。
#[test]
fn keys_struck_together_are_read_from_the_lowest_even_midway() {
    let style = (ParamId::ArpStyle, ArpStyle::Played.into());
    let mut session = chained(&[(ARP, &[style])]);
    let mut engine = Engine::new(RATE);
    let deeds = [(0, on(64, 100)), (0, on(60, 100))];
    play(&mut engine, &planned(&session), &deeds, 0, 100);
    assert_eq!(sounding(&engine), [(60, 100)]);
    for bypassed in [true, false] {
        let bypass = Command::DeviceSetBypass {
            track: 1.into(),
            device: 1.into(),
            bypassed,
        };
        run(&mut session, &bypass);
        play(&mut engine, &planned(&session), &[], 0, 50);
    }
    assert_eq!(sounding(&engine), [(60, 100)]);
}

/// 強さ 0 の足す音は、鳴らない (いちばん弱い音としても)。
#[test]
fn an_added_note_of_no_velocity_is_silent() {
    let params = [
        (ParamId::Chord1, 4.0.into()),
        (ParamId::Chord1Vel, 0.0.into()),
        (ParamId::Chord2, 7.0.into()),
    ];
    let session = chained(&[(DeviceKind::Chord, &params)]);
    let heard = traced(&session, &[(0, on(50, 100))], 1);
    assert_eq!(heard[1].1, [50, 57]);
}

/// 持てる数 (32) を超えたら、ホールドしているだけの、もう離れた鍵から捨てる。押さえている鍵は、いちばん古くても残る。
#[test]
fn a_full_hand_lets_go_of_released_keys_first() {
    let style = (ParamId::ArpStyle, ArpStyle::Chord.into());
    let session = chained(&[(ARP, &[full(), hold(), style])]);
    let mut deeds: Vec<_> = (40..72)
        .map(|key| (usize::from(key - 40), on(key, 100)))
        .collect();
    deeds.extend([(100, off(50)), (200, on(80, 100))]);
    let last = traced(&session, &deeds, 1_100).pop().expect("a chord");
    let expected: Vec<u8> = (40..72).filter(|key| *key != 50).chain([80]).collect();
    assert_eq!(last, (1_000, expected));
}

/// 途中から鳴らすステップは、その頭のあとに来た音を読まない。
#[test]
fn a_step_entered_midway_reads_only_what_was_there_at_its_head() {
    let mut session = chained(&[(ARP, &[full()])]);
    let mut engine = Engine::new(RATE);
    let deeds = [(0, on(64, 100)), (300, on(60, 100))];
    play(&mut engine, &planned(&session), &deeds, 0, 350);
    for bypassed in [true, false] {
        let bypass = Command::DeviceSetBypass {
            track: 1.into(),
            device: 1.into(),
            bypassed,
        };
        run(&mut session, &bypass);
        play(&mut engine, &planned(&session), &[], 0, 50);
    }
    assert_eq!(sounding(&engine), [(64, 100)]);
}

/// 鳴らしながらノートを消したり、もう終わったところまで縮めたりしたら、次のステップからは読まない。
#[test]
fn a_note_taken_away_while_it_sounds_leaves_the_arpeggiator() {
    let (track, note_ref) = (1, 1);
    let remove = Command::NoteRemove {
        track: track.into(),
        scene: 1.into(),
        note: note_ref.into(),
    };
    let shorten = Command::NoteSetLength {
        track: track.into(),
        scene: 1.into(),
        note: note_ref.into(),
        length: 0.05,
    };
    for command in [remove, shorten] {
        let mut session = chained(&[(ARP, &[full()])]);
        run(&mut session, &note(60, 0.0, 3.0, 100));
        launch(&mut session);
        let mut engine = Engine::new(RATE);
        play(&mut engine, &planned(&session), &[], 0, 500);
        run(&mut session, &command);
        let plan = planned(&session);
        play(&mut engine, &plan, &[], 0, 500);
        assert_eq!(sounding(&engine), [(60, 100)], "いまのステップは終わりまで");
        play(&mut engine, &plan, &[], 0, 1);
        assert_eq!(sounding(&engine), [], "{command:?}");
    }
}

/// 同じ制御側が、前の計画から使い回すクリップの索引も、音になる高さが変われば、作り直す。
#[test]
fn a_changed_scale_lets_the_notes_it_dropped_sound_again() {
    let mut session = chained(&[(DeviceKind::Scale, &only_c_major())]);
    run(&mut session, &note(61, 1.0, 1.0, 100));
    launch(&mut session);
    let mut planner = Planner::new(RATE);
    let mut engine = Engine::new(RATE);
    let mut heard = |session: &Session, frames: usize| {
        let (project, runtime) = (session.project(), session.runtime());
        let plan = planner.plan(Generation::FIRST, project, runtime);
        engine.render(&plan.expect("room"), &mut vec![0.0; frames * 2]);
        sounding(&engine)
    };
    assert_eq!(heard(&session, 100), []);
    run(
        &mut session,
        &set(1, ParamId::ScaleOutside, ScaleOutside::Nearest),
    );
    assert_eq!(heard(&session, 4_000), [(60, 100)]);
}

// ---- 上限と、同じフレーム ----

/// 1 拍に 33 個。持てるのは 32 個で、いちばん古いものを捨てる: 続けて鳴らしても、頭出しで途中から入っても、同じ音が残る。
/// ノートが同じ拍に並んでいても、少しずつ遅れていても。
#[test]
fn entering_midway_keeps_the_same_notes_as_playing_through() {
    for apart in [0.0, 0.001] {
        for (devices, steps) in [
            (vec![(ARP, vec![full()])], true),
            (vec![(DeviceKind::Chord, vec![])], false),
        ] {
            let devices: Vec<_> = devices
                .iter()
                .map(|(kind, own)| (*kind, &own[..]))
                .collect();
            let mut session = chained(&devices);
            for (nth, pitch) in (40..=72).enumerate() {
                run(&mut session, &note(pitch, nth as f64 * apart, 1.0, 100));
            }
            launch(&mut session);
            let seek = |beats: f64| Command::TransportSeek {
                position: SongPosition::Beats(beats),
            };
            // 2 つめのステップ (0.25 拍 = 1,000 フレーム) の中まで。
            let through = {
                let mut engine = Engine::new(RATE);
                play(&mut engine, &planned(&session), &[], 0, 1_201);
                sounding(&engine)
            };
            let midway = {
                let mut engine = Engine::new(RATE);
                play(&mut engine, &planned(&session), &[], 0, 1_000);
                let mut session = session.clone();
                run(&mut session, &seek(0.3));
                play(&mut engine, &planned(&session), &[], 0, 1);
                sounding(&engine)
            };
            assert_eq!(through, midway, "{devices:?} {apart}");
            // 並びは、最後の音が来たあとの、はじめの頭から数える。
            let lowest = if steps && apart == 0.0 { 42 } else { 41 };
            assert_eq!(through[0].0, lowest, "いちばん古い 40 は、もう持っていない");
        }
    }
}

/// 同じフレームで押して離した鍵は、持っている音を押し出さず、鳴らせる数も使わない。
#[test]
fn a_key_of_no_length_takes_nothing_from_the_others() {
    let mut session = chained(&[(ARP, &[full()])]);
    for pitch in 40..=71 {
        run(&mut session, &note(pitch, 0.0, 1.0, 100));
    }
    launch(&mut session);
    let brief = [(100, on(90, 100)), (100, off(90))];
    let with = traced(&session, &brief, 1_100);
    assert_eq!(with, [(0, vec![]), (0, vec![40]), (1_000, vec![41])]);

    let session = chained(&[(DeviceKind::Chord, &[(ParamId::Chord1, 7.0.into())])]);
    let mut deeds: Vec<_> = (40..56)
        .flat_map(|key| [(5, on(key, 100)), (5, off(key))])
        .collect();
    deeds.push((5, on(80, 100)));
    assert_eq!(
        traced(&session, &deeds, 10),
        [(0, vec![]), (5, vec![80, 87])]
    );
}

/// 区切りの上限が数えるのは、ノートのデバイスを通った音だけ。デバイスのないあいだにいくつ鳴らしても、同じ区切りのうちにデバイスが戻ったとき、
/// 枠はまるごと残っている。
#[test]
fn what_sounded_without_note_devices_does_not_use_up_the_limit() {
    let session = chained(&[(DeviceKind::Scale, &[])]);
    let remove = Command::DeviceRemove {
        track: 1.into(),
        device: 1.into(),
    };
    // 1 フレームに 1 つ弾いて、次のフレームで離す: 横取りも、持てる数も、かかわらない。
    let tap = |at: usize| {
        let key = 40 + u8::try_from(at % 40).expect("a key");
        [(at, Act::Play(on(key, 100))), (at + 1, Act::Play(off(key)))]
    };
    let run = |through: usize| {
        let mut acts = vec![(0, Act::Edit(remove.clone()))];
        acts.extend((1..50).flat_map(tap));
        acts.push((55, Act::Edit(Command::Undo)));
        acts.extend((60..60 + through).flat_map(tap));
        acts.sort_by_key(|(at, _)| *at);
        compare(&session, 127, &acts).expect("the engine and the definition agree")
    };
    assert_eq!(run(64), Outcome::Whole { crowded: false });
    assert_eq!(
        run(65),
        Outcome::Whole { crowded: true },
        "65 個めは入らない"
    );
}

/// 数えた発音は、頭に戻したときも、別の文書にしたときも、はじめから数え直す。中身の同じ計画への取り替えでは、続きから。
#[test]
fn the_limits_start_again_with_a_new_song() {
    let mut session = chained(&[(DeviceKind::Chord, &[])]);
    run(&mut session, &note(80, 0.0, 1.0, 100));
    launch(&mut session);
    let keys = |at: usize| (40..72).map(move |key| (at, on(key, 100)));
    let gone = (40..72).map(|key| (1, off(key)));
    let deeds: Vec<_> = keys(0).chain(gone).chain(keys(1)).collect();
    let full = |engine: &mut Engine, session: &Session| {
        // 横取りした音が消えるのを待っても、まだ同じ区切りの中。
        play(engine, &planned(session), &deeds, 0, 50);
        assert_eq!(engine.census().started, 64);
    };
    let mut quiet = session.clone();
    run(&mut quiet, &Command::TrackStop { track: 1.into() });

    let mut engine = Engine::new(RATE);
    full(&mut engine, &quiet);
    let before = engine.census().rejected;
    play(
        &mut engine,
        &planned_as(Generation::FIRST.next(), &session),
        &[],
        0,
        1,
    );
    assert_eq!(sounding(&engine), [(80, 100)], "別の文書");
    assert_eq!(engine.census().rejected, before);

    let mut engine = Engine::new(RATE);
    full(&mut engine, &quiet);
    engine.reset();
    play(&mut engine, &planned(&session), &[], 0, 1);
    assert_eq!(sounding(&engine), [(80, 100)], "頭に戻す");

    let mut engine = Engine::new(RATE);
    full(&mut engine, &quiet);
    engine.locate(SampleFrame::ZERO);
    play(&mut engine, &planned(&quiet), &[(0, on(90, 100))], 0, 1);
    assert!(sounding(&engine).contains(&(90, 100)), "番号を戻す");

    let mut engine = Engine::new(RATE);
    full(&mut engine, &quiet);
    play(&mut engine, &planned(&quiet), &[(0, on(90, 100))], 0, 1);
    assert!(
        !sounding(&engine).contains(&(90, 100)),
        "同じ文書の、中身の同じ計画"
    );
}

/// 鳴らさなかった音は、加工したあとの数で数える。
#[test]
fn the_notes_left_out_are_counted_after_the_chord() {
    let mut session = chained(&[(DeviceKind::Chord, &[(ParamId::Chord1, 7.0.into())])]);
    for pitch in 40..=59 {
        run(&mut session, &note(pitch, 0.0, 1.0, 100));
    }
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), &[], 0, 1);
    assert_eq!((engine.census().started, engine.census().rejected), (32, 8));
    // 加工する前に断ったノートも、同じ数え方で: 100 個 × 2 音 − 32。
    let mut session = chained(&[(DeviceKind::Chord, &[(ParamId::Chord1, 7.0.into())])]);
    for pitch in 0..100 {
        run(&mut session, &note(pitch, 0.0, 1.0, 100));
    }
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), &[], 0, 1);
    assert_eq!(
        (engine.census().started, engine.census().rejected),
        (32, 168)
    );
}

/// 和音の途中で枠が埋まったら、入らなかった音だけを数える: 3 つの音の和音 11 個で 33 個、鳴るのは 32 個。
#[test]
fn a_chord_cut_by_the_limit_counts_the_tones_it_lost() {
    let tones = [
        (ParamId::Chord1, 7.0.into()),
        (ParamId::Chord2, 12.0.into()),
    ];
    let mut session = chained(&[(DeviceKind::Chord, &tones)]);
    for pitch in 40..=50 {
        run(&mut session, &note(pitch, 0.0, 1.0, 100));
    }
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), &[], 0, 1);
    assert_eq!((engine.census().started, engine.census().rejected), (32, 1));
}

/// 途中から入れ直す音は、枠を使いきったあとの頭出しでも、すべて持つ。
#[test]
fn entering_midway_does_not_depend_on_what_was_spent() {
    let mut session = chained(&[(ARP, &[full()])]);
    for pitch in 40..=71 {
        run(&mut session, &note(pitch, 0.0, 1.0, 100));
    }
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    // クリップの 32 個と、次のフレームの鍵 32 個で、区切り 1 つぶんを使いきる。鍵は離しておく。
    let mut deeds: Vec<_> = (72..104).map(|key| (1, on(key, 100))).collect();
    deeds.extend((72..104).map(|key| (2, off(key))));
    play(&mut engine, &planned(&session), &deeds, 0, 50);
    let seek = Command::TransportSeek {
        position: SongPosition::Beats(0.3),
    };
    run(&mut session, &seek);
    let plan = planned(&session);
    play(&mut engine, &plan, &[], 0, 1);
    assert_eq!(engine.sounding().count(), 1);
    // 次のステップも、クリップの音。
    play(&mut engine, &plan, &[], 0, 1_000);
    assert_eq!(engine.sounding().count(), 1);
}

/// 1 フレームより短いノートが、同じフレームに 100 個 (1 つずつ渡される) でも、残るのは新しいほうから 32 個。
#[test]
fn a_crowd_of_brief_notes_keeps_the_newest() {
    let mut session = chained(&[(DeviceKind::Chord, &[])]);
    for pitch in 0..100 {
        // 1 フレーム (0.00025 拍) の境をまたぐので、1 フレームだけ鳴る。
        run(&mut session, &note(pitch, 0.0002, 0.0001, 100));
    }
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    let plan = planned(&session);
    play(&mut engine, &plan, &[], 0, 1);
    let mut heard = sounding(&engine);
    if heard.is_empty() {
        play(&mut engine, &plan, &[], 0, 1);
        heard = sounding(&engine);
    }
    let heard: Vec<u8> = heard.iter().map(|own| own.0).collect();
    assert_eq!(heard, (68..100).collect::<Vec<u8>>());
    assert_eq!(
        (engine.census().started, engine.census().rejected),
        (32, 68)
    );
}

/// 時計が跳んだら、押さえている鍵の時刻も動く: 曲を動かしてから挿したアルペジエーターは、止まっているあいだに弾いた鍵を、すぐ全部鳴らす。
#[test]
fn keys_keep_their_age_when_the_song_starts() {
    let mut session = chained(&[]);
    let mut engine = Engine::new(RATE);
    let deeds = [(0, on(60, 100)), (2_500, on(64, 100))];
    play(&mut engine, &planned(&session), &deeds, 0, 3_000);
    run(&mut session, &Command::TransportStart);
    play(&mut engine, &planned(&session), &[], 0, 300);
    run(&mut session, &insert(1, ARP));
    run(&mut session, &set(1, ParamId::ArpStyle, ArpStyle::Chord));
    run(&mut session, &set(1, ParamId::ArpGate, 1.0));
    play(&mut engine, &planned(&session), &[], 0, 1);
    assert_eq!(sounding(&engine), [(60, 100), (64, 100)]);
}

/// 鳴り始めるのを待っている鍵にも、ベンドは効く: 同じフレームなら、弾いてから曲げても、曲げてから弾いても、同じ音。
#[test]
fn a_bend_reaches_a_key_that_is_about_to_sound() {
    let session = chained(&[(ARP, &[full()])]);
    let heard = |deeds: &[(usize, LiveDeed)]| {
        play(&mut Engine::new(RATE), &planned(&session), deeds, 0, 1_500)
    };
    let (key, turn) = ((0, press(1, 0, 60)), (0, bend(1, 0, 8_191)));
    assert_eq!(
        first_change(&heard(&[key, turn]), &heard(&[turn, key])),
        None
    );
    assert!(first_change(&heard(&[key]), &heard(&[turn, key])).is_some());
}

/// 続けて 2 度頭出ししたら、鳴るのは 2 度めの先のノートだけ。1 度めの先で鳴るはずだったノートは、残らない。
#[test]
fn a_second_seek_leaves_nothing_of_the_first() {
    let mut session = chained(&[(DeviceKind::Chord, &[])]);
    run(&mut session, &note(60, 0.0, 1.0, 100));
    run(&mut session, &note(64, 1.0, 1.0, 100));
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), &[], 0, 10);
    for (beats, frames) in [(0.3, 0), (1.3, 1)] {
        let seek = Command::TransportSeek {
            position: SongPosition::Beats(beats),
        };
        run(&mut session, &seek);
        play(&mut engine, &planned(&session), &[], 0, frames);
    }
    assert_eq!(sounding(&engine), [(64, 100)]);
}

/// 頭出しのあと、まだ 1 フレームも書かないうちに消したノートは、鳴らない。
#[test]
fn a_note_removed_before_its_frame_never_sounds() {
    let mut session = chained(&[(DeviceKind::Chord, &[])]);
    run(&mut session, &note(60, 0.0, 1.0, 100));
    run(&mut session, &note(64, 0.0, 1.0, 100));
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), &[], 0, 10);
    let seek = Command::TransportSeek {
        position: SongPosition::Beats(0.3),
    };
    run(&mut session, &seek);
    play(&mut engine, &planned(&session), &[], 0, 0);
    let remove = Command::NoteRemove {
        track: 1.into(),
        scene: 1.into(),
        note: 1.into(),
    };
    run(&mut session, &remove);
    play(&mut engine, &planned(&session), &[], 0, 1);
    assert_eq!(sounding(&engine), [(64, 100)]);
}

/// ホールドを切ったときに、まだ 1 度も読んでいない鍵は、ホールドのないときと同じに、次の頭で 1 度だけ鳴る。
#[test]
fn a_key_not_read_yet_still_sounds_once_when_hold_goes_off() {
    let mut session = chained(&[(ARP, &[full(), hold()])]);
    run(&mut session, &Command::TransportStart);
    let mut engine = Engine::new(RATE);
    let deeds = [(100, on(60, 100)), (200, off(60))];
    play(&mut engine, &planned(&session), &deeds, 0, 300);
    run(
        &mut session,
        &set(1, ParamId::ArpHold, BandSwitch::Disabled),
    );
    let plan = planned(&session);
    play(&mut engine, &plan, &[], 0, 710);
    assert_eq!(sounding(&engine), [(60, 100)]);
    play(&mut engine, &plan, &[], 0, 1_000);
    assert_eq!(sounding(&engine), []);
}

/// 鳴っているクリップを、ノートのデバイスのある別のトラックへ移すと、持っている音も一緒に止まり、先では、起動してから先のデバイスで鳴る。
/// 取り消しても、ひとりでには鳴らない。同じトラックの中で移すなら、何も変わらない。
#[test]
fn a_clip_moved_to_another_track_takes_its_held_notes_along() {
    let mut session = chained(&[(ARP, &[full(), hold()])]);
    for command in [
        note(60, 0.0, 2.0, 100),
        Command::TrackAdd {
            name: "y".to_owned(),
        },
        Command::DeviceInsert {
            track: 2.into(),
            position: 1,
            kind: DeviceKind::Chord,
            chain: None,
        },
        Command::DeviceSetParam {
            track: 2.into(),
            device: 1.into(),
            param: ParamId::Chord1,
            value: 7.0.into(),
        },
        Command::SceneAdd {
            name: "y".to_owned(),
        },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
    ] {
        run(&mut session, &command);
    }
    launch(&mut session);
    let shift = |to_track: usize, to_scene: usize| Command::ClipMove {
        track: 1.into(),
        scene: 1.into(),
        to_track: to_track.into(),
        to_scene: to_scene.into(),
    };
    let frames = |engine: &mut Engine, session: &Session, count| {
        play(engine, &planned(session), &[], 0, count)
    };
    let begin = || {
        let mut engine = Engine::new(RATE);
        frames(&mut engine, &session, 300);
        assert_eq!(sounding(&engine), [(60, 100)]);
        engine
    };

    // 同じトラックの中で。
    let mut stays = session.clone();
    run(&mut stays, &shift(1, 2));
    let heard = frames(&mut begin(), &stays, 3_000);
    assert_eq!(
        first_change(&heard, &frames(&mut begin(), &session, 3_000)),
        None
    );

    // 別のトラックへ。ホールドしていた音も残らない。
    let mut engine = begin();
    run(&mut session, &shift(2, 1));
    for count in [1, 3_000] {
        frames(&mut engine, &session, count);
        assert_eq!(sounding(&engine), []);
    }
    let mut undone = session.clone();
    run(&mut undone, &Command::Undo);
    let there = Command::ClipLaunch {
        track: 2.into(),
        scene: 1.into(),
    };
    run(&mut session, &there);
    frames(&mut engine, &session, 10);
    assert_eq!(sounding(&engine), [(60, 100), (67, 100)]);
    frames(&mut engine, &undone, 3_000);
    assert_eq!(sounding(&engine), []);
}

/// 何かを押さえているところに来た音は、ホールドしている音に加わる。そのすぐあと、次のステップより前に、押さえていた音がなくなっても、同じ。
/// (来たあとの様子で決めると、何も押さえていないところに来たことになり、ホールドしていた音が消える。#165)
#[test]
fn held_notes_stay_when_the_note_beside_them_is_taken_away_before_the_next_step() {
    let straight = (ParamId::ArpRetrigger, BandSwitch::Disabled.into());
    let mut session = chained(&[(ARP, &[full(), hold(), straight])]);
    run(
        &mut session,
        &Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
    );
    let lift = |source, key| by(source, MidiMessage::NoteOff { channel: 0, key });
    // 60 は 400 フレームで離れてホールドになり、70 を押さえているあいだの 1,200 フレームに、64 が来る。1,250 フレームで 70 がなくなる。
    let after = |session: &Session, deeds: &[(usize, LiveDeed)], edit: Option<&Command>| {
        let mut session = session.clone();
        let mut engine = Engine::new(RATE);
        play(&mut engine, &planned(&session), deeds, 0, 1_250);
        assert_eq!(sounding(&engine), [(70, 100)]);
        let late: Vec<_> = deeds.iter().filter(|own| own.0 >= 1_250).collect();
        let late: Vec<_> = late.iter().map(|own| (own.0 - 1_250, own.1)).collect();
        if let Some(edit) = edit {
            run(&mut session, edit);
        }
        let plan = planned(&session);
        play(&mut engine, &plan, &late, 0, 751);
        let step = sounding(&engine);
        play(&mut engine, &plan, &[], 0, 1_000);
        [step, sounding(&engine)]
    };
    let both = [vec![(60, 100)], vec![(64, 100)]];

    // 70 は鍵、ほかはクリップ。
    let mut song = session.clone();
    run(&mut song, &note(60, 0.0, 0.1, 100));
    run(&mut song, &note(64, 0.3, 0.1, 100));
    launch(&mut song);
    let key = (300, press(1, 0, 70));
    assert_eq!(
        after(&song, &[key], Some(&arm(false))),
        both,
        "アームを外す"
    );
    let gone = (1_250, LiveDeed::Release(LiveSource(1)));
    assert_eq!(after(&song, &[key, gone], None), both, "入力がなくなる");

    // 70 はクリップ、ほかは鍵。
    let mut song = session;
    run(&mut song, &note(70, 0.05, 2.0, 100));
    launch(&mut song);
    let keys = [
        (0, press(1, 0, 60)),
        (400, lift(1, 60)),
        (1_200, press(1, 0, 64)),
    ];
    let stop = Command::TrackStop { track: 1.into() };
    assert_eq!(after(&song, &keys, Some(&stop)), both, "クリップを止める");
}

/// ホールドを切るすぐ前に弾き直した高さは、1 つだけ持つ: 前に離れて、まだ読んでいなかったほうは、弾き直したときに捨ててある。
#[test]
fn a_key_struck_again_just_before_hold_goes_off_is_held_once() {
    let mut session = chained(&[(ARP, &[full(), hold()])]);
    run(&mut session, &Command::TransportStart);
    let mut engine = Engine::new(RATE);
    let deeds = [
        (100, on(60, 100)),
        (100, on(72, 100)),
        (150, off(60)),
        (200, on(60, 50)),
    ];
    play(&mut engine, &planned(&session), &deeds, 0, 250);
    run(
        &mut session,
        &set(1, ParamId::ArpHold, BandSwitch::Disabled),
    );
    let plan = planned(&session);
    // 1 度めの頭で 72 と 60 (弾き直したほう) だけを読む: 頭は、低いほうの 60。
    play(&mut engine, &plan, &[], 0, 751);
    assert_eq!(sounding(&engine), [(60, 50)]);
}

/// 置き場がいっぱいのところで、同じフレームのうちに押して離した鍵。ノートのデバイスがあれば、なかったことになり、何も押し出さない。
/// なければ、弾いたときに置き場を取る (ノートのデバイスができる前から同じ)。
#[test]
fn a_key_let_go_in_its_own_frame_takes_a_voice_only_without_note_devices() {
    let octave = [(ParamId::Chord1, 12.0.into())];
    let with = chained(&[(DeviceKind::Chord, &octave)]);
    let mut without = with.clone();
    let remove = Command::DeviceRemove {
        track: 1.into(),
        device: 1.into(),
    };
    run(&mut without, &remove);
    // 16 個の鍵が、2 音ずつ。
    let full: Vec<_> = (0..16u8)
        .map(|nth| (usize::from(nth) * 20, on(30 + nth, 100)))
        .collect();
    let brief = [(0, on(100, 100)), (0, off(100))];
    let after = |plan: &Session| {
        let mut engine = Engine::new(RATE);
        play(&mut engine, &planned(&with), &full, 0, 400);
        assert_eq!(engine.sounding().count(), VOICES);
        play(&mut engine, &planned(plan), &brief, 0, 10);
        engine.sounding().count()
    };
    assert_eq!(after(&with), VOICES);
    assert_eq!(after(&without), VOICES - 1);
}

/// 折り返したフレームで起きた、待たない起動は、どのフレームで起きた起動とも、ノートの長さが違わない (1 フレームに満たない端数も、余らない)。
#[test]
fn an_immediate_launch_on_the_wrap_plays_its_notes_as_without_a_loop() {
    let mut session = chained(&[]);
    run(&mut session, &Command::TempoSet { bpm: 761.0 });
    run(
        &mut session,
        &Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
    );
    // クリップの頭のノートと、そのあとのノート。
    run(&mut session, &note(64, 0.0, 1.0 / 96.0, 100));
    run(&mut session, &note(60, 1.0 / 48.0, 1.0 / 24.0, 100));
    let range = Command::LoopSet {
        start: SongPosition::Beats(0.5),
        end: SongPosition::Beats(1.4375),
    };
    run(&mut session, &range);
    run(&mut session, &Command::TransportStart);
    let heard = |enabled| {
        let mut session = session.clone();
        run(&mut session, &Command::LoopSetEnabled { enabled });
        let mut engine = Engine::new(RATE);
        // ループの終わりは、906 フレームめの途中。
        play(&mut engine, &planned(&session), &[], 0, 906);
        launch(&mut session);
        let plan = planned(&session);
        let mut each = Vec::new();
        for _ in 0..60 {
            play(&mut engine, &plan, &[], 0, 1);
            each.push(sounding(&engine));
        }
        // 頭のノートは、起動したフレームで、1 度だけ鳴り始める。
        assert_eq!(each[0], [(64, 100)]);
        assert_eq!(engine.census().started, 2);
        each
    };
    let looped = heard(true);
    assert!(looped.contains(&vec![(60, 100)]));
    assert_eq!(looped, heard(false));
}

/// 前のステップが離れるちょうどのフレームで、間のデバイスを外す。ホールドする後ろのアルペジエーターは、受け取ってすぐ離れた音を持ち続ける。
#[test]
fn a_step_that_ends_on_the_frame_it_is_handed_over_is_still_held() {
    let first = [
        rate(DelaySync::Quarter),
        (ParamId::ArpGate, ParamValue::Number(0.25)),
    ];
    let last = [rate(DelaySync::Eighth), full(), hold()];
    let mut session = chained(&[(ARP, &first), (ARP, &[]), (ARP, &last)]);
    run(&mut session, &Command::TransportStart);
    let mut engine = Engine::new(RATE);
    play(
        &mut engine,
        &planned(&session),
        &[(0, on(60, 100))],
        0,
        1_000,
    );
    let bypass = Command::DeviceSetBypass {
        track: 1.into(),
        device: 2.into(),
        bypassed: true,
    };
    run(&mut session, &bypass);
    // 次のステップの頭は、2,000 フレーム。
    play(&mut engine, &planned(&session), &[], 0, 1_500);
    assert_eq!(sounding(&engine), [(60, 100)]);
}

/// 同じ高さになった 2 つの音は、鳴り始めたときに先だったほうが鳴る。そのあとで先のノートやその前のノートを消しても、順は入れ替わらない。
#[test]
fn notes_keep_the_order_they_started_in_when_the_clip_is_edited() {
    let major = [
        (ParamId::ScaleTranspose, 3.0.into()),
        (ParamId::ScaleType, ScaleType::Major.into()),
    ];
    let mut session = chained(&[(DeviceKind::Scale, &major), (ARP, &[])]);
    // 38 と 39 は、どちらも 41 になる。
    run(&mut session, &note(30, 0.0, 0.01, 1));
    run(&mut session, &note(38, 0.1, 1.0, 100));
    run(&mut session, &note(39, 0.1, 1.0, 50));
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), &[], 0, 500);
    for (nth, frames) in [(2, 1), (1, 600)] {
        let remove = Command::NoteRemove {
            track: 1.into(),
            scene: 1.into(),
            note: nth.into(),
        };
        run(&mut session, &remove);
        play(&mut engine, &planned(&session), &[], 0, frames);
    }
    assert_eq!(sounding(&engine), [(41, 100)]);
}

/// 鍵を弾いてから、曲を 2.5 拍で止め、`pause` フレームあとに動かして、そこからの 5 つのステップの高さ。1 拍は 4,000 フレーム、
/// ステップは 1,000 フレームで、並びは 4 つ (4 オクターブ)。
fn resumed(key: &[(usize, LiveDeed)], hold: bool, pause: usize, seek: bool) -> Vec<Option<u8>> {
    let mut session = arpeggio(&[
        (ParamId::ArpRate, DelaySync::Sixteenth.into()),
        (ParamId::ArpOctaves, 4.0.into()),
        (
            ParamId::ArpHold,
            if hold {
                BandSwitch::Enabled
            } else {
                BandSwitch::Disabled
            }
            .into(),
        ),
    ]);
    run(&mut session, &arm(true));
    run(&mut session, &note(40, 0.0625, 3.9, 100));
    let at_once = Command::LaunchSetQuantize {
        quantize: LaunchQuantize::None,
    };
    run(&mut session, &at_once);
    launch(&mut session);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &planned(&session), key, 0, 10_000);
    run(&mut session, &Command::TransportStop);
    play(&mut engine, &planned(&session), key, 10_000, pause);
    if seek {
        let position = SongPosition::Beats(2.5);
        run(&mut session, &Command::TransportSeek { position });
    }
    run(&mut session, &Command::TransportStart);
    let plan = planned(&session);
    let step = |_| {
        play(&mut engine, &plan, &[], 0, 100);
        let heard = sounding(&engine).first().map(|own| own.0);
        play(&mut engine, &plan, &[], 0, 900);
        heard
    };
    (0..5).map(step).collect()
}

const PAUSES: [usize; 5] = [500, 1_500, 2_500, 3_500, 4_500];

/// もう離した鍵は、曲を止めて動かしたあとの、クリップの並びを変えない。どれだけ止めていても、鍵を弾かなかったときと同じ (#501)。
#[test]
fn a_key_let_go_long_ago_does_not_move_the_pattern_after_a_pause() {
    let plain = [52, 64, 76, 40, 52].map(Some);
    let before = [(5_500, on(90, 100)), (6_000, off(90))];
    let across = [(5_500, on(90, 100)), (10_100, off(90))];
    for (pause, seek) in PAUSES
        .into_iter()
        .flat_map(|own| [(own, false), (own, true)])
    {
        for key in [&[][..], &before, &across] {
            let heard = resumed(key, false, pause, seek);
            assert_eq!(heard, plain, "{key:?}, {pause}, {seek}");
        }
        // ホールドされていた鍵は、クリップの音が来たところで終わる。並びの頭も、一緒に忘れる。
        let heard = resumed(&before, true, pause, seek);
        assert_eq!(heard, plain, "hold, {pause}, {seek}");
    }
}

/// 押さえたままの鍵は、止めているあいだも、いちばん新しい音: 並びは、弾いてからの長さで決まる。
#[test]
fn a_key_held_over_a_pause_still_leads_the_pattern() {
    let key = [(5_500, on(90, 100))];
    // あとから弾いて、もう離した鍵は、入り直したところで忘れる: 押さえている鍵だけを弾いたのと同じ。
    let tapped = [(5_500, on(90, 100)), (7_100, on(95, 100)), (8_300, off(95))];
    let expected = [
        [114, 76, 126, 40, 90],
        [76, 126, 40, 90, 52],
        [126, 40, 90, 52, 102],
        [40, 90, 52, 102, 64],
        [90, 52, 102, 64, 114],
    ];
    for (pause, expected) in PAUSES.into_iter().zip(expected) {
        for keys in [&key[..], &tapped] {
            let heard = resumed(keys, false, pause, false);
            assert_eq!(heard, expected.map(Some), "{keys:?}, {pause}");
        }
    }
}

/// クリップのないトラックで弾いているあいだは、つまみを回しても、並びの頭は変わらない: 入り直してはいない。
#[test]
fn turning_a_knob_does_not_move_the_pattern_of_keys_without_a_clip() {
    let pattern = |rolling: bool, turns: bool| {
        let mut session = arpeggio(&[(ParamId::ArpOctaves, 4.0.into())]);
        run(&mut session, &arm(true));
        if rolling {
            run(&mut session, &Command::TransportStart);
        }
        let mut engine = Engine::new(RATE);
        // 押さえたままの鍵と、あとから弾いて離した鍵。
        let keys = [(0, on(40, 100)), (1_500, on(90, 100)), (2_500, off(90))];
        let mut plan = planned(&session);
        play(&mut engine, &plan, &keys, 0, 3_100);
        // 回さないほうは、同じ計画のまま: 新しい計画を渡すだけでも、入り直したことになりうる。
        if turns {
            run(&mut session, &set(2, ParamId::FmIndex, 3.0));
            plan = planned(&session);
        }
        let step = |_| {
            play(&mut engine, &plan, &[], 0, 1_000);
            sounding(&engine)
        };
        (0..5).map(step).collect::<Vec<_>>()
    };
    for rolling in [false, true] {
        let still = pattern(rolling, false);
        assert!(still.iter().all(|own| own.len() == 1), "{still:?}");
        assert_eq!(pattern(rolling, true), still, "{rolling}");
    }
}

/// 鍵の離し方。
#[derive(Debug, Clone, Copy)]
enum Way {
    Finger,
    Pedal,
    Unplugged,
    /// もう離して、ホールドで続いている鍵の、鍵盤を抜く。
    UnpluggedHeld,
}

/// 入り直したフレームで離した鍵は、入り直す前に離したのと同じ: クリップの並びを変えない。起動でも、開始でも、頭出しでも、ペダルや端末ごと
/// 離しても同じ。
#[test]
fn a_key_let_go_on_the_frame_a_clip_is_entered_does_not_move_the_pattern() {
    let pedal = |value| {
        let (channel, controller) = (0, 64);
        from(MidiMessage::Control {
            channel,
            controller,
            value,
        })
    };
    let entries = [
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
        Command::TransportStart,
        Command::TransportSeek {
            position: SongPosition::Beats(0.5),
        },
    ];
    for entry in entries {
        let pattern = |last: usize, way: Way| {
            let mut session = arpeggio(&[(ParamId::ArpOctaves, 4.0.into())]);
            if matches!(way, Way::UnpluggedHeld) {
                run(&mut session, &set(1, ParamId::ArpHold, BandSwitch::Enabled));
            }
            run(&mut session, &arm(true));
            let at_once = Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            };
            run(&mut session, &at_once);
            launch(&mut session);
            let mut engine = Engine::new(RATE);
            // 押さえたままの鍵と、あとから弾いて、入り直すところで離す鍵。
            // もう 1 つの鍵盤で弾く: 抜いても、押さえたままの鍵は残る。
            let other = |message| LiveDeed::Message {
                source: LiveSource(9),
                message,
            };
            let (channel, key, velocity) = (0, 90, 100);
            let mut keys = vec![
                (500, on(40, 100)),
                (
                    1_500,
                    other(MidiMessage::NoteOn {
                        channel,
                        key,
                        velocity,
                    }),
                ),
            ];
            let up = other(MidiMessage::NoteOff { channel, key });
            match way {
                Way::Finger => keys.push((last, up)),
                Way::Pedal => keys.extend([(1_600, pedal(127)), (1_700, up), (last, pedal(0))]),
                Way::Unplugged => keys.push((last, LiveDeed::Release(LiveSource(9)))),
                Way::UnpluggedHeld => {
                    keys.extend([(1_700, up), (last, LiveDeed::Release(LiveSource(9)))]);
                }
            }
            play(&mut engine, &planned(&session), &keys, 0, 2_300);
            if entry == Command::TransportStart {
                run(&mut session, &Command::TransportStop);
            }
            play(&mut engine, &planned(&session), &keys, 2_300, 300);
            run(&mut session, &entry);
            let plan = planned(&session);
            play(&mut engine, &plan, &keys, 2_600, 500);
            // 入り直したところで鳴っていたステップは飛ばし、次から比べる。鳴るのは、1,000 フレームのうちの 500。
            let quarter = |_| {
                play(&mut engine, &plan, &[], 0, 250);
                sounding(&engine)
            };
            (0..20).map(quarter).collect::<Vec<_>>()
        };
        for way in [Way::Finger, Way::Pedal, Way::Unplugged, Way::UnpluggedHeld] {
            let before = pattern(2_599, way);
            assert!(
                before.iter().any(|own| !own.is_empty()),
                "{entry:?}, {way:?}: {before:?}"
            );
            assert_eq!(pattern(2_600, way), before, "{entry:?}, {way:?}");
        }
    }
}
