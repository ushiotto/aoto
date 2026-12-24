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
    Beats, Bpm, Clip, Command, Filter, FrameRange, Generation, Instrument, SampleFrame, SampleRate,
    Session, MAX_NOTES_PER_CLIP, TICKS_PER_BEAT,
};
use aoto_engine::timeline::{Event, EventBuffer, EventKind, Playback, Timeline, MIN_LOOP};
use aoto_engine::Engine;
use proptest::prelude::*;

const RATES: [u32; 4] = [8_000, 44_100, 48_000, 96_000];
/// 24 時間ぶんのフレームを測るレート。
const LONG_RATES: [u32; 3] = [44_100, 48_000, 96_000];
const DAY_SECONDS: u64 = 24 * 60 * 60;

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

/// 一定のテンポでの、フレームと tick の正確な対応 (エンジンとは別の式)。
#[derive(Debug, Clone, Copy)]
struct Model {
    /// `frames` フレームあたり `ticks` tick 進む。
    ticks: u128,
    frames: u128,
}

impl Model {
    fn new(rate: u32, tempo: f64) -> Self {
        let micro_bpm = u128::from(whole((tempo * 1e6).round()));
        Self {
            ticks: u128::from(TICKS_PER_BEAT) * micro_bpm,
            frames: 60_000_000 * u128::from(rate),
        }
    }

    /// フレームの頭での tick (切り捨て)。
    fn tick_at(self, frame: u64) -> u64 {
        u64::try_from(u128::from(frame) * self.ticks / self.frames).expect("fits")
    }

