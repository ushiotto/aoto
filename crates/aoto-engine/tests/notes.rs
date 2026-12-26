//! ノートを加工するデバイス (スケール、コード、アルペジエーター) が鳴らす音を、定義から書いた遅い計算と、フレームごとに比べる。
//!
//! 期待値 ([`Reference`]) は、エンジンの部品を使わない: tick とフレームの対応は整数の式で、どのノートを押さえているかは
//! すべてのノートの、すべての回を数えて求める。比べるのは、押さえている発音の高さと強さ。
//!
//! # 契約 (ここの式が、その定義)
//!
//! - スケール: 移調してから、いちばん近いスケールの音 (同じ近さなら低いほう) に動かすか、外の音を捨てる。
//! - コード: もとの音のあとに、足す音を並べる。同じ高さは 1 つ (強いほう)。ノート番号の外は捨てる。
//! - アルペジエーター: ステップの頭 `t` は、クリップの頭から長さ `r` の整数倍。`t` に鳴っているノートと、前の頭より後に始まった
//!   ノート (もう離れていても) を弾いた順に並べ、1 つ選ぶ。鳴るのは `t` から、ステップの長さ × ゲート。
//! - 鳴っている音は、値を変えても変わらない。もとのノート (か、ステップの長さ) が終わるまで鳴る。
//! - アルペジエーターが入る・なくなるときと、頭出しでは、鳴っている音をすべて離し、その時刻に鳴っているはずの音を途中から鳴らす。
//!
//! 落ちたら: 契約を意図して変えたなら、ここの式と docs/architecture.md も合わせる。

#![cfg(test)]

use aoto_core::{
    ArpStyle, BandSwitch, ChainPart, Clip, Command, DelaySync, Device, DeviceKind, DeviceSettings,
    Filter, Generation, Instrument, MidiMessage, Note, ParamId, ParamValue, Range, ScaleOutside,
    ScaleRoot, ScaleType, Session, SongPosition, TICKS_PER_BEAT,
};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use proptest::prelude::*;

/// 低いレートにして、少ないフレームで、たくさんのステップとループの回を通る (999 BPM のいちばん速いステップは 40 フレーム)。
const RATE: u32 = 8_000;
/// 同時に鳴らせる音の数。期待値がこれを超える例は、比べない (横取りは `tests/voices.rs`)。
const VOICES: usize = 32;

// ---- 期待値 ----

/// 音 1 つ: 高さと強さ。
type Pair = (u8, u8);

