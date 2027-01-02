//! 索引からイベントを取り出す走査 (`aoto_engine::scheduler`) が守る性質。契約は、モジュール先頭のコメント。
//!
//! 期待値は、索引を使わない別の経路で求める: 全ノートをなめる `timeline::EventBuffer::fill_audible`
//! (契約は `tests/timeline.rs` が、エンジンの部品を使わない式と比べて検査している)。
//! エンジンの部品を 1 つも使わない期待値との比較は `tests/plan_oracle.rs`。
//!
//! 落ちたら、テストの期待値ではなく走査の側を直す: どのフレームで何が起きるか、フレームの中の順序、読むノートの数。

#![cfg(test)]

use aoto_core::{
    Beats, Bpm, Clip, Command, FrameRange, Instrument, ParamId, SampleFrame, SampleRate, Session,
    MAX_NOTES_PER_CLIP,
};
use aoto_engine::plan::ClipPlan;
use aoto_engine::scheduler::Sink;
use aoto_engine::timeline::{EventBuffer, EventKind, Playback, Timeline};
use proptest::prelude::*;

const RATES: [u32; 4] = [8_000, 44_100, 48_000, 96_000];

/// 1 トラックに 1 クリップを置いて鳴らす。`notes` は (位置, 長さ)。
fn session(length: f64, notes: &[(f64, f64)], tempo: f64) -> Session {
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
        Command::tune(1, ParamId::Instrument, Instrument::Saw),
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

/// 渡されたイベント 1 つ: フレーム、発音か、ノートの添字、発音の拍 (消音は 0)。
type Heard = (SampleFrame, bool, usize, u64);

/// 渡されたイベントを、渡された順に覚える。
#[derive(Default)]
struct Listener {
    heard: Vec<Heard>,
}

impl Sink for Listener {
    fn burst(&self) -> usize {
        usize::MAX
    }

    fn skips_short(&self) -> bool {
        false
    }

    fn note_offs(&mut self, _: SampleFrame, _: u64, _: aoto_engine::scheduler::Offs) {
        panic!("まとめずに受け取る受け手です (burst が usize::MAX)");
    }

    fn note_ons_skipped(&mut self, _: SampleFrame, _: usize) {
        panic!("まとめずに受け取る受け手です (burst が usize::MAX)");
    }

    fn note_off(&mut self, frame: SampleFrame, note: usize, _: u64) {
        self.heard.push((frame, false, note, 0));
    }

    fn note_on(&mut self, frame: SampleFrame, note: usize, tick: u64) {
        self.heard.push((frame, true, note, tick));
    }
}

/// 走査 1 回で読んでよいノートの数 (`scheduler.rs` の先頭の「仕事の量」)。
fn budget(notes: usize, loops: u64, stabs: u64, found: usize) -> u64 {
    let log = u64::from(notes.max(1).ilog2());
    found as u64 + loops * 2 + loops * 4 * (log + 1) + stabs * (log + 3)
}

/// `asked` を索引で走査する。読んだノートの数が上限の中にあることも確かめる。
fn scheduled(timeline: &Timeline, plan: &ClipPlan, asked: FrameRange) -> Vec<Heard> {
    let mut listener = Listener::default();
    let mut visited = 0;
    assert!(
        plan.schedule(timeline, asked, &mut visited, &mut listener),
        "作ったときと同じテンポの時計"
    );
    let ticks = timeline.beats_at(asked.end()).ticks() - timeline.beats_at(asked.start()).ticks();
    let loops = ticks / plan.loop_length().ticks() + 2;
    let allowed = budget(
        plan.note_count(),
        loops,
        asked.len() * 2,
        listener.heard.len(),
    );
    assert!(
        visited <= allowed,
        "{} 個のノートのうち {visited} 個を読みました (上限 {allowed}。イベント {} 個、ループ {loops} 回、{} フレーム)",
        plan.note_count(),
        listener.heard.len(),
        asked.len(),
    );
    listener.heard
}

/// `whole` の音になるイベントを、全ノートをなめる走査で。(フレーム, 発音か, ノート, 発音の拍) の小さい順。
fn scanned(timeline: &Timeline, clip: &Clip, whole: FrameRange) -> Vec<Heard> {
    let playback = Playback::looping(clip);
    let mut buffer = EventBuffer::new();
    let mut events = Vec::new();
    let mut at = whole.start();
    while at < whole.end() {
        let rest = FrameRange::new(at, whole.end()).expect("range");
        at = buffer.fill_audible(timeline, &playback, rest).end();
        events.extend(buffer.events().iter().map(|event| match event.kind {
            EventKind::On { .. } => (event.frame, true, event.note, event.beats.ticks()),
            EventKind::Off => (event.frame, false, event.note, 0),
        }));
    }
    events.sort_unstable();
    events
}

fn sorted(mut heard: Vec<Heard>) -> Vec<Heard> {
    heard.sort_unstable();
    heard
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 走査が渡すのは、全ノートをなめて見つかる「音になるイベント」と同じもの (同じフレームに、同じノートの、同じ発音と消音)。
    /// フレームの順に渡し、同じフレームの順序は、ブロックの切り方によらない (切って走査した列をつなぐと、まとめて走査した列になる)。
    /// テンポを途中で付け替えた時計 (起点に tick の端数がある) でも、どこから始めても (起点より前からでも)、どう切っても。
    /// 読むノートの数は、鳴らないノートの数に比例しない。
    #[test]
    fn the_schedule_is_the_audible_events_in_frame_order_however_the_range_is_cut(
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
        let session = session(length, &notes, tempo);
        let clip = clip_of(&session);
        let mut timeline = Timeline::new(
            SampleRate::new(rate).expect("rate"),
            Bpm::new(before).expect("tempo"),
        );
        timeline.retempo(SampleFrame::new(retempo_at), Bpm::new(tempo).expect("tempo"));
        let plan = ClipPlan::new(clip, timeline.whole_ticks_per_frame());
        prop_assert!(plan.fits(timeline.whole_ticks_per_frame()));
        let first = (retempo_at + start).saturating_sub(lead);
        let total: u64 = sizes.iter().map(|frames| *frames as u64).sum();
        let whole = range(first, first + total);

        let together = scheduled(&timeline, &plan, whole);
        prop_assert!(
            together.windows(2).all(|pair| pair[0].0 <= pair[1].0),
            "フレームの順に渡す"
        );
        prop_assert!(together.iter().all(|event| whole.contains(event.0)));
        prop_assert_eq!(sorted(together.clone()), scanned(&timeline, clip, whole));

        let mut pieces = Vec::new();
        let mut at = first;
        for frames in sizes {
            pieces.extend(scheduled(&timeline, &plan, range(at, at + frames as u64)));
            at += frames as u64;
        }
        prop_assert_eq!(pieces, together, "切って走査した列");
    }

    /// 途中でテンポの変わる曲の索引は、いちばん速いところで分けてある。それより遅い時計で引いても、渡すのは、全ノートをなめて見つかるものと
    /// 同じで、切り方にもよらない: 短いノートが、いくつの境をまたいでも。
    #[test]
    fn an_index_split_at_a_faster_tempo_answers_the_same(
        (length, notes) in clip(),
        tempo in tempo(),
        faster in prop_oneof![1u64..4, 1u64..60],
        more in 0u64..3,
        start in prop_oneof![0u64..300_000, 0u64..40],
        sizes in prop_oneof![blocks(), prop::collection::vec(1usize..=12, 1..12)],
    ) {
        let session = session(length, &notes, tempo);
        let clip = clip_of(&session);
        let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::new(tempo).expect("tempo"));
        let plan = ClipPlan::new(clip, timeline.whole_ticks_per_frame() * faster + more);
        let scan = |from, to| {
            let mut listener = Listener::default();
            assert!(plan.schedule(&timeline, range(from, to), &mut 0, &mut listener));
            listener.heard
        };
        let end = start + sizes.iter().map(|frames| *frames as u64).sum::<u64>();
        let together = scan(start, end);
        prop_assert!(together.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        prop_assert_eq!(sorted(together.clone()), scanned(&timeline, clip, range(start, end)));
        let mut pieces = Vec::new();
        let mut at = start;
        for frames in sizes {
            pieces.extend(scan(at, at + frames as u64));
            at += frames as u64;
        }
        prop_assert_eq!(pieces, together);
    }
}

/// レビューで見つかった例: 時計の起点 (テンポを付け替えたフレーム 1000) より前から始まる範囲。
/// 起点より前のフレームでは拍が進まないので、起点の拍をまたいでいる短いノートが消音するのも、
/// 次の短いノートが発音するのも、起点のフレーム (範囲の先頭の 990 ではない)。
#[test]
fn a_range_starting_before_the_clock_origin_places_short_notes_at_the_origin() {
    // 48 kHz・120 BPM は 1 フレーム 1/24000 拍。フレーム 1000 の境と 1001 の境を、0.6 フレームぶんのノートがまたぐ。
    let frame = 1.0 / 24_000.0;
    let notes = [(999.5 * frame, 0.6 * frame), (1000.5 * frame, 0.6 * frame)];
    let session = session(1.0, &notes, 121.0);
    let clip = clip_of(&session);
    let mut timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(120.0));
    timeline.retempo(SampleFrame::new(1000), Bpm::clamped(121.0));
    assert_eq!(timeline.origin(), SampleFrame::new(1000));
    let plan = ClipPlan::new(clip, timeline.whole_ticks_per_frame());

    let at = SampleFrame::new;
    let events: Vec<_> = scheduled(&timeline, &plan, range(990, 1100))
        .into_iter()
        .map(|(frame, on, note, _)| (frame, on, note))
        .collect();
    assert_eq!(
        events,
        [
            (at(1000), false, 0),
            (at(1000), true, 1),
            (at(1001), false, 1)
        ]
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
            sorted(scheduled(&timeline, &plan, asked)),
            scanned(&timeline, clip, asked),
            "{asked:?}"
        );
    }
}

