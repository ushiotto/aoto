//! 起動の予約 (R15)。

use super::*;

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

/// 画面が見る、トラック 1 (Kick) の止まっていないスロット: 状態と、始まるか止まる拍と、頭の拍。
fn first_track(playhead: &aoto_ipc::Playhead) -> Vec<(SlotPhase, Option<f64>, Option<f64>)> {
    let first = playhead.slots.iter().filter(|slot| slot.track.get() == 7);
    first
        .map(|slot| (slot.phase, slot.target, slot.origin))
        .collect()
}

/// 待っている起動は、受け取られたとき (始まる拍が決まる) と、起きたときに、1 度ずつ画面に届く。
/// 音声のコールバックは、確保も解放もしない (`Mock::pump` が `assert_no_alloc` の中で呼ぶ)。
#[test]
fn a_queued_launch_is_told_when_it_is_taken_and_when_it_fires() {
    // 174 BPM、48 kHz: 4 拍は 66,206.9 フレーム。
    let rig = Rig::playing(vec![device("mock:a")]);
    let told = || {
        rig.state
            .tick_audio()
            .map(|change| first_track(&change.playhead))
    };
    let show = || first_track(&handle(&rig.state, &Request::Show).expect("show").playhead);
    assert_eq!(
        show(),
        [(SlotPhase::Queued, None, None)],
        "まだ当たっていない"
    );
    rig.mock.pump(480).expect("a stream");
    let playing = (SlotPhase::Playing, None, Some(0.0));
    assert_eq!(told(), Some(vec![playing]));

    rig.edit(launch(1, 2));
    assert_eq!(show(), [playing, (SlotPhase::Queued, None, None)]);
    assert_eq!(told(), None);
    rig.mock.pump(480).expect("a stream");
    assert_eq!(
        told(),
        Some(vec![playing, (SlotPhase::Queued, Some(4.0), None)])
    );
    assert_eq!(told(), None);
    rig.mock.pump(66_206 - 960).expect("a stream");
    assert_eq!(told(), None);
    rig.mock.pump(1).expect("a stream");
    assert_eq!(told(), Some(vec![(SlotPhase::Playing, None, Some(4.0))]));

    rig.edit(Command::TrackStop { track: 1.into() });
    rig.mock.pump(480).expect("a stream");
    assert_eq!(
        told(),
        Some(vec![(SlotPhase::Stopping, Some(8.0), Some(4.0))])
    );
    rig.edit(Command::TrackStopNow { track: 1.into() });
    rig.mock.pump(480).expect("a stream");
    assert_eq!(told(), Some(Vec::new()));
}

/// 音声スレッドが受け取る前に溜められる依頼には、上限がある。超えた依頼は断られ、何も変えない (次に送る計画も)。
/// 受け取られたあとは、また通り、用の済んだ依頼は残らない。
#[test]
fn too_many_launches_before_a_callback_are_refused_and_the_next_callback_makes_room() {
    use aoto_core::{CommandError, MAX_PENDING_LAUNCHES};
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.mock.pump(480).expect("a stream");
    let send = |command: Command| {
        let request = Request::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture: None,
        };
        handle(&rig.state, &request)
    };
    // 鳴っている 1 つを含めて、上限まで。
    for index in 1..MAX_PENDING_LAUNCHES {
        send(launch(1, 1 + index % 2)).expect("queued");
    }
    let before = handle(&rig.state, &Request::Show).expect("show");
    let refused = send(launch(1, 1)).expect_err("too many");
    assert!(matches!(
        refused,
        aoto_app::Error::Command(CommandError::TooManyLaunches { .. })
    ));
    let after = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(
        (after.sequence, after.runtime),
        (before.sequence, before.runtime)
    );
    // ほかのトラックと、待たない停止は、いつでも通る。
    send(launch(2, 2)).expect("another track");

    rig.mock.pump(0).expect("a stream");
    rig.state.tick_audio();
    rig.mock.pump(480).expect("a stream");
    let view = send(launch(1, 2)).expect("there is room again");
    let first = view.project.tracks[0].id;
    // 鳴っているもの、待っているもの、いまの依頼。
    assert_eq!(view.runtime.requests_of(first).len(), 3);
}

/// 断られた依頼の前に消した「用の済んだ依頼」は、戻る: 同じ番号の表示は、同じ中身。
#[test]
fn a_refused_command_does_not_even_forget_settled_requests() {
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.mock.pump(480).expect("a stream");
    rig.edit(launch(1, 1));
    rig.edit(launch(1, 2));
    rig.mock.pump(480).expect("a stream");
    let before = handle(&rig.state, &Request::Show).expect("show");
    let refused = Request::Dispatch {
        command: launch(1, 99),
        expected: Expected::NOTHING,
        gesture: None,
    };
    assert!(handle(&rig.state, &refused).is_err());
    let after = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(after.runtime, before.runtime);
}

