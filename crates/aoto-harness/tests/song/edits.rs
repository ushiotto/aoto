//! 曲を鳴らしながら、計画を取り替える・折り返す・頭出しをする・開き直す。

use super::*;
use aoto_core::{ClipId, NoteId};
use aoto_engine::plan::RenderPlan;

/// 曲を鳴らしているエンジンと、続けて計画を作るもの。
pub(super) struct Stage {
    pub(super) planner: Planner,
    pub(super) engine: Engine,
    pub(super) plan: RenderPlan,
}

impl Stage {
    pub(super) fn new(song: &Session, from: Play) -> Self {
        let mut planner = Planner::new(SR);
        let plan = Self::made(&mut planner, song);
        Self {
            engine: Engine::playing(SR, from),
            planner,
            plan,
        }
    }

    fn made(planner: &mut Planner, song: &Session) -> RenderPlan {
        let (project, runtime) = (song.project(), song.runtime());
        let made = planner.plan_with(Generation::FIRST, project, runtime, sounds::samples());
        made.expect("a plan")
    }

    /// `song` の計画を作る。`arrives` でなければ、音声側には届かない (次の計画に追い越された)。
    pub(super) fn edit(&mut self, song: &Session, arrives: bool) {
        let made = Self::made(&mut self.planner, song);
        if arrives {
            self.plan = made;
        }
    }

    pub(super) fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        self.engine.render(&self.plan, &mut out);
        out
    }

    /// 押さえているクリップとノートの名前。
    pub(super) fn held(&self) -> Vec<(ClipId, NoteId)> {
        let mut all: Vec<_> = self.engine.held().map(|own| (own.1, own.2)).collect();
        all.sort_unstable();
        all
    }
}

/// 曲のあるトラックすべてに、同じコマンド。
fn everywhere(song: &Session, command: impl Fn(usize) -> Command) -> Vec<Command> {
    let tracks = (1..).zip(&song.project().tracks);
    let placed = tracks.filter(|(_, own)| !own.song.is_empty());
    placed.map(|(track, _)| command(track)).collect()
}

fn split_at(song: &Session, placement: usize, at: f64) -> Vec<Command> {
    everywhere(song, |track| Command::ArrangeSplit {
        track: track.into(),
        placement: placement.into(),
        at: SongPosition::Beats(at),
    })
}

fn remove(song: &Session, placement: usize) -> Vec<Command> {
    everywhere(song, |track| Command::ArrangeRemove {
        track: track.into(),
        placement: placement.into(),
    })
}

/// 曲だけが鳴るもの: 起動はなく、保存されたループも切ってある。
pub(super) fn only_the_song(song: &Session) -> Session {
    let json = serde_json::to_value(song).expect("a session");
    let mut song: Session = serde_json::from_value(json).expect("a session again");
    assert_eq!(launched(&song), []);
    run(&mut song, &[Command::LoopSetEnabled { enabled: false }]);
    song
}

/// 素材を曲に置いて、動かしたもの。
pub(super) fn rolling() -> Vec<(&'static str, Session)> {
    let mut all = materials();
    for (_, song) in &mut all {
        place(song, 0.0, 64.0);
        *song = only_the_song(song);
        run(song, &[Command::TransportStart]);
    }
    all
}

/// 鳴っている配置を分けても、取り消しても、同じ中身の計画に替えても、1 ビットも変わらない。
#[test]
fn splitting_and_undoing_while_it_sounds_changes_nothing() {
    let mut dice = Dice(29);
    for (name, song) in rolling() {
        let frames = 4 * SR as usize;
        let expected = Stage::new(&song, Play::Song).render(frames);
        let mut edited = song.clone();
        let mut stage = Stage::new(&edited, Play::Song);
        let (mut heard, mut depth) = (Vec::new(), 0);
        while heard.len() < expected.len() {
            let left = frames - heard.len() / 2;
            let n = usize::try_from(1 + dice.below(4_000)).expect("a block");
            heard.extend(stage.render(n.min(left)));
            for _ in 0..=dice.below(2) {
                match dice.below(5) {
                    0 | 1 if depth < 40 => {
                        let before = edited.undo_depth();
                        edited = split(&edited, 9.0, edited_parts(&edited), &mut dice);
                        depth += edited.undo_depth() - before;
                    }
                    2 | 3 if depth > 0 => {
                        run(&mut edited, &[Command::Undo]);
                        depth -= 1;
                    }
                    _ => {}
                }
                stage.edit(&edited, dice.below(3) > 0);
            }
        }
        assert_same(name, &heard, &expected);
    }
}

