//! `aoto_engine::timeline` と、それを使う `Engine::render` が守る性質を、ランダムなクリップ・テンポ・
//! サンプルレート・ブロックの切り方で検査する。契約は `src/timeline.rs` の先頭のコメント。
//!
//! 期待値は、このファイルの中の別の式 ([`Model`] と [`reference`]) で求める: tick は 128 bit 整数の割り算、
//! イベントは「ループの回 × ノート」を総当たりして並べたもの。エンジンと同じコードを通らない。
//!
//! 落ちたら、テストの期待値ではなくエンジンを直す: 時計を整数のフレームから求める (足し込まない)、
//! 範囲 `[s, e)` が受け持つ拍を `[beats_at(s), beats_at(e))` にする、状態をブロックの長さに依らせない。

#![cfg(test)]

use aoto_core::{
    Beats, Bpm, Clip, Command, Filter, FrameRange, Generation, Instrument, ParamId, SampleFrame,
    SampleRate, Session, MAX_NOTES_PER_CLIP, TICKS_PER_BEAT,
};
use aoto_engine::timeline::{Event, EventBuffer, EventKind, Playback, Timeline, MIN_LOOP};
use aoto_engine::Engine;
use proptest::prelude::*;

const RATES: [u32; 4] = [8_000, 44_100, 48_000, 96_000];
/// 長い時間ぶんのフレームを測るレート。
const LONG_RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];
/// 長く回したときの検査の範囲 (25 時間)。
const LONG_SECONDS: u64 = 25 * 60 * 60;

/// 0 以上の値の整数部分。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "テストの中で、0 以上で u64 に収まる値 (フレーム数や拍の番号) にだけ使う"
)]
fn whole(x: f64) -> u64 {
    x as u64
}

fn count(frames: u64) -> usize {
    usize::try_from(frames).expect("fits")
}

/// フレームと tick の正確な対応 (エンジンとは別の式)。位置を、丸めない有理数
/// (`frames` 分のいくつ、という 128 bit の分子) のまま持ち、tick にするときだけ切り捨てる。
/// テンポを変えても、分子に区間ごとの進みを足すだけで、途中では丸めない。
#[derive(Debug, Clone, Copy)]
struct Model {
    /// いまのテンポでは、`frames` フレームあたり `ticks` tick 進む。
    ticks: u128,
    frames: u128,
    /// 最後にテンポを変えたフレームと、そこでの位置 (`frames` 分の `carried` tick)。
    anchor: u64,
    carried: u128,
}

impl Model {
    fn new(rate: u32, tempo: f64) -> Self {
        Self {
            ticks: Self::speed(tempo),
            frames: 60_000_000 * u128::from(rate),
            anchor: 0,
            carried: 0,
        }
    }

    fn speed(tempo: f64) -> u128 {
        u128::from(TICKS_PER_BEAT) * u128::from(whole((tempo * 1e6).round()))
    }

    /// `at` (いまの起点より後) から先のテンポを `tempo` にしたもの。
    fn retempo(self, at: u64, tempo: f64) -> Self {
        Self {
            ticks: Self::speed(tempo),
            anchor: at,
            carried: self.position(at),
            ..self
        }
    }

    /// フレームの頭での位置 (`frames` 分のいくつ tick か)。
    fn position(self, frame: u64) -> u128 {
        self.carried + u128::from(frame - self.anchor) * self.ticks
    }

    /// フレームの頭での tick (切り捨て)。
    fn tick_at(self, frame: u64) -> u64 {
        u64::try_from(self.position(frame) / self.frames).expect("fits")
    }

    /// その tick を含むフレーム (起点より後の tick)。
    fn frame_of(self, tick: u64) -> u64 {
        let frames = ((u128::from(tick) + 1) * self.frames - self.carried).div_ceil(self.ticks) - 1;
        self.anchor + u64::try_from(frames).expect("fits")
    }
}

/// (tick, 消音なら 0・発音なら 1, ノートの添字)。この組の小さい順が、イベントの順序。
type Key = (u64, u8, usize);

fn key(event: &Event) -> Key {
    let kind = match event.kind {
        EventKind::Off => 0,
        EventKind::On { .. } => 1,
    };
    (event.beats.ticks(), kind, event.note)
}

fn ticks(beats: f64) -> u64 {
    Beats::from_f64(beats).expect("beats").ticks()
}

fn loop_ticks(clip: &Clip) -> u64 {
    ticks(clip.length_beats).max(MIN_LOOP.ticks())
}

/// ループの中でのノートの (発音, 消音) の tick。鳴らないノートは `None`。
fn spans(clip: &Clip) -> Vec<Option<(u64, u64)>> {
    let length = loop_ticks(clip);
    clip.notes()
        .iter()
        .map(|note| {
            let on = ticks(note.start);
            let off = (on + ticks(note.length).max(1)).min(length);
            (on < length).then_some((on, off))
        })
        .collect()
}

/// 拍 `origin` を頭にループするクリップの、tick が `[from, to)` にあるイベントを総当たりで並べる。
fn reference(clip: &Clip, origin: u64, from: u64, to: u64) -> Vec<Key> {
    let length = loop_ticks(clip);
    let spans = spans(clip);
    let mut keys = Vec::new();
    let first = (from.saturating_sub(origin) / length).saturating_sub(1);
    for iteration in first.. {
        let base = origin + iteration * length;
        if base >= to {
            break;
        }
        for (note, span) in spans.iter().enumerate() {
            let Some((on, off)) = span else { continue };
            for (tick, kind) in [(base + on, 1), (base + off, 0)] {
                if (from..to).contains(&tick) {
                    keys.push((tick, kind, note));
                }
            }
        }
    }
    keys.sort_unstable();
    keys
}

fn timeline(rate: u32, tempo: f64) -> Timeline {
    Timeline::new(
        SampleRate::new(rate).expect("rate"),
        Bpm::new(tempo).expect("tempo"),
    )
}

fn range(start: u64, end: u64) -> FrameRange {
    FrameRange::new(SampleFrame::new(start), SampleFrame::new(end)).expect("range")
}

/// `range` のイベントをすべて集める。入りきらなかったぶんは、続きから頼み直す。
/// 返すのは (イベント, `fill` を呼んだ回数)。
fn collect(
    timeline: &Timeline,
    playback: &Playback<'_>,
    buffer: &mut EventBuffer,
    whole: FrameRange,
) -> (Vec<Event>, usize) {
    let mut events = Vec::new();
    let mut fills = 0;
    let mut start = whole.start();
    while start < whole.end() {
        let rest = FrameRange::new(start, whole.end()).expect("range");
        let filled = buffer.fill(timeline, playback, rest);
        fills += 1;
        assert_eq!(filled.start(), start);
        assert!(
            !filled.is_empty() && filled.end() <= whole.end(),
            "fill は 1 フレーム以上、頼んだ範囲の中で進む: {filled:?} / {rest:?}"
        );
        for event in buffer.events() {
            assert!(filled.contains(event.frame), "{event:?} が {filled:?} の外");
            assert_eq!(
                event.offset as u64,
                event.frame.get() - start.get(),
                "offset は頼んだ範囲の先頭から数える"
            );
            if let EventKind::On { until } = event.kind {
                assert!(until >= event.frame);
            }
            events.push(*event);
        }
        start = filled.end();
    }
    (events, fills)
}

