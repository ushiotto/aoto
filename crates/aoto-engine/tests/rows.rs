//! 行のフォローアクションの契約 (`aoto_engine::row`): 行の時計が決めたフレームちょうどで、すべてのトラックが一緒に移る。
//! 制御側の答えを待たず、ブロックの切り方にも、計画の取り替えにも、流れの開き直しにも、ループにもよらない。
//!
//! 240 BPM・48 kHz なので、1 拍は 12,000 フレームちょうど。

#![cfg(test)]

use aoto_core::{
    ClipId, Command, EmptySlots, FollowDeed, FollowUnit, Generation, LaunchMode, LaunchQuantize,
    LaunchReport, SampleFrame, SceneDeed, SceneFollowUnit, SceneRef, Session, SlotPhase,
    SongPosition,
};
use aoto_engine::launch::{Launches, Source};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{render_offline, Engine, Play};
use proptest::prelude::*;

const SR: u32 = 48_000;
const BEAT: usize = 12_000;
const TRACKS: usize = 3;
const SCENES: usize = 5;

type Deed = SceneDeed<SceneRef>;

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

fn row(scene: usize) -> Command {
    Command::SceneLaunch {
        scene: scene.into(),
    }
}

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

fn stop(track: usize) -> Command {
    Command::TrackStop {
        track: track.into(),
    }
}

fn quantize(quantize: LaunchQuantize) -> Command {
    Command::LaunchSetQuantize { quantize }
}

fn own_quantize(track: usize, scene: usize, quantize: LaunchQuantize) -> Command {
    Command::ClipSetLaunchQuantize {
        track: track.into(),
        scene: scene.into(),
        quantize: Some(quantize),
    }
}

fn empty(empty_slots: EmptySlots) -> Command {
    Command::LaunchSetEmptySlots { empty_slots }
}

fn seek(beats: f64) -> Command {
    Command::TransportSeek {
        position: SongPosition::Beats(beats),
    }
}

fn remove(scene: usize) -> Command {
    Command::SceneRemove {
        scene: scene.into(),
    }
}

fn to(scene: usize) -> Deed {
    SceneDeed::Scene {
        scene: scene.into(),
    }
}

/// `scene` が、`count` 拍ごとに `a` をする。
fn after(scene: usize, count: u16, a: Deed) -> Command {
    either(scene, count, (a, 1), (SceneDeed::Nothing, 0))
}

fn either(scene: usize, count: u16, a: (Deed, u8), b: (Deed, u8)) -> Command {
    Command::SceneSetFollow {
        scene: scene.into(),
        count,
        unit: SceneFollowUnit::Beats,
        a: a.0,
        chance_a: a.1,
        b: b.0,
        chance_b: b.1,
    }
}

fn clip_after(
    track: usize,
    scene: usize,
    count: u16,
    a: FollowDeed<aoto_core::ClipRef>,
) -> Command {
    Command::ClipSetFollow {
        track: track.into(),
        scene: scene.into(),
        count,
        unit: FollowUnit::Beats,
        a,
        chance_a: 1,
        b: FollowDeed::Nothing,
        chance_b: 0,
    }
}

/// トラック 3 本 (2 はリターンへ送る) と、シーン 5 つ。クリップは 0.75 拍で、高さが違う。シーン 2 はトラック 2 が空、
/// シーン 4 はまるごと空: 組は 1〜3 と 5。待たずに起動し、曲は止まっている。
fn grid() -> Session {
    let mut s = Session::default();
    run(
        &mut s,
        &[
            Command::TempoSet { bpm: 240.0 },
            quantize(LaunchQuantize::None),
        ],
    );
    for scene in 1..=SCENES {
        let name = format!("S{scene}");
        run(&mut s, &[Command::SceneAdd { name }]);
    }
    for track in 1..=TRACKS {
        let name = format!("T{track}");
        run(&mut s, &[Command::TrackAdd { name }]);
        for scene in (1..=SCENES).filter(|scene| *scene != 4 && (track, *scene) != (2, 2)) {
            let pitch = u8::try_from(36 + 7 * track + scene).expect("a pitch");
            run(
                &mut s,
                &[
                    Command::ClipSet {
                        track: track.into(),
                        scene: scene.into(),
                        name: format!("{track}/{scene}"),
                    },
                    Command::ClipSetLength {
                        track: track.into(),
                        scene: scene.into(),
                        beats: 0.75,
                    },
                    Command::NoteAdd {
                        track: track.into(),
                        scene: scene.into(),
                        pitch,
                        start: 0.0,
                        length: 0.5,
                        velocity: 100,
                    },
                ],
            );
        }
    }
    run(
        &mut s,
        &[
            Command::ReturnAdd {
                name: "R".to_owned(),
            },
            Command::SendSet {
                track: 2.into(),
                to: (TRACKS + 1).into(),
                level_db: -6.0,
            },
        ],
    );
    s
}

/// アプリと同じに、何も頼まれていないトラックは曲を鳴らす。
fn new_engine() -> Engine {
    Engine::playing(SR, Play::Song)
}

fn plan(s: &Session) -> RenderPlan {
    RenderPlan::new(Generation::FIRST, s.project(), s.runtime(), SR)
}

fn bits(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<u32> {
    let mut out = vec![0.0; 2 * frames];
    engine.render(plan, &mut out);
    out.iter().map(|x| x.to_bits()).collect()
}

/// 違いはじめるところ。長い並びを、落ちたときに全部は書かない。
fn difference(a: &[u32], b: &[u32]) -> Option<usize> {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).position(|(a, b)| a != b)
}