/// いちばん細かく分けたトラックの、配置の数。
fn edited_parts(song: &Session) -> usize {
    let tracks = song.project().tracks.iter();
    tracks.map(|own| own.song.len()).max().unwrap_or(0)
}

/// 右が鳴っているあいだに左を消しても、戻しても、右は続く: 音も、線も。左だけが鳴っているときに消せば、黙って、右から鳴る。
#[test]
fn the_right_part_goes_on_when_the_left_is_deleted_and_comes_back() {
    let half = SR as usize / 2;
    for skipped in [false, true] {
        for (name, mut song) in rolling() {
            let frames = 4 * SR as usize;
            let expected = Stage::new(&song, Play::Song).render(frames);
            let mut stage = Stage::new(&song, Play::Song);
            let at = frames_of(&song, SR, 2.3) + 1_234;
            let mut heard = stage.render(at);
            let cut = split_at(&song, 1, 2.3);
            run(&mut song, &cut);
            stage.edit(&song, !skipped);
            heard.extend(stage.render(if skipped { 0 } else { half }));
            let left = remove(&song, 1);
            run(&mut song, &left);
            stage.edit(&song, true);
            heard.extend(stage.render(half));
            for _ in &left {
                run(&mut song, &[Command::Undo]);
            }
            stage.edit(&song, true);
            heard.extend(stage.render(frames - heard.len() / 2));
            assert_same(name, &heard, &expected);
        }
    }
    for (name, mut song) in rolling() {
        let mut stage = Stage::new(&song, Play::Song);
        let cut = split_at(&song, 1, 2.3);
        run(&mut song, &cut);
        stage.edit(&song, true);
        stage.render(frames_of(&song, SR, 1.1));
        let left = remove(&song, 1);
        run(&mut song, &left);
        stage.edit(&song, true);
        stage.render(1);
        assert_eq!(stage.held(), [], "{name}");
        stage.render(frames_of(&song, SR, 1.2) + 10);
        let mut fresh = Stage::new(&song, Play::Song);
        fresh.render(frames_of(&song, SR, 2.3) + 11);
        assert_eq!(stage.held().len(), fresh.held().len(), "{name}");
    }
}

/// 右のノートを直す: 左が鳴っていれば、左はそのままで、右は境で入り直す。右が鳴っていれば、直したノートだけが変わる。
#[test]
fn editing_a_note_of_the_right_part_leaves_the_left_and_the_other_notes_alone() {
    for (name, mut song) in rolling() {
        let cut = split_at(&song, 1, 2.3);
        run(&mut song, &cut);
        let frames = 4 * SR as usize;
        let mut edited = song.clone();
        for track in &song.project().tracks {
            let Some(right) = track.song.get(1) else {
                continue;
            };
            let aoto_core::ClipContent::Notes(notes) = &right.clip.content else {
                continue;
            };
            let id = notes[0].id;
            let change = Command::NoteSetVelocity {
                track: aoto_core::TrackRef::Id { id: track.id },
                scene: aoto_core::ClipRef::Clip {
                    clip: right.clip.id,
                },
                note: aoto_core::NoteRef::Id { id },
                velocity: 31,
            };
            run(&mut edited, &[change]);
        }
        // はじめから直してあったもの。名前が同じになるように、直す前の計画を 1 度作る。
        let mut early = Stage::new(&song, Play::Song);
        early.edit(&edited, true);
        let expected = early.render(frames);
        let mut stage = Stage::new(&song, Play::Song);
        let mut heard = stage.render(frames_of(&song, SR, 1.7));
        stage.edit(&edited, true);
        heard.extend(stage.render(frames - heard.len() / 2));
        assert_same(name, &heard, &expected);

        let mut stage = Stage::new(&song, Play::Song);
        stage.render(frames_of(&song, SR, 2.6));
        let mut twin = Stage::new(&song, Play::Song);
        twin.render(frames_of(&song, SR, 2.6));
        stage.edit(&edited, true);
        let _ = (stage.render(1), twin.render(1));
        assert_eq!(stage.held(), twin.held(), "{name}");
        assert_eq!(stage.engine.census(), twin.engine.census(), "{name}");
    }
}