/// 1 トラックに 1 クリップを置いて鳴らす。`notes` は (位置, 長さ)。
fn session(length: f64, notes: &[(f64, f64)], tempo: f64, instrument: Instrument) -> Session {
    let mut session = Session::default();
    let mut commands = vec![
        Command::TrackAdd {
            name: "Voice".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Clip".to_owned(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: length,
        },
        Command::tune(1, ParamId::Instrument, instrument),
        Command::TempoSet { bpm: tempo },
    ];
    for (index, (start, length)) in notes.iter().enumerate() {
        commands.push(Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 36 + u8::try_from(index % 48).expect("pitch"),
            start: *start,
            length: *length,
            velocity: 100,
        });
    }
    commands.push(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    for command in &commands {
        session.dispatch(command).expect("setup");
    }
    session
}

fn clip_of(session: &Session) -> &Clip {
    session.project().tracks[0].clips[0].as_ref().expect("clip")
}

/// `blocks` の長さのブロックで順に書き出す。
fn render(engine: &mut Engine, session: &Session, blocks: &[usize]) -> Vec<f32> {
    let mut out = Vec::new();
    for frames in blocks {
        let mut block = vec![0.0f32; frames * 2];
        engine.render_project(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            &mut block,
        );
        out.extend(block);
    }
    out
}

/// 音を 1 ビットずつ比べるための形。`f32` の `==` は 0.0 と -0.0 を同じとみなすので、ビットで比べる。
fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

/// `total` フレームを、`sizes` を順に使って切る (足りなければ繰り返す)。
fn partition(total: usize, sizes: &[usize]) -> Vec<usize> {
    let mut blocks = Vec::new();
    let mut left = total;
    for size in sizes.iter().cycle() {
        if left == 0 {
            break;
        }
        let size = (*size).min(left);
        blocks.push(size);
        left -= size;
    }
    blocks
}

fn tempo() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(120.0),
        Just(174.0),
        Just(20.0),
        Just(999.0),
        Just(133.333_333),
        20.0..999.0f64,
    ]
}

/// (クリップの長さ, ノートの (位置, 長さ))。ループと同じ長さのノート、ループの終わりを越えるノート、
/// 1 tick に満たないノート、下限より短いクリップを含む。
fn clip() -> impl Strategy<Value = (f64, Vec<(f64, f64)>)> {
    let length = prop_oneof![
        Just(4.0),
        Just(1.0),
        Just(0.75),
        Just(1.0 / 3.0),
        Just(0.05),
        Just(0.0005),
        0.01..8.0f64,
    ];
    length.prop_flat_map(|length| {
        let start = prop_oneof![Just(0.0), 0.0..0.999f64, Just(0.5), Just(0.999_999_999_999)];
        let note_length = prop_oneof![Just(1.0), Just(1e-12), Just(3.0), 0.001..1.0f64, Just(0.25)];
        let notes = prop::collection::vec((start, note_length), 0..10).prop_map(move |notes| {
            notes
                .into_iter()
                .map(|(start, fraction)| (start * length, fraction * length))
                .collect()
        });
        (Just(length), notes)
    })
}