/// いまの計画を `frames` フレーム鳴らし、報告を受け取る。
fn play(engine: &mut Engine, s: &mut Session, frames: usize) -> Vec<u32> {
    let heard = bits(engine, &plan(s), frames);
    s.settle_launches(&engine.launches().report(), false);
    heard
}

fn clip(s: &Session, track: usize, scene: usize) -> Option<ClipId> {
    let slot = s.project().tracks[track - 1].clips[scene - 1].as_ref();
    slot.map(|clip| clip.id)
}

/// トラックごとに鳴っているクリップのシーン (止まっていれば 0、曲なら 9)。
fn sounding(engine: &Engine, s: &Session) -> Vec<usize> {
    let launches = engine.launches();
    let tracks = s.project().tracks.iter().take(TRACKS);
    let sounds = tracks.enumerate().map(|(index, track)| {
        let lane = launches.lanes.iter().flatten();
        let Some(lane) = lane.clone().find(|own| own.track == track.id) else {
            return 9;
        };
        let Source::Session(active) = lane.lane.source else {
            return if lane.lane.source == Source::Stopped {
                0
            } else {
                9
            };
        };
        let requests = s.runtime().requests_of(track.id).iter();
        let asked = requests.filter(|own| own.launch == active.launch);
        let mut asked = asked.filter_map(|own| match own.action {
            aoto_core::LaunchAction::Start { clip } => Some(clip),
            _ => None,
        });
        let now = active.moved.or_else(|| asked.next_back()).expect("a clip");
        let mut scenes = 1..=SCENES;
        scenes
            .find(|scene| clip(s, index + 1, *scene) == Some(now))
            .expect("a scene")
    });
    sounds.collect()
}

/// 進んでいる行のシーンの番号。
fn current(engine: &Engine, s: &Session) -> Option<usize> {
    let row = engine.launches().row.active?;
    let mut scenes = s.project().scenes.iter();
    Some(scenes.position(|scene| scene.id == row.scene)? + 1)
}

/// `beats` 拍ごとに、トラックごとに鳴っているもの。拍の境のすぐあとで見る。
fn seen(s: &mut Session, engine: &mut Engine, beats: usize) -> Vec<Vec<usize>> {
    let mut seen = Vec::new();
    play(engine, s, 10);
    seen.push(sounding(engine, s));
    for _ in 1..beats {
        play(engine, s, BEAT);
        seen.push(sounding(engine, s));
    }
    seen
}

#[test]
fn a_row_moves_every_track_on_its_own_clock() {
    let next = [
        after(1, 2, Deed::Next),
        after(2, 1, Deed::Next),
        after(3, 1, Deed::Next),
        row(1),
    ];
    let mut s = with(&grid(), &next);
    let seen = seen(&mut s, &mut new_engine(), 6);
    // 3 の次は、組の最初の 1。空のスロットは止まる。
    let expected = [
        [1, 1, 1],
        [1, 1, 1],
        [2, 0, 2],
        [3, 3, 3],
        [1, 1, 1],
        [1, 1, 1],
    ];
    assert_eq!(seen, expected.map(Vec::from));
}

/// 移ったフレームちょうどから、その行をその場で起動したのと同じ音がする (1 ビットも違わない)。
#[test]
fn a_moved_row_sounds_like_a_launched_one() {
    let moved = with(&grid(), &[after(1, 2, to(3)), row(1)]);
    let (mut by_itself, mut by_hand) = (new_engine(), new_engine());
    let plain = with(&grid(), &[row(1)]);
    let heard = bits(&mut by_itself, &plan(&moved), 2 * BEAT + 5_000);
    let mut expected = bits(&mut by_hand, &plan(&plain), 2 * BEAT);
    let then = with(&plain, &[row(3)]);
    expected.extend(bits(&mut by_hand, &plan(&then), 5_000));
    assert_eq!(heard.len(), expected.len());
    assert_eq!(difference(&heard, &expected), None);
    assert_eq!(current(&by_itself, &moved), Some(3));
}

#[test]
fn a_row_decides_for_tracks_that_left_it() {
    let base = with(&grid(), &[after(1, 4, Deed::Next), after(2, 9, Deed::Next)]);
    for (leaves, expected) in [
        (EmptySlots::Stop, [2, 0, 2]),
        (EmptySlots::Leave, [2, 5, 2]),
    ] {
        let mut s = with(&base, &[empty(leaves), row(1)]);
        let mut engine = new_engine();
        play(&mut engine, &mut s, BEAT);
        // 1 は止め、2 は別の行のクリップへ、3 は曲へ。
        let back = Command::ArrangeReturn {
            track: Some(3.into()),
            now: true,
        };
        run(&mut s, &[stop(1), launch(2, 5), back]);
        play(&mut engine, &mut s, BEAT);
        assert_eq!(sounding(&engine, &s), [0, 5, 9]);
        play(&mut engine, &mut s, 2 * BEAT + 10);
        assert_eq!(sounding(&engine, &s), expected, "{leaves:?}");
        // 制御側も、同じものを鳴っていると知っている。
        let known: Vec<ClipId> = s.runtime().playing().iter().map(|own| own.clip).collect();
        let sounds = expected.iter().zip(1..).filter(|(scene, _)| **scene != 0);
        let sounds: Vec<ClipId> = sounds
            .filter_map(|(scene, track)| clip(&s, track, *scene))
            .collect();
        assert_eq!(known, sounds, "{leaves:?}");
    }
}

