//! トランスポート (`aoto_engine::transport`) の契約: 位置、ループの折り返し、頭出し、鳴らし直し、メトロノーム、カウントイン。
//!
//! 期待値の作り方は 2 つ。
//!
//! - **位置**: 1 フレームずつ進める単純な実装 ([`Model`]) と比べる。時計 (`Timeline`) だけを分け合い、「次に何かが起きる
//!   フレームまで一気に進む」計算 (`Transport::run`) は使わない。
//! - **音**: 同じ依頼を、別の切り方・別の届け方で鳴らしたものと比べる (1 ビットも違わないこと)。

#![cfg(test)]

use aoto_core::{
    BeatPosition, BeatRange, Beats, Bpm, Command, Filter, FollowDeed, FollowUnit, Generation,
    LaunchQuantize, MixParam, ParamId, SampleFrame, SampleRate, Session, SongPosition,
    TimeSignature, TICKS_PER_BEAT,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::song_time::SongTime;
use aoto_engine::timeline::Timeline;
use aoto_engine::transport::{
    Transport, TransportPlan, Turn, CLICK_ACCENT_HZ, CLICK_BEAT_HZ, CLICK_SECONDS,
};
use aoto_engine::{render_blocks, Engine, Export};
use proptest::prelude::*;

const SR: u32 = 48_000;
/// 120 BPM、48 kHz での 1 拍。
const BEAT: usize = 24_000;

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ここで使う値は、小さな正の数だけ"
)]
fn whole(x: f64) -> usize {
    x as usize
}

fn beats(value: f64) -> Beats {
    Beats::from_f64(value).expect("beats")
}

fn at(beats: f64) -> SongPosition {
    SongPosition::from(beats)
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error:?}"));
    }
}

/// トラック 1 つ、4 拍のクリップ 1 つ。ノートは `notes` (開始の拍、長さ、高さ)。クリップは起動していない。
fn song(notes: &[(f64, f64, u8)]) -> Session {
    let mut session = Session::default();
    run(
        &mut session,
        &[
            Command::TrackAdd {
                name: "A".to_owned(),
            },
            Command::SceneAdd {
                name: "1".to_owned(),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: "clip".to_owned(),
            },
        ],
    );
    for (start, length, pitch) in notes {
        run(
            &mut session,
            &[Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch: *pitch,
                start: *start,
                length: *length,
                velocity: 110,
            }],
        );
    }
    session
}

fn launch() -> Command {
    Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    }
}

fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR)
}

/// 台本: `(フレーム, そのフレームで届く計画)` の並び (フレームの小さい順)。同じフレームの計画は、順に届く。
type Script = Vec<(usize, RenderPlan)>;

/// 台本を `frames` フレームぶん鳴らす。計画が届くフレームのほかに、`block` フレームごとにも切る。
fn play(script: &Script, frames: usize, block: usize) -> Vec<f32> {
    let mut engine = Engine::new(SR);
    play_on(&mut engine, script, frames, block)
}

fn play_on(engine: &mut Engine, script: &Script, frames: usize, block: usize) -> Vec<f32> {
    // 1 つの計画の置き場を受け取れるのは、1 つのエンジンだけ。同じ台本を何度も鳴らせるように、写しを渡す。
    let script = script.clone();
    let mut out = vec![0.0f32; frames * 2];
    let mut done = 0;
    let mut pending = script.iter().peekable();
    let mut current: Option<&RenderPlan> = None;
    while done < frames || pending.peek().is_some() {
        while let Some((_, plan)) = pending.next_if(|(frame, _)| *frame <= done) {
            // 同じフレームに続けて届く計画は、長さ 0 のブロックで受け取らせる (1 つずつ届いたのと同じ)。
            if let Some(earlier) = current.replace(plan) {
                engine.render(earlier, &mut []);
            }
        }
        let until = pending
            .peek()
            .map_or(frames, |(frame, _)| (*frame).min(frames));
        let end = until.min(done + block).max(done);
        let Some(plan) = current else {
            done = end;
            continue;
        };
        engine.render(plan, &mut out[done * 2..end * 2]);
        if end == done {
            break;
        }
        done = end;
    }
    out
}