/// 覚えているのは、同じ計画の作り手だけ: 左を消してから開き直すと、右は自分の ID で鳴る。開き直すまでは、もとのまま。
#[test]
fn the_names_of_a_split_are_kept_in_the_session_and_not_after_reopening() {
    let (_, mut song) = rolling().remove(0);
    let track = song
        .project()
        .tracks
        .iter()
        .position(|own| !own.song.is_empty());
    let track = track.expect("a track with a song");
    let ids = |song: &Session, nth: usize| {
        let clip = &song.project().tracks[track].song[nth].clip;
        let mut ids: Vec<NoteId> = clip.notes().iter().map(|own| own.id).collect();
        ids.sort_unstable();
        ids
    };
    let at = frames_of(&song, SR, 2.3) + 10;
    let own = song.project().tracks[track].id;
    let heard = |stage: &Stage| -> Vec<NoteId> {
        let of_track = stage.engine.held().filter(|held| held.0 == own);
        of_track.map(|held| held.2).collect()
    };
    let original = ids(&song, 0);
    let mut kept = Stage::new(&song, Play::Song);
    for commands in [split_at(&song, 1, 2.3), remove(&song, 1)] {
        run(&mut song, &commands);
        kept.edit(&song, true);
    }
    let right = ids(&song, 0);
    kept.render(at);
    let mut reopened = Stage::new(&song, Play::Song);
    reopened.render(at);
    let (kept, reopened) = (heard(&kept), heard(&reopened));
    assert!(!kept.is_empty() && kept.len() == reopened.len());
    assert!(kept.iter().all(|id| original.contains(id)));
    assert!(reopened.iter().all(|id| right.contains(id)));
}

pub(super) fn seek(beats: f64) -> Command {
    Command::TransportSeek {
        position: SongPosition::Beats(beats),
    }
}

/// 曲を鳴らしながらの頭出しは、起動したクリップを鳴らしながらの頭出しと同じ。
#[test]
fn a_seek_in_the_song_is_a_seek_beside_a_launched_clip() {
    let mut dice = Dice(31);
    for (name, mut song) in materials() {
        place(&mut song, 0.0, 64.0);
        let mut twin = with_slots(&song, &[placed(&song, 0)]);
        run(&mut twin, &[Command::LoopSetEnabled { enabled: false }]);
        run(&mut twin, &[Command::SceneLaunch { scene: 1.into() }]);
        song = only_the_song(&song);
        run(&mut song, &[Command::TransportStart]);
        run(&mut twin, &[Command::TransportStart]);
        let mut one = Stage::new(&song, Play::Song);
        let mut two = Stage::new(&twin, Play::Launched);
        let (mut heard, mut expected) = (Vec::new(), Vec::new());
        for _ in 0..8 {
            let n = usize::try_from(1 + dice.below(30_000)).expect("a block");
            heard.extend(one.render(n));
            expected.extend(two.render(n));
            let to = f64::from(u32::try_from(dice.below(3_000)).expect("small")) / 100.0;
            for (stage, session) in [(&mut one, &mut song), (&mut two, &mut twin)] {
                run(session, &[seek(to)]);
                stage.edit(session, true);
            }
        }
        assert_same(name, &heard, &expected);
    }
}