/// 行が始めたクリップも、止められるし、取り下げられるし、もう一度起動できる。
#[test]
fn a_clip_that_a_row_started_answers_like_any_other() {
    let base = with(
        &grid(),
        &[empty(EmptySlots::Leave), after(2, 1, to(3)), row(2)],
    );
    let mut engine = new_engine();
    let mut s = base;
    play(&mut engine, &mut s, BEAT + 10);
    assert_eq!(sounding(&engine, &s), [3, 3, 3]);
    run(&mut s, &[stop(2)]);
    play(&mut engine, &mut s, 10);
    assert_eq!(sounding(&engine, &s), [3, 0, 3]);
    run(&mut s, &[launch(2, 1)]);
    play(&mut engine, &mut s, 10);
    assert_eq!(sounding(&engine, &s), [3, 1, 3]);
    // 消したクリップは、止まる。
    let clear = Command::ClipClear {
        track: 1.into(),
        scene: 3.into(),
    };
    run(&mut s, &[clear]);
    play(&mut engine, &mut s, 10);
    assert_eq!(sounding(&engine, &s), [0, 1, 3]);
}

/// 曲に戻したトラックを行が止めたら、もう一度、曲に戻せる。
#[test]
fn a_track_stopped_by_a_row_can_return_to_the_song() {
    let back = || Command::ArrangeReturn {
        track: Some(2.into()),
        now: true,
    };
    let mut s = with(&grid(), &[after(1, 2, Deed::Next), row(1)]);
    let mut engine = new_engine();
    play(&mut engine, &mut s, BEAT);
    run(&mut s, &[back()]);
    play(&mut engine, &mut s, BEAT + 10);
    assert_eq!(sounding(&engine, &s), [2, 0, 2]);
    run(&mut s, &[back()]);
    play(&mut engine, &mut s, 10);
    assert_eq!(sounding(&engine, &s), [2, 9, 2]);
}

#[test]
fn a_row_ends_when_nothing_launched_sounds() {
    let ways: [&[Command]; 3] = [
        &[stop(1), stop(2), stop(3)],
        &[Command::ArrangeReturn {
            track: None,
            now: true,
        }],
        &[remove(1)],
    ];
    for end in ways {
        let mut s = with(&grid(), &[after(1, 3, Deed::Next), row(1)]);
        let mut engine = new_engine();
        play(&mut engine, &mut s, BEAT);
        run(&mut s, end);
        play(&mut engine, &mut s, 10);
        assert_eq!(engine.launches().row.active, None);
        // あとからクリップを 1 つ起動しても、行は戻らない。
        run(&mut s, &[launch(1, 2)]);
        play(&mut engine, &mut s, 4 * BEAT);
        assert_eq!(sounding(&engine, &s)[0], 2);
        assert!(!s.runtime().has_row());
    }
    // 「止める」は、すべてのトラックを止めて、行も終わる。
    let mut s = with(
        &grid(),
        &[after(1, 1, Deed::Stop), empty(EmptySlots::Leave), row(1)],
    );
    let mut engine = new_engine();
    play(&mut engine, &mut s, BEAT + 10);
    assert_eq!(sounding(&engine, &s), [0, 0, 0]);
    assert_eq!(engine.launches().row.active, None);
}

/// 同じフレームでは、依頼 > 行 > クリップ。
#[test]
fn at_one_frame_a_request_wins_over_the_row_and_the_row_over_a_clip() {
    let base = with(
        &grid(),
        &[
            after(1, 4, to(3)),
            clip_after(1, 1, 4, FollowDeed::Clip { clip: 5.into() }),
            row(1),
        ],
    );
    // 待っていた依頼が、行の移る拍で起きる。
    let mut s = base.clone();
    let mut engine = new_engine();
    play(&mut engine, &mut s, BEAT);
    run(&mut s, &[quantize(LaunchQuantize::Bar), launch(2, 5)]);
    play(&mut engine, &mut s, 3 * BEAT + 10);
    assert_eq!(sounding(&engine, &s), [3, 5, 3]);
    // 待たない依頼が、ちょうど行の移るフレームで届く。
    let mut s = base;
    let mut engine = new_engine();
    play(&mut engine, &mut s, 4 * BEAT);
    run(&mut s, &[launch(2, 5), stop(3)]);
    play(&mut engine, &mut s, 10);
    assert_eq!(sounding(&engine, &s), [3, 5, 0]);
    // 次に行が移るときは、行に従う。
    run(&mut s, &[after(3, 4, to(1))]);
    play(&mut engine, &mut s, 4 * BEAT);
    assert_eq!(sounding(&engine, &s), [1, 1, 1]);
}