fn blocks() -> impl Strategy<Value = Vec<usize>> {
    prop::collection::vec(1usize..=4096, 1..24)
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// (a) どう切っても、同じイベントが同じフレームで起き、音は 1 ビットも変わらない。
    #[test]
    fn any_partition_yields_the_same_events_and_the_same_audio(
        (length, notes) in clip(),
        tempo in tempo(),
        rate in prop::sample::select(&RATES),
        total in 1usize..20_000,
        sizes in blocks(),
        instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat, Instrument::Fm, Instrument::Wavetable, Instrument::Analog]),
    ) {
        let session = session(length, &notes, tempo, instrument);
        let clip = clip_of(&session);
        let timeline = timeline(rate, tempo);
        let playback = Playback::looping(clip);
        let model = Model::new(rate, tempo);
        let mut buffer = EventBuffer::new();
        let blocks = partition(total, &sizes);

        let (whole, _) = collect(&timeline, &playback, &mut buffer, range(0, total as u64));
        let mut pieces = Vec::new();
        let mut start = 0u64;
        // 切れめごとに、鳴っているノートの集合が、イベントを順に当てたものと合うことも確かめる。
        let mut sounding: Vec<(usize, u64, u64)> = Vec::new();
        for frames in &blocks {
            let block = range(start, start + *frames as u64);
            let stated: Vec<(usize, u64, u64)> = timeline
                .sounding(&playback, block.start())
                .map(|note| (note.note, start - note.age, note.until.get()))
                .collect();
            prop_assert_eq!(&stated, &sounding, "フレーム {} で鳴っているノート", start);
            for event in collect(&timeline, &playback, &mut buffer, block).0 {
                match event.kind {
                    EventKind::On { until } => {
                        prop_assert!(sounding.iter().all(|(note, ..)| *note != event.note));
                        sounding.push((event.note, event.frame.get(), until.get()));
                        sounding.sort_unstable();
                    }
                    EventKind::Off => {
                        let before = sounding.len();
                        sounding.retain(|(note, _, until)| {
                            *note != event.note || *until != event.frame.get()
                        });
                        prop_assert_eq!(sounding.len() + 1, before, "消音は、鳴っているノートに 1 度だけ");
                    }
                }
                pieces.push(event);
            }
            start = block.end().get();
        }
        let strip = |events: &[Event]| -> Vec<(u64, Key)> {
            events.iter().map(|event| (event.frame.get(), key(event))).collect()
        };
        prop_assert_eq!(strip(&whole), strip(&pieces));

        // 総当たりの期待値と、順序も含めて同じ。フレームは、別の式で求めたものと同じ。
        let expected = reference(clip, 0, 0, model.tick_at(total as u64));
        prop_assert_eq!(whole.iter().map(key).collect::<Vec<_>>(), expected);
        for event in &whole {
            prop_assert_eq!(event.frame.get(), model.frame_of(event.beats.ticks()));
        }

        let one = render(&mut Engine::new(rate), &session, &[total]);
        let cut = render(&mut Engine::new(rate), &session, &blocks);
        prop_assert!(bits(&one) == bits(&cut), "ブロックの切り方で音が変わった: {:?}", blocks);
    }

    /// (b) 25 時間のどこでも (192 kHz まで)、イベントは式で求めたフレームちょうどに来る (ずれがたまらない)。
    /// 途中のフレームを 1 つずつ進めずに、その場所だけを調べる。
    #[test]
    fn events_sit_on_the_closed_form_frame_anywhere_in_25_hours(
        (length, notes) in clip(),
        tempo in tempo(),
        rate in prop::sample::select(&LONG_RATES),
        position in 0.0..1.0f64,
        frames in 1u64..4096,
    ) {
        let session = session(length, &notes, tempo, Instrument::Saw);
        let clip = clip_of(&session);
        let timeline = timeline(rate, tempo);
        let model = Model::new(rate, tempo);
        let day = LONG_SECONDS * u64::from(rate);
        let start = whole(position * day as f64);
        let block = range(start, start + frames);

        prop_assert_eq!(timeline.beats_at(block.start()).ticks(), model.tick_at(start));
        let (events, _) = collect(&timeline, &Playback::looping(clip), &mut EventBuffer::new(), block);
        let expected = reference(clip, 0, model.tick_at(start), model.tick_at(start + frames));
        prop_assert_eq!(events.iter().map(key).collect::<Vec<_>>(), expected);
        for event in &events {
            prop_assert_eq!(event.frame.get(), model.frame_of(event.beats.ticks()));
        }
    }

    /// (b) 拍 k の頭のノートは、k がいくつでも、式で求めたフレームで発音する。その 1 つ前のフレームでは発音しない。
    #[test]
    fn the_note_on_beat_k_starts_on_the_closed_form_frame(
        tempo in tempo(),
        rate in prop::sample::select(&LONG_RATES),
        position in 0.0..1.0f64,
    ) {
        let session = session(1.0, &[(0.0, 0.5)], tempo, Instrument::Saw);
        let timeline = timeline(rate, tempo);
        let playback = Playback::looping(clip_of(&session));
        let model = Model::new(rate, tempo);
        let last = model.tick_at(LONG_SECONDS * u64::from(rate)) / TICKS_PER_BEAT;
        let beat = whole(position * last as f64).max(1);
        let frame = model.frame_of(beat * TICKS_PER_BEAT);
        let mut buffer = EventBuffer::new();

        let ons = |events: &[Event]| -> Vec<u64> {
            events
                .iter()
                .filter(|event| matches!(event.kind, EventKind::On { .. }))
                .map(|event| event.beats.ticks())
                .collect()
        };
        buffer.fill(&timeline, &playback, range(frame, frame + 1));
        prop_assert_eq!(ons(buffer.events()), vec![beat * TICKS_PER_BEAT]);
        buffer.fill(&timeline, &playback, range(frame - 1, frame));
        prop_assert_eq!(ons(buffer.events()), Vec::<u64>::new());
    }

    /// (c) ループの境界: どの回も、どのノートも、発音 1 つと消音 1 つ (発音が先)。
    /// ループの終わりちょうどのイベントは次の回の頭で、境界のフレームで切っても片側にしか出ない。
    #[test]
    fn every_loop_iteration_emits_every_note_exactly_once(
        (length, notes) in clip(),
        tempo in tempo(),
        rate in prop::sample::select(&RATES),
        iterations in 1u64..40,
        cut in 0u64..40,
    ) {
        let session = session(length, &notes, tempo, Instrument::Saw);
        let clip = clip_of(&session);
        let timeline = timeline(rate, tempo);
        let playback = Playback::looping(clip);
        let length = loop_ticks(clip);
        prop_assert_eq!(playback.loop_length().ticks(), length);
        // ループの境界を含むフレームの頭で終わる範囲。
        let boundary = |iteration: u64| timeline.frame_at(Beats::from_ticks(iteration * length)).get();
        let end = boundary(iterations);
        let middle = boundary(cut % (iterations + 1));
        let mut buffer = EventBuffer::new();
        let (mut events, _) = collect(&timeline, &playback, &mut buffer, range(0, middle));
        events.extend(collect(&timeline, &playback, &mut buffer, range(middle, end)).0);

        let covered = timeline.beats_at(SampleFrame::new(end)).ticks();
        for (note, span) in spans(clip).iter().enumerate() {
            let mine: Vec<&Event> = events.iter().filter(|event| event.note == note).collect();
            let Some((on, off)) = span else {
                prop_assert!(mine.is_empty(), "鳴らないノートのイベントが出た");
                continue;
            };
            let mut expected = Vec::new();
            for iteration in 0..=iterations {
                for (tick, kind) in [(iteration * length + on, 1), (iteration * length + off, 0)] {
                    if tick < covered {
                        expected.push((tick, kind, note));
                    }
                }
            }
            // ノート 1 つを取り出すと、発音と消音が交互に、発音から始まる。
            prop_assert_eq!(mine.iter().map(|event| key(event)).collect::<Vec<_>>(), expected);
        }
    }

    /// (d) テンポの変更 (何度でも): そのフレームの拍は変更の前後で同じで、変更をまたいでもイベントは増えも減りもせず、
    /// 終わりの位置は、区間ごとの進みを丸めずに足した値ちょうど (変更の回数に比例して遅れない)。
    #[test]
    fn tempo_changes_keep_the_position_and_every_event(
        (length, notes) in clip(),
        first in tempo(),
        changes in prop::collection::vec((0u64..6_000, tempo()), 1..12),
        rate in prop::sample::select(&RATES),
        tail in 1u64..12_000,
        sizes in blocks(),
    ) {
        let session = session(length, &notes, first, Instrument::Saw);
        let clip = clip_of(&session);
        let playback = Playback::looping(clip);
        // 区間ごとの (始まりのフレーム, 終わりのフレーム, そこで使う時計, 期待値の式, テンポ)。
        let mut pieces = Vec::new();
        let (mut timeline, mut model) = (timeline(rate, first), Model::new(rate, first));
        let (mut start, mut bpm) = (0u64, first);
        for (gap, next) in &changes {
            let at = start + gap;
            pieces.push((start, at, timeline.clone(), model, bpm));
            let change = SampleFrame::new(at);
            let old = timeline.clone();
            timeline.retempo(change, Bpm::new(*next).expect("tempo"));
            model = model.retempo(at, *next);
            // 位置は途切れない。変更のフレームで鳴っているノートは、どちらの時計で見ても同じ。
            prop_assert_eq!(timeline.beats_at(change), old.beats_at(change));
            prop_assert_eq!(timeline.beats_at(change).ticks(), model.tick_at(at));
            let sounding = |timeline: &Timeline| -> Vec<usize> {
                timeline.sounding(&playback, change).map(|note| note.note).collect()
            };
            prop_assert_eq!(sounding(&old), sounding(&timeline));
            (start, bpm) = (at, *next);
        }
        let end = start + tail;
        pieces.push((start, end, timeline.clone(), model, bpm));
        prop_assert_eq!(timeline.beats_at(SampleFrame::new(end)).ticks(), model.tick_at(end));
        prop_assert_eq!(timeline.frame_at(timeline.beats_at(SampleFrame::new(end))).get(), end);

        // 区間ごとに、そのときの時計で集めたイベントは、拍の全体を 1 度ずつ覆い、式で求めたフレームに来る。
        let mut buffer = EventBuffer::new();
        let mut keys = Vec::new();
        for (from, to, timeline, model, _) in &pieces {
            for event in collect(timeline, &playback, &mut buffer, range(*from, *to)).0 {
                prop_assert_eq!(event.frame.get(), model.frame_of(event.beats.ticks()));
                keys.push(key(&event));
            }
        }
        prop_assert_eq!(keys, reference(clip, 0, 0, model.tick_at(end)));

        // エンジン: 同じフレームでテンポを変えれば、区間の中をどう切っても音は同じ。
        let play = |sizes: Option<&[usize]>| {
            let mut engine = Engine::new(rate);
            let mut out = Vec::new();
            for (from, to, _, _, bpm) in &pieces {
                let mut changed = session.clone();
                changed.dispatch(&Command::TempoSet { bpm: *bpm }).expect("tempo");
                let frames = count(to - from);
                out.extend(render(&mut engine, &changed, &partition(frames, sizes.unwrap_or(&[frames.max(1)]))));
            }
            prop_assert_eq!(engine.position().get(), end);
            Ok(out)
        };
        prop_assert!(bits(&play(None)?) == bits(&play(Some(&sizes))?), "テンポ変更の前後の切り方で音が変わった");
    }

    /// いまと同じテンポへの変更は、何も変えない: そこから先の拍・フレーム・イベント・鳴っているノートの
    /// 経過フレームが、変えなかった時計と同じ。前にテンポを変えていても同じ。
    #[test]
    fn a_tempo_change_to_the_same_tempo_changes_nothing(
        (length, notes) in clip(),
        before in tempo(),
        tempo in tempo(),
        rate in prop::sample::select(&RATES),
        earlier in 0u64..20_000,
        at in 0u64..20_000,
        frames in 1u64..6_000,
    ) {
        let session = session(length, &notes, tempo, Instrument::Saw);
        let playback = Playback::looping(clip_of(&session));
        let mut plain = timeline(rate, before);
        plain.retempo(SampleFrame::new(earlier), Bpm::new(tempo).expect("tempo"));
        let at = earlier + at;
        let mut same = plain.clone();
        same.retempo(SampleFrame::new(at), Bpm::new(tempo).expect("tempo"));

        let block = range(at, at + frames);
        prop_assert_eq!(same.beats_at(block.end()), plain.beats_at(block.end()));
        let mut buffer = EventBuffer::new();
        let (expected, _) = collect(&plain, &playback, &mut buffer, block);
        let (events, _) = collect(&same, &playback, &mut buffer, block);
        prop_assert_eq!(events, expected);
        for frame in [block.start(), block.end()] {
            let sounding = |timeline: &Timeline| timeline.sounding(&playback, frame).collect::<Vec<_>>();
            prop_assert_eq!(sounding(&same), sounding(&plain));
        }
    }

    /// 音になるイベントだけの走査 (`fill_sounding` / `fill_audible`) は、`fill` のイベントから、同じフレームで
    /// 発音して消音するノートの組を除いたものと、順序も含めて同じ。先頭で鳴っているノートは `Timeline::sounding` と同じ。
    #[test]
    fn the_audible_scan_is_fill_without_the_notes_that_end_in_their_first_frame(
        (length, notes) in clip(),
        tempo in tempo(),
        rate in prop::sample::select(&RATES),
        start in 0u64..30_000,
        frames in 1u64..9_000,
    ) {
        let session = session(length, &notes, tempo, Instrument::Saw);
        let timeline = timeline(rate, tempo);
        let playback = Playback::looping(clip_of(&session));
        let block = range(start, start + frames);
        let mut buffer = EventBuffer::new();
        let (all, _) = collect(&timeline, &playback, &mut buffer, block);

        // 期待値: 発音のフレームで消音するノートは、発音と、その次の同じノートの消音を落とす。
        let mut unheard = Vec::new();
        let mut expected = Vec::new();
        for event in &all {
            match event.kind {
                EventKind::On { until } if until == event.frame => unheard.push(event.note),
                EventKind::Off if unheard.contains(&event.note) => unheard.retain(|note| *note != event.note),
                _ => expected.push(Event { offset: 0, ..*event }),
            }
        }

        let mut audible = Vec::new();
        let mut position = block.start();
        while position < block.end() {
            let rest = FrameRange::new(position, block.end()).expect("range");
            let filled = if position == block.start() {
                let filled = buffer.fill_sounding(&timeline, &playback, rest);
                let stated: Vec<_> = timeline.sounding(&playback, block.start()).collect();
                prop_assert_eq!(buffer.sounding(), stated);
                filled
            } else {
                let filled = buffer.fill_audible(&timeline, &playback, rest);
                prop_assert_eq!(buffer.sounding(), []);
                filled
            };
            prop_assert!(filled.start() == position && !filled.is_empty() && filled.end() <= block.end());
            for event in buffer.events() {
                prop_assert!(filled.contains(event.frame));
                prop_assert_eq!(event.offset as u64, event.frame.get() - position.get());
                audible.push(Event { offset: 0, ..*event });
            }
            position = filled.end();
        }
        prop_assert_eq!(audible, expected);
    }

    /// 起動・停止・切り替えがブロックの途中にあっても、どう切っても同じイベントになり、
    /// どのノートも発音 1 つと消音 1 つで、止めたフレームより後には何も残らない。
    #[test]
    fn launch_stop_and_switch_inside_a_block_emit_each_note_once(
        (length, notes) in clip(),
        (other_length, other_notes) in clip(),
        tempo in tempo(),
        rate in prop::sample::select(&RATES),
        launch in 0u64..6_000,
        played in 0u64..6_000,
        tail in 1u64..6_000,
        enter in any::<bool>(),
        sizes in blocks(),
    ) {
        let first = session(length, &notes, tempo, Instrument::Saw);
        let second = session(other_length, &other_notes, tempo, Instrument::Saw);
        let timeline = timeline(rate, tempo);
        let model = Model::new(rate, tempo);
        let (launched, switched) = (SampleFrame::new(launch), SampleFrame::new(launch + played));
        let end = launch + played + tail;
        // 止まるクリップ: 頭から起動するか、回り続けているところへ途中から入る。
        let stopping = if enter {
            Playback::looping(clip_of(&first)).entered(timeline.beats_at(launched))
        } else {
            Playback::looping(clip_of(&first)).launched(timeline.beats_at(launched))
        }
        .stopped(timeline.beats_at(switched));
        let starting = Playback::looping(clip_of(&second)).launched(timeline.beats_at(switched));

        let mut buffer = EventBuffer::new();
        let blocks = partition(count(end), &sizes);
        for (playback, clip, from, until) in [
            (&stopping, clip_of(&first), launch, Some(launch + played)),
            (&starting, clip_of(&second), launch + played, None),
        ] {
            let (whole, _) = collect(&timeline, playback, &mut buffer, range(0, end));
            let mut pieces = Vec::new();
            let mut start = 0u64;
            for frames in &blocks {
                let block = range(start, start + *frames as u64);
                pieces.extend(collect(&timeline, playback, &mut buffer, block).0);
                start = block.end().get();
            }
            // offset は頼んだ範囲ごとに数え直すので、それ以外 (フレーム・拍・種類・消音のフレーム・ノート) を比べる。
            let absolute = |events: &[Event]| -> Vec<Event> {
                events.iter().map(|event| Event { offset: 0, ..*event }).collect()
            };
            prop_assert_eq!(absolute(&whole), absolute(&pieces));

            // 期待値: 発音が [from, until) のフレームにあるノートだけが鳴り、消音は止めたフレームを越えない。
            let origin = if enter && until.is_some() { 0 } else { model.tick_at(from) };
            let (first_tick, last_tick) = (model.tick_at(from), until.map_or(u64::MAX, |until| model.tick_at(until)));
            let length = loop_ticks(clip);
            let mut expected = Vec::new();
            for iteration in 0.. {
                let base = origin + iteration * length;
                if base >= model.tick_at(end) {
                    break;
                }
                for (note, span) in spans(clip).iter().enumerate() {
                    let Some((on, off)) = span else { continue };
                    let (on, off) = (base + on, (base + off).min(last_tick));
                    if on < first_tick || on >= last_tick {
                        continue;
                    }
                    for (tick, kind) in [(on, 1), (off, 0)] {
                        if tick < model.tick_at(end) {
                            expected.push((tick, kind, note));
                        }
                    }
                }
            }
            expected.sort_unstable();
            prop_assert_eq!(whole.iter().map(key).collect::<Vec<_>>(), expected);
            for event in &whole {
                prop_assert!(event.frame.get() >= from, "起動より前のイベント: {:?}", event);
                if let Some(until) = until {
                    prop_assert!(event.frame.get() <= until, "停止より後のイベント: {:?}", event);
                    // 止めたフレームのあとは、何も鳴っていない。
                    prop_assert_eq!(timeline.sounding(playback, SampleFrame::new(until + 1)).count(), 0);
                }
            }
            // 起動したフレームの手前では、何も鳴っていない (途中から入っても、発音済みのノートは拾わない)。
            prop_assert_eq!(timeline.sounding(playback, SampleFrame::new(from)).count(), 0);
        }
    }

    /// (b) エンジンの音も、25 時間までのどの場所でも、頭からの音と 1 ビットも変わらない
    /// (ループがちょうど整数フレームになるテンポで比べる)。
    #[test]
    fn audio_after_25_hours_is_bit_identical_to_the_first_loop(
        rate in prop::sample::select(&LONG_RATES),
        loops in 0.0..1.0f64,
        frames in 1usize..6_000,
        instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat, Instrument::Fm, Instrument::Wavetable, Instrument::Analog]),
    ) {
        // 120 BPM の 4 拍は 2 秒。どのレートでも整数フレーム。
        let session = session(4.0, &[(0.0, 0.25), (0.5, 1.0), (1.75, 0.5), (3.0, 1.0)], 120.0, instrument);
        let loop_frames = u64::from(rate) * 2;
        let day = LONG_SECONDS * u64::from(rate) / loop_frames;
        let start = whole(loops * day as f64) * loop_frames;
        let mut far = Engine::new(rate);
        far.locate(SampleFrame::new(start));
        let near = render(&mut Engine::new(rate), &session, &[frames]);
        prop_assert!(bits(&render(&mut far, &session, &[frames])) == bits(&near));
        prop_assert_eq!(far.position().get(), start + frames as u64);
    }
}