pub(super) fn loop_over(start: f64, end: f64) -> [Command; 2] {
    let (start, end) = (SongPosition::Beats(start), SongPosition::Beats(end));
    let enabled = true;
    [
        Command::LoopSet { start, end },
        Command::LoopSetEnabled { enabled },
    ]
}

/// ループの折り返しでは、同じ配置の中でも入り直す: 折り返すたびに、ループの頭で起動し直すのと同じ。
/// ループの頭は、フレームの頭とは限らない。
#[test]
fn a_wrap_enters_again_like_a_launch_at_the_head_of_the_loop() {
    for tempo in [None, Some(133.7), Some(999.0)] {
        for (name, mut song) in materials() {
            let bpm = tempo.unwrap_or(song.project().tempo);
            run(&mut song, &[Command::TempoSet { bpm }]);
            place(&mut song, 1.3, 24.0);
            let mut twin = with_slots(&song, &[placed(&song, 0)]);
            song = only_the_song(&song);
            let launch = Command::SceneLaunch { scene: 1.into() };
            let quantize = |quantize| Command::LaunchSetQuantize { quantize };
            let now = [quantize(LaunchQuantize::None), launch.clone()];
            for own in [&mut song, &mut twin] {
                run(own, &loop_over(1.3, 5.0));
                run(own, &[seek(1.3)]);
            }
            run(&mut twin, &now);
            run(&mut song, &[Command::TransportStart]);
            run(&mut twin, &[Command::TransportStart]);
            let mut one = Stage::new(&song, Play::Song);
            let mut two = Stage::new(&twin, Play::Launched);
            let lap = frames_of(&song, SR, 3.7);
            let (mut heard, mut expected) = (one.render(lap / 2), two.render(lap / 2));
            run(&mut twin, &[quantize(LaunchQuantize::EightBars)]);
            for _ in 0..6 {
                // 次の境はループの外: 折り返しで起きる。
                run(&mut twin, std::slice::from_ref(&launch));
                two.edit(&twin, true);
                heard.extend(one.render(lap));
                expected.extend(two.render(lap));
            }
            assert_same(&format!("{name} {tempo:?}"), &heard, &expected);
        }
    }
}

/// 配置の途中への折り返しは、そこへの頭出しと同じ (ループの頭が、フレームの頭にあるとき)。
#[test]
fn a_wrap_into_a_placement_is_a_seek_to_the_head_of_the_loop() {
    for (name, mut song) in materials() {
        run(&mut song, &[Command::TempoSet { bpm: 120.0 }]);
        place(&mut song, 0.0, 24.0);
        song = only_the_song(&song);
        run(&mut song, &[Command::TransportStart]);
        let mut twin = song.clone();
        run(&mut song, &loop_over(1.25, 4.5));
        let mut one = Stage::new(&song, Play::Song);
        let mut two = Stage::new(&twin, Play::Song);
        let first = frames_of(&song, SR, 4.5);
        let (mut heard, mut expected) = (one.render(first), two.render(first));
        for _ in 0..3 {
            run(&mut twin, &[seek(1.25)]);
            two.edit(&twin, true);
            let lap = frames_of(&song, SR, 3.25);
            heard.extend(one.render(lap));
            expected.extend(two.render(lap));
        }
        assert_same(name, &heard, &expected);
    }
}