/// 同じフレームの中の順序: ループの前の回の消音が、次の回の発音より先。同じ回の中は、消音が先で、
/// 長いノートは tick の順 (同じならノートの並び順)。
#[test]
fn within_a_frame_note_offs_come_before_note_ons_and_long_notes_follow_tick_order() {
    // 48 kHz・120 BPM (1 フレーム 403.2 tick)。1 拍のループ。
    // ノート 0 と 1 はループいっぱい (終わりの消音が、次の回の頭の発音と同じフレームに来る)。
    // ノート 2 は、フレーム 100 の中で、ノート 3 の消音より前の tick で発音する (それでも、消音が先)。
    let frame = 1.0 / 24_000.0;
    let notes = [
        (0.0, 1.0),
        (0.0, 1.0),
        (100.3 * frame, 0.25),
        (50.0 * frame, 50.9 * frame),
    ];
    // 長いノートだけのクリップ (イベントのあるフレームだけを見る走査) でも、短いノートが 1 つ混ざったクリップ
    // (フレームを 1 つずつ進む走査) でも、同じ順。足すノートは、フレームの境をまたがないので鳴らない。
    let mut with_short = notes.to_vec();
    with_short.push((12_000.1 * frame, 0.2 * frame));
    for notes in [&notes[..], &with_short[..]] {
        let session = session(1.0, notes, 120.0);
        let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(120.0));
        let plan = ClipPlan::new(clip_of(&session), timeline.whole_ticks_per_frame());
        let at = SampleFrame::new;
        let events = |asked| -> Vec<_> {
            scheduled(&timeline, &plan, asked)
                .into_iter()
                .map(|(frame, on, note, _)| (frame, on, note))
                .collect()
        };
        assert_eq!(
            events(range(100, 101)),
            [(at(100), false, 3), (at(100), true, 2)]
        );
        assert_eq!(
            events(range(24_000, 24_001)),
            [
                (at(24_000), false, 0),
                (at(24_000), false, 1),
                (at(24_000), true, 0),
                (at(24_000), true, 1),
            ]
        );
        assert_eq!(events(range(11_990, 12_010)), []);
    }
}