/// 流れがないあいだは、受け取るものがないので、溜まらない。流れを開き直しても、待っている起動と、鳴っているクリップの頭は続く。
#[test]
fn launches_do_not_pile_up_without_a_stream_and_survive_a_new_one() {
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.mock.pump(480).expect("a stream");
    rig.edit(launch(1, 2));
    rig.mock.pump(480).expect("a stream");
    rig.set(rate(44_100)).expect("44.1 kHz");
    rig.mock.pump(0).expect("a stream");
    let show = || handle(&rig.state, &Request::Show).expect("show");
    let queued = (SlotPhase::Queued, Some(4.0), None);
    let playing = (SlotPhase::Playing, None, Some(0.0));
    assert_eq!(first_track(&show().playhead), [playing, queued]);

    rig.mock.unplug("mock:a");
    for _ in 0..4 {
        rig.state.tick_audio();
    }
    assert!(rig.mock.running().is_none());
    for index in 0..100 {
        rig.edit(launch(1, 1 + index % 2));
    }
    let first = show().project.tracks[0].id;
    assert!(show().runtime.requests_of(first).len() <= 4);
}

/// フォローアクションが止めた・移したことは、そのあとに何も操作しなくても、`show` の再生の状態に出る: いま鳴っているものの
/// 書き出しは、表示と同じ報告のものを鳴らす。何度読んでも、同じ。
#[test]
fn what_show_says_is_sounding_is_what_a_live_export_plays() {
    use aoto_core::{FollowDeed, FollowUnit};
    let follow = |scene: usize, a| Command::ClipSetFollow {
        track: 1.into(),
        scene: scene.into(),
        count: 1,
        unit: FollowUnit::Beats,
        a,
        chance_a: 100,
        b: FollowDeed::Nothing,
        chance_b: 0,
    };
    // 174 BPM、48 kHz: 1 拍は 16,551.7 フレーム。
    for (deed, sounding) in [(FollowDeed::Stop, None), (FollowDeed::Next, Some(1))] {
        let rig = Rig::stopped(vec![device("mock:a")], Preferences::nowhere());
        rig.state.launch_audio();
        rig.edit(follow(1, deed));
        rig.edit(launch(1, 1));
        rig.mock.pump(480).expect("a stream");
        let show = || handle(&rig.state, &Request::Show).expect("show");
        assert_eq!(show().runtime.playing().len(), 1);
        for _ in 0..40 {
            rig.mock.pump(480).expect("a stream");
        }
        let view = show();
        let clip = sounding.map(|scene: usize| {
            let clip = view.project.tracks[0].clips[scene].as_ref();
            clip.expect("a clip").id
        });
        let slots: Vec<_> = view.playhead.slots.iter().map(|slot| slot.clip).collect();
        assert_eq!(slots, Vec::from_iter(clip));
        let playing: Vec<_> = view.runtime.playing().iter().map(|own| own.clip).collect();
        assert_eq!(playing, slots);
        let heard = aoto_engine::render_offline(&view.project, &view.runtime, 48_000, 20_000);
        assert_eq!(heard.iter().any(|x| *x != 0.0), clip.is_some());
        let again = show();
        assert_eq!(
            (again.runtime, again.sequence),
            (view.runtime, view.sequence)
        );

        // 起動したクリップを消しても、移った先は続く。それが止まれば、どちらも空。
        if clip.is_some() {
            rig.edit(Command::ClipClear {
                track: 1.into(),
                scene: 1.into(),
            });
            assert_eq!(show().runtime.playing().len(), 1);
            rig.edit(follow(2, FollowDeed::Stop));
            for _ in 0..80 {
                rig.mock.pump(480).expect("a stream");
            }
            let view = show();
            assert_eq!(view.playhead.slots, []);
            assert_eq!(view.runtime.playing(), []);
        }
    }
}

/// 前の文書について当てたことは、次の文書の依頼を消さない (世代は、文書ごとに 1 から数え直す)。
#[test]
fn what_was_applied_for_the_last_document_says_nothing_about_the_next() {
    let rig = Rig::playing(vec![device("mock:a")]);
    for _ in 0..5 {
        rig.edit(launch(1, 1));
        rig.mock.pump(480).expect("a stream");
    }
    let new = Request::New {
        expected: Expected::NOTHING,
    };
    handle(&rig.state, &new).expect("new");
    for command in [
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::TrackAdd {
            name: "T".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "c".to_owned(),
        },
        launch(1, 1),
        launch(1, 1),
    ] {
        rig.edit(command);
    }
    let view = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(view.runtime.requests().len(), 2);
    let phases: Vec<_> = view.playhead.slots.iter().map(|slot| slot.phase).collect();
    // どちらもまだ受け取られていない: 前の文書の報告で「鳴っている」と言わない。
    assert_eq!(phases, [SlotPhase::Queued]);
}