/// 行の頭は、曲の起動の境界。クリップだけの粗い境界を待っているものは、行が先に移れば、もう起きない。
#[test]
fn a_row_starts_at_the_boundary_of_the_song_and_leaves_its_late_clips_behind() {
    let mut s = with(
        &grid(),
        &[
            after(1, 4, Deed::Next),
            own_quantize(1, 1, LaunchQuantize::TwoBars),
            own_quantize(2, 1, LaunchQuantize::TwoBars),
            own_quantize(3, 1, LaunchQuantize::TwoBars),
            Command::TransportStart,
        ],
    );
    let mut engine = new_engine();
    play(&mut engine, &mut s, BEAT);
    run(&mut s, &[quantize(LaunchQuantize::Bar), row(1)]);
    play(&mut engine, &mut s, 3 * BEAT + 10);
    // 行は 2 小節めの頭から。クリップは、まだどれも待っている。
    assert_eq!(current(&engine, &s), Some(1));
    assert_eq!(sounding(&engine, &s), [9, 9, 9]);
    play(&mut engine, &mut s, 4 * BEAT);
    assert_eq!(current(&engine, &s), Some(2));
    assert_eq!(sounding(&engine, &s), [2, 0, 2]);
    play(&mut engine, &mut s, 8 * BEAT);
    assert_eq!(sounding(&engine, &s), [2, 0, 2]);
}

/// 前から鳴っているクリップは、行の起動の一部が取り消されても、鳴っていると分かっている。
#[test]
fn a_dropped_part_of_a_row_leaves_what_sounded_before() {
    let mut s = with(
        &grid(),
        &[
            empty(EmptySlots::Leave),
            after(1, 4, Deed::Next),
            own_quantize(2, 1, LaunchQuantize::EightBars),
            launch(2, 5),
        ],
    );
    let mut engine = new_engine();
    play(&mut engine, &mut s, BEAT);
    run(&mut s, &[quantize(LaunchQuantize::Bar), row(1)]);
    play(&mut engine, &mut s, 7 * BEAT + 10);
    assert_eq!(sounding(&engine, &s), [2, 5, 2]);
    let track = s.project().tracks[1].id;
    assert_eq!(s.runtime().clip_of(track), clip(&s, 2, 5));
}

/// シーンが消えたら、行は終わる。消えて戻るあいだに計画が 1 つも届かなくても、同じ。
#[test]
fn a_removed_scene_ends_the_row_even_when_it_is_back_before_the_next_plan() {
    let mut start = with(&grid(), &[after(1, 3, to(3)), row(1), launch(2, 5)]);
    let mut engine = new_engine();
    play(&mut engine, &mut start, BEAT);
    let gone = with(&start, &[remove(1)]);
    let back = with(&gone, &[Command::Undo]);
    let resume = |plans: &[&Session]| {
        let mut own = new_engine();
        own.resume(&engine.resume_point().expect("resume"));
        for s in plans {
            bits(&mut own, &plan(s), 1);
        }
        bits(&mut own, &plan(&back), 3 * BEAT);
        (own.launches().row, sounding(&own, &back))
    };
    let (seen, unseen) = (resume(&[&gone]), resume(&[]));
    assert_eq!(seen.0.active, None);
    assert_eq!(seen, unseen);
    assert_eq!(seen.1, [0, 5, 0]);
}

/// シーンを並べ替えても、消えなければ、行は進み続ける。「次」は、移るときの並びで選ぶ。
#[test]
fn a_row_goes_on_through_moves_and_edits() {
    let mut s = with(&grid(), &[after(1, 4, Deed::Next), row(1)]);
    let mut engine = new_engine();
    play(&mut engine, &mut s, BEAT);
    let up = Command::SceneMove {
        scene: 5.into(),
        position: 2,
    };
    run(&mut s, &[up]);
    play(&mut engine, &mut s, BEAT);
    // 間隔を短くすると、いまより後ろの、最初の倍数で。
    run(&mut s, &[after(1, 3, Deed::Next)]);
    play(&mut engine, &mut s, BEAT + 10);
    assert_eq!(current(&engine, &s), Some(2));
    assert_eq!(sounding(&engine, &s), [2, 2, 2]);
}

#[test]
fn the_state_of_the_row_is_shown() {
    let mut s = with(
        &grid(),
        &[after(1, 4, Deed::Next), quantize(LaunchQuantize::Bar)],
    );
    let mut engine = new_engine();
    run(&mut s, &[Command::TransportStart]);
    play(&mut engine, &mut s, BEAT);
    let shown = |s: &Session, report: &LaunchReport| {
        let states = s.runtime().row_states(s.project(), report);
        let states = states.into_iter().map(|own| {
            let mut scenes = s.project().scenes.iter();
            let scene = scenes.position(|scene| scene.id == own.scene);
            (
                scene.expect("a scene") + 1,
                own.phase,
                own.origin,
                own.target,
            )
        });
        states.collect::<Vec<_>>()
    };
    run(&mut s, &[row(1)]);
    let report = engine.launches().report();
    assert_eq!(shown(&s, &report), [(1, SlotPhase::Queued, None, None)]);
    play(&mut engine, &mut s, BEAT);
    let report = engine.launches().report();
    let waits = [(1, SlotPhase::Queued, None, Some(4.0))];
    assert_eq!(shown(&s, &report), waits);
    play(&mut engine, &mut s, 3 * BEAT);
    run(&mut s, &[row(3)]);
    let report = engine.launches().report();
    let both = [
        (1, SlotPhase::Playing, Some(4.0), Some(8.0)),
        (3, SlotPhase::Queued, None, None),
    ];
    assert_eq!(shown(&s, &report), both);
}