#[test]
fn events_on_the_same_beat_come_offs_first_then_in_note_order() {
    // 4 つとも拍 1 で終わり、拍 1 で次が始まる。ループと同じ長さのノート (添字 4) も、ループの頭で終わって始まる。
    let session = session(
        2.0,
        &[(0.0, 1.0), (0.5, 0.5), (1.0, 1.0), (1.0, 0.25), (0.0, 2.0)],
        120.0,
        Instrument::Saw,
    );
    let timeline = timeline(48_000, 120.0);
    let playback = Playback::looping(clip_of(&session));
    let (events, _) = collect(
        &timeline,
        &playback,
        &mut EventBuffer::new(),
        range(0, 48_001),
    );
    let beat = TICKS_PER_BEAT;
    assert_eq!(
        events.iter().map(key).collect::<Vec<_>>(),
        vec![
            (0, 1, 0),
            (0, 1, 4),
            (beat / 2, 1, 1),
            (beat, 0, 0),
            (beat, 0, 1),
            (beat, 1, 2),
            (beat, 1, 3),
            (beat * 5 / 4, 0, 3),
            // ループの終わり = 次の回の頭 (フレーム 48000)。前の回の消音が先、次の回の発音が後。
            (beat * 2, 0, 2),
            (beat * 2, 0, 4),
            (beat * 2, 1, 0),
            (beat * 2, 1, 4),
        ]
    );
    assert_eq!(events[3].frame.get(), 24_000);
    assert_eq!(events[8].frame.get(), 48_000);
    // 境界のフレームで切ると、境界のイベントは後ろの範囲の先頭 (offset 0) にだけ出る。
    let mut buffer = EventBuffer::new();
    assert_eq!(
        collect(&timeline, &playback, &mut buffer, range(0, 48_000))
            .0
            .len(),
        8
    );
    let (after, _) = collect(&timeline, &playback, &mut buffer, range(48_000, 48_001));
    assert_eq!(after.len(), 4);
    assert!(after.iter().all(|event| event.offset == 0));
}

