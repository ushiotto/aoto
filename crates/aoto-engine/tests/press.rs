//! パッドで押した起動の契約 (`aoto_engine::launch` の「押したときに聞こえていた位置」): 押した時刻から、起きるはずだった
//! 境界を決める。もう過ぎていれば、届いたフレームちょうどで、その境界から鳴っていたのと同じ位置を鳴らす。
//!
//! 120 BPM・48 kHz なので、1 拍は 24,000 フレーム (0.5 秒) ちょうど。出力の時刻は `START` から始まる作りものの時計で、
//! デバイスは開かない。

#![cfg(test)]

use aoto_core::{
    Beats, Bpm, Command, FollowDeed, FollowUnit, Generation, LaunchQuantize, Session, SongPosition,
    Tempo, TempoChange, TempoMap, TrackId, TICKS_PER_BEAT,
};
use aoto_engine::launch::{Lane, LATE_LIMIT_NS, LATE_TOLERANCE_NS};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use proptest::prelude::*;

const SR: u32 = 48_000;
const BEAT: usize = 24_000;
const MS: usize = 48;
/// フレーム 0 がスピーカーから出る時刻。
const START: u64 = 7_000_000_000;

fn time(frame: usize) -> u64 {
    START + u64::try_from(frame).unwrap() * 1_000_000_000 / u64::from(SR)
}

fn run(s: &mut Session, commands: &[Command]) {
    for command in commands {
        s.dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// クリップが 1 つ (4 拍。頭に 1 拍のノートと、1.5 拍に半拍のノート)。止まっている。
fn song(quantize: LaunchQuantize) -> Session {
    let mut s = Session::default();
    let note = |start, length, pitch| Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch,
        start,
        length,
        velocity: 100,
    };
    run(
        &mut s,
        &[
            Command::TempoSet { bpm: 120.0 },
            Command::LaunchSetQuantize { quantize },
            Command::SceneAdd {
                name: "A".to_owned(),
            },
            Command::TrackAdd {
                name: "T".to_owned(),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: "clip".to_owned(),
            },
            Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: 4.0,
            },
            note(0.0, 1.0, 45),
            note(1.5, 0.5, 57),
        ],
    );
    s
}

fn launch() -> Command {
    Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    }
}

fn stop() -> Command {
    Command::TrackStop { track: 1.into() }
}

/// 時計つきのエンジン。コールバックは `block` フレームずつ。
struct Stage {
    engine: Engine,
    session: Session,
    frame: usize,
    block: usize,
    out: Vec<f32>,
    /// 曲の途中のテンポの変化。
    changes: Vec<TempoChange>,
}

impl Stage {
    /// 曲を、頭から動かし始めたところ。
    fn rolling(quantize: LaunchQuantize, block: usize) -> Self {
        let mut session = song(quantize);
        run(&mut session, &[Command::TransportStart]);
        Self {
            engine: Engine::new(SR),
            session,
            frame: 0,
            block,
            out: Vec::new(),
            changes: Vec::new(),
        }
    }

    fn until(&mut self, frame: usize) {
        let (project, runtime) = (self.session.project(), self.session.runtime());
        let plan = if self.changes.is_empty() {
            RenderPlan::new(Generation::FIRST, project, runtime, SR)
        } else {
            let first = Bpm::new(120.0).expect("a tempo");
            let map = TempoMap::new(first, self.changes.clone()).expect("in order");
            let heard = (runtime, &aoto_pcm::Samples::NONE);
            RenderPlan::with_tempo(Tempo::changing(map), Generation::FIRST, project, heard, SR)
        };
        while self.frame < frame {
            let frames = self.block.min(frame - self.frame);
            let mut out = vec![0.0; frames * 2];
            self.engine.hear_at(Some(time(self.frame)));
            self.engine.render_live(&plan, &[], &mut out);
            self.out.extend(out);
            self.frame += frames;
        }
    }

    /// フレーム `pressed` が聞こえた瞬間に押し、フレーム `arrives` の頭で計画が届く。
    fn press(&mut self, command: &Command, pressed: usize, arrives: usize) {
        self.until(arrives);
        self.session.press(command, time(pressed)).unwrap();
        self.until(arrives + 1);
    }