/// 折り返しながら鳴っていても、同じ中身の計画への取り替えと、ブロックの切り方は、音を変えない。
#[test]
fn swapping_equal_plans_around_a_wrap_changes_nothing() {
    let mut dice = Dice(37);
    for (name, mut song) in materials() {
        for (at, beats) in [(0.0, 1.5), (1.5, 1.0), (3.0, 1.0), (4.0, 2.0)] {
            place(&mut song, at, beats);
        }
        song = only_the_song(&song);
        run(&mut song, &loop_over(0.7, 4.0));
        run(&mut song, &[Command::TransportStart]);
        let frames = 6 * SR as usize;
        let mut steady = Stage::new(&song, Play::Song);
        let expected = steady.render(frames);
        // 境と折り返しのフレームの前後でも替える。
        let mut cuts: Vec<usize> = (0..200)
            .map(|_| usize::try_from(dice.below(frames as u64)).expect("a frame"))
            .collect();
        for lap in 0..4 {
            for edge in [1.5, 2.5, 3.0, 4.0] {
                let at = frames_of(&song, SR, edge + 3.3 * f64::from(lap));
                cuts.extend((at.saturating_sub(2)..at + 3).filter(|at| *at < frames));
            }
        }
        cuts.sort_unstable();
        let mut stage = Stage::new(&song, Play::Song);
        let mut heard = Vec::new();
        for cut in cuts.into_iter().chain([frames]) {
            heard.extend(stage.render(cut - heard.len() / 2));
            stage.edit(&song, true);
        }
        assert_same(name, &heard, &expected);
        // 折り返しのフレームで、ループの外の配置に一瞬だけ入ることもない。
        assert_eq!(stage.engine.census(), steady.engine.census(), "{name}");
    }
}

/// 止めたトラックは、流れを開き直しても、曲に戻らない。曲を鳴らしているトラックは、曲を続ける。
#[test]
fn a_stopped_track_stays_stopped_in_a_reopened_stream() {
    let mut song = staggered(2, 0);
    let long = [1, 2].map(|track| Command::ArrangeAdd {
        track: track.into(),
        scene: 1.into(),
        start: SongPosition::Beats(0.0),
        length: Some(16.0),
    });
    run(&mut song, &long);
    run(&mut song, &[Command::TransportStart]);
    let mut stage = Stage::new(&song, Play::Song);
    stage.render(1_000);
    let quantize = LaunchQuantize::None;
    let launch = Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    };
    let stop = Command::TrackStop { track: 1.into() };
    run(
        &mut song,
        &[Command::LaunchSetQuantize { quantize }, launch, stop],
    );
    stage.edit(&song, true);
    stage.render(1_000);
    let tracks = |stage: &Stage| {
        let mut all: Vec<_> = stage.engine.held().map(|own| own.0).collect();
        all.dedup();
        all
    };
    let playing = [song.project().tracks[1].id];
    assert_eq!(tracks(&stage), playing);
    let point = stage.engine.resume_point().expect("a point");
    let words = point.launches.to_words();
    assert_eq!(
        aoto_engine::launch::Launches::from_words(&words),
        point.launches
    );
    stage.engine = Engine::playing(SR, Play::Song);
    stage.engine.resume(&point);
    stage.planner = Planner::new(SR);
    stage.plan = Stage::made(&mut stage.planner, &song);
    stage.render(1_000);
    assert_eq!(tracks(&stage), playing);
}

/// 起動と配置の境が同じフレームなら、起動だけが起きる: 境のない曲から起動したのと同じ。
#[test]
fn a_launch_wins_over_a_boundary_in_the_same_frame() {
    for (name, plain) in materials() {
        let rendered = |parts: &[(f64, f64)]| {
            let mut song = plain.clone();
            // どちらの曲でも、はじめの配置は同じ ID。
            for (at, beats) in parts {
                place(&mut song, *at, *beats);
            }
            let scene = launched(&song)[0].1;
            song = only_the_song(&song);
            run(&mut song, &[Command::TransportStart]);
            let mut stage = Stage::new(&song, Play::Song);
            let mut heard = stage.render(frames_of(&song, SR, 3.0));
            let quantize = LaunchQuantize::Bar;
            run(&mut song, &[Command::LaunchSetQuantize { quantize }]);
            run(
                &mut song,
                &[Command::SceneLaunch {
                    scene: scene.into(),
                }],
            );
            stage.edit(&song, true);
            heard.extend(stage.render(frames_of(&song, SR, 3.0)));
            (heard, stage.engine.census().started)
        };
        let (heard, started) = rendered(&[(0.0, 4.0), (4.0, 4.0)]);
        let (expected, once) = rendered(&[(0.0, 8.0)]);
        assert_same(name, &heard, &expected);
        assert_eq!(started, once, "{name}");
    }
}