/// 書き出しも、行が移るところまで同じに鳴る。鳴っているものからの書き出しは、いまの行から。
#[test]
fn an_export_follows_the_rows() {
    let s = with(&grid(), &[after(1, 2, to(3)), after(3, 2, to(5)), row(1)]);
    let mut engine = new_engine();
    let live = bits(&mut engine, &plan(&s), 3 * BEAT);
    let export = |s: &Session| {
        let out = render_offline(s.project(), s.runtime(), SR, 3 * BEAT);
        out.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
    };
    assert_eq!(difference(&export(&s), &live), None);
    let mut later = s.clone();
    later.settle_launches(&engine.launches().report(), false);
    let going = later.runtime().outcomes();
    let out = render_offline(later.project(), &going, SR, 3 * BEAT);
    let from_there: Vec<u32> = out.iter().map(|x| x.to_bits()).collect();
    let expected = export(&with(&s, &[row(3)]));
    let mut both = from_there.iter().zip(&expected);
    assert_eq!(both.position(|(a, b)| a != b), None);
}

/// 行に戻るたびに、クリップが同じくじを引くことはない。
#[test]
fn the_dice_of_the_clips_go_on_from_row_to_row() {
    let dice = Command::ClipSetFollow {
        track: 1.into(),
        scene: 1.into(),
        count: 1,
        unit: FollowUnit::Beats,
        a: FollowDeed::Next,
        chance_a: 50,
        b: FollowDeed::Nothing,
        chance_b: 50,
    };
    let mut s = with(&grid(), &[dice, after(1, 2, Deed::Again), row(1)]);
    let mut engine = new_engine();
    let seen = seen(&mut s, &mut engine, 40);
    let moved = seen.iter().skip(1).step_by(2).map(|own| own[0] == 2);
    let moved: Vec<bool> = moved.collect();
    assert!(moved.contains(&true) && moved.contains(&false), "{moved:?}");
}

/// トラックを止めたあとで、行が、同じ起動のままそのトラックをまた鳴らしたら、制御側もそう言う。CI が見つけた例 (#384)。
#[test]
fn a_track_the_row_starts_again_after_a_stop_is_known_to_sound() {
    let again = either(1, 2, (Deed::Nothing, 0), (Deed::Again, 1));
    let quarter = quantize(LaunchQuantize::Quarter);
    let s = busy(240.0, &[again, quarter]);
    for back in [false, true] {
        let mut s = s.clone();
        let mut engine = new_engine();
        bits(&mut engine, &plan(&s), BEAT / 2);
        let to_song = Command::ArrangeReturn {
            track: Some(2.into()),
            now: false,
        };
        run(&mut s, &[if back { to_song } else { stop(2) }]);
        let track = s.project().tracks[1].id;
        let now = |s: &Session, engine: &Engine| {
            let report = engine.launches().report();
            let runtime = s.runtime_as_of(&report);
            (
                runtime.launch_of(track),
                runtime.outcomes().launch_of(track),
            )
        };
        bits(&mut engine, &plan(&s), BEAT);
        assert_eq!(now(&s, &engine), (None, None), "back {back}");
        bits(&mut engine, &plan(&s), BEAT);
        assert_eq!(now(&s, &engine), (Some(1), Some(1)), "back {back}");
        // 書き写しても、同じことを言う。
        s.settle_launches(&engine.launches().report(), false);
        assert_eq!(now(&s, &engine), (Some(1), Some(1)), "back {back}");
    }
}

/// 行が、止めてあったトラックをまた鳴らした。その報告が届く前に、すべて止めても (曲に戻しても)、すべて止まり、行も終わる。
#[test]
fn everything_stops_even_before_the_row_is_known_to_have_moved() {
    let again = either(1, 2, (Deed::Nothing, 0), (Deed::Again, 1));
    let s = busy(240.0, &[again, quantize(LaunchQuantize::Quarter)]);
    let stop_now = |track: usize| Command::TrackStopNow {
        track: track.into(),
    };
    let to_song = |now| {
        let one = move |track: usize| Command::ArrangeReturn {
            track: Some(track.into()),
            now,
        };
        (1..=TRACKS).map(one).collect::<Vec<_>>()
    };
    let ways = [
        (1..=TRACKS).map(stop_now).collect(),
        (1..=TRACKS).map(stop).collect(),
        to_song(true),
        to_song(false),
    ];
    for commands in ways {
        let (mut s, mut engine) = (s.clone(), new_engine());
        bits(&mut engine, &plan(&s), BEAT / 2);
        run(&mut s, &commands[1..2]);
        bits(&mut engine, &plan(&s), 2 * BEAT);
        let sounding = |engine: &Engine| {
            let report = engine.launches().report();
            let lanes = report.lanes.iter();
            lanes.filter(|own| own.active.is_some()).count()
        };
        assert_eq!(sounding(&engine), TRACKS, "{commands:?}");
        // 報告は渡さない。
        run(&mut s, &commands);
        bits(&mut engine, &plan(&s), 6 * BEAT);
        assert_eq!(sounding(&engine), 0, "{commands:?}");
        assert_eq!(engine.launches().row.active, None, "{commands:?}");
    }
}

