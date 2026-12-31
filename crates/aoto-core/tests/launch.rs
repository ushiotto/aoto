//! 起動の依頼の並び ([`aoto_core::Runtime::requests`]) と、起動の設定。

#![cfg(test)]

use aoto_core::strategies::any_command;
use aoto_core::{
    ActiveReport, Beats, ClipId, ClipOrigin, Command, CommandError, EmptySlots, Grid, LaneReport,
    LaunchAction, LaunchMode, LaunchQuantize, LaunchReport, LaunchRequest, Session, SlotPhase,
    TimeSignature, TrackId, MAX_PENDING_LAUNCHES,
};
use proptest::prelude::*;

fn run(s: &mut Session, command: Command) {
    s.dispatch(&command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn launch(s: &mut Session, track: usize, scene: usize) {
    run(
        s,
        Command::ClipLaunch {
            track: track.into(),
            scene: scene.into(),
        },
    );
}

fn stop(s: &mut Session, track: usize) {
    run(
        s,
        Command::TrackStop {
            track: track.into(),
        },
    );
}

fn track(s: &Session, number: usize) -> TrackId {
    s.project().tracks[number - 1].id
}

fn clip(s: &Session, track: usize, scene: usize) -> ClipId {
    s.project().tracks[track - 1].clips[scene - 1]
        .as_ref()
        .expect("clip")
        .id
}

fn of(s: &Session, number: usize) -> Vec<LaunchRequest> {
    s.runtime().requests_of(track(s, number)).to_vec()
}

/// 起動したクリップのまま鳴っている、世代 `launch` の起動。
fn playing(launch: u64, origin: ClipOrigin) -> ActiveReport {
    ActiveReport {
        launch,
        origin,
        counted: aoto_core::Beats::ZERO,
        moved: None,
    }
}

/// 曲が動いているデモ。何も起動していない。
fn rolling() -> Session {
    let mut s = Session::demo();
    run(&mut s, Command::TransportStart);
    s
}

#[test]
fn a_launch_waits_only_while_the_song_moves_and_the_clip_setting_wins_over_the_global_one() {
    let mut s = Session::demo();
    launch(&mut s, 1, 1);
    assert_eq!(of(&s, 1)[0].quantize, LaunchQuantize::None);
    assert!(s.runtime().transport().playing());
    launch(&mut s, 1, 2);
    assert_eq!(of(&s, 1)[1].quantize, LaunchQuantize::Bar);
    run(
        &mut s,
        Command::ClipSetLaunchQuantize {
            track: 1.into(),
            scene: 1.into(),
            quantize: Some(LaunchQuantize::Quarter),
        },
    );
    run(
        &mut s,
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::EightBars,
        },
    );
    launch(&mut s, 1, 1);
    launch(&mut s, 1, 2);
    stop(&mut s, 1);
    let waits: Vec<_> = of(&s, 1).iter().map(|entry| entry.quantize).collect();
    let [none, bar, quarter, eight] = [
        LaunchQuantize::None,
        LaunchQuantize::Bar,
        LaunchQuantize::Quarter,
        LaunchQuantize::EightBars,
    ];
    assert_eq!(waits, [none, bar, quarter, eight, eight]);
}

#[test]
fn a_toggle_clip_stops_when_it_is_launched_again_and_a_scene_always_starts_it() {
    let mut s = rolling();
    run(
        &mut s,
        Command::ClipSetLaunchMode {
            track: 1.into(),
            scene: 1.into(),
            mode: LaunchMode::Toggle,
        },
    );
    let start = LaunchAction::Start {
        clip: clip(&s, 1, 1),
    };
    for _ in 0..3 {
        launch(&mut s, 1, 1);
    }
    let actions = |s: &Session| -> Vec<_> { of(s, 1).iter().map(|entry| entry.action).collect() };
    let withdraw = LaunchAction::Withdraw { launch: 1 };
    assert_eq!(actions(&s), [start, withdraw, start]);
    run(&mut s, Command::SceneLaunch { scene: 1.into() });
    assert_eq!(actions(&s).last(), Some(&start));
    assert_eq!(actions(&s).len(), 4);
    // 既定のクリップは、頭から鳴らし直す。
    launch(&mut s, 4, 1);
    let again = of(&s, 4);
    assert_eq!(again[0].action, again[1].action);
    assert!(again[0].launch < again[1].launch);
}

#[test]
fn the_empty_slots_of_a_scene_stop_their_tracks_or_leave_them() {
    for (empty_slots, last) in [
        (EmptySlots::Stop, Some(LaunchAction::Stop)),
        (EmptySlots::Leave, None),
    ] {
        let mut s = rolling();
        run(&mut s, Command::LaunchSetEmptySlots { empty_slots });
        // Bass には、1 番めのシーンにクリップがない。
        launch(&mut s, 2, 2);
        let started = of(&s, 2)[0].action;
        run(&mut s, Command::SceneLaunch { scene: 1.into() });
        let actions: Vec<_> = of(&s, 2).iter().map(|entry| entry.action).collect();
        let expected: Vec<_> = [Some(started), last].into_iter().flatten().collect();
        assert_eq!(actions, expected, "{empty_slots:?}");
        // 1 度も頼まれていないトラックは、曲を鳴らしているので、同じに止める。止めてあれば、もう足さない。
        let never = |s: &Session| -> Vec<_> { of(s, 3).iter().map(|entry| entry.action).collect() };
        assert_eq!(never(&s), last.as_slice(), "{empty_slots:?}");
        run(&mut s, Command::SceneLaunch { scene: 1.into() });
        assert_eq!(never(&s), last.as_slice(), "{empty_slots:?}");
    }
}

/// シーンの起動でも、クリップごとの境界が、曲の境界より優先する。
#[test]
fn a_scene_starts_each_clip_on_its_own_boundary() {
    let mut s = rolling();
    run(
        &mut s,
        Command::ClipSetLaunchQuantize {
            track: 1.into(),
            scene: 2.into(),
            quantize: Some(LaunchQuantize::Quarter),
        },
    );
    run(&mut s, Command::SceneLaunch { scene: 2.into() });
    assert_eq!(of(&s, 1)[0].quantize, LaunchQuantize::Quarter);
    assert_eq!(of(&s, 2)[0].quantize, LaunchQuantize::Bar);
}

#[test]
fn a_full_queue_is_refused_whole_and_a_stop_that_does_not_wait_always_goes_through() {
    let mut s = rolling();
    for _ in 0..MAX_PENDING_LAUNCHES {
        launch(&mut s, 1, 1);
    }
    let refused = CommandError::TooManyLaunches {
        track: track(&s, 1),
        limit: MAX_PENDING_LAUNCHES,
    };
    let before = s.clone();
    for command in [
        Command::ClipLaunch {
            track: 1.into(),
            scene: 2.into(),
        },
        Command::SceneLaunch { scene: 1.into() },
        Command::TrackStop { track: 1.into() },
    ] {
        assert_eq!(s.dispatch(&command), Err(refused.clone()));
        assert_eq!(s, before, "{command:?} が、断られたのに何かを変えました");
    }
    run(&mut s, Command::TrackStopNow { track: 1.into() });
    assert_eq!(of(&s, 1).len(), 1);
    launch(&mut s, 1, 1);
}

#[test]
fn settling_drops_only_what_the_engine_has_finished_with() {
    let mut s = rolling();
    for scene in [1, 2, 3, 1] {
        launch(&mut s, 1, scene);
    }
    let all = of(&s, 1);
    let revision = s.runtime().revision();
    let report = |applied, active: Option<usize>, queued: Option<usize>| LaunchReport {
        row: aoto_core::RowReport::default(),
        applied,
        lanes: vec![LaneReport {
            song: None,
            track: all[0].track,
            active: active.map(|index| playing(all[index].launch, ClipOrigin::SONG_START)),
            queued: queued.map(|index| (all[index].launch, Beats::ZERO)),
        }],
    };
    // 何も当てていなければ、何も消さない。
    s.settle_launches(&LaunchReport::default(), false);
    assert_eq!(of(&s, 1), all);
    // 3 つめまで当てて、1 つめが鳴り、3 つめが待っている。
    s.settle_launches(&report(all[2].launch, Some(0), Some(2)), false);
    assert_eq!(of(&s, 1), [all[0], all[2], all[3]]);
    assert_eq!(s.runtime().revision(), revision);
    // すべて当てて、止まっている。最後の依頼だけは、トラックがあるあいだ残す。起動だったなら、フォローアクションが止めた。
    let finished = report(all[3].launch, None, None);
    s.settle_launches(&finished, false);
    let ended = LaunchRequest {
        action: LaunchAction::Stop,
        quantize: LaunchQuantize::None,
        ..all[3]
    };
    assert_eq!(of(&s, 1), [ended]);
    let id = all[0].track;
    run(&mut s, Command::TrackRemove { track: 1.into() });
    s.settle_launches(&finished, false);
    assert_eq!(s.runtime().requests_of(id)[0].action, LaunchAction::Cut);
    s.settle_launches(
        &LaunchReport {
            row: aoto_core::RowReport::default(),
            applied: s.runtime().launches(),
            lanes: Vec::new(),
        },
        false,
    );
    assert_eq!(s.runtime().requests_of(id), []);
}

#[test]
fn without_a_stream_the_queue_never_fills_up() {
    let mut s = rolling();
    for _ in 0..MAX_PENDING_LAUNCHES * 3 {
        launch(&mut s, 1, 1);
        s.settle_launches(&LaunchReport::default(), true);
        assert_eq!(of(&s, 1).len(), 1);
    }
}

#[test]
fn a_clip_or_track_that_goes_away_cancels_its_requests_without_reviving_older_ones() {
    let mut s = rolling();
    launch(&mut s, 1, 1);
    launch(&mut s, 1, 3);
    run(
        &mut s,
        Command::ClipClear {
            track: 1.into(),
            scene: 3.into(),
        },
    );
    run(&mut s, Command::Undo);
    assert_eq!(of(&s, 1)[1].action, LaunchAction::Cancelled);
    // 消えたのは待っていたクリップだけ: その前に鳴っていたものは、鳴り続けることになっている。
    assert_eq!(s.runtime().clip_of(track(&s, 1)), Some(clip(&s, 1, 1)));

    launch(&mut s, 2, 2);
    let before = s.runtime().launches();
    run(&mut s, Command::TrackRemove { track: 2.into() });
    run(&mut s, Command::Undo);
    let left = of(&s, 2);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].action, LaunchAction::Cut);
    assert!(left[0].launch > before);
    // 待たない起動も、トラックが 1 度消えたことは消さない。
    run(&mut s, Command::TransportStop);
    launch(&mut s, 2, 2);
    assert_eq!(of(&s, 2)[0].action, LaunchAction::Cut);
}