    fn lane(&self) -> Lane {
        let id: TrackId = self.session.project().tracks[0].id;
        let launches = self.engine.launches();
        let found = launches.lanes.iter().flatten().find(|l| l.track == id);
        found.map_or_else(Lane::default, |found| found.lane)
    }

    fn origin(&self) -> Option<f64> {
        self.lane()
            .source
            .active()
            .map(|active| active.origin.to_f64())
    }

    fn queued(&self) -> Option<Beats> {
        self.lane().queued.map(|mark| mark.beat)
    }

    fn held(&self) -> usize {
        self.engine.held().count()
    }

    fn sounds_from(&self) -> Option<usize> {
        self.out
            .iter()
            .position(|sample| *sample != 0.0)
            .map(|index| index / 2)
    }
}

fn beats(value: f64) -> Beats {
    Beats::from_f64(value).expect("beats")
}

/// 境界の前に押して、境界のあとに届いたものは、届いたフレームちょうどで、境界から鳴っていたのと同じ位置を鳴らす。
#[test]
fn a_press_before_a_boundary_counts_for_it_even_when_the_plan_arrives_after_it() {
    for block in [1usize, 77, 512, BEAT] {
        let mut stage = Stage::rolling(LaunchQuantize::Quarter, block);
        let arrives = BEAT + 10 * MS;
        stage.press(&launch(), BEAT - 5 * MS, arrives);
        assert_eq!(stage.origin(), Some(1.0), "{block} フレームずつ");
        // 1 拍のノートの途中 (10 ms) から。
        assert_eq!(stage.held(), 1);
        stage.until(BEAT + BEAT);
        assert_eq!(stage.held(), 1);
        stage.until(BEAT + BEAT + 1);
        assert_eq!(stage.held(), 0, "境界から数えて 1 拍で離す");
        // 1.5 拍のノートも、境界から数えたフレームちょうど。
        stage.until(BEAT + BEAT * 3 / 2);
        assert_eq!(stage.held(), 0);
        stage.until(BEAT + BEAT * 3 / 2 + 1);
        assert_eq!(stage.held(), 1);
        let first = stage.sounds_from().unwrap();
        assert!((arrives..arrives + 4).contains(&first), "{first}");
    }
}

/// 境界の前に押して、境界の前に届いたものは、これまでどおり境界のフレームちょうどで始まる。
#[test]
fn a_press_that_arrives_in_time_waits_for_the_boundary() {
    let mut stage = Stage::rolling(LaunchQuantize::Quarter, 512);
    stage.press(&launch(), BEAT / 2, BEAT / 2 + 5 * MS);
    assert_eq!((stage.origin(), stage.queued()), (None, Some(beats(1.0))));
    stage.until(BEAT);
    assert_eq!(stage.held(), 0);
    stage.until(BEAT + 1);
    assert_eq!((stage.origin(), stage.held()), (Some(1.0), 1));
}

/// 境界を過ぎて押したものは、50 ms までは、その境界に数える。それを過ぎたら、次の境界。
#[test]
fn a_press_slightly_after_a_boundary_counts_for_it() {
    assert_eq!(LATE_TOLERANCE_NS, 50_000_000);
    for (after, origin) in [
        (0, Some(1.0)),
        (1, Some(1.0)),
        (50 * MS, Some(1.0)),
        (50 * MS + 1, None),
        (100 * MS, None),
    ] {
        let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
        stage.press(&launch(), BEAT + after, BEAT + after + 3 * MS);
        assert_eq!(stage.origin(), origin, "{after} フレーム後");
        assert_eq!(stage.queued(), origin.is_none().then(|| beats(2.0)));
    }
}