/// すべて止めたと制御側が思ったときには、行がもう 1 つ鳴らしていた。それも止めてすぐにクリップを起動しても、行は終わる。
#[test]
fn a_row_that_outlived_one_end_ends_at_the_next() {
    let again = either(1, 2, (Deed::Nothing, 0), (Deed::Again, 1));
    let mut s = busy(240.0, &[again, quantize(LaunchQuantize::None)]);
    let mut engine = new_engine();
    bits(&mut engine, &plan(&s), BEAT / 2);
    run(&mut s, &[stop(2)]);
    bits(&mut engine, &plan(&s), 2 * BEAT);
    // 報告は渡さない: トラック 2 がまた鳴っていることを、制御側は知らない。
    run(&mut s, &[stop(1), stop(3)]);
    bits(&mut engine, &plan(&s), BEAT / 4);
    assert!(engine.launches().row.active.is_some());
    run(&mut s, &[stop(2), launch(1, 3)]);
    bits(&mut engine, &plan(&s), BEAT / 4);
    assert_eq!(engine.launches().row.active, None);
}

/// 止めてあるトラックを、行が進んでいるあいだに止めても、画面には何も待っているように見えない。境界を過ぎれば、依頼は残らない。
#[test]
fn a_stop_of_a_stopped_track_is_never_shown_as_waiting() {
    let mut s = busy(
        240.0,
        &[
            either(1, 4, (Deed::Nothing, 0), (Deed::Again, 1)),
            quantize(LaunchQuantize::None),
        ],
    );
    let mut engine = new_engine();
    run(&mut s, &[stop(2)]);
    bits(&mut engine, &plan(&s), BEAT / 2);
    s.settle_launches(&engine.launches().report(), false);
    let track = s.project().tracks[1].id;
    let quiet = |s: &Session, engine: &Engine, when: &str| {
        let report = engine.launches().report();
        let (project, runtime) = (s.project(), s.runtime());
        let slots = runtime.slots(project, &report, aoto_core::Beats::ZERO);
        assert!(slots.iter().all(|own| own.track != track), "{when}");
        let mut sources = runtime.sources(project, &report).into_iter();
        let source = sources.find(|own| own.track == track).expect("stopped");
        assert_eq!((source.next, source.target), (None, None), "{when}");
    };
    run(
        &mut s,
        &[quantize(LaunchQuantize::Quarter), stop(2), stop(2)],
    );
    quiet(&s, &engine, "before the engine has it");
    bits(&mut engine, &plan(&s), 16);
    quiet(&s, &engine, "while it waits");
    s.settle_launches(&engine.launches().report(), false);
    quiet(&s, &engine, "while it waits, written down");
    bits(&mut engine, &plan(&s), BEAT);
    s.settle_launches(&engine.launches().report(), false);
    quiet(&s, &engine, "after the boundary");
    assert_eq!(s.runtime().requests_of(track).len(), 1);
    assert!(engine
        .launches()
        .report()
        .lanes
        .iter()
        .all(|own| own.queued.is_none()));
}

/// 空のスロットで鳴らし続けるなら、行の移ったシーンを消しても、前のシーンから鳴っているトラックは、次の編集のあとも鳴り続ける。
#[test]
fn a_track_left_by_the_row_plays_on_when_the_scene_is_removed() {
    let mut s = busy(
        240.0,
        &[
            empty(EmptySlots::Leave),
            after(1, 1, to(3)),
            after(3, 1, to(2)),
        ],
    );
    let mut engine = new_engine();
    // 1 拍で 3 へ、もう 1 拍で 2 へ。トラック 2 は、2 が空なので、3 のまま。
    bits(&mut engine, &plan(&s), 2 * BEAT + BEAT / 4);
    let track = s.project().tracks[1].id;
    let third = s.project().tracks[1].clips[2].as_ref().map(|own| own.id);
    let sounding = |s: &Session, engine: &Engine| {
        let report = engine.launches().report();
        assert_eq!(s.runtime_as_of(&report).clip_of(track), third);
        let lane = report.lanes.iter().find(|own| own.track == track);
        let active = lane.and_then(|own| own.active);
        assert_eq!(active.and_then(|own| own.moved), third);
    };
    sounding(&s, &engine);
    for command in [
        remove(2),
        quantize(LaunchQuantize::Bar),
        empty(EmptySlots::Stop),
    ] {
        s.settle_launches(&engine.launches().report(), false);
        run(&mut s, &[command]);
        bits(&mut engine, &plan(&s), BEAT / 4);
        sounding(&s, &engine);
        assert_eq!(engine.launches().row.active, None);
    }
}

/// 押すと入り切りするクリップは、行が移った報告が届く前に押しても、押したときに見えていたことの逆にはならない。2 度押せば、もとに戻る。
#[test]
fn a_toggle_pressed_while_the_row_moves_does_what_was_shown() {
    let toggle = |scene: usize| Command::ClipSetLaunchMode {
        track: 1.into(),
        scene: scene.into(),
        mode: LaunchMode::Toggle,
    };
    let mut s = with(
        &grid(),
        &[
            after(1, 2, Deed::Next),
            quantize(LaunchQuantize::None),
            toggle(1),
            toggle(2),
            row(1),
        ],
    );
    let mut engine = new_engine();
    bits(&mut engine, &plan(&s), BEAT / 2);
    s.settle_launches(&engine.launches().report(), false);
    bits(&mut engine, &plan(&s), 2 * BEAT);
    let clip = |scene: usize| {
        s.project().tracks[0].clips[scene - 1]
            .as_ref()
            .map(|own| own.id)
    };
    let (first, second) = (clip(1), clip(2));
    let mut known = s.clone();
    known.settle_launches(&engine.launches().report(), false);
    let track = s.project().tracks[0].id;
    let resume = engine.resume_point().expect("rolling");
    let after_pressing = |s: &Session, presses: &[Command]| {
        let s = with(s, presses);
        let mut engine = new_engine();
        engine.resume(&resume);
        bits(&mut engine, &plan(&s), 64);
        s.runtime_as_of(&engine.launches().report()).clip_of(track)
    };
    assert_eq!(known.runtime().clip_of(track), second);
    // まだ 1 が鳴っているように見えている。
    assert_eq!(after_pressing(&s, &[launch(1, 1)]), None);
    assert_eq!(after_pressing(&s, &[launch(1, 1), launch(1, 1)]), first);
    assert_eq!(after_pressing(&s, &[launch(1, 2)]), second);
    // 2 が鳴っているように見えている。
    assert_eq!(after_pressing(&known, &[launch(1, 2)]), None);
    assert_eq!(
        after_pressing(&known, &[launch(1, 2), launch(1, 2)]),
        second
    );
    assert_eq!(after_pressing(&known, &[launch(1, 1)]), first);
}