/// 音が鳴り始めるフレーム (無音のあとの、0 でない最初のフレーム) の並び。`gap` フレーム以上の無音で区切る。
fn onsets(out: &[f32], gap: usize) -> Vec<usize> {
    let mut found = Vec::new();
    let mut quiet = gap;
    for (frame, pair) in out.chunks(2).enumerate() {
        if pair.iter().any(|x| *x != 0.0) {
            if quiet >= gap {
                found.push(frame);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    found
}

// ---------------------------------------------------------------------------------------------
// 位置: 1 フレームずつ進める実装と比べる。
// ---------------------------------------------------------------------------------------------

/// カウントインを半拍の刻みで試せるよう、1 小節が半拍の拍子で数える。
const HALF_BEAT: u64 = TICKS_PER_BEAT / 2;

fn halves(bpm: Bpm) -> SongTime {
    SongTime::constant(bpm, TimeSignature::new(1, 8).expect("1/8"))
}

/// 1 フレームずつ進める、トランスポートの単純な実装。
struct Model {
    /// 動いていれば時計、止まっていれば位置。
    clock: Result<Timeline, BeatPosition>,
    count_in: Option<Timeline>,
    /// 最後に受け取った計画の (再生中か, 頭出し, 停止) の世代。はじめは、止まっている文書。
    applied: (bool, u64, u64),
}

impl Model {
    fn new() -> Self {
        Self {
            clock: Err(BeatPosition::START),
            count_in: None,
            applied: (false, 0, 0),
        }
    }

    fn position(&self, frame: SampleFrame) -> BeatPosition {
        match &self.clock {
            Ok(clock) => clock.position_at(frame),
            Err(position) => *position,
        }
    }

    /// 計画を、フレーム `frame` で受け取る。
    fn adopt(&mut self, plan: &TransportPlan, rate: SampleRate, bpm: Bpm, frame: SampleFrame) {
        let before = std::mem::replace(&mut self.applied, (plan.playing, plan.seeks, plan.stops));
        let sought = plan.seeks != before.1;
        let anchored = |position| Timeline::anchored(rate, bpm, frame, position);
        // 停止 → 頭出し → 開始。
        let mut position = self.position(frame);
        if sought {
            position = BeatPosition::new(plan.origin, 0);
        }
        if !plan.playing {
            self.clock = Err(position);
            self.count_in = None;
            return;
        }
        if !before.0 || plan.stops != before.2 {
            // 新しい再生: 止めてから始める。
            self.clock = Err(position);
            self.count_in = None;
            if plan.counted_in && plan.count_in > 0 {
                self.count_in = Some(anchored(BeatPosition::START));
                return;
            }
        }
        if let Some(count_in) = &mut self.count_in {
            count_in.retempo(frame, bpm);
            self.clock = Err(position);
            return;
        }
        self.clock = Ok(match &self.clock {
            Ok(clock) if !sought => {
                let mut clock = clock.clone();
                clock.retempo(frame, bpm);
                clock
            }
            _ => anchored(position),
        });
    }

    /// フレーム `frame` を書く前に、そこで起きることを済ませる。
    fn step(&mut self, plan: &TransportPlan, frame: SampleFrame) {
        let next = frame.saturating_add(1);
        let holds = |clock: &Timeline, beat: Beats| {
            clock.beats_at(frame) <= beat && beat < clock.beats_at(next)
        };
        if let Some(count_in) = &self.count_in {
            let whole = Beats::from_ticks(HALF_BEAT * u64::from(plan.count_in));
            if whole >= count_in.beats_at(next) {
                return;
            }
            let (rate, bpm) = (count_in.sample_rate(), count_in.bpm());
            let position = self.position(frame);
            self.count_in = None;
            self.clock = Ok(Timeline::anchored(rate, bpm, frame, position));
        }
        let (Ok(clock), Some(range)) = (&self.clock, plan.loop_range) else {
            return;
        };
        if holds(clock, range.end()) {
            let mut clock = clock.clone();
            clock.wrap(frame, range.end(), range.start());
            self.clock = Ok(clock);
        }
    }
}

/// 計画の変わり方 1 つ。
#[derive(Debug, Clone)]
enum Step {
    Start {
        count_in: bool,
    },
    Stop,
    Seek(u64),
    Loop(Option<(u64, u64)>),
    Tempo(f64),
    /// カウントインの長さ (1/8 拍子の小節: 半拍) を変える。
    CountIn(u8),
}

fn step() -> impl Strategy<Value = Step> {
    // 位置は 1/8 拍の刻み (ループは 1/4 拍以上)。
    let eighth = TICKS_PER_BEAT / 8;
    prop_oneof![
        3 => any::<bool>().prop_map(|count_in| Step::Start { count_in }),
        2 => Just(Step::Stop),
        2 => (0u64..40).prop_map(move |n| Step::Seek(n * eighth)),
        3 => prop::option::of((0u64..24, 2u64..24))
            .prop_map(move |range| Step::Loop(range.map(|(a, n)| (a * eighth, (a + n) * eighth)))),
        2 => prop_oneof![Just(60.0), Just(97.3), Just(120.0), Just(174.0), Just(300.0)]
            .prop_map(Step::Tempo),
        1 => (0u8..5).prop_map(Step::CountIn),
    ]
}

/// `step` を、計画と「制御側の状態」に当てる (`aoto_core::TransportState` と同じ世代の進め方)。
fn apply(plan: &mut TransportPlan, bpm: &mut f64, step: &Step) {
    match step {
        Step::Start { count_in } => {
            if !plan.playing {
                plan.counted_in = *count_in;
            }
            plan.playing = true;
            plan.starts += 1;
        }
        Step::Stop => {
            if plan.playing {
                plan.playing = false;
                plan.counted_in = false;
                plan.stops += 1;
            } else {
                plan.origin = Beats::ZERO;
                plan.seeks += 1;
            }
        }
        Step::Seek(ticks) => {
            plan.origin = Beats::from_ticks(*ticks);
            plan.seeks += 1;
        }
        Step::Loop(range) => {
            plan.loop_range = range.and_then(|(start, end)| {
                BeatRange::new(Beats::from_ticks(start), Beats::from_ticks(end)).ok()
            });
        }
        Step::Tempo(next) => *bpm = *next,
        Step::CountIn(bars) => plan.count_in = *bars,
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// どのフレームでも、位置・動いているか・数えているかが、1 フレームずつ進める実装と同じ。ブロックの切り方によらない。
    #[test]
    fn the_position_is_what_a_frame_at_a_time_transport_would_reach(
        steps in prop::collection::vec((0usize..6000, step()), 0..14),
        blocks in prop::collection::vec(1u64..900, 1..40),
        count_in_beats in 0u8..3,
        low_rate in any::<bool>(),
    ) {
        const FRAMES: u64 = 30_000;
        // 低いレートでは、短い時間で何度も折り返す。
        let rate = SampleRate::new(if low_rate { 8_000 } else { 48_000 }).expect("rate");
        let mut steps = steps;
        steps.sort_by_key(|(frame, _)| *frame);
        let mut plan = TransportPlan {
            playing: false,
            count_in: count_in_beats * 2,
            ..TransportPlan::PLAYING
        };
        let mut bpm = 120.0;

        let mut transport = Transport::new();
        let mut model = Model::new();
        let tempo = |bpm: f64| Bpm::new(bpm).expect("bpm");
        transport.adopt(&plan, rate, &halves(tempo(bpm)), SampleFrame::ZERO);
        model.adopt(&plan, rate, tempo(bpm), SampleFrame::ZERO);

        let mut pending = steps.iter().peekable();
        let mut blocks = blocks.iter().cycle();
        let mut frame = 0u64;
        let mut block_end = 0u64;
        // エンジンと同じ進め方: ブロックの頭で計画を受け取り、起きることを済ませ、何も起きないフレーム数だけ進む。
        let mut checked = 0u64;
        while frame < FRAMES {
            if frame == block_end {
                block_end = frame + blocks.next().copied().unwrap_or(1);
                while let Some((_, step)) = pending.next_if(|(at, _)| (*at as u64) <= frame) {
                    apply(&mut plan, &mut bpm, step);
                    transport.adopt(&plan, rate, &halves(tempo(bpm)), SampleFrame::new(frame));
                    model.adopt(&plan, rate, tempo(bpm), SampleFrame::new(frame));
                }
            }
            for _ in 0..2 {
                if transport.due(&plan, &halves(tempo(bpm)), SampleFrame::new(frame)).is_none() {
                    break;
                }
            }
            let run = transport.run(&plan, &halves(tempo(bpm)), SampleFrame::new(frame), block_end - frame);
            prop_assert!(run >= 1 && run <= block_end - frame, "run {run}");
            for offset in 0..run {
                let at = SampleFrame::new(frame + offset);
                model.step(&plan, at);
                prop_assert_eq!(
                    transport.position_at(at),
                    Some(model.position(at)),
                    "frame {}", frame + offset
                );
                prop_assert_eq!(transport.is_rolling(), model.clock.is_ok());
                prop_assert_eq!(transport.is_counting_in(), model.count_in.is_some());
                checked += 1;
            }
            frame += run;
        }
        prop_assert!(checked >= FRAMES);
    }
}

#[test]
fn a_loop_wraps_in_the_frame_that_holds_its_end_and_lands_exactly_on_its_start() {
    let rate = SampleRate::new(SR).expect("rate");
    let bpm = Bpm::new(120.0).expect("bpm");
    let range = BeatRange::new(Beats::whole(1), Beats::whole(3)).expect("range");
    let plan = TransportPlan {
        loop_range: Some(range),
        ..TransportPlan::PLAYING
    };
    let mut transport = Transport::new();
    assert_eq!(
        transport.adopt(&plan, rate, &halves(bpm), SampleFrame::ZERO),
        Turn::Kept
    );
    // 範囲より前から始めると、範囲に入っていく。3 拍め (72000 フレーム) の手前までは、何も起きない。
    assert!(transport
        .due(&plan, &halves(bpm), SampleFrame::ZERO)
        .is_none());
    assert_eq!(
        transport.run(&plan, &halves(bpm), SampleFrame::ZERO, 1 << 20),
        72_000
    );
    let last = SampleFrame::new(71_999);
    assert!(transport.due(&plan, &halves(bpm), last).is_none());
    assert!(transport.position_at(last).expect("position").beats() < range.end());
    // 3 拍めを含むフレームの頭が、1 拍めちょうど。
    let wrap = SampleFrame::new(72_000);
    assert!(transport.due(&plan, &halves(bpm), wrap).is_some());
    assert_eq!(
        transport.position_at(wrap),
        Some(BeatPosition::new(range.start(), 0))
    );
    assert!(transport.due(&plan, &halves(bpm), wrap).is_none());
    // 次は 2 拍 (48000 フレーム) 先。
    assert_eq!(transport.run(&plan, &halves(bpm), wrap, 1 << 20), 48_000);
}

#[test]
fn a_playhead_past_the_loop_end_does_not_wrap_and_a_seek_onto_the_end_lands_on_the_start() {
    let rate = SampleRate::new(SR).expect("rate");
    let bpm = Bpm::new(120.0).expect("bpm");
    let range = BeatRange::new(Beats::whole(1), Beats::whole(3)).expect("range");
    let mut plan = TransportPlan {
        loop_range: Some(range),
        origin: Beats::whole(5),
        seeks: 1,
        ..TransportPlan::PLAYING
    };
    let mut transport = Transport::new();
    transport.adopt(&plan, rate, &halves(bpm), SampleFrame::ZERO);
    assert!(transport
        .due(&plan, &halves(bpm), SampleFrame::ZERO)
        .is_none());
    assert_eq!(
        transport.run(&plan, &halves(bpm), SampleFrame::ZERO, 1 << 30),
        1 << 30
    );

    // 終わりちょうどへの頭出しは、始まりに着く (終わりは範囲の外)。
    plan.origin = range.end();
    plan.seeks = 2;
    let frame = SampleFrame::new(1000);
    assert_eq!(
        transport.adopt(&plan, rate, &halves(bpm), frame),
        Turn::Retriggered
    );
    assert!(transport.due(&plan, &halves(bpm), frame).is_some());
    assert_eq!(
        transport.position_at(frame),
        Some(BeatPosition::new(range.start(), 0))
    );
}

// ---------------------------------------------------------------------------------------------
// 音。
// ---------------------------------------------------------------------------------------------

/// 短いノート 4 つと、長いノート 1 つ。
fn busy() -> Session {
    let mut session = song(&[
        (0.0, 0.25, 48),
        (1.0, 0.5, 55),
        (1.5, 2.0, 60),
        (2.75, 0.25, 67),
        (3.5, 0.5, 72),
    ]);
    run(
        &mut session,
        &[
            Command::tune(1, ParamId::DriveDb, 9.0),
            Command::tune(1, ParamId::CutoffHz, 2400.0),
            launch(),
        ],
    );
    session
}

/// 再生中に、ループを入れ、テンポを変え、頭出しし、ループを変え、止めて、始める台本。
fn eventful() -> Script {
    let mut session = busy();
    let mut script = vec![(0, plan(&session))];
    let mut push = |frame: usize, session: &mut Session, commands: &[Command]| {
        run(session, commands);
        script.push((frame, plan(session)));
    };
    push(
        5_000,
        &mut session,
        &[
            Command::LoopSet {
                start: at(1.0),
                end: at(2.25),
            },
            Command::LoopSetEnabled { enabled: true },
        ],
    );
    push(61_111, &mut session, &[Command::TempoSet { bpm: 171.5 }]);
    push(
        90_001,
        &mut session,
        &[Command::TransportSeek { position: at(1.75) }],
    );
    push(
        120_000,
        &mut session,
        &[
            Command::LoopSet {
                start: at(0.0),
                end: at(0.5),
            },
            Command::tune(1, ParamId::CutoffHz, 700.0),
        ],
    );
    push(140_017, &mut session, &[Command::TransportStop]);
    push(150_000, &mut session, &[Command::TransportStart]);
    push(
        170_000,
        &mut session,
        &[Command::MetronomeSetEnabled { enabled: true }],
    );
    script
}

#[test]
fn the_output_does_not_depend_on_how_blocks_fall() {
    const FRAMES: usize = 200_000;
    let script = eventful();
    let whole = play(&script, FRAMES, FRAMES);
    assert!(whole.iter().any(|x| *x != 0.0));
    for block in [1, 63, 64, 127, 128, 480, 4096] {
        assert_eq!(
            play(&script, FRAMES, block),
            whole,
            "ブロック {block} フレームで切ると、音が変わりました"
        );
    }
}

/// 折り返しは、範囲の終わりを含むフレームちょうど。範囲と同じ長さのクリップは、どの周も同じところで鳴る。
#[test]
fn a_clip_as_long_as_the_loop_starts_every_pass_on_the_wrap() {
    const FRAMES: usize = 6 * BEAT;
    let mut looped = song(&[(0.0, 0.25, 48), (1.0, 0.25, 60)]);
    run(
        &mut looped,
        &[
            Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: 2.0,
            },
            Command::LoopSet {
                start: at(0.0),
                end: at(2.0),
            },
            Command::LoopSetEnabled { enabled: true },
            launch(),
        ],
    );
    let expected = play(&vec![(0, plan(&looped))], FRAMES, FRAMES);
    // (発音の最初のフレームは 0 なので、見つかるのは 1 フレームあと。)
    let heard: Vec<usize> = onsets(&expected, 2000)
        .into_iter()
        .map(|at| at - 1)
        .collect();
    let beats: Vec<usize> = (0..6).map(|n| n * BEAT).collect();
    assert_eq!(heard, beats);
    for block in [128, 1] {
        assert_eq!(play(&vec![(0, plan(&looped))], FRAMES, block), expected);
    }
}

/// 折り返しをまたぐノートは、切れも、鳴り直しもしない: クリップは自分の時計で続くので、ループなしと同じ音になる。
#[test]
fn a_note_held_across_the_loop_end_goes_on_as_if_there_were_no_loop() {
    const FRAMES: usize = 5 * BEAT;
    let mut session = song(&[(0.5, 3.0, 57)]);
    run(
        &mut session,
        &[
            Command::LoopSet {
                start: at(1.0),
                end: at(2.0),
            },
            Command::LoopSetEnabled { enabled: true },
            launch(),
        ],
    );
    let mut engine = Engine::new(SR);
    let looped = play_on(&mut engine, &vec![(0, plan(&session))], FRAMES, 128);
    assert_eq!(engine.census().started, 2, "0.5 拍めと、次の周の 4.5 拍め");
    assert!(engine.beat_position().expect("position").beats() <= beats(2.0));
    run(&mut session, &[Command::LoopSetEnabled { enabled: false }]);
    let straight = play(&vec![(0, plan(&session))], FRAMES, 128);
    assert_eq!(looped, straight);
}

#[test]
fn a_seek_cuts_what_sounds_and_chases_what_is_under_way_at_the_target() {
    const FRAMES: usize = 3 * BEAT;
    let mut session = song(&[(0.0, 1.0, 48), (2.0, 1.5, 64)]);
    run(&mut session, &[launch()]);
    let playing = plan(&session);
    run(
        &mut session,
        &[Command::TransportSeek { position: at(2.5) }],
    );
    let sought = plan(&session);
    let at_frame = BEAT / 2;
    let script = vec![(0, playing.clone()), (at_frame, sought)];
    let out = play(&script, FRAMES, 256);
    let straight = play(&vec![(0, playing)], FRAMES, 256);
    assert_eq!(out[..at_frame * 2], straight[..at_frame * 2]);
    // 頭出しの直後から、行き先で鳴っているはずのノート (2 拍めから 0.5 拍ぶん鳴ったところ) が鳴る。
    let after = &out[at_frame * 2..(at_frame + 4800) * 2];
    assert!(after.iter().any(|x| x.abs() > 1e-2));
    assert_ne!(after, &straight[at_frame * 2..(at_frame + 4800) * 2]);
    // そのノートは、3.5 拍めで終わる (頭出しから 1 拍)。そのあとは、4 拍め (クリップの頭) まで無音。
    let engine_position = {
        let mut engine = Engine::new(SR);
        play_on(&mut engine, &script, at_frame + BEAT, 256);
        engine.beat_position().expect("position")
    };
    assert_eq!(
        engine_position.beats(),
        Beats::from_ticks(TICKS_PER_BEAT * 7 / 2)
    );
    let gap = &out[(at_frame + BEAT + BEAT / 4) * 2..(at_frame + BEAT + BEAT / 2 - 100) * 2];
    assert!(
        gap.iter().all(|x| x.abs() < 1e-4),
        "頭出しの前のノートが、鳴り続けています"
    );

    // 同じ位置への頭出しでも、もう 1 度鳴らし直す (世代が進む)。
    run(
        &mut session,
        &[Command::TransportSeek { position: at(2.5) }],
    );
    let again = vec![
        script[0].clone(),
        script[1].clone(),
        (at_frame + 6000, plan(&session)),
    ];
    assert_ne!(play(&again, FRAMES, 256), out);
}

#[test]
fn stop_and_start_between_two_blocks_retrigger_exactly_as_if_each_had_been_heard() {
    const FRAMES: usize = 3 * BEAT;
    let mut session = busy();
    let playing = plan(&session);
    run(&mut session, &[Command::TransportStop]);
    let stopped = plan(&session);
    run(&mut session, &[Command::TransportStart]);
    let restarted = plan(&session);
    let frame = BEAT * 7 / 4;

    // 1 つずつ届いた場合 (止めた計画を、長さ 0 のブロックが受け取る)。
    let separately = vec![
        (0, playing.clone()),
        (frame, stopped.clone()),
        (frame, restarted.clone()),
    ];
    // 2 回の render のあいだに両方が通って、最後の計画だけが届いた場合。
    let coalesced = vec![(0, playing.clone()), (frame, restarted)];
    let expected = play(&separately, FRAMES, 512);
    for block in [512, 1, FRAMES] {
        assert_eq!(play(&coalesced, FRAMES, block), expected);
    }
    // 鳴らし直している: 何も届かなかったときとは違う (長いノートが、途中から鳴り直す)。
    let untouched = play(&vec![(0, playing.clone())], FRAMES, 512);
    assert_eq!(expected[..frame * 2], untouched[..frame * 2]);
    assert_ne!(expected[frame * 2..], untouched[frame * 2..]);

    // 止めているあいだ、位置は動かない: 100 ms 止めてから始めると、そのぶん遅れて続きが鳴る。
    let mut engine = Engine::new(SR);
    play_on(
        &mut engine,
        &vec![(0, playing), (frame, stopped)],
        frame + 4800,
        512,
    );
    assert!(!engine.is_rolling());
    assert_eq!(
        engine.beat_position().expect("position").beats(),
        Beats::from_ticks(TICKS_PER_BEAT * 7 / 4)
    );
}

#[test]
fn stopping_the_transport_silences_every_track_and_keeps_the_clips_launched() {
    let mut session = busy();
    let playing = plan(&session);
    run(&mut session, &[Command::TransportStop]);
    assert_ne!(session.runtime().playing(), &[]);
    let out = play(&vec![(0, playing), (BEAT, plan(&session))], 3 * BEAT, 256);
    assert!(out[..BEAT * 2].iter().any(|x| *x != 0.0));
    // 余韻が消えたあとは、無音。
    assert!(out[(BEAT + BEAT / 2) * 2..].iter().all(|x| *x == 0.0));
}

/// 頭出しの前にも先にも鳴っているノートは、鳴り続けるのではない: 離して、移った先の位置から鳴らし直す。
#[test]
fn a_seek_inside_a_note_that_keeps_sounding_cuts_it_and_chases_it() {
    const FRAMES: usize = 2 * BEAT;
    let mut session = song(&[(0.0, 3.5, 50)]);
    run(&mut session, &[launch()]);
    let playing = plan(&session);
    run(
        &mut session,
        &[Command::TransportSeek { position: at(1.25) }],
    );
    let sought = plan(&session);
    let at_frame = BEAT / 2 + 37;
    let script = vec![(0, playing.clone()), (at_frame, sought.clone())];
    let out = play(&script, FRAMES, 256);
    let straight = play(&vec![(0, playing)], FRAMES, 256);
    assert_eq!(out[..at_frame * 2], straight[..at_frame * 2]);
    assert_ne!(out[at_frame * 2..], straight[at_frame * 2..]);
    for block in [1, 100] {
        assert_eq!(play(&script, FRAMES, block), out, "ブロック {block}");
    }

    // 余韻 (離した発音) が消えたあとは、その位置から鳴らし始めたエンジンと同じ音 (同じフレームに頭出しした、止まっていたもの)。
    let mut stopped = song(&[(0.0, 3.5, 50)]);
    run(
        &mut stopped,
        &[
            launch(),
            Command::TransportStop,
            Command::TransportSeek { position: at(1.25) },
        ],
    );
    let held = plan(&stopped);
    run(&mut stopped, &[Command::TransportStart]);
    let fresh = play(&vec![(0, held), (at_frame, plan(&stopped))], FRAMES, 256);
    let settled = (at_frame + BEAT / 4) * 2;
    assert_eq!(out[settled..], fresh[settled..]);
}

/// 止めているあいだ、トラックのエフェクトは回り続けない: 余韻が消えたら状態を捨てるので、止めて、頭から始め直した音は、
/// 何も鳴らしていなかったエンジンの音と 1 ビットも違わない。
#[test]
fn a_stopped_transport_leaves_no_effect_state_behind() {
    let mut session = busy();
    run(
        &mut session,
        &[
            Command::tune(1, ParamId::Filter, Filter::Lowpass),
            Command::tune(1, ParamId::CutoffHz, 700.0),
            Command::tune(1, ParamId::Resonance, 0.9),
            Command::tune(1, ParamId::CrushRateHz, 5000.0),
        ],
    );
    let playing = plan(&session);
    run(&mut session, &[Command::TransportStop]);
    let stopped = plan(&session);
    run(
        &mut session,
        &[
            Command::TransportSeek { position: at(0.0) },
            Command::TransportStart,
        ],
    );
    let again = plan(&session);
    let fresh = play(&vec![(0, again.clone())], BEAT, 256);
    assert!(fresh.iter().any(|x| *x != 0.0));
    for block in [1, 64, 256] {
        let script = vec![
            (0, playing.clone()),
            (BEAT, stopped.clone()),
            (2 * BEAT, again.clone()),
        ];
        let out = play(&script, 3 * BEAT, block);
        assert_eq!(out[2 * BEAT * 2..], fresh[..], "ブロック {block}");
    }
}

/// 書き出しは、カウントインを数えない: カウントインつきで始めた再生の状態を渡しても、メトロノームを入れても。
#[test]
fn an_export_never_counts_in() {
    let mut session = busy();
    let mut plain = Vec::new();
    let export = Export {
        click: true,
        ..Export::PLAIN
    };
    render_blocks(
        session.project(),
        session.runtime(),
        SR,
        2 * BEAT,
        export,
        |x| {
            plain.extend_from_slice(x);
            Ok::<(), std::convert::Infallible>(())
        },
    )
    .expect("render");

    run(
        &mut session,
        &[
            Command::TransportStop,
            Command::CountInSet { bars: 2 },
            Command::TransportStart,
        ],
    );
    assert!(session.runtime().transport().counted_in());
    let mut counted = Vec::new();
    render_blocks(
        session.project(),
        session.runtime(),
        SR,
        2 * BEAT,
        export,
        |x| {
            counted.extend_from_slice(x);
            Ok::<(), std::convert::Infallible>(())
        },
    )
    .expect("render");
    assert_eq!(counted, plain);
}

#[test]
fn launching_a_clip_again_retriggers_that_track_only() {
    const FRAMES: usize = 3 * BEAT;
    let mut session = song(&[(0.0, 3.5, 52)]);
    run(
        &mut session,
        &[
            Command::TrackAdd {
                name: "B".to_owned(),
            },
            Command::ClipSet {
                track: 2.into(),
                scene: 1.into(),
                name: "empty".to_owned(),
            },
            Command::SceneLaunch { scene: 1.into() },
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            },
        ],
    );
    let playing = plan(&session);
    let untouched = play(&vec![(0, playing.clone())], FRAMES, 256);

    // ノートのないトラック 2 を起動し直しても、トラック 1 は鳴らし直さない。
    let mut other = session.clone();
    run(
        &mut other,
        &[Command::ClipLaunch {
            track: 2.into(),
            scene: 1.into(),
        }],
    );
    let script = vec![(0, playing.clone()), (BEAT, plan(&other))];
    assert_eq!(play(&script, FRAMES, 256), untouched);

    // トラック 1 を起動し直すと、そのフレームで鳴らし直す。ブロックの切り方によらない。
    run(&mut session, &[launch()]);
    let script = vec![(0, playing), (BEAT, plan(&session))];
    let relaunched = play(&script, FRAMES, 256);
    assert_eq!(relaunched[..BEAT * 2], untouched[..BEAT * 2]);
    assert_ne!(
        relaunched[BEAT * 2..(BEAT + 256) * 2],
        untouched[BEAT * 2..(BEAT + 256) * 2]
    );
    assert_eq!(play(&script, FRAMES, 1), relaunched);
}

#[test]
fn a_parameter_change_and_a_seek_in_the_same_frame_apply_in_one_order_however_they_arrive() {
    const FRAMES: usize = 2 * BEAT;
    let mut session = busy();
    let playing = plan(&session);
    run(&mut session, &[Command::tune(1, ParamId::CutoffHz, 500.0)]);
    let tuned = plan(&session);
    run(
        &mut session,
        &[Command::TransportSeek { position: at(1.5) }],
    );
    let both = plan(&session);
    let frame = 10_000;
    let separately = vec![(0, playing.clone()), (frame, tuned), (frame, both.clone())];
    let coalesced = vec![(0, playing), (frame, both)];
    assert_eq!(
        play(&coalesced, FRAMES, 128),
        play(&separately, FRAMES, 128)
    );
}

// ---------------------------------------------------------------------------------------------
// メトロノームとカウントイン。
// ---------------------------------------------------------------------------------------------

/// メトロノームの音 1 つが、0 を何度またぐか (高さの見分けに使う)。
fn crossings(out: &[f32], onset: usize) -> usize {
    let length = whole((CLICK_SECONDS * f64::from(SR)).round());
    let mono: Vec<f32> = out[onset * 2..(onset + length) * 2]
        .chunks(2)
        .map(|pair| pair[0])
        .collect();
    mono.windows(2)
        .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
        .count()
}

/// 何も鳴らさずに、メトロノームだけを `frames` フレーム書き出す。
fn click_only(setup: &[Command], frames: usize) -> Vec<f32> {
    let mut session = Session::default();
    run(&mut session, setup);
    run(&mut session, &[Command::TransportStart]);
    let mut out = Vec::new();
    render_blocks(
        session.project(),
        session.runtime(),
        SR,
        frames,
        Export {
            click: true,
            ..Export::PLAIN
        },
        |block| {
            out.extend_from_slice(block);
            Ok::<(), ()>(())
        },
    )
    .expect("render");
    out
}

#[test]
fn the_click_ticks_on_every_beat_of_the_signature_and_accents_the_bar() {
    let accent = whole(CLICK_ACCENT_HZ * CLICK_SECONDS * 2.0);
    let beat = whole(CLICK_BEAT_HZ * CLICK_SECONDS * 2.0);
    let is_accent = |out: &[f32], onset: usize| {
        let n = crossings(out, onset);
        assert!(n.abs_diff(accent) <= 2 || n.abs_diff(beat) <= 2, "{n}");
        n.abs_diff(accent) <= 2
    };
    let pattern = |setup: &[Command], frames: usize| -> Vec<(usize, bool)> {
        let out = click_only(setup, frames);
        // 鳴り始めのフレームは sin(0) = 0 なので、見つかるのは 1 フレームあと。
        onsets(&out, 1000)
            .into_iter()
            .map(|onset| (onset - 1, is_accent(&out, onset - 1)))
            .collect()
    };

    // 4/4: 4 分音符ごと。小節の頭 (4 つめごと) が高い。
    let four = pattern(&[], 9 * BEAT);
    let expected: Vec<(usize, bool)> = (0..9).map(|n| (n * BEAT, n % 4 == 0)).collect();
    assert_eq!(four, expected);

    // 3/4: 3 つめごと。
    let three = pattern(
        &[Command::TimeSignatureSet {
            numerator: 3,
            denominator: 4,
        }],
        7 * BEAT,
    );
    let expected: Vec<(usize, bool)> = (0..7).map(|n| (n * BEAT, n % 3 == 0)).collect();
    assert_eq!(three, expected);

    // 6/8: 8 分音符ごと (半拍)。6 つめごと。
    let six = pattern(
        &[Command::TimeSignatureSet {
            numerator: 6,
            denominator: 8,
        }],
        7 * BEAT,
    );
    let expected: Vec<(usize, bool)> = (0..14).map(|n| (n * BEAT / 2, n % 6 == 0)).collect();
    assert_eq!(six, expected);
}

#[test]
fn the_click_level_is_its_own_and_the_peak_follows_it() {
    let peak = |db: f64| {
        let out = click_only(&[Command::MetronomeSetLevel { db }], BEAT);
        out.iter().fold(0.0f32, |peak, x| peak.max(x.abs()))
    };
    let (quiet, loud) = (peak(-24.0), peak(-12.0));
    assert!(quiet > 0.0);
    let ratio = f64::from(loud / quiet);
    assert!((ratio - 10f64.powf(12.0 / 20.0)).abs() < 1e-3, "{ratio}");
    // 既定の -12 dB: ピークは、その少し下 (音の頭は、まだ立ち上がっていない)。
    assert!(loud < 0.2512 && loud > 0.2, "{loud}");
}

#[test]
fn a_click_that_is_off_adds_nothing_to_the_output() {
    const FRAMES: usize = 4 * BEAT;
    let session = busy();
    let plain = play(&vec![(0, plan(&session))], FRAMES, 128);

    // 音量・カウントイン・拍子を変えても、切ってあるあいだは 1 ビットも変わらない。
    let mut configured = session.clone();
    run(
        &mut configured,
        &[
            Command::MetronomeSetLevel { db: 6.0 },
            Command::CountInSet { bars: 2 },
            Command::TimeSignatureSet {
                numerator: 7,
                denominator: 8,
            },
        ],
    );
    assert_eq!(play(&vec![(0, plan(&configured))], FRAMES, 128), plain);

    // 入れると変わる。切ると、鳴っている途中の音は 5 ms (240 フレーム) で消え、そのあとは元の音。
    let mut on = session.clone();
    run(&mut on, &[Command::MetronomeSetEnabled { enabled: true }]);
    let clicked = play(&vec![(0, plan(&on))], FRAMES, 128);
    assert_ne!(clicked, plain);
    let script = vec![(0, plan(&on)), (BEAT + 100, plan(&session))];
    let cut = play(&script, FRAMES, 128);
    assert_eq!(cut[..(BEAT + 100) * 2], clicked[..(BEAT + 100) * 2]);
    let faded = (BEAT + 100 + 240) * 2;
    assert!(
        cut[faded..].iter().eq(&plain[faded..]),
        "切ったあとの音が違います"
    );

    // 書き出しは、プロジェクトで入れてあっても、頼まなければメトロノームを入れない。
    let exported = |session: &Session, click: bool| {
        let mut out = Vec::new();
        render_blocks(
            session.project(),
            session.runtime(),
            SR,
            FRAMES,
            Export {
                click,
                ..Export::PLAIN
            },
            |block| {
                out.extend_from_slice(block);
                Ok::<(), ()>(())
            },
        )
        .expect("render");
        out
    };
    assert_eq!(exported(&on, false), plain);
    assert_eq!(exported(&session, true), clicked);
}

#[test]
fn a_count_in_clicks_for_its_bars_before_the_song_moves_and_then_starts_on_the_exact_frame() {
    const BAR: usize = 3 * BEAT;
    let mut session = busy();
    run(
        &mut session,
        &[
            Command::TimeSignatureSet {
                numerator: 3,
                denominator: 4,
            },
            Command::CountInSet { bars: 2 },
            Command::TransportStop,
            Command::TransportSeek { position: at(1.0) },
        ],
    );
    let stopped = plan(&session);
    run(&mut session, &[Command::TransportStart]);
    let counting = plan(&session);
    let start = 777;
    let script = vec![(0, stopped.clone()), (start, counting)];
    let frames = start + 2 * BAR + 2 * BEAT;
    let out = play(&script, frames, 128);
    assert_eq!(play(&script, frames, 1), out);

    // 数えているあいだは、メトロノームだけ: 6 つ、小節の頭が高い。
    let counted = &out[..(start + 2 * BAR) * 2];
    let ticks: Vec<usize> = onsets(counted, 1000).into_iter().map(|at| at - 1).collect();
    let expected: Vec<usize> = (0..6).map(|n| start + n * BEAT).collect();
    assert_eq!(ticks, expected);
    let accent = whole(CLICK_ACCENT_HZ * CLICK_SECONDS * 2.0);
    let accents: Vec<bool> = ticks
        .iter()
        .map(|at| crossings(&out, *at).abs_diff(accent) <= 2)
        .collect();
    assert_eq!(accents, [true, false, false, true, false, false]);

    // 数えているあいだ、曲の位置は動かない。数え終わったフレームから動く。
    let mut engine = Engine::new(SR);
    play_on(&mut engine, &script, start + 2 * BAR - 1, 128);
    assert!(engine.is_counting_in() && !engine.is_rolling());
    // 数えた拍は、6 拍 (2 小節) の 1 フレーム手前。
    let counted = engine.counted().expect("counting");
    assert!(
        counted < Beats::whole(6)
            && counted.saturating_add(Beats::from_ticks(TICKS_PER_BEAT / 1000)) > Beats::whole(6)
    );
    assert_eq!(
        engine.beat_position(),
        Some(BeatPosition::new(Beats::whole(1), 0))
    );
    let mut engine = Engine::new(SR);
    play_on(&mut engine, &script, start + 2 * BAR + 1, 128);
    assert!(!engine.is_counting_in() && engine.is_rolling());

    // 数え終わったあとの音は、カウントインなしで同じ位置から始めたときの音 (メトロノームは入れていない)。
    let mut direct = session.clone();
    run(
        &mut direct,
        &[
            Command::TransportStop,
            Command::CountInSet { bars: 0 },
            Command::TransportStart,
        ],
    );
    let script = vec![(0, stopped), (0, plan(&direct))];
    let expected = play(&script, 2 * BEAT, 128);
    assert!(expected.iter().any(|x| *x != 0.0));
    assert_eq!(out[(start + 2 * BAR) * 2..], expected[..]);
}

/// 開き直した文書 (世代が違い、止まっている) は、前の文書のメトロノームの鳴りかけも、再生位置も引き継がない。
#[test]
fn another_document_takes_neither_the_click_tail_nor_the_position_of_the_one_before() {
    let mut before = song(&[]);
    run(
        &mut before,
        &[
            Command::MetronomeSetEnabled { enabled: true },
            Command::TransportSeek { position: at(8.0) },
            Command::TransportStart,
        ],
    );
    let mut engine = Engine::new(SR);
    // 8 拍めの音が鳴っている途中 (30 ms = 1440 フレームのうちの 256 フレーム) で、文書が替わる。
    let mut out = vec![0.0f32; 512];
    engine.render_project(
        Generation::FIRST,
        before.project(),
        before.runtime(),
        &mut out,
    );
    assert!(
        out.iter().any(|x| *x != 0.0),
        "メトロノームが鳴っていません"
    );

    // 同じ設定 (メトロノームは入ったまま) を、開き直したもの: 再生の状態は、まっさら。
    let mut opened = song(&[]);
    run(
        &mut opened,
        &[Command::MetronomeSetEnabled { enabled: true }],
    );
    let second = Generation::FIRST.next();
    engine.render_project(second, opened.project(), opened.runtime(), &mut out);
    assert!(
        out.iter().all(|x| *x == 0.0),
        "前の文書のメトロノームの音が残っています"
    );
    assert_eq!(engine.beat_position(), Some(BeatPosition::START));
    assert!(!engine.is_rolling());

    // 開き直した文書を再生すれば、頭から鳴る (前の文書の 8 拍めからではない)。
    run(&mut opened, &[Command::TransportStart]);
    let mut started = vec![0.0f32; 512];
    engine.render_project(second, opened.project(), opened.runtime(), &mut started);
    let mut fresh = Engine::new(SR);
    let mut expected = vec![0.0f32; 512];
    fresh.render_project(second, opened.project(), opened.runtime(), &mut expected);
    assert_eq!(started, expected);
}

#[test]
fn stopping_cancels_a_count_in_and_launching_a_clip_does_not_count() {
    let mut session = song(&[(0.0, 1.0, 60)]);
    run(&mut session, &[Command::CountInSet { bars: 1 }]);
    let idle = plan(&session);
    let mut counting = session.clone();
    run(
        &mut counting,
        &[launch(), Command::TransportStop, Command::TransportStart],
    );
    let started = plan(&counting);
    run(&mut counting, &[Command::TransportStop]);
    let cancelled = plan(&counting);
    let script = vec![(0, idle.clone()), (0, started), (BEAT + 5000, cancelled)];
    let mut engine = Engine::new(SR);
    let out = play_on(&mut engine, &script, 6 * BEAT, 128);
    // 2 つ鳴って、やめる。曲は始まらない。
    assert_eq!(onsets(&out, 1000).len(), 2);
    assert!(!engine.is_rolling() && !engine.is_counting_in());

    // クリップの起動で始まる再生は、数えない: 起動したフレームから鳴る。
    run(&mut session, &[launch()]);
    let out = play(&vec![(0, idle), (100, plan(&session))], BEAT, 128);
    // (発音の最初のフレームは 0 なので、見つかるのは 1 フレームあと。)
    assert_eq!(onsets(&out, 1000).first(), Some(&101));
}

#[test]
fn the_work_of_a_block_is_bounded_by_the_wraps_inside_it() {
    // いちばん短いループ (1/4 拍) を、いちばん速いテンポで。
    let mut session = busy();
    run(
        &mut session,
        &[
            Command::TempoSet { bpm: 300.0 },
            Command::LoopSet {
                start: at(1.5),
                end: at(1.75),
            },
            Command::LoopSetEnabled { enabled: true },
            Command::TransportSeek { position: at(1.5) },
        ],
    );
    let plan = plan(&session);
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0f32; 128 * 2];
    // 折り返しは、ブロックを 2 つに切るだけ: 索引を読む数は、折り返さないエンジンが 1 ブロックで読む数の 2 倍まで。
    run(&mut session, &[Command::LoopSetEnabled { enabled: false }]);
    let straight = self::plan(&session);
    let mut reference = Engine::new(SR);
    engine.render(&plan, &mut out);
    reference.render(&straight, &mut out);
    let mut jumps = 0;
    let (mut steady, mut wrapping) = (0, 0);
    for _ in 1..400 {
        reference.render(&straight, &mut out);
        steady = steady.max(reference.work().index_reads);
        engine.render(&plan, &mut out);
        let work = engine.work();
        // 1/4 拍 = 2400 フレーム: 128 フレームのブロックに、折り返しは 1 つまで。
        assert!(work.jumps <= 1, "{work:?}");
        wrapping = wrapping.max(work.index_reads);
        jumps += work.jumps;
    }
    assert!(wrapping <= 2 * steady, "{wrapping} > 2 * {steady}");
    assert_eq!(jumps, 400 * 128 / 2400);
}

#[test]
fn time_signature_changes_nothing_but_the_click() {
    let session = busy();
    let mut waltz = session.clone();
    run(
        &mut waltz,
        &[Command::TimeSignatureSet {
            numerator: 3,
            denominator: 4,
        }],
    );
    let frames = 4 * BEAT;
    assert_eq!(
        play(&vec![(0, plan(&waltz))], frames, 128),
        play(&vec![(0, plan(&session))], frames, 128)
    );
    assert_eq!(
        plan(&waltz).time().meter().at(Beats::ZERO),
        TimeSignature::new(3, 4).expect("3/4")
    );
}

// ---------------------------------------------------------------------------------------------
// 最後の計画だけが届く: 音声スレッドは、2 回の render のあいだに通った計画のうち、いちばん新しいものしか見ない。
// ---------------------------------------------------------------------------------------------

/// `plans` のうち、`every` なら 1 つずつ (長さ 0 のブロックで) 受け取らせ、そうでなければ最後だけを渡す。
fn deliver(engine: &mut Engine, plans: &[RenderPlan], every: bool) {
    let Some((last, earlier)) = plans.split_last() else {
        return;
    };
    if every {
        for plan in earlier {
            engine.render(&plan.clone(), &mut []);
        }
    }
    engine.render(&last.clone(), &mut []);
}

fn plan_of(generation: Generation, session: &Session) -> RenderPlan {
    RenderPlan::new(generation, session.project(), session.runtime(), SR)
}

/// 別の文書が開かれて、次のブロックまでに起動まで済んでも、前の文書の位置から始めない (前の文書が再生中でも)。
#[test]
fn a_document_opened_and_started_between_two_blocks_starts_from_its_own_position() {
    let mut before = song(&[(0.0, 1.0, 40)]);
    run(&mut before, &[launch()]);
    let mut opened = song(&[(0.0, 0.5, 60), (1.0, 0.5, 72)]);
    run(&mut opened, &[launch()]);
    let second = Generation::FIRST.next();
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0f32; BEAT * 2];
    engine.render(&plan(&before), &mut out);
    let mut heard = vec![0.0f32; 128 * 2];
    engine.render(&plan_of(second, &opened), &mut heard);
    let mut fresh = Engine::new(SR);
    let mut expected = vec![0.0f32; 128 * 2];
    fresh.render(&plan_of(second, &opened), &mut expected);
    assert_eq!(engine.beat_position(), fresh.beat_position());
    assert!(heard == expected, "前の文書の途中から鳴っています");
}

