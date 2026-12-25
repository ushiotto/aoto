//! 準備済みの計画 (`aoto_engine::plan`) が守る性質。契約は、モジュール先頭のコメント。
//! 受け渡し (`aoto_engine::exchange`) の性質は `tests/exchange.rs`。
//!
//! 期待値は、計画を使わない別の経路で求める:
//!
//! - イベントは、全ノートをなめる `timeline::EventBuffer` (契約は `tests/timeline.rs` が検査している)。
//! - 音は、`Project` を直接読む `Engine::render_reference` (計画を入れる前の書き出し方)。
//!
//! 落ちたら、テストの期待値ではなく計画の側を直す: 索引が返すイベントの順序と `until`、
//! 設定を計算に使う形にする式、計画を取り替えても状態を持ち越すこと。

#![cfg(test)]

use aoto_core::strategies::any_command;
use aoto_core::{
    Beats, Bpm, Clip, Command, Filter, FrameRange, Generation, Instrument, ParamId, SampleFrame,
    SampleRate, Session, MAX_NOTES_PER_CLIP,
};
use aoto_engine::exchange::{exchange, Capacity};
use aoto_engine::plan::{ClipPlan, EventList, Planner, RenderPlan};
use aoto_engine::timeline::{Event, EventBuffer, EventKind, Playback, SoundingNote, Timeline};
use aoto_engine::Engine;
use proptest::prelude::*;

const RATES: [u32; 4] = [8_000, 44_100, 48_000, 96_000];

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

fn range(start: u64, end: u64) -> FrameRange {
    FrameRange::new(SampleFrame::new(start), SampleFrame::new(end)).expect("range")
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
        20.0..999.0f64,
    ]
}

/// (クリップの長さ, ノートの (位置, 長さ))。1 フレームぶんの拍 (48 kHz・120 BPM で約 0.00004 拍) の前後の長さの
/// ノートを多く含む: フレームの境をまたぐもの、またがないもの、ちょうど 1 フレームのもの。
/// 下限の長さのループ、1 tick に満たないノート、ループの終わりを越えるノートも含む。
fn clip() -> impl Strategy<Value = (f64, Vec<(f64, f64)>)> {
    let length = prop_oneof![
        Just(4.0),
        Just(1.0),
        Just(1.0 / 3.0),
        Just(0.002),
        Just(0.0005),
        0.001..4.0f64,
    ];
    length.prop_flat_map(|length| {
        let start = prop_oneof![Just(0.0), 0.0..0.999f64, Just(0.999_999_999_999)];
        let note_length = prop_oneof![
            // 1 フレームの前後 (どのテンポ・レートでも、短いものと長いものが混ざる)。
            1e-7..3e-3f64,
            Just(1e-12),
            Just(4.166_666_666e-5),
            0.01..1.0f64,
            Just(8.0),
        ];
        let notes = prop::collection::vec((start, note_length), 0..24).prop_map(move |notes| {
            notes
                .into_iter()
                .map(|(start, note_length)| (start * length, note_length))
                .collect()
        });
        (Just(length), notes)
    })
}

fn blocks() -> impl Strategy<Value = Vec<usize>> {
    prop::collection::vec(1usize..=3000, 1..12)
}

/// イベントの、頼んだ範囲によらない部分 (`offset` は頼んだ範囲の先頭から数えるので、比べない)。
fn essence(event: &Event) -> (SampleFrame, Beats, EventKind, usize) {
    (event.frame, event.beats, event.kind, event.note)
}

/// 範囲の先頭で鳴っているノートと、範囲の中の音になるイベント。
type Heard = (
    Vec<SoundingNote>,
    Vec<(SampleFrame, Beats, EventKind, usize)>,
);

/// `whole` を、全ノートをなめる走査で。入りきらなかったぶんは、続きから頼み直す。
fn scanned(timeline: &Timeline, clip: &Clip, buffer: &mut EventBuffer, whole: FrameRange) -> Heard {
    let playback = Playback::looping(clip);
    let mut filled = buffer.fill_sounding(timeline, &playback, whole);
    let sounding = buffer.sounding().to_vec();
    let mut events: Vec<_> = buffer.events().iter().map(essence).collect();
    while filled.end() < whole.end() {
        let rest = FrameRange::new(filled.end(), whole.end()).expect("range");
        filled = buffer.fill_audible(timeline, &playback, rest);
        events.extend(buffer.events().iter().map(essence));
    }
    (sounding, events)
}