fn deed() -> impl Strategy<Value = Deed> {
    prop_oneof![
        5 => prop::sample::select(vec![
            Deed::Nothing, Deed::Again, Deed::Stop, Deed::Next, Deed::Next, Deed::Next,
            Deed::Previous, Deed::First, Deed::Last, Deed::Any, Deed::Other,
        ]),
        2 => (1..=SCENES).prop_map(to),
    ]
}

fn action() -> impl Strategy<Value = Command> {
    (1..=SCENES, 1u16..4, (deed(), 0u8..3), (deed(), 1u8..3))
        .prop_map(|(scene, count, a, b)| either(scene, count, a, b))
}

fn step() -> impl Strategy<Value = Command> {
    let at = || (1..=TRACKS, prop::sample::select(&[1usize, 3, 5][..]));
    prop_oneof![
        4 => action(),
        5 => (1..=SCENES).prop_map(row),
        3 => at().prop_map(|(track, scene)| launch(track, scene)),
        2 => (1..=TRACKS).prop_map(stop),
        1 => prop::option::of(1..=TRACKS).prop_map(|track| Command::ArrangeReturn {
            track: track.map(Into::into), now: false,
        }),
        1 => prop::sample::select(&[0.3, 1.0, 1.6, 1.9][..]).prop_map(seek),
        1 => any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
        2 => prop::sample::select(&LaunchQuantize::ALL[..4]).prop_map(quantize),
        2 => prop::sample::select(&[EmptySlots::Stop, EmptySlots::Leave][..]).prop_map(empty),
        2 => Just(Command::TransportToggle),
        2 => (at(), 1u16..3, prop::sample::select(vec![FollowDeed::Next, FollowDeed::Any, FollowDeed::Stop]))
            .prop_map(|((track, scene), count, deed)| clip_after(track, scene, count, deed)),
        1 => (1..=SCENES, 1..=SCENES).prop_map(|(scene, position)| Command::SceneMove {
            scene: scene.into(), position,
        }),
        1 => (1..=SCENES).prop_map(remove),
        1 => (1..=TRACKS).prop_map(|track| Command::TrackRemove { track: track.into() }),
        3 => Just(Command::Undo),
    ]
}