/// 上限の数のノートが `start` 拍めから `length` 拍鳴るクリップ。
fn crowded(notes: usize, start: f64, length: f64, clip_beats: f64, tempo: f64) -> Session {
    let notes: Vec<(f64, f64)> = (0..notes).map(|_| (start, length)).collect();
    session(clip_beats, &notes, tempo)
}

/// `all_notes_waiting` の形: 鳴らないノートがいくらあっても、無音のブロックで読むノートの数は変わらない
/// (二分探索の段数ぶんしか増えない)。
#[test]
fn waiting_notes_cost_a_binary_search_however_many_there_are() {
    let visited = |notes: usize| {
        let session = crowded(notes, 3.0, 1.0, 4.0, 174.0);
        let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(174.0));
        let plan = ClipPlan::new(clip_of(&session), timeline.whole_ticks_per_frame());
        let mut most = 0;
        // 3 拍め (49,655 フレーム) より前の、無音の区間。
        for block in 0..300u64 {
            let mut listener = Listener::default();
            let mut visited = 0;
            let asked = range(block * 128, block * 128 + 128);
            assert!(plan.schedule(&timeline, asked, &mut visited, &mut listener));
            assert_eq!(listener.heard, []);
            most = most.max(visited);
        }
        most
    };
    let (few, many) = (visited(16), visited(MAX_NOTES_PER_CLIP));
    assert!(few > 0, "二分探索は数える");
    assert!(
        many <= budget(MAX_NOTES_PER_CLIP, 1, 0, 0),
        "無音のブロックで {many} 個のノートを読みました"
    );
    assert!(
        many <= few + 4 * 8 + 8,
        "ノートを 256 倍にしたら、読む数が {few} から {many} に増えました (増えてよいのは二分探索の 8 段ぶん)"
    );
}