/// 走査 1 回で読んでよいノートの数 (`plan.rs` の先頭の「仕事の量」)。
fn budget(notes: usize, loops: u64, stabs: u64, found: usize) -> u64 {
    let log = u64::from(notes.max(1).ilog2());
    found as u64 + loops * 4 * (log + 1) + stabs * (log + 3)
}

/// `whole` を、索引で。走査のたびに、読んだノートの数が上限の中にあることも確かめる。
fn indexed(timeline: &Timeline, plan: &ClipPlan, list: &mut EventList, whole: FrameRange) -> Heard {
    let start_tick = |frame: SampleFrame| timeline.beats_at(frame).ticks();
    let check = |list: &EventList, asked: FrameRange, filled: FrameRange| {
        assert_eq!(filled.start(), asked.start());
        assert!(
            filled.end() <= asked.end() && (asked.is_empty() || !filled.is_empty()),
            "1 フレーム以上、頼んだ範囲の中で進む: {filled:?} / {asked:?}"
        );
        let ticks = start_tick(asked.end()) - start_tick(asked.start());
        let loops = ticks / plan.loop_length().ticks() + 2;
        let found = list.events().len() + list.sounding().len();
        // 入りきらずに切った回は、取り出す前に数だけ数えている。その二分探索も 1 回ぶんに入れる。
        let allowed = budget(plan.note_count(), loops + 1, filled.len() + 2, found);
        assert!(
            list.visited() <= allowed,
            "{} 個のノートのうち {} 個を読みました (上限 {allowed}。イベント {found} 個、ループ {loops} 回、{} フレーム)",
            plan.note_count(),
            list.visited(),
            filled.len(),
        );
    };
    let mut filled = plan
        .fill_sounding(timeline, whole, list)
        .expect("作ったときと同じテンポの時計");
    check(list, whole, filled);
    let sounding = list.sounding().to_vec();
    let mut events: Vec<_> = list.events().iter().map(essence).collect();
    while filled.end() < whole.end() {
        let rest = FrameRange::new(filled.end(), whole.end()).expect("range");
        filled = plan
            .fill_audible(timeline, rest, list)
            .expect("作ったときと同じテンポの時計");
        check(list, rest, filled);
        assert_eq!(
            list.sounding(),
            [],
            "続きの走査は、鳴っているノートを入れない"
        );
        events.extend(list.events().iter().map(essence));
    }
    (sounding, events)
}