#[test]
fn a_note_shorter_than_a_tick_still_starts_and_stops_once_in_that_order() {
    let session = session(1.0, &[(0.25, 1e-12)], 120.0, Instrument::Saw);
    let timeline = timeline(48_000, 120.0);
    let playback = Playback::looping(clip_of(&session));
    let (events, _) = collect(
        &timeline,
        &playback,
        &mut EventBuffer::new(),
        range(0, 24_000),
    );
    let on = TICKS_PER_BEAT / 4;
    assert_eq!(
        events.iter().map(key).collect::<Vec<_>>(),
        vec![(on, 1, 0), (on + 1, 0, 0)]
    );
    // 同じフレームで始まって終わる: 1 フレームも鳴らないが、鳴りっぱなしにもならない。
    assert_eq!(events[0].frame, events[1].frame);
    assert_eq!(
        events[0].kind,
        EventKind::On {
            until: events[1].frame
        }
    );
}

#[test]
fn a_clip_shorter_than_the_minimum_loops_at_the_minimum() {
    let session = session(1e-6, &[(0.0, 1.0)], 999.0, Instrument::Saw);
    let playback = Playback::looping(clip_of(&session));
    assert_eq!(playback.loop_length(), MIN_LOOP);
    // 最高のテンポ・最低のレートでも、1 フレームに入るのは、前の回の消音と次の回の発音の 1 組まで。
    let timeline = timeline(8_000, 999.0);
    let (events, fills) = collect(
        &timeline,
        &playback,
        &mut EventBuffer::new(),
        range(0, 4_000),
    );
    assert_eq!(fills, 1);
    for frame in 0..4_000 {
        let here = events
            .iter()
            .filter(|event| event.frame.get() == frame)
            .count();
        assert!(here <= 2, "フレーム {frame} に {here} 個");
    }
    assert_eq!(
        events.iter().map(key).collect::<Vec<_>>(),
        reference(
            clip_of(&session),
            0,
            0,
            Model::new(8_000, 999.0).tick_at(4_000)
        )
    );
}