#[test]
fn slots_tell_queued_playing_and_stopping_apart() {
    let mut s = Session::demo();
    let (id, one, two) = (track(&s, 1), clip(&s, 1, 1), clip(&s, 1, 2));
    launch(&mut s, 1, 1);
    let rows = |s: &Session, report: &LaunchReport| -> Vec<_> {
        let slots = s
            .runtime()
            .slots(s.project(), report, Beats::from_f64(9.0).expect("beats"));
        slots
            .iter()
            .map(|slot| {
                (
                    slot.clip,
                    slot.phase,
                    slot.origin,
                    slot.target,
                    slot.position,
                )
            })
            .collect()
    };
    let none = LaunchReport::default();
    assert_eq!(
        rows(&s, &none),
        [(one, SlotPhase::Queued, None, None, None)],
        "音声スレッドが受け取るまでは、鳴っていると言わない"
    );
    let playing = LaunchReport {
        row: aoto_core::RowReport::default(),
        applied: 1,
        lanes: vec![LaneReport {
            song: None,
            track: id,
            active: Some(playing(
                1,
                ClipOrigin::at(Beats::from_f64(8.0).expect("beats")),
            )),
            queued: None,
        }],
    };
    launch(&mut s, 1, 2);
    assert_eq!(
        rows(&s, &playing),
        [
            (one, SlotPhase::Playing, Some(8.0), None, Some(1.0)),
            (two, SlotPhase::Queued, None, None, None),
        ]
    );
    stop(&mut s, 1);
    assert_eq!(
        rows(&s, &playing),
        [(one, SlotPhase::Stopping, Some(8.0), None, Some(1.0))]
    );
    let stopping = LaunchReport {
        row: aoto_core::RowReport::default(),
        applied: 3,
        lanes: vec![LaneReport {
            song: None,
            queued: Some((3, Beats::from_f64(12.0).expect("beats"))),
            ..playing.lanes[0]
        }],
    };
    assert_eq!(
        rows(&s, &stopping),
        [(one, SlotPhase::Stopping, Some(8.0), Some(12.0), Some(1.0))]
    );
}