proptest! {
    /// (c)(d) 索引で引いたものは、全ノートをなめたものと同じ (先頭で鳴っているノート、イベントの順序、`until`)。
    /// テンポを途中で付け替えた時計 (起点に tick の端数がある) でも、どこから始めても (起点より前からでも、
    /// 起点をまたいでも)、どう切っても。読むノートの数は、鳴らないノートの数に比例しない。
    #[test]
    fn the_index_finds_exactly_what_scanning_every_note_finds(
        (length, notes) in clip(),
        before in tempo(),
        tempo in tempo(),
        retempo_at in 0u64..5_000,
        rate in prop::sample::select(&RATES),
        start in prop_oneof![0u64..300_000, 0u64..40],
        // 時計の起点 (テンポを付け替えたフレーム) より、これだけ前から始める。
        lead in prop_oneof![Just(0u64), 0u64..3_000, 0u64..40],
        sizes in prop_oneof![blocks(), prop::collection::vec(1usize..=12, 1..12)],
    ) {
        let session = session(length, &notes, tempo, Instrument::Saw);
        let clip = clip_of(&session);
        let mut timeline = Timeline::new(
            SampleRate::new(rate).expect("rate"),
            Bpm::new(before).expect("tempo"),
        );
        timeline.retempo(SampleFrame::new(retempo_at), Bpm::new(tempo).expect("tempo"));
        let plan = ClipPlan::new(clip, timeline.whole_ticks_per_frame());
        prop_assert!(plan.fits(timeline.whole_ticks_per_frame()));
        let mut buffer = EventBuffer::new();
        let mut list = EventList::new();
        let mut at = (retempo_at + start).saturating_sub(lead);
        for frames in sizes {
            let whole = range(at, at + frames as u64);
            at += frames as u64;
            let expected = scanned(&timeline, clip, &mut buffer, whole);
            let actual = indexed(&timeline, &plan, &mut list, whole);
            prop_assert_eq!(&actual.0, &expected.0, "先頭で鳴っているノート ({:?})", whole);
            prop_assert_eq!(&actual.1, &expected.1, "イベント ({:?})", whole);
        }
    }

    /// (d) 計画を通した音は、`Project` を直接読む書き出しと 1 ビットも違わない。
    /// フレームの境の前後の長さのノートを含むクリップで、どの音源でも、どう切っても。
    #[test]
    fn a_planned_clip_sounds_bit_identical_to_the_reference(
        (length, notes) in clip(),
        tempo in tempo(),
        rate in prop::sample::select(&RATES),
        instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat]),
        total in 1usize..6_000,
        sizes in blocks(),
    ) {
        let session = session(length, &notes, tempo, instrument);
        let (project, runtime) = (session.project(), session.runtime());
        let plan = RenderPlan::new(Generation::FIRST, project, runtime, rate);
        let mut planned = Engine::new(rate);
        let mut reference = Engine::new(rate);
        let mut expected = vec![0.0f32; total * 2];
        reference.render_reference(Generation::FIRST, project, runtime, &mut expected);
        let mut actual = Vec::new();
        for frames in partition(total, &sizes) {
            let mut block = vec![0.0f32; frames * 2];
            planned.render(&plan, &mut block);
            actual.extend(block);
        }
        prop_assert_eq!(bits(&actual), bits(&expected));
    }

    /// (d) どんなコマンドの並びのあとでも (編集、起動と停止、Undo、テンポ、トラックの出入り)、ブロックごとに
    /// 作り直した計画を通した音は、`Project` を直接読む書き出しと 1 ビットも違わない。
    /// 計画は 1 つの `Planner` で続けて作る (変わっていないクリップの索引を使い回す経路を通る)。
    #[test]
    fn planned_audio_is_bit_identical_to_the_reference_across_any_commands(
        steps in prop::collection::vec((any_command(), 1usize..700), 1..40),
        rate in prop::sample::select(&RATES),
        scene in 1usize..=4,
    ) {
        let mut session = Session::demo();
        let _ = session.dispatch(&Command::SceneLaunch { scene: scene.into() });
        let mut planner = Planner::new(rate);
        let mut planned = Engine::new(rate);
        let mut reference = Engine::new(rate);
        for (command, frames) in steps {
            let _ = session.dispatch(&command);
            let (project, runtime) = (session.project(), session.runtime());
            let plan = planner.plan(Generation::FIRST, project, runtime);
            let mut actual = vec![0.0f32; frames * 2];
            let mut expected = vec![0.0f32; frames * 2];
            planned.render(&plan, &mut actual);
            reference.render_reference(Generation::FIRST, project, runtime, &mut expected);
            prop_assert_eq!(bits(&actual), bits(&expected), "{:?} のあと", command);
        }
    }

    /// (e) 中身が同じ計画に取り替えても (ノートが鳴っている最中でも)、取り替えなかったときと 1 ビットも違わない。
    /// 取り替える計画は、別々に作る (同じ確保を指さない)。受け渡しの口 (`exchange`) を通しても同じ。
    #[test]
    fn switching_to_an_equal_plan_mid_note_changes_nothing(
        scene in 1usize..=4,
        tempo in tempo(),
        rate in prop::sample::select(&RATES),
        total in 1usize..12_000,
        sizes in blocks(),
    ) {
        let mut session = Session::demo();
        session.dispatch(&Command::TempoSet { bpm: tempo }).expect("tempo");
        session.dispatch(&Command::SceneLaunch { scene: scene.into() }).expect("launch");
        // どのトラックにも、持ち越す状態のあるエフェクトをかける (フィルターとサンプルホールド)。
        // 計画を取り替えたときに状態を捨てていれば、音が変わる。
        for track in 1..=session.project().tracks.len() {
            for command in [
                Command::tune(track, ParamId::Filter, Filter::Lowpass),
                Command::tune(track, ParamId::CutoffHz, 900.0),
                Command::tune(track, ParamId::Resonance, 0.8),
                Command::tune(track, ParamId::CrushRateHz, 7_000.0),
            ] {
                session.dispatch(&command).expect("shape");
            }
        }
        let build = || RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), rate);

        let plan = build();
        let mut expected = vec![0.0f32; total * 2];
        Engine::new(rate).render(&plan, &mut expected);

        let mut engine = Engine::new(rate);
        let mut switched = Vec::new();
        let mut through_exchange = Engine::new(rate);
        let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
        let mut exchanged = Vec::new();
        for frames in partition(total, &sizes) {
            let mut block = vec![0.0f32; frames * 2];
            engine.render(&build(), &mut block);
            switched.extend(&block);

            sender.send(build());
            let latest = receiver.latest().expect("a plan");
            through_exchange.render(latest, &mut block);
            exchanged.extend(&block);
        }
        prop_assert_eq!(bits(&switched), bits(&expected));
        prop_assert_eq!(bits(&exchanged), bits(&expected));
    }

    /// (e) 中身の違う計画に取り替えると、新しい計画の値は、取り替えたコールバックの最初のフレームから効く (それより後ではない)。
    /// 受け渡しの口 (`exchange`) を通して、鳴っている計画・音量とテンポの違う計画・何も鳴らさない計画を行き来する。
    /// 古い計画を 1 ブロックでも使い続ければ、無音のはずのブロックに音が残り、`Project` を直接読む書き出しとも食い違う。
    #[test]
    fn a_different_plan_takes_effect_at_the_first_frame_after_the_switch(
        scene in 1usize..=4,
        rate in prop::sample::select(&RATES),
        steps in prop::collection::vec((0usize..3, 1usize..700), 2..24),
    ) {
        let silent = Session::demo();
        let mut playing = silent.clone();
        playing.dispatch(&Command::SceneLaunch { scene: scene.into() }).expect("launch");
        let mut changed = playing.clone();
        changed.dispatch(&Command::TempoSet { bpm: 141.0 }).expect("tempo");
        for track in 1..=changed.project().tracks.len() {
            changed
                .dispatch(&Command::tune(track, ParamId::GainDb, -9.0))
                .expect("gain");
        }
        let sessions = [&playing, &changed, &silent];

        let (mut sender, mut receiver) = exchange(Capacity::MIN);
        let mut engine = Engine::new(rate);
        let mut reference = Engine::new(rate);
        let mut previous = None;
        for (which, frames) in steps {
            let session = sessions[which];
            let (project, runtime) = (session.project(), session.runtime());
            // 制御側: 送る。音声スレッド: 次のコールバックで、届いた計画に切り替えて鳴らす。
            let sequence = sender.send(RenderPlan::new(Generation::FIRST, project, runtime, rate));
            let mut actual = vec![1.0f32; frames * 2];
            engine.render(receiver.latest().expect("a plan"), &mut actual);
            prop_assert_eq!(sender.acknowledged(), Some(sequence));

            let mut expected = vec![0.0f32; frames * 2];
            reference.render_reference(Generation::FIRST, project, runtime, &mut expected);
            prop_assert_eq!(
                bits(&actual), bits(&expected),
                "計画 {} (前は {:?}) に取り替えたブロック", which, previous
            );
            if which == 2 {
                // 何も鳴らさない計画は、取り替えた最初のフレームから無音 (エンジンの部品に頼らない期待値)。
                prop_assert!(actual.iter().all(|sample| sample.to_bits() == 0));
            }
            previous = Some(which);
        }
    }
}