/// あふれたとき: 入りきらないイベントは捨てず、範囲の前のほうだけを埋めて返す。続きを頼めば、全部が順に出る。
#[test]
fn a_full_buffer_covers_a_shorter_range_and_drops_nothing() {
    // 8 ノートのクリップを 1/100 拍で回す。10 秒ぶん (2,000 回) は、1 度には入らない。
    let notes: Vec<(f64, f64)> = (0..8)
        .map(|index| (f64::from(index) * 0.001, 0.0005))
        .collect();
    let session = session(0.01, &notes, 120.0, Instrument::Saw);
    let clip = clip_of(&session);
    let timeline = timeline(48_000, 120.0);
    let playback = Playback::looping(clip);
    let mut buffer = EventBuffer::new();
    let whole = range(0, 480_000);

    let first = buffer.fill(&timeline, &playback, whole);
    assert!(
        first.end() < whole.end(),
        "1 度に入りきる大きさでは、あふれを試せない"
    );
    assert_ne!(buffer.events(), []);
    let (events, fills) = collect(&timeline, &playback, &mut buffer, whole);
    assert!(fills > 1);
    let expected = reference(
        clip,
        0,
        0,
        Model::new(48_000, 120.0).tick_at(whole.end().get()),
    );
    assert_eq!(expected.len(), 2_000 * 16);
    assert_eq!(events.iter().map(key).collect::<Vec<_>>(), expected);
}

/// エンジンが 1 度に処理する範囲のイベントが置き場に入りきらなくても、音はブロックの切り方で変わらず、鳴り続ける。
#[test]
fn the_engine_keeps_going_when_one_chunk_overflows_the_buffer() {
    // 下限の長さのループに 64 ノート。999 BPM・48 kHz では、1,024 フレームに 2 万個を超えるイベントが来る。
    let notes: Vec<(f64, f64)> = (0..64)
        .map(|index| (f64::from(index) * 0.000_03, 0.001_5))
        .collect();
    let session = session(0.002, &notes, 999.0, Instrument::Saw);
    let timeline = timeline(48_000, 999.0);
    let mut buffer = EventBuffer::new();
    let chunk = range(0, 1024);
    let filled = buffer.fill(&timeline, &Playback::looping(clip_of(&session)), chunk);
    assert!(
        filled.end() < chunk.end(),
        "1 度に入りきる大きさでは、あふれを試せない"
    );

    let one = render(&mut Engine::new(48_000), &session, &[20_000]);
    for sizes in [&[1usize][..], &[4096], &[1024], &[333, 1500, 2]] {
        let cut = render(
            &mut Engine::new(48_000),
            &session,
            &partition(20_000, sizes),
        );
        assert!(bits(&one) == bits(&cut), "{sizes:?}");
    }
    assert!(one[30_000..].iter().any(|x| *x != 0.0));
}

/// コマンドでは作れない数のノートを持つクリップ (手で書いたファイル) は、先頭から上限の数だけを鳴らす。
#[test]
fn notes_beyond_the_limit_are_left_out_whole() {
    let session = session(4.0, &[(0.0, 1.0), (1.0, 1.0)], 120.0, Instrument::Saw);
    let mut clip = serde_json::to_value(clip_of(&session)).expect("json");
    let notes = clip["notes"].as_array_mut().expect("notes");
    let (kept, extra) = (notes[0].clone(), notes[1].clone());
    *notes = vec![kept; MAX_NOTES_PER_CLIP];
    notes.extend(vec![extra; 5]);
    let clip: Clip = serde_json::from_value(clip).expect("clip");

    let playback = Playback::looping(&clip);
    assert_eq!(playback.notes().len(), MAX_NOTES_PER_CLIP);
    let timeline = timeline(48_000, 120.0);
    let (events, fills) = collect(
        &timeline,
        &playback,
        &mut EventBuffer::new(),
        range(0, 96_000),
    );
    assert_eq!(fills, 1);
    assert_eq!(events.len(), MAX_NOTES_PER_CLIP * 2);
    assert!(events.iter().all(|event| event.note < MAX_NOTES_PER_CLIP));
    assert_eq!(
        timeline
            .sounding(&playback, SampleFrame::new(48_000))
            .count(),
        0
    );
}

/// 鳴っている途中でテンポが変わっても、ノートは鳴り直さない (音量が頭に戻らない)。
#[test]
fn a_tempo_change_does_not_restart_the_sounding_notes() {
    let slow = session(8.0, &[(0.0, 8.0)], 120.0, Instrument::Kick);
    let mut fast = slow.clone();
    fast.dispatch(&Command::TempoSet { bpm: 121.0 })
        .expect("tempo");
    let mut engine = Engine::new(48_000);
    let head = render(&mut engine, &slow, &[24_000]);
    let tail = render(&mut engine, &fast, &[2_400]);
    let peak = |samples: &[f32]| samples.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
    // キックは発音から 0.5 秒で、頭の 1/10 以下まで減っている。
    assert!(peak(&head[..4_800]) > 0.5);
    assert!(
        peak(&tail) < 0.1,
        "テンポの変更でキックが鳴り直した: {}",
        peak(&tail)
    );
}

/// フィルターを通るトラックでも、ブロックの切り方で音は変わらない (状態を持つ処理と、イベントでの区切りの組み合わせ)。
#[test]
fn filtered_tracks_do_not_depend_on_block_size_either() {
    let mut session = session(
        1.0,
        &[(0.0, 0.3), (0.25, 0.5), (0.9, 0.1)],
        133.333_333,
        Instrument::Saw,
    );
    for command in [
        Command::tune(1, ParamId::Filter, Filter::Lowpass),
        Command::tune(1, ParamId::CrushRateHz, 9_000.0),
    ] {
        session.dispatch(&command).expect("shape");
    }
    let one = render(&mut Engine::new(44_100), &session, &[30_000]);
    for sizes in [&[1usize][..], &[7, 1025, 1024, 3], &[4096], &[1023, 1]] {
        let cut = render(
            &mut Engine::new(44_100),
            &session,
            &partition(30_000, sizes),
        );
        assert!(bits(&one) == bits(&cut), "{sizes:?}");
    }
}