    /// その tick を含むフレーム。
    fn frame_of(self, tick: u64) -> u64 {
        let frame = ((u128::from(tick) + 1) * self.frames).div_ceil(self.ticks) - 1;
        u64::try_from(frame).expect("fits")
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
    clip.notes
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
        Command::TrackSetInstrument {
            track: 1.into(),
            instrument,
        },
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
        engine.render(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            &mut block,
        );
        out.extend(block);
    }
    out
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
    /// (a) どう切っても、同じイベントが同じフレームで起き、音は 1 ビットも変わらない。
    #[test]
    fn any_partition_yields_the_same_events_and_the_same_audio(
        (length, notes) in clip(),
        tempo in tempo(),
        rate in prop::sample::select(&RATES),
        total in 1usize..20_000,
        sizes in blocks(),
        instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat]),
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
        prop_assert!(one == cut, "ブロックの切り方で音が変わった: {:?}", blocks);
    }

    /// (b) 24 時間のどこでも、イベントは式で求めたフレームちょうどに来る (ずれがたまらない)。
    /// 途中のフレームを 1 つずつ進めずに、その場所だけを調べる。
    #[test]
    fn events_sit_on_the_closed_form_frame_anywhere_in_24_hours(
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
        let day = DAY_SECONDS * u64::from(rate);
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
        let last = model.tick_at(DAY_SECONDS * u64::from(rate)) / TICKS_PER_BEAT;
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

    /// (d) テンポの変更: そのフレームの拍は変更の前後で同じで、変更をまたいでもイベントは増えも減りもしない。
    #[test]
    fn a_tempo_change_keeps_the_position_and_every_event(
        (length, notes) in clip(),
        before in tempo(),
        after in tempo(),
        rate in prop::sample::select(&RATES),
        at in 0u64..20_000,
        tail in 1u64..20_000,
        sizes in blocks(),
    ) {
        let session = session(length, &notes, before, Instrument::Saw);
        let clip = clip_of(&session);
        let playback = Playback::looping(clip);
        let old = timeline(rate, before);
        let mut new = old.clone();
        new.retempo(SampleFrame::new(at), Bpm::new(after).expect("tempo"));
        let change = SampleFrame::new(at);
        let end = at + tail;

        // 位置は途切れない。変更のあとは、変更のフレームと拍を起点に、新しいテンポの式どおりに進む。
        prop_assert_eq!(new.beats_at(change), old.beats_at(change));
        let (old_model, new_model) = (Model::new(rate, before), Model::new(rate, after));
        let anchor = old_model.tick_at(at);
        prop_assert_eq!(new.beats_at(change).ticks(), anchor);
        prop_assert_eq!(new.beats_at(SampleFrame::new(end)).ticks(), anchor + new_model.tick_at(tail));
        prop_assert_eq!(new.frame_at(new.beats_at(SampleFrame::new(end))).get(), end);

        // 変更の前は古い時計、後は新しい時計。イベントは、拍の全体を 1 度ずつ覆う。
        let mut buffer = EventBuffer::new();
        let (mut events, _) = collect(&old, &playback, &mut buffer, range(0, at));
        let split = events.len();
        events.extend(collect(&new, &playback, &mut buffer, range(at, end)).0);
        let expected = reference(clip, 0, 0, anchor + new_model.tick_at(tail));
        prop_assert_eq!(events.iter().map(key).collect::<Vec<_>>(), expected);
        for (index, event) in events.iter().enumerate() {
            let tick = event.beats.ticks();
            let frame = if index < split {
                old_model.frame_of(tick)
            } else {
                at + new_model.frame_of(tick - anchor)
            };
            prop_assert_eq!(event.frame.get(), frame);
        }
        // 変更のフレームで鳴っているノートは、どちらの時計で見ても同じ。
        let notes = |timeline: &Timeline| -> Vec<usize> {
            timeline.sounding(&playback, change).map(|note| note.note).collect()
        };
        prop_assert_eq!(notes(&old), notes(&new));

        // エンジン: 同じフレームでテンポを変えれば、前後をどう切っても音は同じ。
        let mut changed = session.clone();
        changed.dispatch(&Command::TempoSet { bpm: after }).expect("tempo");
        let play = |head: &[usize], rest: &[usize]| {
            let mut engine = Engine::new(rate);
            let mut out = render(&mut engine, &session, head);
            out.extend(render(&mut engine, &changed, rest));
            prop_assert_eq!(engine.position().get(), end);
            Ok(out)
        };
        let (at, tail) = (count(at), count(tail));
        let whole = play(&partition(at, &[at]), &[tail])?;
        let cut = play(&partition(at, &sizes), &partition(tail, &sizes))?;
        prop_assert!(whole == cut, "テンポ変更の前後の切り方で音が変わった");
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

    /// (b) エンジンの音も、24 時間たった場所で、頭からの音と 1 ビットも変わらない
    /// (ループがちょうど整数フレームになるテンポで比べる)。
    #[test]
    fn audio_after_24_hours_is_bit_identical_to_the_first_loop(
        rate in prop::sample::select(&LONG_RATES),
        loops in 0.0..1.0f64,
        frames in 1usize..6_000,
        instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat]),
    ) {
        // 120 BPM の 4 拍は 2 秒。どのレートでも整数フレーム。
        let session = session(4.0, &[(0.0, 0.25), (0.5, 1.0), (1.75, 0.5), (3.0, 1.0)], 120.0, instrument);
        let loop_frames = u64::from(rate) * 2;
        let day = DAY_SECONDS * u64::from(rate) / loop_frames;
        let start = whole(loops * day as f64) * loop_frames;
        let mut far = Engine::new(rate);
        far.locate(SampleFrame::new(start));
        prop_assert!(render(&mut far, &session, &[frames]) == render(&mut Engine::new(rate), &session, &[frames]));
        prop_assert_eq!(far.position().get(), start + frames as u64);
    }

    /// 24 時間たった場所でも、手前から続けて書き出した音と、その場所から書き出した音は同じ
    /// (エフェクトを使わなければ、音はフレームの位置だけで決まる)。
    #[test]
    fn audio_far_from_the_start_depends_only_on_the_frame(
        (length, notes) in clip(),
        tempo in tempo(),
        rate in prop::sample::select(&LONG_RATES),
        position in 0.0..1.0f64,
        lead in 1usize..3_000,
        frames in 1usize..3_000,
    ) {
        let session = session(length, &notes, tempo, Instrument::Saw);
        let start = whole(position * (DAY_SECONDS * u64::from(rate)) as f64) + lead as u64;
        let mut led = Engine::new(rate);
        led.locate(SampleFrame::new(start - lead as u64));
        let with_lead = render(&mut led, &session, &[lead, frames]);
        let mut direct = Engine::new(rate);
        direct.locate(SampleFrame::new(start));
        prop_assert!(with_lead[lead * 2..] == render(&mut direct, &session, &[frames]));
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
        assert!(one == cut, "{sizes:?}");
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
        Command::TrackSetFilter {
            track: 1.into(),
            filter: Filter::Lowpass,
        },
        Command::TrackSetCrushRate {
            track: 1.into(),
            hz: 9_000.0,
        },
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
        assert!(one == cut, "{sizes:?}");
    }
}