/// (e) の前提: 上のテストが行き来する 3 つの計画は、同じ位置から鳴らすと、どれも違う音になる
/// (同じ音なら、古い計画を使い続けても見分けられない)。
#[test]
fn the_plans_the_switch_test_alternates_between_sound_different() {
    let silent = Session::demo();
    let mut playing = silent.clone();
    playing
        .dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let mut changed = playing.clone();
    changed
        .dispatch(&Command::tune(1, ParamId::GainDb, -9.0))
        .expect("gain");
    let first_block = |session: &Session| {
        let plan = RenderPlan::new(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            48_000,
        );
        let mut engine = Engine::new(48_000);
        // 最初の 1 フレームだけでは、どの音源も立ち上がりで 0 に近い。少し先の 64 フレームを見る。
        engine.locate(SampleFrame::new(4_000));
        let mut out = vec![0.0f32; 128];
        engine.render(&plan, &mut out);
        bits(&out)
    };
    let (a, b, c) = (
        first_block(&playing),
        first_block(&changed),
        first_block(&silent),
    );
    assert!(a != b && b != c && a != c);
    assert!(c.iter().all(|sample| *sample == 0));
}

/// レビューで見つかった例: 時計の起点 (テンポを付け替えたフレーム 1000) より前から始まる範囲。
/// 起点より前のフレームでは拍が進まないので、起点の拍をまたいでいる短いノートが消音するのも、
/// 次の短いノートが発音するのも、起点のフレーム (範囲の先頭の 990 ではない)。
#[test]
fn a_range_starting_before_the_clock_origin_places_short_notes_at_the_origin() {
    // 48 kHz・120 BPM は 1 フレーム 1/24000 拍。フレーム 1000 の境と 1001 の境を、0.6 フレームぶんのノートがまたぐ。
    let frame = 1.0 / 24_000.0;
    let notes = [(999.5 * frame, 0.6 * frame), (1000.5 * frame, 0.6 * frame)];
    let session = session(1.0, &notes, 121.0, Instrument::Saw);
    let clip = clip_of(&session);
    let mut timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(120.0));
    timeline.retempo(SampleFrame::new(1000), Bpm::clamped(121.0));
    assert_eq!(timeline.origin(), SampleFrame::new(1000));
    let plan = ClipPlan::new(clip, timeline.whole_ticks_per_frame());
    let mut buffer = EventBuffer::new();
    let mut list = EventList::new();

    let whole = range(990, 1100);
    let (sounding, events) = indexed(&timeline, &plan, &mut list, whole);
    let at = SampleFrame::new;
    assert_eq!(
        sounding
            .iter()
            .map(|note| (note.note, note.until))
            .collect::<Vec<_>>(),
        [(0, at(1000))]
    );
    assert_eq!(
        events
            .iter()
            .map(|(frame, _, kind, note)| (*frame, *kind, *note))
            .collect::<Vec<_>>(),
        [
            (at(1000), EventKind::Off, 0),
            (at(1000), EventKind::On { until: at(1001) }, 1),
            (at(1001), EventKind::Off, 1),
        ]
    );
    assert_eq!(
        (sounding, events),
        scanned(&timeline, clip, &mut buffer, whole)
    );

    // 起点の前で終わる範囲、起点で終わる範囲、起点をまたぐ短い範囲、起点から始まる範囲でも、全ノートをなめた結果と同じ。
    for (start, end) in [
        (990, 995),
        (990, 1000),
        (999, 1001),
        (999, 1000),
        (1000, 1001),
        (1000, 1100),
        (0, 2000),
    ] {
        let asked = range(start, end);
        assert_eq!(
            indexed(&timeline, &plan, &mut list, asked),
            scanned(&timeline, clip, &mut buffer, asked),
            "{asked:?}"
        );
    }
}

