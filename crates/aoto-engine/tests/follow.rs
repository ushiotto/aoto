//! フォローアクションの契約 (`aoto_engine::launch`): クリップの時計が決めたフレームちょうどで移り、制御側の答えを待たず、
//! ブロックの切り方にも、計画の取り替えにも、流れの開き直しにもよらない。
//!
//! 240 BPM・48 kHz なので、1 拍は 12,000 フレームちょうど。

#![cfg(test)]

use aoto_core::{
    Beats, ClipId, ClipOrigin, Command, DeviceKind, FollowDeed, FollowUnit, Generation, LaunchMode,
    LaunchQuantize, SampleFrame, Session, SongPosition, TrackId, MAX_TRACKS,
};
use aoto_engine::launch::{Active, Launches};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{render_offline, Engine};
use proptest::prelude::*;

const SR: u32 = 48_000;
const BEAT: usize = 12_000;
/// クリップの置き場 (シーン)。4 は空きで、組は 1〜3 と 5〜6。
const SCENES: [usize; 5] = [1, 2, 3, 5, 6];

type Deed = FollowDeed<aoto_core::ClipRef>;

fn run(s: &mut Session, commands: &[Command]) {
    for command in commands {
        s.dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn with(s: &Session, commands: &[Command]) -> Session {
    let mut s = s.clone();
    run(&mut s, commands);
    s
}

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

fn quantize(quantize: LaunchQuantize) -> Command {
    Command::LaunchSetQuantize { quantize }
}

fn seek(beats: f64) -> Command {
    Command::TransportSeek {
        position: SongPosition::Beats(beats),
    }
}

fn clear(scene: usize) -> Command {
    Command::ClipClear {
        track: 1.into(),
        scene: scene.into(),
    }
}

fn seed(seed: u32) -> Command {
    Command::FollowSetSeed { seed }
}

fn to(scene: usize) -> Deed {
    FollowDeed::Clip { clip: scene.into() }
}

/// トラック 1 の `scene` が、`count` 拍ごとに `a` をする。
fn after(scene: usize, count: u16, a: Deed) -> Command {
    either(1, scene, count, (a, 1), (FollowDeed::Nothing, 0))
}

fn either(track: usize, scene: usize, count: u16, a: (Deed, u8), b: (Deed, u8)) -> Command {
    Command::ClipSetFollow {
        track: track.into(),
        scene: scene.into(),
        count,
        unit: FollowUnit::Beats,
        a: a.0,
        chance_a: a.1,
        b: b.0,
        chance_b: b.1,
    }
}

fn no_follow(scene: usize) -> Command {
    Command::ClipClearFollow {
        track: 1.into(),
        scene: scene.into(),
    }
}

/// `tracks` 本のトラックに、クリップが 5 つずつ ([`SCENES`])。どれも 1 拍 (クリップ 3 だけ 0.75 拍) で、高さが違う。
/// 待たずに起動し、曲は止まっている。
fn grid(tracks: usize) -> Session {
    let mut s = Session::default();
    run(
        &mut s,
        &[
            Command::TempoSet { bpm: 240.0 },
            quantize(LaunchQuantize::None),
        ],
    );
    for scene in 1..=6usize {
        let name = format!("S{scene}");
        run(&mut s, &[Command::SceneAdd { name }]);
    }
    for track in 1..=tracks {
        let name = format!("T{track}");
        run(&mut s, &[Command::TrackAdd { name }]);
        for (scene, pitch) in SCENES.into_iter().zip(40u8..) {
            let (track, scene) = (track.into(), scene.into());
            run(
                &mut s,
                &[
                    Command::ClipSet {
                        track,
                        scene,
                        name: format!("C{scene}"),
                    },
                    Command::ClipSetLength {
                        track,
                        scene: scene.into(),
                        beats: if pitch == 42 { 0.75 } else { 1.0 },
                    },
                ],
            );
            for (start, length, up) in [(0.0, 0.6, 0), (0.5, 0.2, 12)] {
                run(
                    &mut s,
                    &[Command::NoteAdd {
                        track,
                        scene: scene.into(),
                        pitch: pitch + up,
                        start,
                        length,
                        velocity: 100,
                    }],
                );
            }
        }
    }
    s
}

fn plan(s: &Session) -> RenderPlan {
    RenderPlan::new(Generation::FIRST, s.project(), s.runtime(), SR)
}

fn bits(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<u32> {
    let mut out = vec![0.0f32; frames * 2];
    engine.render(plan, &mut out);
    out.iter().map(|x| x.to_bits()).collect()
}

/// `(届くフレーム, セッション)` の台本を、`cut` フレームごとに切って `frames` フレームぶん鳴らす。
fn play(script: &[(usize, &Session)], frames: usize, cut: usize) -> (Vec<u32>, Engine) {
    let mut engine = Engine::new(SR);
    let mut out = Vec::new();
    for (index, (at, s)) in script.iter().enumerate() {
        let end = script.get(index + 1).map_or(frames, |(next, _)| *next);
        let plan = plan(s);
        let mut at = *at;
        while at < end {
            let next = ((at / cut + 1) * cut).min(end);
            out.extend(bits(&mut engine, &plan, next - at));
            at = next;
        }
    }
    (out, engine)
}

fn active(engine: &Engine, s: &Session, track: usize) -> Option<Active> {
    let id: TrackId = s.project().tracks[track - 1].id;
    let launches = engine.launches();
    let mut lanes = launches.lanes.iter().flatten();
    lanes.find(|lane| lane.track == id)?.lane.source.active()
}

/// トラック 1 で鳴っているクリップのシーン (止まっていれば 0)。`root` は、起動したシーン。
fn scene_of(engine: &Engine, s: &Session, root: usize) -> usize {
    let Some(active) = active(engine, s, 1) else {
        return 0;
    };
    let Some(moved) = active.moved else {
        return root;
    };
    let slots = s.project().tracks[0].clips.iter();
    let place = slots
        .map(|slot| slot.as_ref().map(|clip| clip.id))
        .position(|id| id == Some(moved));
    place.expect("a clip on the track") + 1
}

/// `root` を起動してから、拍の途中 (0.5 拍ずつ) で鳴っているシーン。
fn walk(s: &Session, root: usize, beats: usize) -> Vec<usize> {
    let s = with(s, &[launch(1, root)]);
    let plan = plan(&s);
    let mut engine = Engine::new(SR);
    bits(&mut engine, &plan, BEAT / 2);
    let mut seen = Vec::new();
    for _ in 0..beats {
        seen.push(scene_of(&engine, &s, root));
        bits(&mut engine, &plan, BEAT);
    }
    seen
}

fn beats(value: f64) -> Beats {
    Beats::from_f64(value).expect("beats")
}

#[test]
fn each_action_goes_where_its_name_says() {
    let base = grid(1);
    let all = |a: Deed| -> Session {
        let commands = SCENES.map(|scene| after(scene, 1, a));
        with(&base, &commands)
    };
    for (deed, root, expected) in [
        (FollowDeed::Nothing, 2, [2, 2, 2, 2, 2]),
        (FollowDeed::Again, 2, [2, 2, 2, 2, 2]),
        (FollowDeed::Stop, 2, [2, 0, 0, 0, 0]),
        (FollowDeed::Next, 1, [1, 2, 3, 1, 2]),
        (FollowDeed::Next, 5, [5, 6, 5, 6, 5]),
        (FollowDeed::Previous, 2, [2, 1, 3, 2, 1]),
        (FollowDeed::First, 3, [3, 1, 1, 1, 1]),
        (FollowDeed::Last, 1, [1, 3, 3, 3, 3]),
        (to(6), 1, [1, 6, 6, 6, 6]),
    ] {
        assert_eq!(walk(&all(deed), root, 5), expected, "{deed:?}");
    }
    // 移った先に設定がなければ、そこで鳴り続ける。
    let once = with(&base, &[after(1, 2, FollowDeed::Next)]);
    assert_eq!(walk(&once, 1, 5), [1, 1, 2, 2, 2]);
    // 組の中の全部に行き、「ほかの」は、続けて同じものにならない。
    let any = walk(&all(FollowDeed::Any), 1, 60);
    assert!([1, 2, 3].iter().all(|scene| any.contains(scene)));
    assert!(any.iter().all(|scene| *scene <= 3));
    assert!(any.windows(2).any(|pair| pair[0] == pair[1]));
    let other = walk(&all(FollowDeed::Other), 5, 60);
    assert!(other.windows(2).all(|pair| pair[0] != pair[1]));
    let other = walk(&all(FollowDeed::Other), 1, 60);
    assert!(other.windows(2).all(|pair| pair[0] != pair[1]));
    assert!([1, 2, 3].iter().all(|scene| other.contains(scene)));
}

/// 移るのは、その拍のフレームちょうどで、移った先は頭から鳴る: 同じフレームに、待たない起動が届いたのと 1 ビットも違わない。
#[test]
fn a_move_sounds_exactly_like_a_launch_on_that_frame() {
    let base = grid(1);
    let follows = with(
        &base,
        &[
            after(1, 2, FollowDeed::Next),
            after(2, 1, FollowDeed::Again),
            launch(1, 1),
        ],
    );
    let first = with(&base, &[launch(1, 1)]);
    let second = with(&first, &[launch(1, 2)]);
    let third = with(&second, &[launch(1, 2)]);
    let fourth = with(&third, &[launch(1, 2)]);
    let script = [
        (0, &first),
        (2 * BEAT, &second),
        (3 * BEAT, &third),
        (4 * BEAT, &fourth),
    ];
    let total = 9 * BEAT / 2;
    let (expected, _) = play(&script, total, total);
    assert!(expected.iter().any(|x| *x != 0));
    for cut in [total, BEAT, 512, 77, 1] {
        let (heard, engine) = play(&[(0, &follows)], total, cut);
        assert!(heard == expected, "{cut} フレームずつ");
        let active = active(&engine, &follows, 1).expect("active");
        assert_eq!((active.launch, active.step), (1, 3));
        assert_eq!(active.origin, ClipOrigin::at(beats(4.0)));
    }
}

/// 止まったあとは、発音を離して無音になる。曲は進み続け、もう一度起動すれば鳴る。
#[test]
fn a_stop_action_silences_the_track_and_leaves_the_song_running() {
    let s = with(&grid(1), &[after(1, 1, FollowDeed::Stop), launch(1, 1)]);
    let (heard, engine) = play(&[(0, &s)], 3 * BEAT, 512);
    assert!(heard[BEAT..2 * BEAT].iter().any(|x| *x != 0));
    assert!(heard[(BEAT + BEAT / 2) * 2..].iter().all(|x| *x == 0));
    assert_eq!((active(&engine, &s, 1), engine.held().count()), (None, 0));
    assert!(engine.is_rolling());
    let mut again = s.clone();
    again.settle_launches(&engine.launches().report(), false);
    assert_eq!(again.runtime().playing(), []);
    let again = with(&again, &[launch(1, 1)]);
    let (_, engine) = play(&[(0, &s), (2 * BEAT, &again)], 2 * BEAT + 10, 512);
    assert_eq!(engine.held().count(), 1);
}

/// 「何もしない」は、音に触らない: 設定がないのと 1 ビットも違わず、起きた数だけが進む。
#[test]
fn doing_nothing_changes_nothing_that_is_heard() {
    let plain = with(&grid(1), &[launch(1, 3)]);
    let nothing = with(&grid(1), &[after(3, 1, FollowDeed::Nothing), launch(1, 3)]);
    let (expected, _) = play(&[(0, &plain)], 6 * BEAT, 512);
    let (heard, engine) = play(&[(0, &nothing)], 6 * BEAT, 512);
    assert!(heard == expected, "音が変わりました");
    let active = active(&engine, &nothing, 1).expect("active");
    assert_eq!((active.step, active.moved), (5, None));
    assert_eq!(active.done, beats(5.0));
}

/// 同じフレームなら、利用者の依頼が勝つ。依頼がまだ先を待っていれば、フォローアクションはそれまで続き、依頼は自分の境界で起きる。
#[test]
fn a_request_wins_on_the_same_frame_and_waits_while_actions_go_on() {
    let base = with(
        &grid(1),
        &[
            after(1, 1, FollowDeed::Next),
            after(2, 1, FollowDeed::Next),
            after(3, 1, FollowDeed::Next),
            launch(1, 1),
        ],
    );
    let same = with(&base, &[quantize(LaunchQuantize::Quarter), launch(1, 5)]);
    let (_, engine) = play(&[(0, &base), (100, &same)], BEAT + 1, 512);
    let heard = active(&engine, &same, 1).expect("active");
    assert_eq!((heard.launch, heard.moved, heard.step), (2, None, 0));
    assert_eq!(engine.work().follows, 0);

    let later = with(&base, &[quantize(LaunchQuantize::Bar), launch(1, 5)]);
    let script = [(0, &base), (100, &later)];
    for (frames, scene) in [(BEAT + 1, 2), (3 * BEAT + 1, 1)] {
        let (_, engine) = play(&script, frames, 512);
        assert_eq!(scene_of(&engine, &later, 1), scene);
        assert_eq!(
            engine.launches().lanes[0]
                .expect("lane")
                .lane
                .queued
                .map(|q| q.launch),
            Some(2)
        );
    }
    let (_, engine) = play(&script, 4 * BEAT + 1, 512);
    let heard = active(&engine, &later, 1).expect("active");
    assert_eq!(
        (heard.launch, heard.origin),
        (2, ClipOrigin::at(beats(4.0)))
    );

    // 停止の依頼も同じ。
    let stop = with(
        &base,
        &[
            quantize(LaunchQuantize::Quarter),
            Command::TrackStop { track: 1.into() },
        ],
    );
    let (_, engine) = play(&[(0, &base), (100, &stop)], BEAT + 1, 512);
    assert_eq!(active(&engine, &stop, 1), None);
}

/// toggle のクリップを押して止める依頼は、待っているあいだに別のクリップへ移っていても、その演奏を止める。
#[test]
fn withdrawing_a_launch_stops_wherever_it_has_moved_to() {
    let mut s = with(
        &grid(1),
        &[
            after(1, 1, FollowDeed::Next),
            after(2, 1, FollowDeed::Next),
            Command::ClipSetLaunchMode {
                track: 1.into(),
                scene: 2.into(),
                mode: LaunchMode::Toggle,
            },
            launch(1, 1),
        ],
    );
    let (_, engine) = play(&[(0, &s)], BEAT + 100, 512);
    s.settle_launches(&engine.launches().report(), false);
    let base = s.clone();
    let off = with(&s, &[quantize(LaunchQuantize::Bar), launch(1, 2)]);
    let script = [(0, &base), (BEAT + 100, &off)];
    let (_, engine) = play(&script, 3 * BEAT, 512);
    assert_eq!(scene_of(&engine, &off, 1), 3);
    let (_, engine) = play(&script, 4 * BEAT + 1, 512);
    assert_eq!(active(&engine, &off, 1), None);
}

/// 移った先が消えて、1 つも計画が届かないうちに戻っても、止まる。起動したクリップが消えただけなら、続く。
/// 移った先でないクリップが消えても、続く。
#[test]
fn removing_a_clip_stops_only_the_clip_that_sounds_even_if_it_comes_back_at_once() {
    let base = with(&grid(1), &[after(1, 1, FollowDeed::Next), launch(1, 1)]);
    let at = BEAT + 100;
    for (scene, sounds) in [(1, true), (2, false), (3, true)] {
        let cleared = with(&base, &[clear(scene)]);
        let restored = with(&cleared, &[Command::Undo]);
        for script in [
            vec![(0, &base), (at, &cleared)],
            vec![(0, &base), (at, &restored)],
            vec![(0, &base), (at, &cleared), (at + 100, &restored)],
        ] {
            let last = script.last().expect("a plan").1;
            let (_, engine) = play(&script, at + 200, 512);
            assert_eq!(active(&engine, last, 1).is_some(), sounds, "{scene}");
        }
    }
    // 置き換えも、消したのと同じ。戻ったあとで移っていく先としては、また使える。
    let replaced = with(
        &base,
        &[Command::ClipSet {
            track: 1.into(),
            scene: 2.into(),
            name: "new".to_owned(),
        }],
    );
    let (_, engine) = play(&[(0, &base), (at, &replaced)], at + 1, 512);
    assert_eq!(active(&engine, &replaced, 1), None);
    let early = with(&base, &[clear(2), Command::Undo]);
    let (_, engine) = play(&[(0, &base), (100, &early)], at, 512);
    assert_eq!(scene_of(&engine, &early, 1), 2);
}

/// トラックごと消えて戻ったときは、移った先でも止まる。
#[test]
fn removing_the_track_ends_the_performance() {
    let base = with(&grid(1), &[after(1, 1, FollowDeed::Next), launch(1, 1)]);
    let restored = with(
        &base,
        &[Command::TrackRemove { track: 1.into() }, Command::Undo],
    );
    let (heard, engine) = play(&[(0, &base), (BEAT + 100, &restored)], 2 * BEAT, 512);
    assert_eq!(active(&engine, &restored, 1), None);
    assert!(heard[(BEAT + 100) * 2..].iter().all(|x| *x == 0));
}

/// 移ったことを制御側がまだ知らないうちに、設定がすべて消えても、移った先は鳴り続ける。
#[test]
fn taking_the_action_away_leaves_the_moved_clip_playing() {
    let base = with(&grid(1), &[after(1, 1, FollowDeed::Next), launch(1, 1)]);
    for edit in [no_follow(1), Command::Undo] {
        let mut s = base.clone();
        run(&mut s, &[edit]);
        let (_, engine) = play(&[(0, &base), (BEAT + 100, &s)], 3 * BEAT + 100, 512);
        assert_eq!(scene_of(&engine, &s, 1), 2);
        // 起きる前に消せば、起きない。
        let (_, engine) = play(&[(0, &base), (BEAT - 1, &s)], 3 * BEAT, 512);
        assert_eq!(scene_of(&engine, &s, 1), 1);
    }
}

/// 鳴っているあいだに間隔を変えると、クリップの頭から数えた、いまより後ろの最初の倍数で起きる。通り過ぎたぶんは起きない。
#[test]
fn changing_the_interval_counts_again_from_the_head_of_the_clip() {
    let base = with(&grid(1), &[after(1, 8, FollowDeed::Next), launch(1, 1)]);
    let at = 5 * BEAT / 2;
    for (count, moves) in [(1, 3), (2, 4), (4, 4), (5, 5), (3, 3)] {
        let edited = with(&base, &[after(1, count, FollowDeed::Next)]);
        let script = [(0, &base), (at, &edited)];
        let (_, engine) = play(&script, moves * BEAT, 512);
        assert_eq!(scene_of(&engine, &edited, 1), 1, "{count} 拍");
        let (_, engine) = play(&script, moves * BEAT + 1, 512);
        assert_eq!(scene_of(&engine, &edited, 1), 2, "{count} 拍");
    }
    // 長さを変えると、「回」の間隔も変わる。
    let loops = |count| Command::ClipSetFollow {
        track: 1.into(),
        scene: 1.into(),
        count,
        unit: FollowUnit::Loops,
        a: FollowDeed::Next,
        chance_a: 1,
        b: FollowDeed::Nothing,
        chance_b: 0,
    };
    let base = with(&grid(1), &[loops(4), launch(1, 1)]);
    let longer = with(
        &base,
        &[Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: 1.5,
        }],
    );
    let (_, engine) = play(&[(0, &base), (at, &longer)], 6 * BEAT, 512);
    assert_eq!(scene_of(&engine, &longer, 1), 1);
    let (_, engine) = play(&[(0, &base), (at, &longer)], 6 * BEAT + 1, 512);
    assert_eq!(scene_of(&engine, &longer, 1), 2);
}

/// もう起きた倍数では、計画を取り替えても、流れを開き直しても、2 度は起きない。
#[test]
fn an_action_is_taken_once_per_beat_it_falls_on() {
    let s = with(&grid(1), &[after(1, 1, FollowDeed::Nothing), launch(1, 1)]);
    let mut engine = Engine::new(SR);
    for frames in [BEAT, 1, 0, 1] {
        bits(&mut engine, &plan(&s), frames);
    }
    assert_eq!(active(&engine, &s, 1).expect("active").step, 1);
    // 1 拍が 1 フレームに満たない端数を残すテンポでも。
    let slow = with(&s, &[Command::TempoSet { bpm: 137.0 }]);
    let mut engine = Engine::new(SR);
    for _ in 0..90_000 {
        bits(&mut engine, &plan(&slow), 1);
        if engine.position().get().is_multiple_of(7) {
            let mut next = Engine::new(SR);
            next.resume(&engine.resume_point().expect("resume"));
            engine = next;
        }
        if engine.position().get() < 21_000 {
            // 最初の拍までは、まとめて進める。
            bits(&mut engine, &plan(&slow), 1_000);
        }
        if engine.position().get() > 45_000 {
            break;
        }
    }
    assert_eq!(active(&engine, &slow, 1).expect("active").step, 2);
}

/// 頭出しは、鳴っているクリップを曲の頭から鳴っていたことにする。ちょうど倍数の拍へ移っても、そこでは起きず、次の倍数で起きる。
#[test]
fn a_seek_keeps_the_clip_and_waits_for_the_next_multiple() {
    let base = with(
        &grid(1),
        &[
            after(1, 2, FollowDeed::Next),
            after(2, 4, FollowDeed::Next),
            launch(1, 1),
        ],
    );
    // 半拍いくつで、次の倍数に着くか。
    for (position, halves) in [(8.0, 8), (9.5, 5), (0.0, 8)] {
        let sought = with(&base, &[seek(position)]);
        let at = 2 * BEAT + 100;
        let script = [(0, &base), (at, &sought)];
        let frames = at + halves * BEAT / 2;
        let (_, engine) = play(&script, frames, 512);
        assert_eq!(scene_of(&engine, &sought, 1), 2, "{position}");
        let (_, engine) = play(&script, frames + 1, 512);
        assert_eq!(scene_of(&engine, &sought, 1), 3, "{position}");
    }
}

/// 止めているあいだと、カウントインのあいだは、起きない。始めれば、残りの長さだけ鳴ってから起きる。
#[test]
fn a_stopped_song_and_a_count_in_take_no_action() {
    let base = with(&grid(1), &[after(1, 1, FollowDeed::Next), launch(1, 1)]);
    let stopped = with(&base, &[Command::TransportStop]);
    let counted = with(
        &stopped,
        &[Command::CountInSet { bars: 1 }, Command::TransportStart],
    );
    let (half, bar) = (BEAT / 2, 4 * BEAT);
    let script = [(0, &base), (half, &stopped), (5 * BEAT, &counted)];
    let start = 5 * BEAT + bar;
    let (_, engine) = play(&script, start + half, 512);
    assert_eq!(scene_of(&engine, &counted, 1), 1);
    let (_, engine) = play(&script, start + half + 1, 512);
    assert_eq!(scene_of(&engine, &counted, 1), 2);
}

/// 止まっている曲の起動が、曲を境界まで戻しても、鳴っていたクリップの時計で数える。
#[test]
fn an_aligned_start_goes_back_through_the_same_beats() {
    let base = with(
        &grid(2),
        &[
            quantize(LaunchQuantize::Bar),
            either(1, 1, 3, (FollowDeed::Nothing, 1), (FollowDeed::Next, 0)),
            launch(1, 1),
        ],
    );
    let stopped = with(&base, &[Command::TransportStop]);
    let other = with(&stopped, &[launch(2, 1)]);
    // 3 拍めで 1 度起き、3.5 拍で止めて、曲の頭へ戻って始まる: 3 拍めを、もう 1 度通る。
    let script = [(0, &base), (7 * BEAT / 2, &stopped), (4 * BEAT, &other)];
    let (_, engine) = play(&script, 7 * BEAT + 1, 512);
    let heard = active(&engine, &other, 1).expect("active");
    assert_eq!((heard.origin, heard.step), (ClipOrigin::SONG_START, 2));
}

/// ミュートしているあいだも進む。ミュートを外すと、進んだ先が聞こえる。
#[test]
fn a_muted_track_keeps_moving() {
    let base = with(&grid(1), &[after(1, 1, FollowDeed::Next), launch(1, 1)]);
    let muted = with(
        &base,
        &[Command::TrackSetMute {
            track: 1.into(),
            muted: true,
        }],
    );
    let (heard, engine) = play(&[(0, &muted)], BEAT + 1, 512);
    assert!(heard.iter().all(|x| *x == 0));
    assert_eq!(scene_of(&engine, &muted, 1), 2);
}

/// 別の文書を開くと、移った先も、起きた数も残らない。
#[test]
fn opening_another_document_forgets_the_performance() {
    let s = with(&grid(1), &[after(1, 1, FollowDeed::Next), launch(1, 1)]);
    let (_, mut engine) = play(&[(0, &s)], BEAT + 100, 512);
    let other = RenderPlan::new(Generation::FIRST.next(), s.project(), s.runtime(), SR);
    bits(&mut engine, &other, 100);
    let heard = active(&engine, &s, 1).expect("active");
    assert_eq!((heard.moved, heard.step), (None, 0));
}

fn wandering(tracks: usize) -> Session {
    let mut s = grid(tracks);
    for track in 1..=tracks {
        for scene in SCENES {
            let (a, b) = ((FollowDeed::Any, 60), (FollowDeed::Nothing, 40));
            run(&mut s, &[either(track, scene, 1, a, b)]);
        }
        run(&mut s, &[launch(track, 1)]);
    }
    s
}

/// 同じ種なら同じ演奏で、書き出しても、起動中のアプリの状態から書き出しても、同じ音になる。種が違えば、違う演奏になる。
#[test]
fn a_seed_names_one_performance_live_and_rendered() {
    let s = wandering(2);
    let total = 24 * BEAT;
    let (live, engine) = play(&[(0, &s)], total, 512);
    let offline = |s: &Session| -> Vec<u32> {
        let out = render_offline(s.project(), s.runtime(), SR, total);
        out.iter().map(|x| x.to_bits()).collect()
    };
    assert!(offline(&s) == live, "書き出しが、鳴らした音と違います");
    // 演奏の途中で書き出しても、起動からの演奏が、頭から書き出される。
    let mut later = s.clone();
    later.settle_launches(&engine.launches().report(), false);
    assert_ne!(later.runtime().requests()[0].moved, None);
    assert!(
        offline(&later) == live,
        "演奏の途中からの書き出しが、起動からの演奏と違います"
    );
    assert!(
        offline(&with(&s, &[seed(1)])) != live,
        "種を変えても、同じ演奏です"
    );
    // 2 本のトラックは、別々に選ぶ。
    let [one, two] = [1, 2].map(|track| active(&engine, &s, track).expect("active"));
    assert_eq!(one.step, two.step);
    let scenes = |track: usize| -> Vec<Option<ClipId>> {
        let plan = plan(&s);
        let mut engine = Engine::new(SR);
        let mut seen = Vec::new();
        for _ in 0..24 {
            bits(&mut engine, &plan, BEAT);
            let moved = active(&engine, &s, track).expect("active").moved;
            let clips = s.project().tracks[track - 1].clips.iter().flatten();
            seen.push(clips.map(|clip| clip.id).position(|id| Some(id) == moved));
        }
        seen.into_iter()
            .map(|place| place.map(|place| ClipId::from_number(place as u64)))
            .collect()
    };
    assert_ne!(scenes(1), scenes(2));
}

/// くじは、起動の世代ごとに引き直す: 同じクリップを起動し直すと、`follow::draw` の、その世代の並びになる。
#[test]
fn a_new_launch_draws_a_new_order() {
    let actions = SCENES.map(|scene| after(scene, 1, Deed::Any));
    let mut s = with(&grid(1), &actions[..3]);
    let mut orders = Vec::new();
    for launched in 1..=4u64 {
        run(&mut s, &[launch(1, 1)]);
        let track = s.project().tracks[0].id;
        assert_eq!(s.runtime().launches(), launched);
        let own = |scene: usize| s.project().tracks[0].clips[scene].as_ref().map(|c| c.id);
        let mut expected = Vec::new();
        for step in 0..3 {
            let draw = aoto_core::follow::draw(0, track, launched, step);
            let to = aoto_core::follow::follow(FollowDeed::Any, 0, &(0..3), draw, |_: ClipId| None);
            let aoto_core::follow::Followed::Start(place) = to else {
                panic!("{to:?}")
            };
            expected.push(own(place));
        }
        let (plan, mut engine) = (plan(&s), Engine::new(SR));
        let mut heard = Vec::new();
        while heard.len() < 3 {
            bits(&mut engine, &plan, 8);
            let now = active(&engine, &s, 1).expect("active");
            if now.step > heard.len() as u64 {
                heard.push(now.moved);
            }
        }
        assert_eq!(heard, expected, "世代 {launched}");
        orders.push(heard);
    }
    assert!(orders.iter().any(|order| *order != orders[0]));
}

/// 消えて戻ったことをエンジンがもう知っていれば、そのあとでそこへ移った演奏は、同じ計画をもう 1 度受け取っても続く。
#[test]
fn a_clip_that_came_back_before_the_move_is_not_stopped_by_an_equal_plan() {
    let base = with(&grid(1), &[after(1, 1, Deed::Next), launch(1, 1)]);
    let back = with(&base, &[clear(2), Command::Undo]);
    let script = [(0, &base), (100, &back), (BEAT + 100, &back)];
    let (_, engine) = play(&script, BEAT + 200, 512);
    assert_eq!(scene_of(&engine, &back, 1), 2);
}

/// 移るフレームとループを折り返すフレームが重なっても、移った先の頭の音を鳴らすのは 1 度だけ: 発音と消音の数も、ループなしと同じ。
#[test]
fn a_move_on_the_frame_of_a_wrap_starts_its_first_notes_once() {
    for (tempo, chord) in [
        (240.0, 13u8),
        (240.0, 1),
        (137.0, 1),
        (137.0, 13),
        (97.3, 5),
    ] {
        let mut s = with(&grid(1), &[Command::TempoSet { bpm: tempo }]);
        for pitch in 0..chord {
            run(
                &mut s,
                &[Command::NoteAdd {
                    track: 1.into(),
                    scene: 2.into(),
                    pitch: 60 + pitch,
                    start: 0.0,
                    length: 0.3,
                    velocity: 90,
                }],
            );
        }
        let s = with(&s, &[after(1, 1, Deed::Next), launch(1, 1)]);
        let (expected, straight) = play(&[(0, &s)], 60_000, 512);
        for end in [0.99999, 0.999_999, 1.0, 1.000_001, 1.00001, 1.0001] {
            let around = with(
                &s,
                &[
                    Command::LoopSet {
                        start: SongPosition::Beats(0.0),
                        end: SongPosition::Beats(end),
                    },
                    Command::LoopSetEnabled { enabled: true },
                ],
            );
            let (heard, engine) = play(&[(0, &around)], 60_000, 512);
            assert!(heard == expected, "{tempo} BPM、{end} 拍");
            assert_eq!(engine.census(), straight.census(), "{tempo} BPM、{end} 拍");
        }
    }
}

/// 種だけが違う計画は、同じ計画ではない (取り替えを省くと、くじが変わらない)。
#[test]
fn plans_with_different_seeds_are_different() {
    let s = wandering(1);
    assert_eq!(plan(&s), plan(&s));
    assert_ne!(plan(&s), plan(&with(&s, &[seed(1)])));
}

/// 起動したクリップが消えたあとは、移った先から書き出す。
#[test]
fn an_export_starts_from_the_moved_clip_when_the_launched_one_is_gone() {
    let mut s = with(&grid(1), &[after(1, 1, FollowDeed::Next), launch(1, 1)]);
    let (_, engine) = play(&[(0, &s)], BEAT + 100, 512);
    s.settle_launches(&engine.launches().report(), false);
    let s = with(&s, &[clear(1)]);
    let direct = with(&grid(1), &[launch(1, 2)]);
    let export = |s: &Session| render_offline(s.project(), s.runtime(), SR, 2 * BEAT);
    assert_eq!(export(&s), export(&direct));
    assert!(export(&s).iter().any(|x| *x != 0.0));
}

/// 1/4 拍より短いクリップを 1 回ごとに回しても、1 つのブロックで起きる数には上限がある。
#[test]
fn the_shortest_clips_at_the_fastest_tempo_act_a_bounded_number_of_times() {
    let mut s = with(&grid(MAX_TRACKS), &[Command::TempoSet { bpm: 999.0 }]);
    for track in 1..=MAX_TRACKS {
        for scene in SCENES {
            let (track, scene) = (track.into(), aoto_core::ClipRef::from(scene));
            run(
                &mut s,
                &[
                    Command::ClipSetLength {
                        track,
                        scene,
                        beats: 0.001,
                    },
                    Command::ClipSetFollow {
                        track,
                        scene,
                        count: 1,
                        unit: FollowUnit::Loops,
                        a: FollowDeed::Next,
                        chance_a: 1,
                        b: FollowDeed::Nothing,
                        chance_b: 0,
                    },
                ],
            );
        }
    }
    run(&mut s, &[Command::SceneLaunch { scene: 1.into() }]);
    let plan = plan(&s);
    let mut engine = Engine::new(SR);
    let mut taken = 0;
    for _ in 0..200 {
        bits(&mut engine, &plan, 128);
        let work = engine.work();
        assert!(work.follows <= MAX_TRACKS as u64);
        assert!(work.jumps <= 1);
        taken += work.follows;
    }
    // 1/4 拍は 720.7 フレーム。
    assert_eq!(taken, 35 * MAX_TRACKS as u64);
}

fn deed() -> impl Strategy<Value = Deed> {
    prop_oneof![
        4 => prop::sample::select(vec![
            FollowDeed::Nothing,
            FollowDeed::Again,
            FollowDeed::Stop,
            FollowDeed::Next,
            FollowDeed::Next,
            FollowDeed::Previous,
            FollowDeed::First,
            FollowDeed::Last,
            FollowDeed::Any,
            FollowDeed::Other,
        ]),
        1 => prop::sample::select(&SCENES[..]).prop_map(to),
    ]
}

/// どこかのクリップの、フォローアクション (短い間隔が多い)。
fn action(tracks: usize) -> impl Strategy<Value = Command> {
    (
        (1..=tracks, prop::sample::select(&SCENES[..])),
        1u16..4,
        prop::sample::select(&[FollowUnit::Loops, FollowUnit::Loops, FollowUnit::Beats][..]),
        (deed(), 0u8..3),
        (deed(), 1u8..3),
    )
        .prop_map(
            |((track, scene), count, unit, a, b)| Command::ClipSetFollow {
                track: track.into(),
                scene: scene.into(),
                count,
                unit,
                a: a.0,
                chance_a: a.1,
                b: b.0,
                chance_b: b.1,
            },
        )
}

fn step() -> impl Strategy<Value = Command> {
    prop_oneof![
        4 => action(2),
        3 => (1usize..=2, prop::sample::select(&SCENES[..])).prop_map(|(track, scene)| launch(track, scene)),
        1 => (1usize..=2).prop_map(|track| Command::TrackStop { track: track.into() }),
        1 => prop::sample::select(&[0.3, 1.0, 1.6, 1.9][..]).prop_map(seek),
        1 => any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
        2 => prop::sample::select(&LaunchQuantize::ALL[..4]).prop_map(quantize),
        2 => Just(Command::TransportToggle),
        2 => (1usize..=2, prop::sample::select(&SCENES[..])).prop_map(|(track, scene)| {
            Command::ClipClear { track: track.into(), scene: scene.into() }
        }),
        2 => Just(Command::Undo),
        1 => (0u32..3).prop_map(seed),
        1 => (1usize..=2, prop::sample::select(&SCENES[..]), prop::sample::select(&[0.1, 0.4, 0.7][..]))
            .prop_map(|(track, scene, beats)| Command::ClipSetLength {
                track: track.into(),
                scene: scene.into(),
                beats,
            }),
    ]
}

/// 短いクリップで、ループと小節の境界がいくつも来る、フォローアクションつきのセッション。
fn busy(tempo: f64, actions: &[Command]) -> Session {
    let mut s = grid(2);
    for track in 1..=2usize {
        for (scene, beats) in SCENES.into_iter().zip([0.25, 0.3, 0.75, 0.1, 0.5]) {
            run(
                &mut s,
                &[Command::ClipSetLength {
                    track: track.into(),
                    scene: scene.into(),
                    beats,
                }],
            );
        }
    }
    run(&mut s, actions);
    run(
        &mut s,
        &[
            Command::LoopSet {
                start: SongPosition::Beats(0.25),
                end: SongPosition::Beats(1.6),
            },
            Command::LoopSetEnabled { enabled: false },
            Command::TempoSet { bpm: tempo },
            launch(1, 1),
            launch(2, 5),
        ],
    );
    s
}

/// トラック 1 はグループ (トラック 3) の中、トラック 2 はリターン (トラック 4) へ送る。グループには遅れのあるデバイスが入っていて、
/// ほかの道の音は、それに合わせて遅れて出る。
fn routed() -> [Command; 5] {
    let name = || "bus".to_owned();
    [
        Command::GroupAdd { name: name() },
        Command::ReturnAdd { name: name() },
        Command::TrackSetOutput {
            track: 1.into(),
            group: Some(3.into()),
        },
        Command::SendSet {
            track: 2.into(),
            to: 4.into(),
            level_db: -3.0,
        },
        Command::DeviceInsert {
            track: 3.into(),
            position: 1,
            kind: DeviceKind::Saturator,
            chain: None,
        },
    ]
}

/// グループとリターンはクリップを持たず、移らない。トラックは、そこを通っていても、同じ拍で同じクリップへ移る。
#[test]
fn a_bus_takes_no_action_and_does_not_change_when_its_tracks_do() {
    let s = with(
        &grid(2),
        &[after(1, 2, Deed::Next), launch(1, 1), launch(2, 5)],
    );
    let through = with(&s, &routed());
    let bus = plan(&through);
    assert!(bus.latency_frames() > 0);
    for frames in (1..12).map(|beat| beat * BEAT / 2) {
        let (_, dry) = play(&[(0, &s)], frames, 512);
        let (_, wet) = play(&[(0, &through)], frames, 512);
        for track in 1..=2 {
            assert_eq!(active(&dry, &s, track), active(&wet, &through, track));
        }
        for track in 3..=4 {
            assert_eq!(active(&wet, &through, track), None);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// どんな命令の列でも、ブロックをどう切っても、ブロックごとに同じ中身の新しい計画に取り替えても、同じ音で、同じ状態になる。
    /// 制御側が報告を受け取っていても、いなくても。
    #[test]
    fn the_performance_does_not_depend_on_blocks_or_on_equal_plans(
        actions in prop::collection::vec(action(2), 4..12),
        steps in prop::collection::vec((step(), 1usize..14_000, any::<bool>()), 1..8),
        tempo in prop::sample::select(&[240.0, 137.0, 999.0][..]),
        cut in prop::sample::select(&[3usize, 64, 512, 1000][..]),
        buses in any::<bool>(),
    ) {
        let mut s = busy(tempo, &actions);
        if buses {
            run(&mut s, &routed());
        }
        let (mut whole, mut parts) = (Engine::new(SR), Engine::new(SR));
        for (command, frames, settles) in steps {
            if settles {
                s.settle_launches(&whole.launches().report(), false);
            }
            let _ = s.dispatch(&command);
            let expected = bits(&mut whole, &plan(&s), frames);
            let mut heard = Vec::new();
            let mut left = frames;
            while left > 0 {
                heard.extend(bits(&mut parts, &plan(&s), left.min(cut)));
                left -= left.min(cut);
            }
            prop_assert!(heard == expected, "{:?}", command);
            prop_assert_eq!(whole.launches(), parts.launches());
            prop_assert_eq!(whole.census(), parts.census());
        }
    }

    /// トランスポートのループは、演奏を変えない: 移る順も、拍も、音も、ループを切っているときと 1 ビットも違わない。
    #[test]
    fn a_transport_loop_never_changes_the_performance(
        actions in prop::collection::vec(action(2), 4..12),
        range in prop_oneof![
            Just((0.0, 1.0)),
            (0.0..1.0f64, 0.25..2.0f64).prop_map(|(a, b)| (a, a + b)),
            // 移る拍のすぐ前後で折り返す。
            (1u8..8, -1e-4..1e-4f64).prop_map(|(quarters, off)| (0.0, f64::from(quarters) * 0.25 + 1e-4 + off)),
        ],
        tempo in prop::sample::select(&[240.0, 137.0, 97.3, 999.0][..]),
        cut in prop::sample::select(&[61usize, 512, 60_000][..]),
    ) {
        let s = busy(tempo, &actions);
        let around = with(&s, &[
            Command::LoopSet {
                start: SongPosition::Beats(range.0),
                end: SongPosition::Beats(range.1),
            },
            Command::LoopSetEnabled { enabled: true },
        ]);
        let (expected, straight) = play(&[(0, &s)], 60_000, 60_000);
        let (heard, engine) = play(&[(0, &around)], 60_000, cut);
        prop_assert_eq!(heard.iter().zip(&expected).position(|(a, b)| a != b), None);
        prop_assert_eq!(engine.census(), straight.census());
        for track in 1..=2 {
            let of = |engine: &Engine| active(engine, &s, track).map(|own| (own.moved, own.step, own.done));
            prop_assert_eq!(of(&engine), of(&straight));
        }
    }

    /// 流れをどこで開き直しても (状態は、数の並びを通って渡る)、演奏は同じところへ進む。
    #[test]
    fn a_reopened_stream_goes_on_with_the_same_performance(
        actions in prop::collection::vec(action(2), 4..12),
        parts in prop::collection::vec(1usize..15_000, 1..8),
        tempo in prop::sample::select(&[240.0, 137.0, 999.0][..]),
    ) {
        let s = busy(tempo, &actions);
        let plan = plan(&s);
        let (mut steady, mut reopened) = (Engine::new(SR), Engine::new(SR));
        for frames in parts {
            bits(&mut steady, &plan.clone(), frames);
            bits(&mut reopened, &plan.clone(), frames);
            // 開き直すと、置き場の番号は振り直される。トラックごとに比べる。
            prop_assert_eq!(steady.launches().applied, reopened.launches().applied);
            for track in 1..=2 {
                prop_assert_eq!(active(&steady, &s, track), active(&reopened, &s, track));
            }
            let mut resume = reopened.resume_point().expect("resume");
            resume.launches = Launches::from_words(&resume.launches.to_words());
            reopened = Engine::new(SR);
            reopened.resume(&resume);
        }
        prop_assert!(steady.position() > SampleFrame::ZERO);
    }
}