/// テンポを何度変えても遅れない。192 kHz で、120 と 121 BPM を 128 フレームごとに交互に 10,000 区間。
/// 終わりの位置は、有理数で計算した値 (640,000 フレームずつを 120 と 121 BPM で進んだ拍) ちょうど。
/// 変更のたびに tick 未満の端数を捨てると、1 回につき最大 1 tick ずつ遅れていく。
#[test]
fn ten_thousand_tempo_changes_end_on_the_exact_tick() {
    let mut timeline = timeline(192_000, 120.0);
    for segment in 1..10_000u64 {
        let bpm = if segment % 2 == 1 { 121.0 } else { 120.0 };
        timeline.retempo(
            SampleFrame::new(segment * 128),
            Bpm::new(bpm).expect("tempo"),
        );
    }
    let end = SampleFrame::new(10_000 * 128);
    // 640,000 フレーム = 10/3 秒。(120 + 121) / 60 拍毎秒 × 10/3 秒 × 9,676,800 tick。
    assert_eq!(timeline.beats_at(end).ticks(), 129_561_600);
    assert_eq!(timeline.frame_at(Beats::from_ticks(129_561_600)), end);
}

/// 丸めの約束を、式ではなく数で固定する。48 kHz・120 BPM では 1 フレームが 403.2 tick。
/// フレームの頭の拍は tick に切り捨てるので、フレーム 1 の頭は tick 403 (実際は 403.2)。
/// だから tick 403 のイベントは、実時間ではフレーム 0 の終わり (0.2 tick 手前) にあるが、**フレーム 1** で起きる。
/// 「拍 `b` のイベントは `beats_at(f) <= b` を満たす最後のフレーム `f` で起きる」という約束の、端の例。
#[test]
fn tick_403_at_48k_and_120_bpm_belongs_to_frame_1() {
    let timeline = timeline(48_000, 120.0);
    let tick_of = |frame: u64| timeline.beats_at(SampleFrame::new(frame)).ticks();
    assert_eq!(
        [tick_of(0), tick_of(1), tick_of(2), tick_of(3), tick_of(5)],
        [0, 403, 806, 1209, 2016]
    );
    let frame_of = |tick: u64| timeline.frame_at(Beats::from_ticks(tick)).get();
    assert_eq!(
        [frame_of(0), frame_of(402), frame_of(403), frame_of(805)],
        [0, 0, 1, 1]
    );
    assert_eq!([frame_of(806), frame_of(2015), frame_of(2016)], [2, 4, 5]);

    // tick 403 で始まり tick 806 で終わるノートは、フレーム 1 で発音し、フレーム 2 で消音する。
    let unit = 1.0 / TICKS_PER_BEAT as f64;
    let session = session(1.0, &[(403.0 * unit, 403.0 * unit)], 120.0, Instrument::Saw);
    let (events, _) = collect(
        &timeline,
        &Playback::looping(clip_of(&session)),
        &mut EventBuffer::new(),
        range(0, 8),
    );
    assert_eq!(
        events
            .iter()
            .map(|event| (event.frame.get(), event.offset, key(event)))
            .collect::<Vec<_>>(),
        vec![(1, 1, (403, 1, 0)), (2, 2, (806, 0, 0))]
    );
    // フレーム 0 だけ、フレーム 1 だけを頼んでも、発音はフレーム 1 の側にだけ出る。
    let mut buffer = EventBuffer::new();
    let playback = Playback::looping(clip_of(&session));
    buffer.fill(&timeline, &playback, range(0, 1));
    assert_eq!(buffer.events(), []);
    buffer.fill(&timeline, &playback, range(1, 2));
    assert_eq!(buffer.events().len(), 1);
}

/// レビューで測った例 (999 BPM、1/480 拍のループ、上限の数のノートが頭で始まって 1e-7 拍で終わる) は、
/// 128 フレームのブロックに 17 万個を超えるイベントがあるが、音になるものは 1 つもない。
/// 音になるイベントだけの走査は、それを 1 度で読み飛ばす (並べ替えるものがない)。
#[test]
fn a_flood_of_notes_that_end_in_their_first_frame_leaves_nothing_to_sort() {
    let notes = vec![(0.0, 1e-7); MAX_NOTES_PER_CLIP];
    let session = session(1.0 / 480.0, &notes, 999.0, Instrument::Saw);
    let timeline = timeline(48_000, 999.0);
    let playback = Playback::looping(clip_of(&session));
    let mut buffer = EventBuffer::new();
    let block = range(0, 128);

    let (all, fills) = collect(&timeline, &playback, &mut buffer, block);
    assert!(all.len() > 170_000 && fills > 10, "{} / {fills}", all.len());
    assert_eq!(buffer.fill_sounding(&timeline, &playback, block), block);
    assert_eq!((buffer.events(), buffer.sounding()), (&[][..], &[][..]));
    assert_eq!(buffer.fill_audible(&timeline, &playback, block), block);
    assert_eq!(buffer.events(), []);

    let audio = render(&mut Engine::new(48_000), &session, &[128, 512, 4096]);
    assert!(audio.iter().all(|sample| sample.to_bits() == 0));
}

/// クリップの切り替え: 同じフレームで、止まるクリップのイベントが先、始まるクリップのイベントが後。
/// 2 つのクリップのイベントを混ぜた列は、どう切っても同じ順になる。
#[test]
fn a_switch_orders_the_stopping_clip_before_the_starting_clip_in_any_partition() {
    // 止まる側: 切り替えの拍 (拍 1) をまたいで鳴るノートと、切り替えの拍ちょうどで始まるはずだったノート。
    let first = session(
        2.0,
        &[(0.0, 2.0), (0.5, 0.25), (1.0, 0.5)],
        120.0,
        Instrument::Saw,
    );
    // 始まる側: 頭で始まるノートが 2 つと、後から始まるノート。
    let second = session(
        1.0,
        &[(0.0, 0.5), (0.0, 1.0), (0.25, 0.25)],
        120.0,
        Instrument::Saw,
    );
    let timeline = timeline(48_000, 120.0);
    let switch = Beats::whole(1);
    let stopping = Playback::looping(clip_of(&first)).stopped(switch);
    let starting = Playback::looping(clip_of(&second)).launched(switch);
    let beat = TICKS_PER_BEAT;

    // (フレーム, 止まる側なら 0・始まる側なら 1, tick, 種類, ノート)
    let mixed = |sizes: &[usize]| {
        let mut buffer = EventBuffer::new();
        let mut merged = Vec::new();
        let mut start = 0u64;
        for frames in partition(40_000, sizes) {
            let block = range(start, start + frames as u64);
            // トラックの並び順に 1 つずつ: 止まるクリップ、始まるクリップ。フレームの順は、安定な並べ替えで作る。
            let mut here = Vec::new();
            for (clip, playback) in [(0u8, &stopping), (1, &starting)] {
                for event in collect(&timeline, playback, &mut buffer, block).0 {
                    let (tick, kind, note) = key(&event);
                    here.push((event.frame.get(), clip, tick, kind, note));
                }
            }
            here.sort_by_key(|event| event.0);
            merged.extend(here);
            start = block.end().get();
        }
        merged
    };
    let whole = mixed(&[40_000]);
    assert_eq!(
        whole,
        vec![
            (0, 0, 0, 1, 0),
            (12_000, 0, beat / 2, 1, 1),
            (18_000, 0, beat * 3 / 4, 0, 1),
            // 切り替えのフレーム: 止まる側の消音 (拍 1 で切られたノート 0) が先。拍 1 で始まるはずのノート 2 は鳴らない。
            (24_000, 0, beat, 0, 0),
            (24_000, 1, beat, 1, 0),
            (24_000, 1, beat, 1, 1),
            (30_000, 1, beat * 5 / 4, 1, 2),
            (36_000, 1, beat * 3 / 2, 0, 0),
            (36_000, 1, beat * 3 / 2, 0, 2),
        ]
    );
    for sizes in [
        &[1usize][..],
        &[24_000, 1],
        &[23_999, 2, 4096],
        &[1024],
        &[7, 333],
    ] {
        assert_eq!(mixed(sizes), whole, "{sizes:?}");
    }
    // 切り替えのあと、止まった側は何も鳴っていない。
    assert_eq!(
        timeline
            .sounding(&stopping, SampleFrame::new(24_001))
            .count(),
        0
    );
    assert_eq!(
        timeline
            .sounding(&starting, SampleFrame::new(24_001))
            .count(),
        2
    );
}