/// 上限の数のノートが `start` 拍めから `length` 拍鳴る、4 拍のクリップ。
fn crowded(notes: usize, start: f64, length: f64, clip_beats: f64, tempo: f64) -> Session {
    let notes: Vec<(f64, f64)> = (0..notes).map(|_| (start, length)).collect();
    session(clip_beats, &notes, tempo, Instrument::Saw)
}

/// (c) `all_notes_waiting` の形: 鳴らないノートがいくらあっても、無音のブロックで読むノートの数は変わらない
/// (二分探索の段数ぶんしか増えない)。
#[test]
fn waiting_notes_cost_a_binary_search_however_many_there_are() {
    let visited = |notes: usize| {
        let session = crowded(notes, 3.0, 1.0, 4.0, 174.0);
        let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(174.0));
        let plan = ClipPlan::new(clip_of(&session), timeline.whole_ticks_per_frame());
        let mut list = EventList::new();
        let mut most = 0;
        // 3 拍め (49,655 フレーム) より前の、無音の区間。
        for block in 0..300u64 {
            let filled = plan
                .fill_sounding(&timeline, range(block * 128, block * 128 + 128), &mut list)
                .expect("fits");
            assert_eq!(filled.len(), 128);
            assert_eq!((list.events(), list.sounding()), (&[][..], &[][..]));
            most = most.max(list.visited());
        }
        most
    };
    let (few, many) = (visited(16), visited(MAX_NOTES_PER_CLIP));
    assert!(few > 0, "二分探索は数える");
    assert!(
        many <= budget(MAX_NOTES_PER_CLIP, 1, 1, 0),
        "無音のブロックで {many} 個のノートを読みました"
    );
    assert!(
        many <= few + 4 * 8 + 8,
        "ノートを 256 倍にしたら、読む数が {few} から {many} に増えました (増えてよいのは二分探索の 8 段ぶん)"
    );
}