/// `all_notes_unheard` の形: 1 フレームも鳴らないノートは、ループが何回まわっても読まない。
/// `all_notes_sounding` の形: 全部が鳴っているブロックの途中では、探索の段数ぶんしか読まない。
#[test]
fn unheard_notes_are_never_read_and_sounding_notes_are_not_read_again() {
    // 999 BPM・1/480 拍 (48 kHz で約 6 フレーム) のループの頭で、全ノートが 1e-7 拍 (1 tick) だけ鳴る。
    let session = crowded(MAX_NOTES_PER_CLIP, 0.0, 1e-7, 1.0 / 480.0, 999.0);
    let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(999.0));
    let plan = ClipPlan::new(clip_of(&session), timeline.whole_ticks_per_frame());
    for block in 0..200u64 {
        let mut listener = Listener::default();
        let mut visited = 0;
        let asked = range(block * 128, block * 128 + 128);
        assert!(plan.schedule(&timeline, asked, &mut visited, &mut listener));
        assert_eq!(listener.heard, []);
        // フレームの境ごとに、木を根から 1 本たどる (発音と消音のために 2 度)。ノートの数 4,096 にはよらない。
        assert!(
            visited <= 2 * 129 * 3,
            "1 音も鳴らないブロックで {visited} 個のノートを読みました"
        );
    }

    let session = crowded(MAX_NOTES_PER_CLIP, 0.0, 4.0, 4.0, 174.0);
    let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(174.0));
    let plan = ClipPlan::new(clip_of(&session), timeline.whole_ticks_per_frame());
    // 最初のブロックは、全部の発音を渡す。
    assert_eq!(
        scheduled(&timeline, &plan, range(0, 128)).len(),
        MAX_NOTES_PER_CLIP
    );
    // 途中のブロック: 全部が鳴っていて、範囲の中にイベントはない。
    let mut listener = Listener::default();
    let mut visited = 0;
    assert!(plan.schedule(
        &timeline,
        range(20_000, 20_128),
        &mut visited,
        &mut listener
    ));
    assert_eq!(listener.heard, []);
    assert!(visited <= budget(MAX_NOTES_PER_CLIP, 1, 0, 0));
}