/// カウントインの途中で停止し、次のブロックまでにクリップを起動したら、数えずに鳴り出す。
#[test]
fn a_stop_and_a_launch_during_a_count_in_end_the_count_even_when_only_the_last_plan_arrives() {
    let mut session = song(&[(0.0, 1.0, 60)]);
    run(&mut session, &[Command::CountInSet { bars: 1 }]);
    let idle = plan(&session);
    run(&mut session, &[Command::TransportStart]);
    let counting = plan(&session);
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0f32; 128 * 2];
    engine.render(&idle, &mut []);
    engine.render(&counting, &mut out);
    assert!(engine.is_counting_in());
    run(&mut session, &[Command::TransportStop, launch()]);
    engine.render(&plan(&session), &mut out);
    assert!(!engine.is_counting_in() && engine.is_rolling());
}

/// 最初のブロックより前に始めた再生も、カウントインを数える。
#[test]
fn a_start_before_the_first_block_counts_in() {
    let mut session = song(&[(0.0, 1.0, 60)]);
    run(
        &mut session,
        &[Command::CountInSet { bars: 1 }, Command::TransportStart],
    );
    let mut engine = Engine::new(SR);
    engine.render(&plan(&session), &mut [0.0; 256]);
    assert!(engine.is_counting_in() && !engine.is_rolling());
}