/// (c) `all_notes_unheard` の形: 1 フレームも鳴らないノートは、ループが何回まわっても読まない。
/// `all_notes_sounding` の形: 全部が鳴っているブロックの途中でも、読むのは鳴っている数と、探索の段数ぶんだけ。
#[test]
fn unheard_notes_are_never_read_and_sounding_notes_are_read_once() {
    // 999 BPM・1/480 拍 (48 kHz で約 6 フレーム) のループの頭で、全ノートが 1e-7 拍 (1 tick) だけ鳴る。
    let session = crowded(MAX_NOTES_PER_CLIP, 0.0, 1e-7, 1.0 / 480.0, 999.0);
    let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(999.0));
    let plan = ClipPlan::new(clip_of(&session), timeline.whole_ticks_per_frame());
    let mut list = EventList::new();
    for block in 0..200u64 {
        let asked = range(block * 128, block * 128 + 128);
        assert_eq!(plan.fill_sounding(&timeline, asked, &mut list), Some(asked));
        assert_eq!((list.events(), list.sounding()), (&[][..], &[][..]));
        // フレームの境ごとに、木を根から 1 本たどるだけ (ノートの数 4,096 にはよらない)。
        assert!(
            list.visited() <= 129 * 3,
            "1 音も鳴らないブロックで {} 個のノートを読みました",
            list.visited()
        );
    }

    let session = crowded(MAX_NOTES_PER_CLIP, 0.0, 4.0, 4.0, 174.0);
    let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(174.0));
    let plan = ClipPlan::new(clip_of(&session), timeline.whole_ticks_per_frame());
    // 途中から始める: 先頭で全部が鳴っていて、範囲の中にイベントはない。
    let asked = range(20_000, 20_128);
    assert_eq!(plan.fill_sounding(&timeline, asked, &mut list), Some(asked));
    assert_eq!(list.sounding().len(), MAX_NOTES_PER_CLIP);
    assert_eq!(list.events(), []);
    assert!(list.visited() <= budget(MAX_NOTES_PER_CLIP, 1, 1, MAX_NOTES_PER_CLIP));
    // 続きの走査は、鳴っているノートを読み直さない。
    assert_eq!(plan.fill_audible(&timeline, asked, &mut list), Some(asked));
    assert!(list.visited() <= budget(MAX_NOTES_PER_CLIP, 1, 1, 0));
}