/// 音の出所: 曲のままのトラックは出ない。エンジンが受け取る前の依頼も、受け取ったあとの報告も、同じに見える。
#[test]
fn the_sources_show_the_tracks_that_have_left_the_song() {
    use aoto_core::SourceKind::{Session as Launched, Song, Stopped};
    let mut s = rolling();
    let id = track(&s, 1);
    let of = |s: &Session, report: &LaunchReport| -> Vec<_> {
        let sources = s.runtime().sources(s.project(), report);
        let own = sources
            .iter()
            .map(|own| (own.track, own.source, own.next, own.target));
        own.collect()
    };
    let at = |applied, active, song, queued| LaunchReport {
        row: aoto_core::RowReport::default(),
        applied,
        lanes: vec![LaneReport {
            track: id,
            active,
            song,
            queued,
        }],
    };
    let new = LaunchReport::default();
    assert_eq!(of(&s, &new), []);
    let bar = Beats::from_f64(4.0).expect("beats");
    let back = |now| Command::ArrangeReturn {
        track: Some(1.into()),
        now,
    };
    launch(&mut s, 1, 1);
    assert_eq!(of(&s, &new), [(id, Song, Some(Launched), None)]);
    let waiting = at(1, None, Some(0), Some((1, bar)));
    assert_eq!(of(&s, &waiting), [(id, Song, Some(Launched), Some(4.0))]);
    let playing = at(1, Some(playing(1, ClipOrigin::SONG_START)), None, None);
    assert_eq!(of(&s, &playing), [(id, Launched, None, None)]);
    run(&mut s, back(false));
    assert_eq!(of(&s, &playing), [(id, Launched, Some(Song), None)]);
    assert_eq!(of(&s, &at(2, None, Some(2), None)), []);
    run(&mut s, Command::TrackStopNow { track: 1.into() });
    let stopped = at(3, None, None, None);
    assert_eq!(of(&s, &stopped), [(id, Stopped, None, None)]);
    // 消えて戻ったトラックは、はじめから。
    run(&mut s, Command::TrackRemove { track: 1.into() });
    run(&mut s, Command::Undo);
    assert_eq!(of(&s, &stopped), []);
}