fn add(out: &mut Vec<Pair>, pitch: i32, velocity: u8) {
    let Ok(pitch) = u8::try_from(pitch) else {
        return;
    };
    if pitch > 127 {
        return;
    }
    match out.iter_mut().find(|own| own.0 == pitch) {
        Some(own) => own.1 = own.1.max(velocity),
        None => out.push((pitch, velocity)),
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

fn scale(device: &Device, notes: &[Pair]) -> Vec<Pair> {
    let DeviceSettings::Scale(own) = device.settings else {
        panic!("a scale");
    };
    let inside = |pitch: i32| {
        let from_root = (pitch + 120 - i32::from(own.scale_root.semitones())) % 12;
        let degrees = own.scale_type.degrees();
        degrees.iter().any(|degree| i32::from(*degree) == from_root)
    };
    let mut out = Vec::new();
    for (pitch, velocity) in notes {
        let moved = i32::from(*pitch) + semitones(device, ParamId::ScaleTranspose);
        if !(0..=127).contains(&moved) {
            continue;
        }
        let target = match own.scale_outside {
            ScaleOutside::Drop => Some(moved).filter(|pitch| inside(*pitch)),
            ScaleOutside::Nearest => (0..=127)
                .filter(|pitch| inside(*pitch))
                .min_by_key(|pitch| ((pitch - moved).abs(), *pitch)),
        };
        if let Some(target) = target {
            add(&mut out, target, *velocity);
        }
    }
    out
}

fn chord(device: &Device, notes: &[Pair]) -> Vec<Pair> {
    let params = DeviceKind::Chord.params();
    let mut out = Vec::new();
    for (pitch, velocity) in notes {
        add(&mut out, i32::from(*pitch), *velocity);
        for pair in params.chunks(2) {
            let (up, factor) = (semitones(device, pair[0]), number(device, pair[1]));
            if up != 0 && factor > 0.0 {
                let velocity = (f64::from(*velocity) * factor).round().clamp(1.0, 127.0);
                add(
                    &mut out,
                    i32::from(*pitch) + up,
                    u8::try_from(whole(velocity)).expect("1 to 127"),
                );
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

fn step_ticks(device: &Device) -> u64 {
    let beats = arp_of(device).arp_rate.beats().expect("a length");
    whole((beats * TICKS_PER_BEAT as f64).round())
}

fn gate_ticks(device: &Device) -> u64 {
    let step = step_ticks(device) as f64;
    whole((step * number(device, ParamId::ArpGate)).round()).max(1)
}

/// 並びの `place` 番めの音。並びを、実際に並べて作る。
fn picked(device: &Device, notes: &[Pair], place: u64) -> Vec<Pair> {
    let own = arp_of(device);
    let octaves = semitones(device, ParamId::ArpOctaves);
    let mut notes = notes.to_vec();
    let up = |octave: i32, notes: &[Pair]| -> Vec<(i32, u8)> {
        let raised = notes.iter().map(|(p, v)| (i32::from(*p) + 12 * octave, *v));
        raised.filter(|(pitch, _)| *pitch <= 127).collect()
    };
    if own.arp_style == ArpStyle::Chord {
        let octave =
            i32::try_from(place % u64::try_from(octaves).expect("octaves")).expect("small");
        let mut out = Vec::new();
        for (pitch, velocity) in up(octave, &notes) {
            add(&mut out, pitch, velocity);
        }
        return out;
    }
    if own.arp_style != ArpStyle::Played {
        notes.sort_unstable();
    }
    let mut line: Vec<(i32, u8)> = (0..octaves).flat_map(|octave| up(octave, &notes)).collect();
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
    let (pitch, velocity) = line[usize::try_from(place % line.len() as u64).expect("in the line")];
    vec![(u8::try_from(pitch).expect("a pitch"), velocity)]
}

/// `SplitMix64` (公開されている式) に、種と番号を 1 つの数にして入れたもの。
fn aoto_test_scatter(seed: u64, place: u64) -> u64 {
    let mut z = ((seed * (1 << 32)) ^ place).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// もとのノートの、ある回の発音 1 つ。
#[derive(Debug, Clone)]
struct Occurrence {
    on: u64,
    off: u64,
    note: Note,
}

fn round(beats: f64) -> u64 {
    whole((beats * TICKS_PER_BEAT as f64).round())
}

/// `until` より前に始まる発音すべて。弾いた順。
fn occurrences(clip: &Clip, until: u64) -> Vec<Occurrence> {
    let length = round(clip.length_beats).max(TICKS_PER_BEAT / 480);
    let mut all = Vec::new();
    for pass in 0..=until / length {
        let base = pass * length;
        for (index, note) in clip.notes().iter().enumerate() {
            let start = round(note.start);
            let end = (start + round(note.length).max(1)).min(length);
            if start < length && base + start < until {
                let own = Occurrence {
                    on: base + start,
                    off: base + end,
                    note: note.clone(),
                };
                all.push((own.on, note.pitch, index, own));
            }
        }
    }
    all.sort_by_key(|(on, pitch, index, _)| (*on, *pitch, *index));
    all.into_iter().map(|(_, _, _, own)| own).collect()
}

/// 頭が `head` のステップで鳴る音。
fn step(chain: &[Device], clip: &Clip, head: u64) -> Vec<Pair> {
    let arps: Vec<usize> = (0..chain.len())
        .filter(|at| chain[*at].kind() == DeviceKind::Arpeggiator)
        .collect();
    // どのアルペジエーターも、うしろのステップの頭を含む、自分のステップの頭で読む。
    let mut heads = vec![0; chain.len()];
    let mut at = head;
    for arp in arps.iter().rev() {
        let step = step_ticks(&chain[*arp]);
        at = at / step * step;
        heads[*arp] = at;
    }
    let hold = |device: &Device| arp_of(device).arp_hold == BandSwitch::Enabled;
    let first = arps[0];
    let (at, step) = (heads[first], step_ticks(&chain[first]));
    let all = occurrences(clip, at + 1);
    let Some(last) = all.last() else {
        return Vec::new();
    };
    // 新しいひと続き: 前のノートがすべて離れてから始まったノートから。
    let phrase = (0..all.len())
        .rev()
        .find(|n| all[..*n].iter().all(|before| before.off <= all[*n].on))
        .unwrap_or(0);
    let mut own_notes: Vec<Occurrence> = Vec::new();
    for (n, own) in all.iter().enumerate() {
        let sounding = own.off > at;
        let missed = own.on + step > at;
        let kept = arps.iter().any(|arp| hold(&chain[*arp])) && n >= phrase;
        if sounding || missed || kept {
            // 同じノートの前の回は、弾き直した。
            own_notes.retain(|before| before.note.id != own.note.id);
            own_notes.push(own.clone());
        }
    }
    let mut notes = Vec::new();
    for own in &own_notes[own_notes.len().saturating_sub(VOICES)..] {
        add(&mut notes, i32::from(own.note.pitch), own.note.velocity);
    }
    let mut last = last.on;
    let mut gate: Option<(u64, u64)> = None;
    for (index, device) in chain.iter().enumerate() {
        notes = match device.kind() {
            DeviceKind::Scale => scale(device, &notes),
            DeviceKind::Chord => chord(device, &notes),
            _ => {
                let (at, step) = (heads[index], step_ticks(device));
                if let Some((on, off)) = gate {
                    last = on;
                    if off <= at && on + step <= at && !hold(device) {
                        notes.clear();
                    }
                }
                let from = match arp_of(device).arp_retrigger {
                    BandSwitch::Enabled => last.div_ceil(step),
                    BandSwitch::Disabled => 0,
                };
                gate = Some((at, at + gate_ticks(device)));
                picked(device, &notes, at / step - from)
            }
        };
    }
    notes
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cause {
    Note(aoto_core::NoteId),
    Step,
}

#[derive(Debug, Clone, Copy)]
struct Sounding {
    cause: Cause,
    /// 加工のないチェーンで鳴った音は、ノートそのもの: ノートの高さを変えると、ついていく。
    plain: bool,
    off: u64,
    tone: Pair,
}

/// フレームを 1 つずつ進む、遅い計算。クリップは曲の頭で起動し、そのまま回り続ける。
struct Reference {
    /// 位置の分子: tick × 60 × レート。
    position: u128,
    bpm: u32,
    held: Vec<Sounding>,
    clip: Clip,
    chain: Vec<Device>,
    /// これまでに、同時に鳴った音・1 フレームに鳴り始めた音の、いちばん多い数。
    most: usize,
}

fn chain_of(session: &Session) -> Vec<Device> {
    let track = &session.project().tracks[0];
    let devices = track.part(ChainPart::Notes).iter();
    devices.filter(|own| !own.bypassed).copied().collect()
}

fn clip_of(session: &Session) -> Clip {
    session.project().tracks[0].clips[0].clone().expect("clip")
}

impl Reference {
    fn new(session: &Session) -> Self {
        Self {
            position: 0,
            bpm: u32::try_from(whole(session.project().tempo)).expect("a tempo"),
            held: Vec::new(),
            clip: clip_of(session),
            chain: chain_of(session),
            most: 0,
        }
    }

    fn tick(&self, ahead: u32) -> u64 {
        let moved = self.position + u128::from(ahead * self.bpm) * u128::from(TICKS_PER_BEAT);
        u64::try_from(moved / (60 * u128::from(RATE))).expect("tick")
    }

    fn arp(&self) -> Option<&Device> {
        let mut arps = self.chain.iter().rev();
        arps.find(|device| device.kind() == DeviceKind::Arpeggiator)
    }

    fn spread(&self, own: &Occurrence) -> Vec<Sounding> {
        let mut notes = vec![(own.note.pitch, own.note.velocity)];
        for device in &self.chain {
            notes = match device.kind() {
                DeviceKind::Scale => scale(device, &notes),
                _ => chord(device, &notes),
            };
        }
        let sounding = |tone| Sounding {
            cause: Cause::Note(own.note.id),
            plain: self.chain.is_empty(),
            off: own.off,
            tone,
        };
        notes.into_iter().map(sounding).collect()
    }

    fn stepped(&self, head: u64) -> Vec<Sounding> {
        let gate = gate_ticks(self.arp().expect("an arpeggiator"));
        let tones = step(&self.chain, &self.clip, head).into_iter();
        let sounding = |tone| Sounding {
            cause: Cause::Step,
            plain: false,
            off: head + gate,
            tone,
        };
        tones.map(sounding).collect()
    }

    /// 編集したあとの `session` に合わせる。`sought` は、頭出しの行き先 (拍)。
    fn edit(&mut self, session: &Session, sought: Option<u32>) {
        let stepped = self.arp().is_some();
        (self.clip, self.chain) = (clip_of(session), chain_of(session));
        self.bpm = u32::try_from(whole(session.project().tempo)).expect("a tempo");
        if let Some(beats) = sought {
            self.position = u128::from(beats) * u128::from(TICKS_PER_BEAT) * 60 * u128::from(RATE);
        }
        let (now, next) = (self.tick(0), self.tick(1));
        let all = occurrences(&self.clip, now);
        if sought.is_none() && stepped == self.arp().is_some() {
            self.held.retain_mut(|own| {
                let Cause::Note(id) = own.cause else {
                    return true;
                };
                let still = all.iter().find(|new| new.note.id == id && new.off >= now);
                if let Some(new) = still {
                    own.off = new.off;
                    if own.plain {
                        own.tone.0 = new.note.pitch;
                    }
                }
                still.is_some()
            });
            return;
        }
        // 離して、途中から。
        self.held.clear();
        if let Some(arp) = self.arp() {
            let step = step_ticks(arp);
            let head = now / step * step;
            if head < now && head + gate_ticks(arp) >= next {
                self.held = self.stepped(head);
            }
        } else {
            for own in all.iter().filter(|own| own.off >= next) {
                let new = self.spread(own);
                self.held.extend(new);
            }
        }
        self.most = self.most.max(self.held.len());
    }

    /// 1 フレーム進む。
    fn advance(&mut self) {
        let (now, next) = (self.tick(0), self.tick(1));
        self.held.retain(|own| own.off >= next);
        let mut started = Vec::new();
        if let Some(arp) = self.arp() {
            let step = step_ticks(arp);
            let gate = gate_ticks(arp);
            let mut head = now.div_ceil(step) * step;
            while head < next {
                self.held.retain(|own| own.cause != Cause::Step);
                started.clear();
                if head + gate >= next {
                    started = self.stepped(head);
                }
                head += step;
            }
        } else {
            let all = occurrences(&self.clip, next).into_iter();
            for own in all.filter(|own| own.on >= now && own.off >= next) {
                started.extend(self.spread(&own));
            }
        }
        self.held.extend(started);
        self.most = self.most.max(self.held.len());
        self.position += u128::from(self.bpm) * u128::from(TICKS_PER_BEAT);
    }

    fn tones(&self) -> Vec<Pair> {
        let mut tones: Vec<Pair> = self.held.iter().map(|own| own.tone).collect();
        tones.sort_unstable();
        tones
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
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        RATE,
    )
}

fn sounding(engine: &Engine) -> Vec<Pair> {
    let mut tones: Vec<Pair> = engine.sounding().map(|(_, p, v)| (p, v)).collect();
    tones.sort_unstable();
    tones
}

/// エンジンと期待値を並べて、`cuts` のブロックで進め、`edits` (ブロックの番号と、編集) を当てる。
fn compare(
    mut session: Session,
    cuts: &[usize],
    edits: &[(usize, Command)],
) -> Result<(), TestCaseError> {
    let mut engine = Engine::new(RATE);
    let mut reference = Reference::new(&session);
    let mut plan = planned(&session);
    for (block, frames) in cuts.iter().enumerate() {
        for (_, edit) in edits.iter().filter(|(at, _)| *at == block) {
            let _ = session.dispatch(edit);
            let sought = match edit {
                Command::TransportSeek {
                    position: SongPosition::Beats(beats),
                } => Some(u32::try_from(whole(*beats)).expect("beats")),
                _ => None,
            };
            // エンジンが受け取るのは、ブロックの頭で 1 つだけなので、編集ごとに 0 フレーム書く。
            plan = planned(&session);
            engine.render(&plan, &mut []);
            reference.edit(&session, sought);
        }
        let mut out = vec![0.0; frames * 2];
        engine.render(&plan, &mut out);
        (0..*frames).for_each(|_| reference.advance());
        if reference.most > VOICES || engine.census().rejected > 0 {
            return Ok(());
        }
        prop_assert_eq!(
            sounding(&engine),
            reference.tones(),
            "ブロック {} のあと (tick {})\n{:?}\n{:?}",
            block,
            reference.tick(0),
            reference.chain,
            reference.clip.notes()
        );
    }
    Ok(())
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

/// `kinds` のデバイスのパラメータと値。足す音は、はじめの 2 つだけ (音が増えすぎると、比べられない)。
fn note_param(kinds: &[DeviceKind]) -> impl Strategy<Value = (ParamId, ParamValue)> + use<> {
    let few = |kind: &DeviceKind| match kind {
        DeviceKind::Chord => 4,
        _ => usize::MAX,
    };
    let params = kinds
        .iter()
        .flat_map(|kind| kind.params().iter().take(few(kind)));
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
    (30u8..100, beats(0..90), beats(1..70), 1u8..=127)
        .prop_map(|(pitch, start, length, velocity)| note(pitch, start, length, velocity))
}

fn an_edit() -> impl Strategy<Value = Command> {
    let device = || (1usize..5).prop_map(Into::into);
    let own = || (1usize..6).prop_map(Into::into);
    prop_oneof![
        6 => (1usize..5, note_param(&NOTE_KINDS)).prop_map(|(device, (param, value))| set(device, param, value)),
        2 => (1usize..5, prop::sample::select(NOTE_KINDS.to_vec()))
            .prop_map(|(position, kind)| insert(position, kind)),
        2 => device().prop_map(|device| Command::DeviceRemove { track: 1.into(), device }),
        1 => (device(), 1usize..5)
            .prop_map(|(device, position)| Command::DeviceMove { track: 1.into(), device, position }),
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
        1 => (0u32..4).prop_map(|beats| Command::TransportSeek {
            position: SongPosition::Beats(f64::from(beats)),
        }),
    ]
}

fn a_song() -> impl Strategy<Value = Session> {
    let devices = prop::collection::vec(
        (
            prop::sample::select(NOTE_KINDS.to_vec()).prop_flat_map(|kind| {
                (Just(kind), prop::collection::vec(note_param(&[kind]), 0..6))
            }),
            prop::bool::weighted(0.1),
        ),
        0..5,
    );
    let notes = prop::collection::vec(some_note(), 1..8);
    let looped = prop::option::weighted(0.3, (0u32..3, 1u32..4));
    (200u32..999, beats(6..96), notes, devices, looped).prop_map(
        |(bpm, length, notes, devices, looped)| {
            // ノートは 2 拍の中に置き、そのあとで縮める (外に出たノートは鳴らない)。
            let mut session = song(bpm, 2.0);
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
                // 曲のループは、クリップの時計を変えない: 期待値は、ループのないときと同じ。
                let (start, end) = (f64::from(start), f64::from(start + length));
                let range = Command::LoopSet {
                    start: SongPosition::Beats(start),
                    end: SongPosition::Beats(end),
                };
                run(&mut session, &range);
                run(&mut session, &Command::LoopSetEnabled { enabled: true });
            }
            launch(&mut session);
            session
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    /// どのクリップ・チェーン・値・編集・ループ・テンポでも、押さえている音は、定義どおり。
    #[test]
    fn the_sounding_notes_are_the_ones_the_definition_gives(
        session in a_song(),
        cuts in prop::collection::vec(1usize..400, 1..30),
        edits in prop::collection::vec((0usize..30, an_edit()), 0..8),
    ) {
        // 頭出しは、ループしていないときだけ (ループの外へ出ると、クリップの頭がずれる)。
        let looped = session.project().transport.loop_range.active().is_some();
        let seeks = |edit: &Command| matches!(edit, Command::TransportSeek { .. });
        let edits: Vec<_> = edits.into_iter().filter(|(_, edit)| !(looped && seeks(edit))).collect();
        compare(session, &cuts, &edits)?;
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

/// 押さえた鍵 1 つ: 高さ、弾いたフレーム、押さえたフレーム数、強さ。
type Press = (u8, usize, usize, u8);

/// 重ならない鍵にした、起きる順のイベント (同じフレームでは、離すのが先、次に低い鍵から)。
fn events(presses: &[Press]) -> Vec<(usize, LiveDeed)> {
    let mut events = Vec::new();
    for (key, at, length, velocity) in presses {
        events.push(((at + length, 0, *key), off(*key)));
        events.push(((*at, 1, *key), on(*key, *velocity)));
    }
    events.sort_by_key(|(order, _)| *order);
    events
        .into_iter()
        .map(|((at, ..), deed)| (at, deed))
        .collect()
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

fn presses() -> impl Strategy<Value = Vec<Press>> {
    let press = (30u8..100, 0usize..3_000, 1usize..1_500, 1u8..=127);
    prop::collection::vec(press, 1..10).prop_map(|mut all| {
        // 同じ鍵は、1 度だけ。
        all.sort_unstable();
        all.dedup_by_key(|press| press.0);
        all
    })
}

/// アルペジエーターは 1 つまでの、ノートのデバイスの並び。
fn one_arp() -> impl Strategy<Value = Vec<(DeviceKind, Vec<(ParamId, ParamValue)>)>> {
    let device = |kind: DeviceKind| (Just(kind), prop::collection::vec(note_param(&[kind]), 0..7));
    let around = || {
        prop::option::of(prop_oneof![
            device(DeviceKind::Scale),
            device(DeviceKind::Chord)
        ])
    };
    let arp = prop::option::weighted(0.9, device(DeviceKind::Arpeggiator));
    (around(), arp, around())
        .prop_map(|(before, arp, after)| [before, arp, after].into_iter().flatten().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    /// 曲を動かしながら弾いた音は、同じノートのクリップと、いつも同じ音を鳴らす (ホールド・頭からのやり直し・1 ステップより
    /// 短い鍵も)。クリップのほうは、上の性質が定義と比べている。
    #[test]
    fn played_keys_make_the_same_notes_as_a_clip_with_the_same_notes(
        bpm in 200u32..999,
        chain in one_arp(),
        presses in presses(),
        cuts in prop::collection::vec(1usize..400, 20..40),
    ) {
        let tick = |frame: usize| {
            let moved = frame as u128 * u128::from(bpm) * u128::from(TICKS_PER_BEAT);
            (moved / (60 * u128::from(RATE))) as f64 / TICKS_PER_BEAT as f64
        };
        let mut live = song(bpm, 64.0);
        for (at, (kind, params)) in chain.iter().enumerate() {
            run(&mut live, &insert(at + 1, *kind));
            for (param, value) in params {
                run(&mut live, &set(at + 1, *param, *value));
            }
        }
        let mut clip = live.clone();
        for (key, at, length, velocity) in &presses {
            let start = tick(*at);
            run(&mut clip, &note(*key, start, tick(at + length) - start, *velocity));
        }
        launch(&mut clip);
        run(&mut live, &arm(true));
        run(&mut live, &Command::TransportStart);
        let (live, clip) = (planned(&live), planned(&clip));
        let (mut played, mut looped) = (Engine::new(RATE), Engine::new(RATE));
        let events = events(&presses);
        let mut at = 0;
        for frames in cuts {
            play(&mut played, &live, &events, at, frames);
            play(&mut looped, &clip, &[], at, frames);
            at += frames;
            if looped.sounding().count() >= VOICES || looped.census().rejected > 0 {
                return Ok(());
            }
            prop_assert_eq!(sounding(&played), sounding(&looped), "フレーム {}: {:?}", at, chain);
        }
    }

    /// 弾いた音は、ブロックの切り方でも、計画の取り替えでも、1 ビットも変わらない。曲の開始・停止・頭出し・ループ・テンポの
    /// 変更をはさんでも同じ。すべての鍵を離してホールドを切れば、1 ステップのうちに、押さえている音はなくなる。
    #[test]
    fn played_keys_never_depend_on_blocks_and_never_stay(
        chain in one_arp(),
        presses in presses(),
        cuts in prop::collection::vec(1usize..500, 1..12),
        turns in prop::collection::vec((0usize..10, 0u8..6), 0..5),
    ) {
        let mut session = song(300, 2.0);
        for (at, (kind, params)) in chain.iter().enumerate() {
            run(&mut session, &insert(at + 1, *kind));
            for (param, value) in params {
                run(&mut session, &set(at + 1, *param, *value));
            }
        }
        run(&mut session, &arm(true));
        // 500 フレームごとの区切りの頭で、曲を操作する。
        let mut plans = vec![planned(&session)];
        for section in 1..10 {
            for (_, turn) in turns.iter().filter(|(at, _)| *at == section) {
                let command = match turn {
                    0 => Command::TransportStart,
                    1 => Command::TransportStop,
                    2 => Command::TransportSeek { position: SongPosition::Beats(1.3) },
                    3 => Command::LoopSet {
                        start: SongPosition::Beats(0.0),
                        end: SongPosition::Beats(1.7),
                    },
                    4 => Command::LoopSetEnabled { enabled: true },
                    _ => Command::TempoSet { bpm: 457.0 },
                };
                let _ = session.dispatch(&command);
            }
            plans.push(planned(&session));
        }
        let events = events(&presses);
        let sizes = cuts;
        let heard = |sizes: &[usize]| {
            let mut engine = Engine::new(RATE);
            let mut sizes = sizes.iter().cycle();
            let mut out = Vec::new();
            for (section, plan) in plans.iter().enumerate() {
                let (mut at, end) = (section * 500, section * 500 + 500);
                let plan = plan.clone();
                while at < end {
                    let frames = (*sizes.next().expect("a size")).min(end - at);
                    out.extend(play(&mut engine, &plan, &events, at, frames));
                    at += frames;
                }
            }
            (engine, out)
        };
        let (mut engine, uncut) = heard(&[500]);
        let (_, cut) = heard(&sizes);
        prop_assert!(uncut == cut, "切り方 {:?} で変わりました", sizes);

        // 弾き終わり (4,500 フレームまで) のあと、ホールドを切って 1 ステップ (いちばん長くて 4 拍)。
        let devices = chain_of(&session);
        for at in 0..devices.len() {
            let _ = session.dispatch(&set(at + 1, ParamId::ArpHold, BandSwitch::Disabled));
        }
        let plan = planned(&session);
        let rest = 4 * 60 * u64::from(RATE) / whole(session.project().tempo) + 2;
        let rest = usize::try_from(rest).expect("frames");
        play(&mut engine, &plan, &[], 0, rest);
        prop_assert_eq!(sounding(&engine), vec![]);
    }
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
    play(&mut engine, &plan, &[], 0, 100);
    assert_eq!(sounding(&engine), []);
    play(&mut engine, &plan, &[], 0, 750);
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

/// 1 フレームに鳴らし始める音は、トラックごとに 32 個まで。早いノートから鳴らし、残りは数えて捨てる。離すほうは、落とさない。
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