/// 索引は、作ったときと分かれ方が違う時計では引かない (短いノートを長いものとして扱うと、鳴らないイベントが出る)。
#[test]
fn an_index_built_for_another_tempo_refuses_to_answer() {
    // 48 kHz・120 BPM では 1 フレーム 403 tick。500 tick のノートは長く、999 BPM (3,356 tick) では短い。
    let length = Beats::from_ticks(500).to_f64();
    let session = session(1.0, &[(0.25, length), (0.5, 0.25)], 120.0, Instrument::Saw);
    let rate = SampleRate::clamped(48_000);
    let slow = Timeline::new(rate, Bpm::clamped(120.0));
    let fast = Timeline::new(rate, Bpm::clamped(999.0));
    let plan = ClipPlan::new(clip_of(&session), slow.whole_ticks_per_frame());
    let mut list = EventList::new();
    assert!(plan
        .fill_sounding(&slow, range(0, 512), &mut list)
        .is_some());
    assert_eq!(plan.fill_sounding(&fast, range(0, 512), &mut list), None);
    assert_eq!((list.events(), list.sounding()), (&[][..], &[][..]));
    // 長いノートだけのクリップは、どのテンポでも同じ索引で引ける。
    let long_only = session_with_long_notes();
    let plan = ClipPlan::new(clip_of(&long_only), slow.whole_ticks_per_frame());
    assert!(plan.fits(fast.whole_ticks_per_frame()));
}

fn session_with_long_notes() -> Session {
    session(
        4.0,
        &[(0.0, 1.0), (1.0, 0.5), (3.5, 0.5)],
        120.0,
        Instrument::Saw,
    )
}

/// 続けて作る計画は、変わっていないクリップの索引を作り直さない (音量やテンポを動かすたびに全ノートを並べ直さない)。
/// ノートを変えたクリップと、テンポを変えて分かれ方が変わったクリップは、作り直す。
#[test]
fn the_planner_reuses_the_index_of_an_unchanged_clip() {
    let same_index = |a: &RenderPlan, b: &RenderPlan| {
        let (a, b) = (
            a.clips().next().expect("clip"),
            b.clips().next().expect("clip"),
        );
        std::ptr::eq(a, b)
    };
    let mut session = session_with_long_notes();
    let mut planner = Planner::new(48_000);
    let mut plan =
        |session: &Session| planner.plan(Generation::FIRST, session.project(), session.runtime());
    let first = plan(&session);
    session
        .dispatch(&Command::tune(1, ParamId::GainDb, -6.0))
        .expect("gain");
    let quieter = plan(&session);
    assert!(same_index(&first, &quieter));
    assert_ne!(first, quieter, "音量は計画に入っている");

    session
        .dispatch(&Command::TempoSet { bpm: 90.0 })
        .expect("tempo");
    let slower = plan(&session);
    assert!(
        same_index(&quieter, &slower),
        "長いノートだけなら、テンポを変えても同じ索引"
    );

    session
        .dispatch(&Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 60,
            start: 2.0,
            length: 0.25,
            velocity: 100,
        })
        .expect("note");
    let edited = plan(&session);
    assert!(!same_index(&slower, &edited));
    assert_eq!(edited.clips().next().expect("clip").note_count(), 4);

    // 使い回した計画と、いちから作った計画は、同じもの。
    assert_eq!(
        edited,
        RenderPlan::new(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            48_000
        )
    );
}