/// テンポが変わるのと同じ計画で届いても、押したのが境界の何秒あとかは、押したときのテンポで数える (レビュー #139)。
#[test]
fn the_tolerance_is_measured_on_the_time_line_that_was_playing_when_the_pad_was_pressed() {
    // 120 BPM で押し、20 ms 後に、別のテンポと一緒に届く。
    for bpm in [240.0, 60.0, 119.0] {
        for (after, late) in [
            (0, true),
            (40 * MS, true),
            (50 * MS, true),
            (60 * MS, false),
        ] {
            let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
            stage.until(BEAT + after + 20 * MS);
            run(&mut stage.session, &[Command::TempoSet { bpm }]);
            stage.press(&launch(), BEAT + after, BEAT + after + 20 * MS);
            assert_eq!(stage.origin(), late.then_some(1.0), "{bpm} BPM, {after}");
            assert_eq!(stage.queued(), (!late).then(|| beats(2.0)));
        }
    }
    // 変わってから届くまでに何度変わっても、押したときの時計で数える。
    for (after, late) in [(45 * MS, true), (55 * MS, false)] {
        let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
        for step in 1..=40 {
            stage.until(BEAT + after + step * MS);
            let bpm = 120.0 + f64::from(u8::try_from(step).unwrap());
            run(&mut stage.session, &[Command::TempoSet { bpm }]);
        }
        stage.press(&launch(), BEAT + after, BEAT + after + 41 * MS);
        assert_eq!(stage.origin().is_some(), late, "{after}");
    }
}

/// 遅れの上限も、実際にたった時間で数える: 届くまでにテンポが上がっても、間に合ったものを捨てない。
#[test]
fn the_limit_is_measured_in_the_time_that_really_passed() {
    for (arrives, origin) in [(250 * MS, Some(4.0)), (250 * MS + 1, None)] {
        for bpm in [240.0, 60.0] {
            let mut stage = Stage::rolling(LaunchQuantize::Bar, 480);
            stage.until(4 * BEAT + 100 * MS);
            run(&mut stage.session, &[Command::TempoSet { bpm }]);
            stage.press(&launch(), 4 * BEAT - MS, 4 * BEAT + arrives);
            assert_eq!(stage.origin(), origin, "{bpm}");
        }
    }
}

fn change(at: f64, bpm: f64) -> TempoChange {
    TempoChange {
        at: beats(at),
        bpm: Bpm::new(bpm).expect("a tempo"),
    }
}

/// 曲の途中でテンポが変わっても、押したのが境界の何秒あとかと、届くまでに何秒たったかは、そのとき動いていた時計で数える。
#[test]
fn a_late_press_is_counted_back_over_the_changes_of_the_song() {
    // 境界 (4 拍) の少し前、ちょうどそこ、少しあと (24 フレーム、48 ms) で変わる曲。変化の手前は 120 BPM なので、境界はいつも同じフレーム。
    for at in [4.0, 4.001, 4.096] {
        for bpm in [20.0, 60.0, 240.0, 999.0] {
            for (pressed, arrives, late) in [
                (4 * BEAT - MS, 250 * MS, true),
                (4 * BEAT - MS, 250 * MS + 1, false),
                (4 * BEAT, 60 * MS, true),
            ] {
                let mut stage = Stage::rolling(LaunchQuantize::Bar, 480);
                stage.changes = vec![change(at, bpm)];
                stage.press(&launch(), pressed, 4 * BEAT + arrives);
                let origin = late.then_some(4.0);
                assert_eq!(stage.origin(), origin, "{at} {bpm} {pressed} {arrives}");
            }
        }
        // 許す遅れ (50 ms) も。拍では、テンポしだいで何倍も違う。
        for (after, late) in [(50 * MS, true), (50 * MS + 1, false)] {
            let mut stage = Stage::rolling(LaunchQuantize::Bar, 77);
            stage.changes = vec![change(at, 60.0)];
            stage.press(&launch(), 4 * BEAT + after, 4 * BEAT + after + 3 * MS);
            assert_eq!(stage.origin(), late.then_some(4.0), "{at} {after}");
        }
    }
}