/// 数え終わったあと、メトロノームが切ってあれば、曲に残るのは短く消える音 (発音の余韻と同じ 5 ms) だけ。
#[test]
fn a_count_in_leaves_no_click_ringing_into_the_song_when_the_metronome_is_off() {
    let mut session = song(&[]);
    run(
        &mut session,
        &[
            Command::TempoSet { bpm: 300.0 },
            Command::TimeSignatureSet {
                numerator: 1,
                denominator: 64,
            },
            Command::CountInSet { bars: 1 },
        ],
    );
    let idle = plan(&session);
    run(&mut session, &[Command::TransportStart]);
    // 1/64 音符 1 つ = 600 フレーム。音の長さは 1440 フレーム。
    let script = vec![(0, idle), (0, plan(&session))];
    let out = play(&script, 4_800, 128);
    assert!(out[..600 * 2].iter().any(|x| *x != 0.0));
    let faded = 600 + 240;
    assert!(
        out[faded * 2..].iter().all(|x| *x == 0.0),
        "カウントインの音が、曲に残っています"
    );
    assert!(
        play(&script, 4_800, 1).iter().eq(&out),
        "ブロックの切り方で音が違います"
    );
}

/// 書き出しは、曲の頭から: 起動中のアプリの頭出しや停止の状態は、書き出しに影響しない。
#[test]
fn an_export_starts_at_the_beginning_of_the_song_wherever_the_transport_was_sent() {
    let mut session = song(&[(0.0, 0.5, 60)]);
    run(
        &mut session,
        &[
            Command::LoopSet {
                start: at(0.0),
                end: at(1.0),
            },
            Command::LoopSetEnabled { enabled: true },
            launch(),
        ],
    );
    let export = |session: &Session| {
        aoto_engine::render_offline(session.project(), session.runtime(), SR, 2 * BEAT)
    };
    let expected = export(&session);
    assert!(expected[..BEAT].iter().any(|x| *x != 0.0));
    run(
        &mut session,
        &[Command::TransportSeek { position: at(2.0) }],
    );
    assert!(
        export(&session) == expected,
        "書き出しの起点が、曲の頭ではありません"
    );
    run(&mut session, &[Command::TransportStop]);
    assert!(
        export(&session) == expected,
        "書き出しの起点が、曲の頭ではありません"
    );
}