// 独立レビュー (#85): 索引を使い回すかどうかは、ノートの並び (同じ `Arc` か) とループの長さで決める。
// 長さの比較を消しても、どのテストも落ちなかった。クリップを延ばすだけなら、ノートの並びは同じ `Arc` のまま、
// ループだけが長くなる: 前の索引を使い回すと、4 拍で折り返したまま鳴る。
#[test]
fn a_clip_that_only_grew_longer_gets_a_new_index_and_its_next_pass_sounds_like_a_fresh_plan() {
    const RATE: u32 = 48_000;
    // 120 BPM。1 拍が 24000 フレーム。
    const BEAT: usize = 24_000;
    let mut session = session_with_long_notes();
    let mut planner = Planner::new(RATE);
    let mut plan =
        |session: &Session| planner.plan(Generation::FIRST, session.project(), session.runtime());
    let short = plan(&session);
    let notes = std::sync::Arc::clone(&clip_of(&session).notes);
    let (track, scene) = (1.into(), 1.into());
    session
        .dispatch(&Command::ClipSetLength {
            track,
            scene,
            beats: 8.0,
        })
        .expect("length");
    assert!(
        std::sync::Arc::ptr_eq(&notes, &clip_of(&session).notes),
        "延ばしただけなら、ノートの並びは同じ Arc のまま (このテストの前提)"
    );
    let grown = plan(&session);
    let fresh = RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        RATE,
    );
    let index = |plan: &RenderPlan| std::ptr::from_ref(plan.clips().next().expect("clip"));
    assert_ne!(
        index(&short),
        index(&grown),
        "長さの違う索引を使い回しています"
    );
    assert!(
        grown == fresh,
        "続けて作った計画が、いちから作った計画と違います"
    );

    // 3 拍めまで鳴らしてから取り替え、次の周回 (8 拍のループの残りと、その次の頭) まで鳴らす。
    let render = |next: &RenderPlan| {
        let mut engine = Engine::new(RATE);
        let mut out = vec![0.0f32; 3 * BEAT * 2];
        engine.render(&short, &mut out);
        let mut out = vec![0.0f32; 10 * BEAT * 2];
        engine.render(next, &mut out);
        bits(&out)
    };
    let heard = render(&grown);
    assert!(
        heard == render(&fresh),
        "延ばしたあとの音が、いちから作った計画の音と違います"
    );
    assert!(
        heard != render(&short),
        "4 拍のままの計画と同じ音です。比べる意味がありません"
    );
    // 5 拍めから 8 拍めは、8 拍のループでは何も鳴らない (ノートは 4 拍めまで)。4 拍のループなら、頭に戻って鳴る。
    let silent = &heard[(2 * BEAT + 12_000) * 2..5 * BEAT * 2];
    assert!(silent.iter().all(|sample| f32::from_bits(*sample) == 0.0));
}

// 索引は、どのクリップのものか (`ClipId`) を持つ。ノートの並びを分け合う 2 つのクリップ (複製) が同じ長さでも、
// 一方の索引をもう一方に使い回さない。
#[test]
fn clips_that_share_their_notes_do_not_share_an_index() {
    const RATE: u32 = 48_000;
    let mut session = session_with_long_notes();
    let scene = 1.into();
    let name = |name: &str| name.to_owned();
    for command in [
        Command::TrackAdd { name: name("Twin") },
        Command::ClipSet {
            track: 2.into(),
            scene,
            name: name("Copy"),
        },
        Command::SceneLaunch { scene },
    ] {
        session.dispatch(&command).expect("setup");
    }
    // 2 つめのクリップに、1 つめと同じノートの並び (同じ `Arc`) を持たせる。コマンドには、まだその操作がない。
    let mut project = session.project().clone();
    let shared = std::sync::Arc::clone(&clip_of(&session).notes);
    let twin = project.tracks[1].clips[0].as_mut().expect("clip");
    twin.notes = shared;
    let both = session.runtime().clone();
    session
        .dispatch(&Command::TrackStop { track: 1.into() })
        .expect("stop");
    let only_twin = session.runtime().clone();

    let mut planner = Planner::new(RATE);
    let _ = planner.plan(Generation::FIRST, &project, &both);
    let continued = planner.plan(Generation::FIRST, &project, &only_twin);
    let fresh = RenderPlan::new(Generation::FIRST, &project, &only_twin, RATE);
    assert!(
        continued == fresh,
        "複製のクリップに、元のクリップの索引 (別の ClipId) を使い回しています"
    );
}

/// 違うサンプルレートのために作った計画は、鳴らさない (高さも長さも違う音になる)。位置は進める。
#[test]
fn a_plan_for_another_sample_rate_is_silence() {
    let mut session = Session::demo();
    session
        .dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let plan = |rate| {
        RenderPlan::new(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            rate,
        )
    };
    let mut engine = Engine::new(48_000);
    let mut out = vec![1.0f32; 512];
    engine.render(&plan(44_100), &mut out);
    assert!(out.iter().all(|sample| *sample == 0.0));
    assert_eq!(engine.position(), SampleFrame::new(256));
    engine.render(&plan(48_000), &mut out);
    assert!(out.iter().any(|sample| *sample != 0.0));
}