/// 曲へ戻す依頼は、すべてのトラックで 1 つの世代、revision 1 つ。再生は始めず、プロジェクトは変わらない。
#[test]
fn returning_every_track_is_one_request() {
    let mut s = Session::demo();
    let (project, revision) = (s.project().clone(), s.runtime().revision());
    let all = Command::ArrangeReturn {
        track: None,
        now: false,
    };
    run(&mut s, all);
    let requests = s.runtime().requests();
    let tracks = s.project().tracks.iter().filter(|own| own.role.has_clips());
    assert_eq!(requests.len(), tracks.count());
    // 曲が止まっているので、待たない。
    assert!(requests
        .iter()
        .all(|own| (own.launch, own.action, own.quantize)
            == (1, LaunchAction::Return, LaunchQuantize::None)));
    assert_eq!(s.runtime().revision().get(), revision.get() + 1);
    assert!(!s.runtime().transport().playing());
    assert_eq!(*s.project(), project);
}

fn toggle(track: usize, scene: usize) -> Command {
    Command::ClipSetLaunchMode {
        track: track.into(),
        scene: scene.into(),
        mode: LaunchMode::Toggle,
    }
}

/// 待っている toggle のクリップをもう一度押すと、その起動だけが取り下げられ、鳴っているクリップは続く (画面の見え方も)。
/// 鳴っている toggle のクリップなら、次の境界で止まる。どちらも、エンジンが受け取る前から、そう見える。
#[test]
fn pressing_a_queued_toggle_clip_again_withdraws_only_that_launch() {
    let mut s = rolling();
    run(&mut s, toggle(1, 1));
    run(&mut s, toggle(1, 2));
    let (id, one, two) = (track(&s, 1), clip(&s, 1, 1), clip(&s, 1, 2));
    launch(&mut s, 1, 1);
    let report = LaunchReport {
        row: aoto_core::RowReport::default(),
        applied: 1,
        lanes: vec![LaneReport {
            song: None,
            track: id,
            active: Some(playing(1, ClipOrigin::SONG_START)),
            queued: None,
        }],
    };
    let phases = |s: &Session| -> Vec<_> {
        let slots = s.runtime().slots(s.project(), &report, Beats::ZERO);
        slots.iter().map(|slot| (slot.clip, slot.phase)).collect()
    };
    launch(&mut s, 1, 2);
    assert_eq!(
        phases(&s),
        [(one, SlotPhase::Playing), (two, SlotPhase::Queued)]
    );
    launch(&mut s, 1, 2);
    assert_eq!(phases(&s), [(one, SlotPhase::Playing)]);
    assert_eq!(s.runtime().clip_of(id), Some(one));
    assert_eq!(of(&s, 1).len(), 3, "鳴っている起動の依頼を消さない");
    // 鳴っているのか、置き換えられるまで待っていただけなのかは、報告で分かる。
    s.settle_launches(&report, false);
    launch(&mut s, 1, 1);
    assert_eq!(phases(&s), [(one, SlotPhase::Stopping)]);
}