/// 押してから届くまでに、テンポの変わるフレームが、覚えておける数より多ければ、当て推量をせずに次の境界を待つ。
#[test]
fn a_press_from_before_more_changes_than_are_kept_waits_for_the_next_boundary() {
    // 境界のすぐあとから、20 フレームほどごとに変わる。
    for (count, origin) in [(250u32, Some(4.0)), (300, None)] {
        let mut stage = Stage::rolling(LaunchQuantize::Bar, 480);
        stage.changes = (1..=count)
            .map(|step| TempoChange {
                at: Beats::from_ticks(4 * TICKS_PER_BEAT + u64::from(step) * 8_064),
                ..change(4.0, 120.0 + f64::from(step % 2))
            })
            .collect();
        stage.press(&launch(), 4 * BEAT - MS, 4 * BEAT + 200 * MS);
        assert_eq!(stage.origin(), origin, "{count}");
        assert_eq!(stage.queued(), origin.is_none().then(|| beats(8.0)));
    }
}

/// 覚えていないところを、覚えているいちばん古いところで代えない: 代えると、押したあとに来た別の境界 (5 拍) から始まる。
#[test]
fn a_forgotten_press_does_not_count_for_a_boundary_that_came_after_it() {
    // 4 拍から 480 BPM ほど (1 拍が 125 ms) で、5 拍までに 300 回変わる。
    let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
    stage.changes = (0..300u32)
        .map(|step| change(4.0 + f64::from(step) / 400.0, 480.0 + f64::from(step % 2)))
        .collect();
    stage.press(&launch(), 4 * BEAT - MS, 4 * BEAT + 200 * MS);
    assert_eq!(stage.origin(), None);
    assert_eq!(stage.queued(), Some(beats(6.0)));
}

/// 境界が、変化を越えるフレームの中にあれば、そのフレームから数える。前のテンポのまま数えると、1 フレーム遅い。
#[test]
fn a_boundary_inside_the_frame_of_a_change_is_counted_from_that_frame() {
    // 境界の 100 tick 手前で 999 BPM になるので、境界は 1 フレーム早い。
    for (arrives, origin) in [(250 * MS - 1, Some(4.0)), (250 * MS, None)] {
        let mut stage = Stage::rolling(LaunchQuantize::Bar, 480);
        stage.changes = vec![TempoChange {
            at: Beats::from_ticks(4 * TICKS_PER_BEAT - 100),
            ..change(4.0, 999.0)
        }];
        stage.press(&launch(), 4 * BEAT - MS, 4 * BEAT + arrives);
        assert_eq!(stage.origin(), origin, "{arrives}");
    }
}

/// 間隔が短ければ、許す遅れも短い (間隔の 1/4): 次の境界のために押したものを、前の境界に数えない。
#[test]
fn the_tolerance_never_exceeds_a_quarter_of_the_interval() {
    // 999 BPM では 1 拍が 60 ms、1/4 は 15 ms。
    for (after, late) in [(14 * MS, true), (16 * MS, false)] {
        let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
        run(&mut stage.session, &[Command::TempoSet { bpm: 999.0 }]);
        let beat = usize::try_from(u64::from(SR) * 60 / 999).unwrap() + 1;
        stage.press(&launch(), beat + after, beat + after + MS);
        assert_eq!(stage.origin().is_some(), late);
    }
}

/// 届くのが遅すぎたら (250 ms より後)、頭を大きく失うので、次の境界を待つ。
#[test]
fn a_press_that_arrives_much_too_late_waits_for_the_next_boundary() {
    assert_eq!(LATE_LIMIT_NS, 250_000_000);
    for (arrives, origin) in [(250 * MS, Some(4.0)), (250 * MS + 1, None)] {
        let mut stage = Stage::rolling(LaunchQuantize::Bar, 480);
        stage.press(&launch(), 4 * BEAT - MS, 4 * BEAT + arrives);
        assert_eq!(stage.origin(), origin);
        assert_eq!(stage.queued(), origin.is_none().then(|| beats(8.0)));
    }
}