/// 折り返しより先に何もない曲でも、折り返せば、頭の配置に入る。
#[test]
fn a_wrap_finds_the_song_again_when_nothing_was_ahead() {
    let started = |far: bool| {
        let mut song = staggered(1, 0);
        for at in std::iter::once(0.0).chain(far.then_some(40.0)) {
            let add = Command::ArrangeAdd {
                track: 1.into(),
                scene: 1.into(),
                start: SongPosition::Beats(at),
                length: Some(1.0),
            };
            run(&mut song, &[add]);
        }
        run(&mut song, &loop_over(0.0, 2.0));
        run(&mut song, &[Command::TransportStart]);
        let mut stage = Stage::new(&song, Play::Song);
        stage.render(frames_of(&song, SR, 9.0));
        stage.engine.census().started
    };
    assert_eq!(started(false), 5 * 16);
    assert_eq!(started(true), 5 * 16);
}

/// 鳴っている右を動かすと、頭が違うので、同じ株でも入り直す。
#[test]
fn a_part_moved_under_the_playhead_enters_again() {
    let mut song = staggered(1, 0);
    let add = Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: SongPosition::Beats(0.0),
        length: Some(16.0),
    };
    run(&mut song, &[add, Command::TransportStart]);
    let cut = split_at(&song, 1, 4.0);
    run(&mut song, &cut);
    let mut stage = Stage::new(&song, Play::Song);
    stage.render(frames_of(&song, SR, 6.4));
    let (before, held) = (stage.engine.census(), stage.held().len());
    assert!(held > 1);
    let shift = Command::ArrangeMove {
        track: 1.into(),
        placement: 2.into(),
        start: SongPosition::Beats(4.001),
        to_track: None,
    };
    run(&mut song, &[shift]);
    stage.edit(&song, true);
    stage.render(1);
    let after = stage.engine.census();
    let held = u64::try_from(held).expect("a few");
    assert_eq!(after.released - before.released, held);
    assert_eq!(after.started - before.started, held);
}

/// 左がもうない右を、さらに分けて、その左も同時に消す。残りの右は、続く。
#[test]
fn a_part_of_a_part_goes_on_too() {
    for (name, mut song) in rolling() {
        let frames = 4 * SR as usize;
        let expected = Stage::new(&song, Play::Song).render(frames);
        let mut stage = Stage::new(&song, Play::Song);
        let mut heard = stage.render(frames_of(&song, SR, 2.6));
        for at in [1.1, 1.9, 2.4] {
            let cut = split_at(&song, 1, at);
            run(&mut song, &cut);
            let left = remove(&song, 1);
            run(&mut song, &left);
            stage.edit(&song, true);
            heard.extend(stage.render(3_000));
        }
        heard.extend(stage.render(frames - heard.len() / 2));
        assert_same(name, &heard, &expected);
    }
}