/// 命令 1 つ (`None` は、同じ中身の別の文書を開く)。
fn order() -> impl Strategy<Value = Option<Command>> {
    let position = || prop_oneof![Just(0.0), Just(0.75), Just(1.0), Just(2.5), Just(6.0)];
    prop_oneof![
        4 => Just(Some(Command::TransportStart)),
        4 => Just(Some(Command::TransportStop)),
        3 => position().prop_map(|beats| Some(Command::TransportSeek { position: at(beats) })),
        4 => Just(Some(launch())),
        2 => Just(Some(Command::ClipLaunch { track: 1.into(), scene: 2.into() })),
        1 => Just(Some(Command::SceneLaunch { scene: 1.into() })),
        2 => Just(Some(Command::TrackStop { track: 1.into() })),
        1 => Just(Some(Command::TrackStopNow { track: 1.into() })),
        2 => prop::sample::select(&LaunchQuantize::ALL[..])
            .prop_map(|quantize| Some(Command::LaunchSetQuantize { quantize })),
        1 => (1u8..4).prop_map(|numerator| {
            Some(Command::TimeSignatureSet { numerator, denominator: 8 })
        }),
        // 待っている (か、鳴っている) クリップやトラックを消す。1 つめのクリップとトラックは、すぐに Undo で戻す。
        2 => (1usize..=2).prop_map(|scene| Some(Command::ClipClear {
            track: 1.into(),
            scene: scene.into(),
        })),
        1 => Just(Some(Command::TrackRemove { track: 1.into() })),
        // 移った先 (か、起動したクリップ) が消えることもある。間隔を変えると、もう済んだ拍から数え直す。
        3 => (1usize..=2, 1u16..4, 0u8..3).prop_map(|(scene, count, stay)| Some(Command::ClipSetFollow {
            track: 1.into(),
            scene: scene.into(),
            count,
            unit: if stay == 0 { FollowUnit::Loops } else { FollowUnit::Beats },
            a: FollowDeed::Other,
            chance_a: 2,
            b: FollowDeed::Nothing,
            chance_b: stay,
        })),
        1 => (1usize..=2).prop_map(|scene| Some(Command::ClipClearFollow {
            track: 1.into(),
            scene: scene.into(),
        })),
        2 => (0u8..3).prop_map(|bars| Some(Command::CountInSet { bars })),
        1 => any::<bool>().prop_map(|enabled| Some(Command::MetronomeSetEnabled { enabled })),
        1 => any::<bool>().prop_map(|enabled| Some(Command::LoopSetEnabled { enabled })),
        1 => prop_oneof![Just(97.3), Just(120.0), Just(300.0)]
            .prop_map(|bpm| Some(Command::TempoSet { bpm })),
        1 => Just(None),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(192))]

    /// どんな命令の列でも、ブロックのあいだに通った計画を 1 つずつ受け取ったエンジンと、最後の計画だけを受け取った
    /// エンジンは、同じ位置で、同じ状態で、1 ビットも違わない音を出す。
    #[test]
    fn the_last_plan_alone_does_what_every_plan_in_between_would_have_done(
        rounds in prop::collection::vec(
            (prop::option::of(-40i8..=6), prop::collection::vec(order(), 0..7), 1usize..9_000),
            1..7,
        ),
    ) {
        let opened = || {
            let mut session = song(&[(0.0, 0.25, 48), (0.5, 3.0, 57), (2.5, 0.5, 64)]);
            run(&mut session, &[
                // 1/8 音符 1 つの小節: カウントインが、ブロックいくつかぶんで終わる。
                Command::TimeSignatureSet { numerator: 1, denominator: 8 },
                Command::LoopSet { start: at(0.5), end: at(0.8125) },
                // 長さの違う、もう 1 つのクリップ。
                Command::SceneAdd { name: "B".to_owned() },
                Command::ClipSet { track: 1.into(), scene: 2.into(), name: "b".to_owned() },
                Command::ClipSetLength { track: 1.into(), scene: 2.into(), beats: 0.75 },
                Command::NoteAdd {
                    track: 1.into(),
                    scene: 2.into(),
                    pitch: 70,
                    start: 0.125,
                    length: 0.5,
                    velocity: 90,
                },
            ]);
            session
        };
        let mut session = opened();
        let mut generation = Generation::FIRST;
        let mut engines = [Engine::new(SR), Engine::new(SR)];
        // 1 つめの計画は、止まっている文書。片方だけが受け取る (最初の render より前の命令も、失われない)。
        let mut plans = vec![plan_of(generation, &session)];
        for (volume, mut orders, frames) in rounds {
            // ミキサーの値は、傾斜の途中でも、あいだの停止・開始・頭出しでやり直しにならない。(動かして戻すと、あいだの計画を
            // 当てたほうだけが、その値から向かい直すので、1 回のあいだに動かすのは 1 度。)
            if let Some(volume_db) = volume.map(f32::from) {
                let mix = Command::TrackSetMix {
                    track: 1.into(),
                    param: MixParam::VolumeDb,
                    value: volume_db,
                };
                for command in [mix, Command::MasterSetVolume { volume_db }] {
                    let _ = session.dispatch(&command);
                }
                plans.push(plan_of(generation, &session));
            }
            // テンポは、先に変える: 途中から鳴らす発音の「鳴ってからの長さ」は、鳴らし始めたときのテンポで数えるので、
            // 長さ 0 のブロックで鳴らし始めてからテンポを変える (アプリでは起きない) と、そこだけが違う。
            orders.sort_by_key(|order| !matches!(order, Some(Command::TempoSet { .. })));
            for order in orders {
                if let Some(command) = order {
                    // 断られる命令 (同じ値など) は、何も変えない。空のクリップを消すのは、通っても何も変えない: それを Undo すると、
                    // 代わりに音量が戻ってしまう (動かして戻すことになる。`a_level_moved_and_taken_back_in_silence_glides_once`)。
                    let before = session.project().clone();
                    let done = session.dispatch(&command).is_ok() && *session.project() != before;
                    let first = Command::ClipClear { track: 1.into(), scene: 1.into() };
                    let second = Command::ClipClear { track: 1.into(), scene: 2.into() };
                    // 2 つめのクリップは、消したままにもする。
                    let back = command == first || command == second && frames % 2 == 0;
                    if done && (back || matches!(command, Command::TrackRemove { .. })) {
                        plans.push(plan_of(generation, &session));
                        run(&mut session, &[Command::Undo]);
                    }
                } else {
                    generation = generation.next();
                    session = opened();
                }
                plans.push(plan_of(generation, &session));
            }
            let mut heard = [vec![0.0f32; frames * 2], vec![0.0f32; frames * 2]];
            for (index, (engine, out)) in engines.iter_mut().zip(&mut heard).enumerate() {
                deliver(engine, &plans, index == 0);
                if let Some(plan) = plans.last() {
                    engine.render(&plan.clone(), out);
                }
            }
            let [each, last] = &engines;
            // 止めて始めるたびに、端数は時計の細かさ (1 tick の 60,000,000 × レート 分の 1) に切り捨てられる。
            // あいだの計画を当てたほうは、その回数ぶん (1 回のあいだに 7 つまで) だけ違ってよい。
            let grain = u64::MAX / (60_000_000 * u64::from(SR)) + 1;
            let place = |engine: &Engine| engine.beat_position().expect("position");
            let (a, b) = (place(each), place(last));
            prop_assert_eq!(a.beats(), b.beats());
            prop_assert!(a.fraction().abs_diff(b.fraction()) <= 7 * 7 * grain, "{:?} {:?}", a, b);
            prop_assert_eq!(each.is_rolling(), last.is_rolling());
            prop_assert_eq!(each.counted(), last.counted());
            prop_assert_eq!(each.held().collect::<Vec<_>>(), last.held().collect::<Vec<_>>());
            prop_assert_eq!(each.launches(), last.launches());
            prop_assert!(heard[0] == heard[1], "音が違います");
            // アプリと同じように、用の済んだ依頼を消す。消しても、次の回から何も変わらない。
            session.settle_launches(&last.launches().report(), false);
            let current = plans.pop();
            plans.clear();
            plans.extend(current);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 折り返しの端数: 何周しても、範囲の長さちょうどの周期で回る。
// ---------------------------------------------------------------------------------------------

/// 137 BPM・48 kHz の 1/4 拍は 5255.47… フレーム。1 周ごとに端数を捨てると、1 万周で 98.8 ms 早くなる。
/// どの周でも、位置は「頭から進んだ拍を、範囲の長さで割った余り」ちょうど (tick に満たない端数まで)。
#[test]
fn ten_thousand_passes_of_a_loop_stay_on_the_exact_timeline() {
    const LAST: u64 = 52_550_001;
    let rate = SampleRate::new(SR).expect("rate");
    let bpm = Bpm::new(137.0).expect("bpm");
    let length = TICKS_PER_BEAT / 4;
    let range = BeatRange::new(Beats::ZERO, Beats::from_ticks(length)).expect("range");
    let plan = TransportPlan {
        loop_range: Some(range),
        ..TransportPlan::PLAYING
    };
    let mut transport = Transport::new();
    transport.adopt(&plan, rate, &halves(bpm), SampleFrame::ZERO);
    let (mut frame, mut wraps) = (0, 0);
    // 1 フレームで進む tick は 137 × TICKS_PER_BEAT / (60 × 48000)。
    let (per, span) = (137 * u128::from(TICKS_PER_BEAT), 60 * u128::from(SR));
    let exact = |frame: u64| {
        let along = (u128::from(frame) * per) % (u128::from(length) * span);
        let fraction = ((along % span) << 64) / span;
        BeatPosition::new(
            Beats::from_ticks(u64::try_from(along / span).expect("ticks")),
            u64::try_from(fraction).expect("fraction"),
        )
    };
    while frame < LAST {
        wraps += u64::from(
            transport
                .due(&plan, &halves(bpm), SampleFrame::new(frame))
                .is_some(),
        );
        // 折り返すフレームは、終わりをまたいでいるので、頭は始まりちょうど。その次のフレームからは、端数まで正確。
        let next = SampleFrame::new(frame + 1);
        assert_eq!(
            transport.position_at(next),
            Some(exact(frame + 1)),
            "{wraps} 周め"
        );
        frame += transport.run(&plan, &halves(bpm), SampleFrame::new(frame), LAST - frame);
    }
    assert_eq!(wraps, 9_999);
    let end = transport
        .position_at(SampleFrame::new(LAST))
        .expect("position");
    assert_eq!(end, exact(LAST));
}

/// 上の性質に 1 つだけある例外と、その大きさ。何も鳴っていないマスターの音量は、新しい値をすぐに取る
/// (`Master::settle` の `silent`。傾けても、聞こえない)。だから、黙っている
/// あいだに音量を動かして戻し、同じところで鳴らし始めると、あいだの計画も受け取ったエンジンだけが、動かした値から 5 ms かけて戻る。
/// 違うのは、その 5 ms だけで、動かしたぶんより大きくは違わない。鳴っているあいだなら、どちらもいまの値から向かうので、違わない。
#[test]
fn a_level_moved_and_taken_back_in_silence_glides_once() {
    for (quiet, differs) in [(4_375, true), (100, false)] {
        let mut session = song(&[(0.0, 0.25, 48), (0.5, 3.0, 57)]);
        run(&mut session, &[launch()]);
        let mut engines = [Engine::new(SR), Engine::new(SR)];
        let mut heard = |plans: &[RenderPlan], frames: usize| {
            let mut out = [vec![0.0_f32; frames * 2], vec![0.0_f32; frames * 2]];
            for (index, (engine, out)) in engines.iter_mut().zip(&mut out).enumerate() {
                deliver(engine, plans, index == 0);
                engine.render(&plans[plans.len() - 1].clone(), out);
            }
            out
        };
        let [each, last] = heard(&[plan_of(Generation::FIRST, &session)], 1_865 + quiet);
        assert_eq!(each, last);

        let mut plans = Vec::new();
        for command in [
            Command::MasterSetVolume { volume_db: -1.0 },
            Command::TransportSeek { position: at(0.75) },
            Command::Undo,
        ] {
            run(&mut session, &[command]);
            plans.push(plan_of(Generation::FIRST, &session));
        }
        let [each, last] = heard(&plans, 4_800);
        assert_eq!(each != last, differs, "{quiet}");
        let glide = 2 * 240;
        assert_eq!(each[glide..], last[glide..]);
        let one_db_less = 10.0_f32.powf(-1.0 / 20.0);
        for (each, last) in each.iter().zip(&last) {
            let (each, last) = (each.abs(), last.abs());
            assert!(each <= last + 1e-6 && each >= last * one_db_less - 1e-6);
        }
    }
}