/// 画面と CLI の依頼には、押した時刻がない: 境界の 1 フレーム後に届けば、次の境界。書き出し (時計なし) も同じ。
#[test]
fn a_request_without_a_press_time_is_decided_where_it_arrives() {
    let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
    stage.until(BEAT + 1);
    run(&mut stage.session, &[launch()]);
    stage.until(BEAT + 2);
    assert_eq!((stage.origin(), stage.queued()), (None, Some(beats(2.0))));

    let mut silent = song(LaunchQuantize::Quarter);
    run(&mut silent, &[Command::TransportStart]);
    let plan = |s: &Session| RenderPlan::new(Generation::FIRST, s.project(), s.runtime(), SR);
    let mut engine = Engine::new(SR);
    engine.render(&plan(&silent), &mut vec![0.0; (BEAT + 1) * 2]);
    silent.press(&launch(), time(BEAT)).unwrap();
    engine.render(&plan(&silent), &mut [0.0; 2]);
    let launches = engine.launches();
    let lane = launches.lanes.iter().flatten().next().unwrap().lane;
    assert_eq!(lane.queued.map(|mark| mark.beat), Some(beats(2.0)));
}

/// 停止も同じ境界に数える。もう過ぎているので、すぐに止める。
#[test]
fn a_late_stop_stops_at_once() {
    let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
    run(&mut stage.session, &[launch()]);
    stage.until(BEAT / 2);
    assert_eq!(stage.held(), 1);
    stage.press(&stop(), 4 * BEAT - MS, 4 * BEAT + 5 * MS);
    assert_eq!((stage.origin(), stage.queued()), (None, None));
    assert_eq!(stage.held(), 0);
}

/// 止まっている曲と、そろえない設定では、押した時刻があっても、受け取ったところから: 遅れを取り戻す境界がない。
#[test]
fn a_press_without_a_boundary_starts_where_it_arrives() {
    // そろえない: 届いた位置が、クリップの頭。
    let mut stage = Stage::rolling(LaunchQuantize::None, 480);
    stage.press(&launch(), BEAT, BEAT + 10 * MS);
    let origin = stage.origin().unwrap();
    assert!((origin - 1.02).abs() < 1e-6, "{origin}");
    assert_eq!(stage.held(), 1);
    // 止まっている曲: 起動が曲を動かし、押した時刻が前の再生の中でも、止まっていた位置の前の境界から始まる。
    let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
    stage.until(BEAT + BEAT / 2);
    run(&mut stage.session, &[Command::TransportStop]);
    stage.until(2 * BEAT);
    stage.press(&launch(), BEAT / 2, 2 * BEAT + 5 * MS);
    assert_eq!((stage.origin(), stage.held()), (Some(1.0), 1));
}

/// 短い周期のフォローアクションの途中で、遅れて届いた起動: 境界に数えたあとは、通り過ぎた倍数を起こさず、次の倍数から続く。
#[test]
fn a_late_press_restarts_a_short_follow_action_from_the_boundary() {
    let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
    run(
        &mut stage.session,
        &[
            Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: 0.25,
            },
            Command::ClipSetFollow {
                track: 1.into(),
                scene: 1.into(),
                count: 1,
                unit: FollowUnit::Loops,
                a: FollowDeed::Again,
                chance_a: 1,
                b: FollowDeed::Nothing,
                chance_b: 0,
            },
            launch(),
        ],
    );
    stage.until(4 * BEAT);
    // 拍 4 の直前に押し、間隔 (125 ms) を 1 つ過ぎてから届く。
    stage.press(&launch(), 4 * BEAT - MS, 4 * BEAT + 130 * MS);
    let origin = stage.origin().unwrap();
    assert!((origin - 4.0).abs() < 1e-9, "{origin}");
    stage.until(4 * BEAT + 250 * MS);
    assert_eq!(stage.origin(), Some(4.0), "次の倍数の手前");
    stage.until(4 * BEAT + 250 * MS + 1);
    assert_eq!(stage.origin(), Some(4.5));
}