/// 待っているうちに置き換えられた起動は、置き換えたものが取り下げられても戻らない (#282)。もう鳴っていたのなら、鳴り続ける。
/// 書き出すのは、このまま待てば鳴るもの。
#[test]
fn a_launch_replaced_while_it_waited_does_not_come_back() {
    let mut s = rolling();
    run(&mut s, toggle(1, 2));
    let (id, one, two) = (track(&s, 1), clip(&s, 1, 1), clip(&s, 1, 2));
    let heard = |s: &Session, report: &LaunchReport| {
        let runtime = s.runtime_as_of(report).outcomes();
        assert_eq!(
            runtime.requests_of(id).len(),
            runtime.clip_of(id).iter().count()
        );
        runtime.clip_of(id)
    };
    // まだ 1 つも当たっていないエンジンと、最初の起動がもう鳴っているエンジン。
    let waiting = LaunchReport {
        row: aoto_core::RowReport::default(),
        applied: 0,
        lanes: Vec::new(),
    };
    let sounding = LaunchReport {
        row: aoto_core::RowReport::default(),
        applied: 1,
        lanes: vec![LaneReport {
            song: None,
            track: id,
            active: Some(playing(1, ClipOrigin::SONG_START)),
            queued: None,
        }],
    };
    launch(&mut s, 1, 1);
    assert_eq!(heard(&s, &waiting), Some(one));
    launch(&mut s, 1, 2);
    assert_eq!(heard(&s, &waiting), Some(two));
    assert_eq!(heard(&s, &sounding), Some(two));
    launch(&mut s, 1, 2);
    assert_eq!(heard(&s, &waiting), None);
    assert_eq!(heard(&s, &sounding), Some(one));
}