/// ループの頭がフレームの途中にあっても、鳴るのは頭から後ろだけ: そこから始まるように切った配置と同じ。
#[test]
fn a_wrap_plays_nothing_from_before_the_head_of_the_loop() {
    // 240 BPM・48 kHz: 1 フレームは 806.4 tick。頭から鳴らし始めるので、終わりは、フレームの頭の 400 tick あと。
    let tick = |ticks: u64| Beats::from_ticks(ticks).to_f64();
    let start = 5_000 * 8_064 / 10 + 97;
    let end = start + 15_000 * 8_064 / 10 + 400;
    for style in [None, Some(ArpStyle::Up), Some(ArpStyle::Random)] {
        let mut song = staggered(1, 0);
        let (track, scene) = (1.into(), 1.into());
        if let Some(style) = style {
            let kind = DeviceKind::Arpeggiator;
            let position = 1;
            run(
                &mut song,
                &[Command::DeviceInsert {
                    track: 1.into(),
                    position,
                    kind,
                    chain: None,
                }],
            );
            let set = |param, value| Command::DeviceSetParam {
                track: 1.into(),
                device: 1.into(),
                param,
                value,
            };
            run(
                &mut song,
                &[
                    set(ParamId::ArpStyle, style.into()),
                    set(ParamId::ArpRetrigger, BandSwitch::Enabled.into()),
                ],
            );
        }
        // 頭のすぐ手前で、始まって終わるものと、始まって伸びるもの。伸びるほうは、頭では、もう鳴っている途中。
        let note = |pitch, length| Command::NoteAdd {
            track,
            scene,
            pitch,
            start: tick(start - 200),
            length,
            velocity: 100,
        };
        let add = Command::ArrangeAdd {
            track,
            scene,
            start: SongPosition::Beats(0.0),
            length: Some(8.0),
        };
        run(&mut song, &[note(100, tick(100)), note(101, 0.3), add]);
        run(&mut song, &loop_over(tick(start), tick(end)));
        let mut twin = song.clone();
        let trim = Command::ArrangeTrim {
            track,
            placement: 1.into(),
            start: SongPosition::Beats(tick(start)),
            end: SongPosition::Beats(8.0),
        };
        run(&mut twin, &[trim]);
        let [(heard, one), (expected, two)] = [song, twin].map(|mut own| {
            run(&mut own, &[seek(tick(start)), Command::TransportStart]);
            let mut stage = Stage::new(&own, Play::Song);
            (stage.render(80_000), stage.engine.census())
        });
        assert_eq!(one, two);
        assert_same("trimmed", &heard, &expected);
    }
}

/// 消して戻したトラックは、別のトラックとして、はじめから: 前の起動ではなく、曲を鳴らす。
#[test]
fn a_track_that_comes_back_plays_the_song() {
    let mut song = staggered(1, 0);
    let (track, scene) = (1.into(), 1.into());
    let add = Command::ArrangeAdd {
        track,
        scene,
        start: SongPosition::Beats(0.0),
        length: Some(16.0),
    };
    let quantize = LaunchQuantize::None;
    let launch = Command::ClipLaunch { track, scene };
    run(&mut song, &[add, Command::LaunchSetQuantize { quantize }]);
    run(&mut song, &[launch, Command::TransportStart]);
    let clips = |stage: &Stage| {
        let mut all: Vec<_> = stage.held().iter().map(|own| own.0).collect();
        all.dedup();
        all
    };
    let own = &song.project().tracks[0];
    let slot = own.clips[0].as_ref().expect("a clip").id;
    let placed = own.song[0].clip.id;
    let mut stage = Stage::new(&song, Play::Song);
    stage.render(1_000);
    assert_eq!(clips(&stage), [slot]);
    run(&mut song, &[Command::TrackRemove { track }, Command::Undo]);
    stage.edit(&song, true);
    stage.render(1_000);
    assert_eq!(clips(&stage), [placed]);
}

/// ループの終わりのフレームで同じ計画に替えても、ループのすぐ外にある配置の、伸びているノートに入らない。
#[test]
fn a_swap_at_the_end_of_a_loop_does_not_peek_behind_it() {
    let mut song = staggered(1, 0);
    let (track, scene) = (1.into(), 1.into());
    let at = SongPosition::Beats;
    let add = |start: f64| Command::ArrangeAdd {
        track,
        scene,
        start: at(start),
        length: Some(1.0),
    };
    let trim = Command::ArrangeTrim {
        track,
        placement: 2.into(),
        start: at(1.25),
        end: at(2.0),
    };
    run(&mut song, &[add(0.0), add(1.0), trim]);
    run(&mut song, &loop_over(0.0, 1.25));
    run(&mut song, &[Command::TransportStart]);
    // 1.25 拍は 15,000 フレーム。
    let counted = |swapped: bool| {
        let mut stage = Stage::new(&song, Play::Song);
        stage.render(15_000);
        if swapped {
            stage.edit(&song, true);
        }
        stage.render(1);
        stage.engine.census()
    };
    assert_eq!(counted(true), counted(false));
}