/// 32 個ずつまとめて受け取り、受け取った数だけを覚える。
#[derive(Default)]
struct Bundled(usize);

impl Sink for Bundled {
    fn burst(&self) -> usize {
        32
    }

    fn skips_short(&self) -> bool {
        true
    }

    fn note_offs(&mut self, _: SampleFrame, _: u64, _: aoto_engine::scheduler::Offs) {
        self.0 += 1;
    }

    fn note_ons_skipped(&mut self, _: SampleFrame, _: usize) {
        self.0 += 1;
    }

    fn note_off(&mut self, _: SampleFrame, _: usize, _: u64) {
        self.0 += 1;
    }

    fn note_on(&mut self, _: SampleFrame, _: usize, _: u64) {
        self.0 += 1;
    }
}

/// 遅いところで、上限の数の短いノートが、何十ものフレームをまたいで重なっていても、フレームごとに読み直さない。
#[test]
fn a_crowd_of_short_notes_is_read_once_however_many_frames_it_crosses() {
    // 20 BPM の 1 フレームは 67 tick、999 BPM なら 3,356 tick。3,000 tick のノートは、45 フレームにまたがる。
    let length = Beats::from_ticks(3_000).to_f64();
    let session = crowded(MAX_NOTES_PER_CLIP, 0.25, length, 4.0, 20.0);
    let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(20.0));
    let plan = ClipPlan::new(clip_of(&session), 3_358);
    // 0.25 拍は 36,000 フレーム。
    let (mut visited, mut sink) = (0, Bundled::default());
    let asked = range(35_990, 35_990 + 128);
    assert!(plan.schedule(&timeline, asked, &mut visited, &mut sink));
    assert!(sink.0 > 64, "発音と消音がある: {}", sink.0);
    let most = 2 * MAX_NOTES_PER_CLIP as u64 + 47 * 33 + budget(MAX_NOTES_PER_CLIP, 2, 256, 200);
    assert!(visited <= most, "{visited} > {most}");
}

/// 索引は、長いノートが境をまたがないかもしれない時計では引かない (短いノートを長いものとして扱うと、鳴らないイベントが出る)。
#[test]
fn an_index_built_for_another_tempo_refuses_to_answer() {
    // 48 kHz・120 BPM では 1 フレーム 403 tick。500 tick のノートは長く、999 BPM (3,356 tick) では短い。
    let length = Beats::from_ticks(500).to_f64();
    let session = session(1.0, &[(0.25, length), (0.5, 0.25)], 120.0);
    let rate = SampleRate::clamped(48_000);
    let slow = Timeline::new(rate, Bpm::clamped(120.0));
    let fast = Timeline::new(rate, Bpm::clamped(999.0));
    let plan = ClipPlan::new(clip_of(&session), slow.whole_ticks_per_frame());
    let mut listener = Listener::default();
    let mut visited = 0;
    assert!(plan.schedule(&slow, range(0, 512), &mut visited, &mut listener));
    assert!(!plan.schedule(&fast, range(0, 24_000), &mut visited, &mut listener));
    assert_eq!(listener.heard, [], "断った走査は、何も渡さない");
    // 長いノートだけのクリップは、どのテンポでも同じ索引で引ける。
    let long_only = self::session(4.0, &[(0.0, 1.0), (1.0, 0.5), (3.5, 0.5)], 120.0);
    let plan = ClipPlan::new(clip_of(&long_only), slow.whole_ticks_per_frame());
    assert!(plan.fits(fast.whole_ticks_per_frame()));
}