/// 曲が止まっているあいだは、鳴っていた toggle のクリップを押しても、始まる (止める依頼にならない)。
#[test]
fn a_toggle_clip_pressed_while_the_song_is_stopped_starts() {
    let mut s = rolling();
    run(&mut s, toggle(1, 1));
    launch(&mut s, 1, 1);
    run(&mut s, Command::TransportStop);
    launch(&mut s, 1, 1);
    assert!(s.runtime().transport().playing());
    let last = *of(&s, 1).last().expect("a request");
    let start = LaunchAction::Start {
        clip: clip(&s, 1, 1),
    };
    assert_eq!((last.action, last.quantize), (start, LaunchQuantize::None));
}

/// 止まっているときの起動は、直前の境界へ戻って始まる。シーンでは、クリップごとの境界のうち、いちばん粗いもの。
/// 止めても、頭出しをしても、忘れる。
#[test]
fn a_launch_from_a_stopped_song_asks_to_start_from_its_boundary() {
    let mut s = Session::demo();
    let align = |s: &Session| s.runtime().transport().align();
    assert_eq!(align(&s), LaunchQuantize::None);
    launch(&mut s, 1, 1);
    assert_eq!(align(&s), LaunchQuantize::Bar);
    run(&mut s, Command::TransportStop);
    assert_eq!(align(&s), LaunchQuantize::None);
    run(
        &mut s,
        Command::ClipSetLaunchQuantize {
            track: 1.into(),
            scene: 2.into(),
            quantize: Some(LaunchQuantize::FourBars),
        },
    );
    run(&mut s, Command::SceneLaunch { scene: 2.into() });
    assert_eq!(align(&s), LaunchQuantize::FourBars);
    run(
        &mut s,
        Command::TransportSeek {
            position: 3.0.into(),
        },
    );
    assert_eq!(align(&s), LaunchQuantize::None);
    run(&mut s, Command::TransportStop);
    run(&mut s, Command::TransportStart);
    assert_eq!(align(&s), LaunchQuantize::None);
}

#[test]
fn grids_longer_than_a_bar_count_from_the_start_of_the_song() {
    let beats = |value: f64| Beats::from_f64(value).expect("beats");
    let waltz = TimeSignature::new(3, 4).expect("signature");
    for (grid, position, next) in [
        (Grid::Bars(2), 0.0, 0.0),
        (Grid::Bars(2), 0.5, 6.0),
        (Grid::Bars(2), 3.0, 6.0),
        (Grid::Bars(8), 24.25, 48.0),
        (Grid::Bars(0), 3.5, 6.0),
        // 3/4 の 2 分音符は、小節の頭で数え直す。
        (Grid::Half, 0.5, 2.0),
        (Grid::Half, 2.5, 3.0),
    ] {
        assert_eq!(
            grid.at_or_after(beats(position), waltz),
            beats(next),
            "{grid:?} {position}"
        );
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どんな依頼の列のあとでも、並びは決まりを守る: トラックごとに世代の順で、上限を超えず、指すものはいまのプロジェクトにある。
    #[test]
    fn the_queue_keeps_its_rules(commands in prop::collection::vec(any_command(), 0..80)) {
        let mut s = rolling();
        for command in &commands {
            let _ = s.dispatch(command);
            let requests = s.runtime().requests();
            prop_assert!(requests.windows(2).all(|pair| {
                (pair[0].track, pair[0].launch) < (pair[1].track, pair[1].launch)
            }), "{:?}", requests);
            for track in requests.chunk_by(|a, b| a.track == b.track) {
                prop_assert!(track.len() <= MAX_PENDING_LAUNCHES + 1);
                let here = s.project().tracks.iter().find(|t| t.id == track[0].track);
                for entry in track {
                    prop_assert!(entry.launch <= s.runtime().launches());
                    if let LaunchAction::Start { clip } = entry.action {
                        prop_assert!(here.is_some_and(|t| t.clips.iter().flatten().any(|c| c.id == clip)));
                    }
                }
            }
        }
    }
}