/// 折り返しは、待っている依頼が起きるところ: 折り返しの前に押したものは、折り返したあとに届いても、ループの頭に数える。
#[test]
fn a_press_just_before_the_loop_wraps_counts_for_the_wrap() {
    for (pressed, origin) in [
        (3 * BEAT - MS, Some(0.5)),
        (3 * BEAT + 10 * MS, Some(0.5)),
        (3 * BEAT + 60 * MS, None),
    ] {
        let mut stage = Stage::rolling(LaunchQuantize::Bar, 480);
        run(
            &mut stage.session,
            &[
                Command::LoopSet {
                    start: SongPosition::Beats(0.5),
                    end: SongPosition::Beats(3.0),
                },
                Command::LoopSetEnabled { enabled: true },
            ],
        );
        stage.press(&launch(), pressed, 3 * BEAT + 70 * MS);
        assert_eq!(stage.origin(), origin, "{pressed}");
    }
}

/// 頭出しで飛び越えた境界には数えない: 頭出しの前に押した時刻は、頭出しの先の位置に写さない。
#[test]
fn a_seek_does_not_turn_an_early_press_into_a_late_one() {
    let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
    stage.until(BEAT / 2);
    run(
        &mut stage.session,
        &[Command::TransportSeek {
            position: SongPosition::Beats(8.01),
        }],
    );
    stage.until(BEAT / 2 + 5 * MS);
    stage.press(&launch(), BEAT / 2 - 20 * MS, BEAT / 2 + 6 * MS);
    assert_eq!((stage.origin(), stage.queued()), (None, Some(beats(9.0))));
}

/// 戻る頭出しでも同じ。頭出しの前にテンポが変わっていても、頭出しの前に押した時刻は、着いたところとして数える。
#[test]
fn a_press_before_a_seek_back_counts_from_where_the_seek_landed() {
    let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
    stage.until(4 * BEAT);
    run(&mut stage.session, &[Command::TempoSet { bpm: 121.0 }]);
    stage.until(4 * BEAT + BEAT / 2);
    let position = SongPosition::Beats(2.0);
    run(&mut stage.session, &[Command::TransportSeek { position }]);
    stage.until(4 * BEAT + BEAT / 2 + 5 * MS);
    let pressed = 4 * BEAT + BEAT / 2 - 20 * MS;
    stage.press(&launch(), pressed, 4 * BEAT + BEAT / 2 + 6 * MS);
    assert_eq!((stage.origin(), stage.queued()), (Some(2.0), None));
}

/// 止まっていた曲を始めたところも同じ: 始める前の位置にあった境界には数えない。
#[test]
fn a_press_right_after_the_song_starts_does_not_reach_behind_the_start() {
    let mut stage = Stage::rolling(LaunchQuantize::Quarter, 480);
    stage.until(BEAT + 5 * MS);
    run(&mut stage.session, &[Command::TransportStop]);
    stage.until(BEAT + BEAT / 2);
    run(&mut stage.session, &[Command::TransportStart]);
    stage.until(BEAT + BEAT / 2 + 5 * MS);
    stage.press(&launch(), BEAT + BEAT / 2, BEAT + BEAT / 2 + 6 * MS);
    assert_eq!((stage.origin(), stage.queued()), (None, Some(beats(2.0))));
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// いつ押して、いつ届いても、起きる境界は「押した位置 - 許す遅れ」と同じか後ろの最初の境界で (間に合う限り)、
    /// ブロックの切り方によらない。
    #[test]
    fn the_boundary_depends_only_on_when_the_pad_was_pressed(
        pressed in BEAT..3 * BEAT,
        delay in 0..200 * MS,
        blocks in (1usize..3000, 1usize..3000),
    ) {
        let play = |block| {
            let mut stage = Stage::rolling(LaunchQuantize::Quarter, block);
            stage.press(&launch(), pressed, pressed + delay);
            stage.until(6 * BEAT);
            stage
        };
        let (one, other) = (play(blocks.0), play(blocks.1));
        let expected = (pressed - 50 * MS).div_ceil(BEAT);
        prop_assert_eq!(one.origin(), Some(expected as f64));
        let bits = |stage: &Stage| stage.out.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        prop_assert!(bits(&one) == bits(&other));
    }
}