/// ノートは ID で引ける (鳴っている発音が、計画を取り替えたあとで自分のノートを探すのに使う)。
#[test]
fn notes_are_found_by_id() {
    let session = session(4.0, &[(0.0, 1.0), (1.0, 0.5), (3.5, 0.5)], 120.0);
    let clip = clip_of(&session);
    let plan = ClipPlan::new(clip, 403);
    assert_eq!(plan.id(), clip.id);
    for (index, note) in clip.notes().iter().enumerate() {
        assert_eq!(plan.find(note.id), Some(index));
        let planned = plan.note(index).expect("note");
        assert_eq!((planned.id, planned.pitch), (note.id, note.pitch));
    }
    let other = self::session(1.0, &[(0.0, 1.0); 9], 120.0);
    let stranger = clip_of(&other).notes()[8].id;
    assert_eq!(plan.find(stranger), None);
}

/// 拍の新しいものを残す受け取り手。渡された発音 (拍と添字) と、飛ばされた数を覚える。
#[derive(Default)]
struct Newest {
    ons: Vec<(u64, usize)>,
    skipped: usize,
}

impl Sink for Newest {
    fn burst(&self) -> usize {
        32
    }

    fn skips_short(&self) -> bool {
        false
    }

    fn note_offs(&mut self, _: SampleFrame, _: u64, _: aoto_engine::scheduler::Offs) {}

    fn note_ons_skipped(&mut self, _: SampleFrame, count: usize) {
        self.skipped += count;
    }

    fn note_off(&mut self, _: SampleFrame, _: usize, _: u64) {}

    fn note_on(&mut self, _: SampleFrame, note: usize, tick: u64) {
        self.ons.push((tick, note));
    }
}

/// 集まった短いノートのうち、拍の新しい 32 個は必ず渡り、どれも 2 度は渡らず、残りは数に入る。鳴らない、もっと新しいノートが
/// 混ざっていても、読むのは集まりの数まで。
#[test]
fn a_track_that_keeps_the_newest_gets_them_from_a_crowd() {
    // 120 BPM・48 kHz の 1 フレームは 403 tick と少し。
    let timeline = Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(120.0));
    let beats = |ticks: u64| Beats::from_ticks(ticks).to_f64();
    for (heard, unheard, apart) in [
        (33, 0, 1),
        (65, 0, 3),
        (200, 0, 0),
        (200, 0, 1),
        (200, 100, 1),
        (MAX_NOTES_PER_CLIP as u64, 0, 0),
        (100, MAX_NOTES_PER_CLIP - 100, 1),
    ] {
        // はじめは、次の境 (403 tick と少し) をまたぐもの。あとは、そのフレームの中で終わる、もっと新しいもの。
        let long = (0..heard).map(|own| (beats(10 + own * apart), beats(400)));
        let short = (0..unheard as u64).map(|_| (beats(300), beats(50)));
        let notes: Vec<(f64, f64)> = long.chain(short).collect();
        let session = session(1.0, &notes, 120.0);
        let plan = ClipPlan::new(clip_of(&session), timeline.whole_ticks_per_frame());
        let mut all: Vec<_> = scheduled(&timeline, &plan, range(0, 1))
            .into_iter()
            .map(|(_, _, note, tick)| (tick, note))
            .collect();
        assert_eq!(all.len() as u64, heard);
        all.sort_unstable();
        let (mut visited, mut sink) = (0, Newest::default());
        assert!(plan.schedule(&timeline, range(0, 1), &mut visited, &mut sink));
        let given = sink.ons.len();
        sink.ons.sort_unstable();
        sink.ons.dedup();
        assert_eq!(sink.ons.len(), given, "2 度は渡さない");
        assert!(given <= 64, "{given}");
        assert_eq!((given + sink.skipped) as u64, heard);
        for own in all.iter().rev().take(32) {
            assert!(sink.ons.contains(own), "{heard}, {unheard}: {own:?}");
        }
        let most = unheard as u64 + budget(notes.len(), 1, 1, 200);
        assert!(visited <= most, "{heard}, {unheard}: {visited} > {most}");
    }
}