/// 流れの速い、ループの短いセッション。
fn busy(tempo: f64, actions: &[Command]) -> Session {
    let mut s = with(&grid(), actions);
    run(
        &mut s,
        &[
            Command::LoopSet {
                start: SongPosition::Beats(0.25),
                end: SongPosition::Beats(2.6),
            },
            Command::LoopSetEnabled { enabled: false },
            Command::TempoSet { bpm: tempo },
            row(1),
        ],
    );
    s
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// どんな命令の列でも、ブロックをどう切っても、同じ中身の新しい計画に取り替えても、同じ音で、同じ状態になる。制御側が報告を
    /// 受け取っていても、いなくても。
    #[test]
    fn rows_do_not_depend_on_blocks_or_on_equal_plans(
        actions in prop::collection::vec(action(), 3..8),
        steps in prop::collection::vec((step(), 1usize..20_000, any::<bool>()), 1..9),
        tempo in prop::sample::select(&[240.0, 137.0, 999.0][..]),
        cut in prop::sample::select(&[3usize, 64, 512, 1000][..]),
    ) {
        let mut s = busy(tempo, &actions);
        let (mut whole, mut parts) = (new_engine(), new_engine());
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
        }
    }

    /// 制御側がいつ報告を受け取っても、音は変わらない: いつも受け取る側と、1 度も受け取らない側に、同じ命令を出す。
    /// 並べ替えや Undo で指すものが変わらないように、報告によって断られうる命令 (取り下げ) は混ぜない。
    #[test]
    fn the_control_side_only_writes_down_what_the_rows_did(
        actions in prop::collection::vec(action(), 3..8),
        steps in prop::collection::vec((step(), 1usize..20_000), 1..9),
        tempo in prop::sample::select(&[240.0, 137.0][..]),
    ) {
        let mut told = busy(tempo, &actions);
        let mut engine = new_engine();
        for (command, frames) in steps {
            let before = told.clone();
            told.settle_launches(&engine.launches().report(), false);
            // 同じ報告を 2 度受け取っても、1 度と同じ。
            let mut twice = told.clone();
            twice.settle_launches(&engine.launches().report(), false);
            prop_assert_eq!(twice.runtime(), told.runtime());
            // 書き写しただけでは、鳴るものは変わらない。
            let mut same = new_engine();
            let mut other = new_engine();
            if let Some(resume) = engine.resume_point() {
                same.resume(&resume);
                other.resume(&resume);
            }
            let quiet = bits(&mut same, &plan(&before), 15_000);
            prop_assert!(quiet == bits(&mut other, &plan(&told), 15_000), "{:?}", command);
            prop_assert_eq!(same.launches(), other.launches());
            let _ = told.dispatch(&command);
            bits(&mut engine, &plan(&told), frames);
            // 制御側が「鳴らすことになっている」と言うものは、待っているものがなければ、エンジンの鳴らしているもの。
            let report = engine.launches().report();
            let now = told.runtime_as_of(&report);
            for lane in report.lanes.iter().filter(|lane| lane.queued.is_none()) {
                let requests = now.requests_of(lane.track);
                if requests.iter().any(|own| own.launch > report.applied) {
                    continue;
                }
                let launch = lane.active.map(|own| own.launch);
                prop_assert_eq!(now.launch_of(lane.track), launch, "{:?}", command);
            }
        }
    }

    /// トランスポートのループは、行の進み方を変えない。
    #[test]
    fn a_transport_loop_never_changes_the_rows(
        actions in prop::collection::vec(action(), 3..8),
        range in prop_oneof![
            Just((0.0, 1.0)),
            (0.0..1.0f64, 0.25..2.0f64).prop_map(|(a, b)| (a, a + b)),
            // 行の移る拍のすぐ前後で折り返す。
            (1u8..4, -1e-4..1e-4f64).prop_map(|(beats, off)| (0.0, f64::from(beats) + off)),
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
        let (mut straight, mut looped) = (new_engine(), new_engine());
        let expected = bits(&mut straight, &plan(&s), 60_000);
        let (plan, mut heard) = (plan(&around), Vec::new());
        while heard.len() < expected.len() {
            let left = (expected.len() - heard.len()) / 2;
            heard.extend(bits(&mut looped, &plan, left.min(cut)));
        }
        prop_assert_eq!(heard.iter().zip(&expected).position(|(a, b)| a != b), None);
        let of = |engine: &Engine| engine.launches().row.active.map(|own| (own.scene, own.step, own.done));
        prop_assert_eq!(of(&looped), of(&straight));
    }

    /// 流れをどこで開き直しても (状態は、数の並びを通って渡る)、行は同じところへ進む。
    #[test]
    fn a_reopened_stream_goes_on_with_the_same_row(
        actions in prop::collection::vec(action(), 3..8),
        parts in prop::collection::vec(1usize..15_000, 1..8),
        tempo in prop::sample::select(&[240.0, 137.0, 999.0][..]),
    ) {
        let s = busy(tempo, &actions);
        let plan = plan(&s);
        let (mut steady, mut reopened) = (new_engine(), new_engine());
        for frames in parts {
            bits(&mut steady, &plan.clone(), frames);
            bits(&mut reopened, &plan.clone(), frames);
            prop_assert_eq!(steady.launches().row, reopened.launches().row);
            prop_assert_eq!(sounding(&steady, &s), sounding(&reopened, &s));
            let mut resume = reopened.resume_point().expect("resume");
            let words = resume.launches.to_words();
            resume.launches = Launches::from_words(&words);
            prop_assert_eq!(resume.launches.to_words(), words);
            reopened = new_engine();
            reopened.resume(&resume);
        }
        prop_assert!(steady.position() > SampleFrame::ZERO);
    }
}

/// 止めてから、計画が 1 つも届かないうちに別のクリップを起動しても、行は終わっている。
#[test]
fn a_row_that_ended_between_two_plans_is_over() {
    let empty_row = [row(4), launch(1, 5)];
    let stopped = [stop(1), stop(2), stop(3), launch(1, 5)];
    let cleared = [
        remove(2),
        remove(2),
        remove(3),
        remove(1),
        Command::Undo,
        launch(1, 1),
    ];
    // 待っているだけの起動は、行を続けさせない。
    let waited = [
        own_quantize(1, 5, LaunchQuantize::EightBars),
        launch(1, 5),
        stop(2),
        stop(3),
        Command::ClipClear {
            track: 1.into(),
            scene: 1.into(),
        },
        Command::Undo,
        launch(1, 1),
    ];
    // 待たずに取り下げた起動も。
    let withdrawn = [
        Command::ClipSetLaunchMode {
            track: 1.into(),
            scene: 1.into(),
            mode: LaunchMode::Toggle,
        },
        stop(2),
        stop(3),
        launch(1, 1),
        launch(1, 5),
    ];
    let ways: [&[Command]; 5] = [&empty_row, &stopped, &cleared, &waited, &withdrawn];
    for way in ways {
        let mut s = with(
            &grid(),
            &[after(1, 3, Deed::Next), after(4, 1, Deed::Again), row(1)],
        );
        let (mut every, mut last) = (new_engine(), new_engine());
        bits(&mut every, &plan(&s), BEAT);
        bits(&mut last, &plan(&s), BEAT);
        for command in way {
            run(&mut s, std::slice::from_ref(command));
            bits(&mut every, &plan(&s), 0);
        }
        let heard = bits(&mut last, &plan(&s), 4 * BEAT);
        let expected = bits(&mut every, &plan(&s), 4 * BEAT);
        assert_eq!(difference(&heard, &expected), None);
        assert_eq!(every.launches(), last.launches());
        assert_eq!(last.launches().row.active, None, "{way:?}");
    }
}