/// 同じクリップを鳴らし直す: 前の起動のノートは起動し直した拍で消音し、同じノートが、その後で頭から発音する。
/// 経過フレームは、起動し直したフレームから数え直す。
#[test]
fn relaunching_the_same_clip_stops_the_old_notes_before_starting_them_again() {
    let session = session(4.0, &[(0.0, 4.0), (1.0, 0.5)], 120.0, Instrument::Saw);
    let clip = clip_of(&session);
    let timeline = timeline(48_000, 120.0);
    // フレーム 30,000 (拍 1.25) で起動し直す。ノート 1 (拍 1〜1.5) も鳴っている最中。
    let again = timeline.beats_at(SampleFrame::new(30_000));
    let old = Playback::looping(clip).stopped(again);
    let new = Playback::looping(clip).launched(again);
    let mut buffer = EventBuffer::new();
    let relaunch = range(30_000, 30_001);

    let (stops, _) = collect(&timeline, &old, &mut buffer, relaunch);
    let (starts, _) = collect(&timeline, &new, &mut buffer, relaunch);
    let ticks = again.ticks();
    assert_eq!(
        stops.iter().map(key).collect::<Vec<_>>(),
        vec![(ticks, 0, 0), (ticks, 0, 1)]
    );
    assert_eq!(
        starts.iter().map(key).collect::<Vec<_>>(),
        vec![(ticks, 1, 0)]
    );
    // 同じ拍なので、止まる側 → 始まる側の順に当てると、ノート 0 は「消音してから発音」になる。
    assert!(stops
        .iter()
        .chain(&starts)
        .all(|event| event.frame.get() == 30_000));
    assert_eq!(
        starts[0].kind,
        EventKind::On {
            until: SampleFrame::new(30_000 + 96_000)
        }
    );

    let after = SampleFrame::new(30_100);
    assert_eq!(timeline.sounding(&old, after).count(), 0);
    let sounding: Vec<_> = timeline
        .sounding(&new, after)
        .map(|note| (note.note, note.age, note.until.get()))
        .collect();
    assert_eq!(sounding, vec![(0, 100, 126_000)]);
    // 起動し直したあとのノート 1 は、新しい頭から 1 拍 (24,000 フレーム) 後。
    let (later, _) = collect(&timeline, &new, &mut buffer, range(30_001, 60_000));
    assert_eq!(
        later
            .iter()
            .map(|event| (event.frame.get(), event.note))
            .collect::<Vec<_>>(),
        vec![(54_000, 1)]
    );
}

/// 止めたトラックは、止めたフレームから余韻に入り、余韻が終わったあとは 1 サンプルも出さない (ビットがすべて 0)。
/// 止める前の音は、止めなかったときと 1 ビットも変わらず、ブロックの切り方にも依らない。
#[test]
fn stopping_a_track_silences_the_audio_from_that_block_on() {
    // 48 kHz の 5 ms。FM の既定は 10 ms。
    for (instrument, tail) in [
        (Instrument::Saw, 240),
        (Instrument::Kick, 240),
        (Instrument::Hat, 240),
        (Instrument::Fm, 480),
        (Instrument::Wavetable, 480),
        (Instrument::Analog, 480),
    ] {
        let playing = session(2.0, &[(0.0, 2.0), (0.5, 1.0)], 174.0, instrument);
        let mut stopped = playing.clone();
        stopped
            .dispatch(&Command::TrackStopNow { track: 1.into() })
            .expect("stop");
        let uninterrupted = render(&mut Engine::new(48_000), &playing, &[10_000]);
        for sizes in [&[10_000usize][..], &[1], &[1024, 77], &[4096]] {
            let mut engine = Engine::new(48_000);
            let before = render(&mut engine, &playing, &partition(10_000, sizes));
            let after = render(&mut engine, &stopped, &partition(5_000, sizes));
            assert!(
                bits(&before) == bits(&uninterrupted),
                "{instrument:?} {sizes:?}"
            );
            assert!(before[19_000..].iter().any(|sample| *sample != 0.0));
            assert!(after[..tail * 2].iter().any(|sample| *sample != 0.0));
            assert!(
                after[tail * 2..].iter().all(|sample| sample.to_bits() == 0),
                "{instrument:?} {sizes:?}: 余韻のあとに音が残った"
            );
            // 起動し直すと、クリップの頭から鳴る: 消音のフレームが、曲の頭から鳴らしたときと丸めで違う手前までを比べる。
            let mut again = stopped.clone();
            again
                .dispatch(&Command::LaunchSetQuantize {
                    quantize: aoto_core::LaunchQuantize::None,
                })
                .expect("quantize");
            again
                .dispatch(&Command::ClipLaunch {
                    track: 1.into(),
                    scene: 1.into(),
                })
                .expect("launch");
            let resumed = render(&mut engine, &again, &[8_000]);
            assert!(resumed.iter().any(|sample| *sample != 0.0));
            assert!(
                bits(&resumed) == bits(&uninterrupted[..16_000]),
                "{instrument:?} {sizes:?}: 起動し直した音が、クリップの頭からの音と違う"
            );
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 曲の位相を決めるクリップの周期 (`Clip::period`) は、エンジンがループさせる長さと同じ: 長さそのもので、[`MIN_LOOP`] より短くない。
    #[test]
    fn the_period_of_a_clip_is_the_length_that_the_engine_loops(
        beats in prop_oneof![
            0.0f64..0.01,
            0.0f64..512.0,
            Just(f64::NAN),
            Just(-1.0),
            Just(MIN_LOOP.to_f64()),
        ],
    ) {
        let mut session = Session::demo();
        let command = Command::ClipSetLength { track: 1.into(), scene: 1.into(), beats };
        let _ = session.dispatch(&command);
        let mut clip = session.project().tracks[0].clips[0].clone().expect("clip");
        clip.length_beats = beats;
        let expected = Beats::from_f64(beats).map_or(MIN_LOOP, |length| length.max(MIN_LOOP));
        prop_assert_eq!(clip.period(), expected);
        prop_assert_eq!(Playback::looping(&clip).length(), expected);
    }
}
