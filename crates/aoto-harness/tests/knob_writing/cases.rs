//! 名前のついた場合。

use super::rig::*;

#[test]
fn nothing_is_written_until_it_is_armed_and_opening_a_document_disarms() {
    let mut rig = Rig::new(4.0);
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(20);
    rig.turn_now("a", 0.5);
    rig.play(100);
    rig.release("a");
    rig.play(1_000);
    assert_eq!(rig.at(PAN, 0.0), None);
    assert_eq!(rig.app.playhead().playhead.writing, None);

    let view = rig.run(Command::EnvelopeArm { armed: true });
    assert!(view.playhead.writing.expect("writing").armed);
    let new = Request::New {
        expected: Expected::NOTHING,
    };
    let view = rig.app.execute(&new).expect("new");
    assert_eq!(view.playhead.writing, None);
}

#[test]
fn one_pass_is_what_was_heard_and_one_step_of_undo() {
    let mut rig = Rig::armed(4.0);
    let before = rig.project();
    rig.play(480); // 1 拍め
    for step in 0..=20_u8 {
        rig.turn_now("a", f32::from(step) / 20.0);
        rig.play(50);
    }
    let view = rig.release("a");
    assert_eq!(view.playhead.writing.expect("armed").hands, []);
    assert!(close(rig.at(PAN, 0.5), 0.0));
    assert!(close(rig.at(PAN, 2.0), 0.5), "{:?}", rig.at(PAN, 2.0));
    assert!(close(rig.at(PAN, 3.5), 0.0), "触っていないところは、前の値");
    assert_eq!(view.playhead.overrides, [], "書いた線が鳴る");
    rig.run(Command::Undo);
    assert_eq!(rig.project(), before, "触ってから放すまでが、1 段");
    rig.run(Command::Redo);
    assert!(close(rig.at(PAN, 2.0), 0.5));
}

/// 動かしているあいだの音と、次の周の音を、10 ms ごとの大きさで比べる。
#[test]
fn the_next_turn_sounds_like_the_hand_did() {
    let mut rig = Rig::armed(4.0);
    rig.play(1_980); // 次の周の頭まで (4 拍 = 2 秒)
    let first = rig.deck.0.lock().expect("stage").out.len();
    // -30 dB まで、少しずつ下げてから戻す。動かす時刻は、ブロックの途中。
    let gain = |ms: u64| {
        let along = if ms < 1_000 { ms } else { 2_000 - ms };
        -30.0 * f32::from(u16::try_from(along).expect("small")) / 1_000.0
    };
    for step in 0..200_u64 {
        rig.deck.0.lock().expect("stage").late = 3;
        let now = rig.now();
        let moves = [(now, gain(step * 10))];
        rig.hand("a", HandGrip::Held, MixParam::VolumeDb, &moves);
        rig.block();
    }
    let at = rig.now();
    let grip = HandGrip::Released { at };
    rig.hand("a", grip, MixParam::VolumeDb, &[]);
    let clip = rig.project().tracks[0].clips[0].clone().expect("clip");
    let points = clip.envelope(VOLUME.into()).expect("written").points.len();
    assert!(points < 20, "まっすぐな動きは、少ない点になる: {points}");
    // 書いた線が鳴り始めるところの、つまみの値への切り替わりが終わってから比べる。
    let second = rig.deck.0.lock().expect("stage").out.len();
    rig.play(2_000);
    let worst = rig.worst_difference(first, second, |_| false);
    // 傾きは 0.3 dB / ブロック。ずれは 1 ブロックまで。
    assert!(worst < 0.45, "{worst} dB");
}

#[test]
fn a_hand_held_over_the_loop_keeps_the_last_turn() {
    let mut rig = Rig::armed(2.0);
    rig.play(480);
    rig.turn_now("a", 0.8); // 1 拍め
    rig.play(1_000);
    rig.turn_now("a", -0.4); // 次の周の 1 拍め
    rig.play(250);
    rig.release("a"); // 1.5 拍
    assert!(close(rig.at(PAN, 0.5), 0.8));
    assert!(close(rig.at(PAN, 1.25), -0.4));
    assert!(close(rig.at(PAN, 1.75), 0.8), "前の周に触ったところ");
}

#[test]
fn a_hand_that_only_presses_writes_nothing() {
    let mut rig = Rig::armed(2.0);
    let before = rig.project();
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[]);
    rig.play(500);
    rig.release("a");
    rig.play(1_000);
    assert_eq!(rig.project(), before);
    assert_eq!(rig.refused(), None);
}

#[test]
fn a_loose_hand_is_let_go_and_the_window_is_told() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    rig.run(turn(MixParam::Pan, 0.5));
    let told = rig.play(LET_GO_MS - 100);
    assert!(told.is_empty() && rig.at(PAN, 1.0).is_none());
    let told = rig.play(200);
    assert_eq!(told.len(), 1);
    let (view, request) = &told[0];
    assert!(matches!(
        request,
        Request::Dispatch {
            command: Command::EnvelopeSet { .. },
            ..
        }
    ));
    assert_eq!(view.playhead.overrides, []);
    assert!(close(rig.at(PAN, 1.5), 0.5));
    assert!(close(rig.at(PAN, 3.5), 0.0));
}

#[test]
fn a_disturbing_request_finds_the_line_written_and_its_premise_kept() {
    let mut rig = Rig::armed(4.0);
    let start = rig.project();
    rig.play(480);
    let view = rig.turn_now("a", 0.5);
    rig.play(300);
    let expected = Expected {
        document: Some(view.document),
        revision: Some(view.revision),
    };
    // 前提は、線が書かれる前のもの。
    let name = Request::Dispatch {
        command: Command::TrackRename {
            track: 1.into(),
            name: "bass".into(),
        },
        expected,
        gesture: None,
    };
    rig.app.execute(&name).expect("the line is ours");
    assert!(close(rig.at(PAN, 1.2), 0.5));
    assert!(rig.app.execute(&name).is_err(), "名前は、ほかの編集");
    rig.run(Command::Undo);
    rig.run(Command::Undo);
    assert_eq!(rig.project(), start);
}

/// エンベロープを書き換える依頼は、書いた線を見ずには通らない。
#[test]
fn an_edit_of_envelopes_must_have_seen_the_line() {
    let mut rig = Rig::armed(4.0);
    let view = rig.turn_now("a", 0.5);
    rig.play(300);
    rig.release("a");
    let clear = Request::Dispatch {
        command: Command::EnvelopeClear {
            track: 1.into(),
            scene: 1.into(),
            target: EnvelopeTarget::TrackMix {
                param: MixParam::Pan,
            },
        },
        expected: Expected {
            document: None,
            revision: Some(view.revision),
        },
        gesture: None,
    };
    assert!(rig.app.execute(&clear).is_err());
    assert!(close(rig.at(PAN, 0.2), 0.5), "線は残る");
}

#[test]
fn the_next_launch_ends_the_pass_at_the_boundary() {
    let mut rig = Rig::armed(4.0);
    rig.play(980); // 2 拍め
    rig.turn_now("a", 0.5);
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 2.into(),
    });
    rig.play(100);
    assert!(rig.at(PAN, 2.1).is_none(), "起動の予約では、終わらない");
    rig.play(1_000 + LATE_MS); // 小節の頭で移る
    assert!(close(rig.at(PAN, 1.5), 0.0));
    assert!(close(rig.at(PAN, 3.95), 0.5));
    let project = rig.project();
    let next = project.tracks[0].clips[1].as_ref().expect("clip");
    assert_eq!(
        next.envelopes,
        [],
        "動かしていないあいだは、次のクリップに書かない"
    );
    rig.turn_now("a", -0.5);
    rig.play(100);
    rig.release("a");
    let project = rig.project();
    let next = project.tracks[0].clips[1].as_ref().expect("clip");
    assert_eq!(next.envelopes.len(), 1);
}

/// 書くのは、起動したクリップにだけ。曲へ戻すと、その境界で書き終え、そのあと鳴る曲の配置には書かない。
#[test]
fn the_return_to_the_song_ends_the_pass_and_a_placement_is_never_written() {
    let mut rig = Rig::new(4.0);
    rig.run(Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: aoto_core::SongPosition::Beats(0.0),
        length: Some(16.0),
    });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(1_000); // 2 拍め
    rig.turn_now("a", 0.5);
    rig.run(Command::ArrangeReturn {
        track: Some(1.into()),
        now: false,
    });
    rig.play(100);
    assert!(rig.at(PAN, 2.1).is_none(), "戻す予約では、終わらない");
    rig.play(1_000 + LATE_MS); // 小節の頭で戻る
    assert_eq!(rig.app.playhead().playhead.sources, []);
    assert!(close(rig.at(PAN, 1.5), 0.0));
    assert!(close(rig.at(PAN, 3.95), 0.5));
    let written = rig.clip(0);
    rig.release("a");
    rig.turn_now("b", -0.5);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::NoClip));
    rig.play(300);
    rig.release("b");
    rig.play(300);
    assert_eq!(rig.clip(0), written);
    let song = &rig.project().tracks[0].song;
    assert_eq!(song.len(), 1);
    assert_eq!(song[0].clip.envelopes, []);
    let pan = rig.project().tracks[0].strip.get(MixParam::Pan);
    assert!(close(Some(f64::from(pan)), -0.5), "つまみは動く");
}

#[test]
fn refusals_say_why_and_the_knob_still_moves() {
    let mut rig = Rig::new(4.0);
    rig.run(Command::EnvelopeArm { armed: true });
    rig.turn_now("a", 0.5);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Stopped));
    rig.run(Command::ClipLaunch {
        track: 2.into(),
        scene: 1.into(),
    });
    rig.play(20);
    rig.turn_now("a", 0.6);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::NoClip));
    rig.run(Command::MasterSetVolume { volume_db: -3.0 });
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Master));
    // 曲の時間の線があれば、書かなくても、手のものにはなる。
    rig.run(Command::EnvelopeSet {
        track: aoto_core::Host::Master,
        scene: aoto_core::LineHome::Song,
        target: "track_mix/volume_db".parse().expect("target"),
        points: vec!["0:0".parse().expect("point")],
    });
    rig.run(Command::MasterSetVolume { volume_db: -4.0 });
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Master));
    assert_eq!(rig.by_hand(), [aoto_core::Host::Master]);
    let synth = rig.project().tracks[1].devices[0];
    let own = synth.kind().params().iter().copied().find(|param| {
        param.descriptor().automation == aoto_core::Automation::Never
            && synth
                .settings
                .get(*param)
                .is_some_and(|own| own.number().is_some())
    });
    let param = own.expect("a synth has them");
    let now = synth.settings.get(param).expect("value");
    let range = param.descriptor();
    let other = [0.0_f32, 1.0, 0.5, 100.0]
        .map(ParamValue::Number)
        .into_iter()
        .find(|own| *own != now && range.check(*own).is_ok());
    rig.run(Command::DeviceSetParam {
        track: aoto_core::Host::Track(2.into()),
        device: synth.id.into(),
        param,
        value: other.expect("another value"),
    });
    assert_eq!(rig.refused(), Some(WriteRefusalReason::NotAutomatable));
    let project = rig.project();
    assert_eq!(
        f64::from(project.tracks[0].strip.get(MixParam::Pan)),
        f64::from(0.6_f32)
    );
    let clips = project
        .tracks
        .iter()
        .flat_map(|own| own.clips.iter().flatten());
    assert!(clips.into_iter().all(|own| own.envelopes.is_empty()));
    // 次に書けたら、理由は消える。
    rig.run(Command::TrackSetMix {
        track: 2.into(),
        param: MixParam::Pan,
        value: 0.1,
    });
    assert_eq!(rig.refused(), None);
}

#[test]
fn a_move_that_names_nothing_is_refused_before_anything_changes() {
    let mut rig = Rig::armed(4.0);
    let before = rig.project();
    for (command, value) in [(0, 0.1), (2, 0.1), (1, 7.0)] {
        let touch = Request::Touch {
            gesture: "a".into(),
            grip: HandGrip::Held,
            commands: vec![turn(MixParam::Pan, 0.1)],
            moves: vec![HandMove {
                command,
                at: rig.now(),
                value: ParamValue::Number(value),
            }],
            expected: Expected::NOTHING,
        };
        assert!(rig.app.execute(&touch).is_err(), "{command} {value}");
    }
    assert_eq!(rig.project(), before);
}

#[test]
fn a_late_request_writes_where_the_hand_was() {
    let mut rig = Rig::armed(4.0);
    rig.play(480); // 1 拍め
    let moved = rig.now();
    rig.play(300);
    // 300 ms 待たされて届いた。
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(moved, 0.5)]);
    let grip = HandGrip::Released { at: moved + 250 };
    rig.play(300);
    rig.hand("a", grip, MixParam::Pan, &[]);
    assert!(close(rig.at(PAN, 0.95), 0.0));
    assert!(close(rig.at(PAN, 1.05), 0.5));
    assert!(close(rig.at(PAN, 1.45), 0.5));
    assert!(close(rig.at(PAN, 1.55), 0.0));
}

#[test]
fn leaving_and_losing_the_stream_write_what_was_moved() {
    for leave in [true, false] {
        let mut rig = Rig::armed(4.0);
        rig.play(480);
        rig.turn_now("a", 0.5);
        rig.play(200);
        rig.turn_now("a", 0.7);
        if leave {
            rig.app.leave();
        } else {
            rig.deck.0.lock().expect("stage").open = false;
            assert_eq!(rig.app.tend_writing().len(), 1);
        }
        assert!(close(rig.at(PAN, 1.2), 0.5), "{leave}");
    }
}

#[test]
fn another_hand_on_the_same_knob_ends_the_first() {
    let mut rig = Rig::armed(4.0);
    rig.turn_now("a", 0.5);
    rig.play(200);
    rig.turn_now("b", -0.5);
    assert!(close(rig.at(PAN, 0.2), 0.5));
    rig.play(200);
    rig.release("b");
    assert!(close(rig.at(PAN, 0.2), 0.5));
    assert!(close(rig.at(PAN, 0.6), -0.5));
    rig.run(Command::Undo);
    assert!(close(rig.at(PAN, 0.2), 0.5) && close(rig.at(PAN, 0.6), 0.0));
}

/// 黙った手は、ほかの手が掴んでいても、終わったら書く。掴んでいる手の見ていた revision は、そのまま通る。
#[test]
fn a_loose_hand_is_written_while_another_still_holds() {
    let mut rig = Rig::armed(4.0);
    let view = rig.turn_now("a", 0.5);
    let now = rig.now();
    let view = Expected::seen(
        view.document,
        rig.hand("midi", HandGrip::Loose, MixParam::VolumeDb, &[(now, -6.0)])
            .revision,
    );
    assert_eq!(rig.play(LET_GO_MS + 100).len(), 1);
    assert!(close(rig.at(VOLUME, 1.0), -6.0));
    assert!(
        close(rig.at(VOLUME, 1.95), 0.0),
        "放したことになったところまで"
    );
    assert_eq!(rig.hands(), 1);
    let touch = Request::Touch {
        gesture: "a".into(),
        grip: HandGrip::Held,
        commands: vec![turn(MixParam::Pan, 0.7)],
        moves: Vec::new(),
        expected: view,
    };
    rig.app.execute(&touch).expect("only a line was written");
    rig.play(50);
    rig.release("a");
    assert!(close(rig.at(PAN, 1.5), 0.5));
}

#[test]
fn a_deleted_clip_takes_nothing_with_it() {
    let mut rig = Rig::armed(4.0);
    rig.turn_now("a", 0.5);
    rig.play(200);
    rig.run(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(1_000);
    rig.run(Command::Undo);
    assert!(close(rig.at(PAN, 0.2), 0.5), "消す前に書いてある");
}

/// 触っているものを終わらせる依頼も、断られるなら、触っているままにする。
#[test]
fn a_refused_request_leaves_the_hand_on_the_knob() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    let view = rig.turn_now("a", 0.5);
    rig.play(200);
    let elsewhere = Expected {
        document: Some(aoto_ipc::DocumentId::named(b"another")),
        revision: None,
    };
    let stale = Expected {
        document: None,
        revision: Some((view.revision.get() - 1).into()),
    };
    let ask = |command: &Command, expected| Request::Dispatch {
        command: command.clone(),
        expected,
        gesture: None,
    };
    let refused = [
        ask(&Command::Undo, elsewhere),
        ask(&Command::Undo, stale),
        ask(&Command::TempoSet { bpm: -1.0 }, Expected::NOTHING),
        ask(&Command::Redo, Expected::NOTHING),
        ask(
            &Command::ClipClear {
                track: 9.into(),
                scene: 1.into(),
            },
            Expected::NOTHING,
        ),
        Request::Batch {
            commands: vec![Command::TempoSet { bpm: 90.0 }, Command::Undo],
            expected: Expected::NOTHING,
            gesture: None,
        },
        // 保存先がない。
        Request::Save {
            path: None,
            overwrite: None,
            expected: Expected::NOTHING,
        },
        // 触っているものは、保存していない作業。
        Request::Quit {
            discard: false,
            expected: Expected::NOTHING,
        },
        Request::Open {
            path: "/nowhere/at/all.aoto".into(),
            expected: Expected::NOTHING,
        },
        Request::Touch {
            gesture: "b".into(),
            grip: HandGrip::Held,
            commands: vec![turn(MixParam::Pan, 7.0)],
            moves: Vec::new(),
            expected: Expected::NOTHING,
        },
    ];
    let before = rig.app.document().session().clone();
    for request in &refused {
        assert!(rig.app.execute(request).is_err(), "{request:?}");
        assert_eq!(rig.app.document().session(), &before, "{request:?}");
        let writing = rig.app.playhead().playhead.writing.expect("armed");
        assert_eq!(writing.hands.len(), 1, "{request:?}");
    }
    assert_eq!(rig.app.tend_writing().len(), 0);
    rig.play(200);
    rig.release("a");
    assert!(close(rig.at(PAN, 1.7), 0.5), "1 つの線のまま");
    rig.run(Command::Undo);
    assert!(rig.app.execute(&dispatch(Command::Undo)).is_ok());
}

/// 前提が、書く前の revision でも、保存・編集・Undo は通り、線は自分の知らせを持つ。
#[test]
fn a_premise_from_before_the_line_holds_for_every_kind_of_request() {
    let folder = aoto_cases::Folder::new("knob-writing");
    let path = folder.join("song.aoto");
    drop(std::fs::remove_file(&path));
    for (at, name) in ["save", "edit", "undo", "later"].into_iter().enumerate() {
        let mut rig = Rig::armed(4.0);
        rig.play(480);
        let view = rig.turn_now("a", 0.5);
        rig.play(200);
        let expected = Expected::seen(view.document, view.revision);
        let rename = Command::TrackRename {
            track: 1.into(),
            name: "x".into(),
        };
        let request = match at {
            0 => Request::Save {
                path: Some(path.clone()),
                overwrite: None,
                expected,
            },
            2 => Request::Dispatch {
                command: Command::Undo,
                expected,
                gesture: None,
            },
            _ => Request::Dispatch {
                command: rename,
                expected,
                gesture: None,
            },
        };
        if name == "later" {
            // もう書いたあとに届いた。
            rig.release("a");
        }
        rig.app
            .execute(&request)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let told = rig.app.tend_writing();
        assert_eq!(told.len(), 1, "{name}: 線の知らせは、依頼とは別");
        if name == "undo" {
            assert_eq!(rig.at(PAN, 1.2), None);
        } else {
            assert!(close(rig.at(PAN, 1.2), 0.5), "{name}");
        }
        if name == "save" {
            let saved = aoto_file::load(&path).expect("load");
            assert_eq!(saved.project(), rig.app.document().session().project());
            assert!(!rig.app.dirty());
        }
    }
    drop(std::fs::remove_file(&path));
}

/// 触っている線を変える編集は、触っているものを終わらせない。放したら、変わった線の上に書く。
#[test]
fn an_edit_of_the_line_under_the_hand_is_kept_around_what_the_hand_did() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    let view = rig.turn_now("a", 0.5);
    rig.play(200);
    let set = Request::Dispatch {
        command: Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target: EnvelopeTarget::TrackMix {
                param: MixParam::Pan,
            },
            points: vec!["0:-1".parse().expect("point")],
        },
        expected: Expected::seen(view.document, view.revision),
        gesture: None,
    };
    rig.app.execute(&set).expect("nothing was written yet");
    rig.play(200);
    rig.release("a");
    assert!(close(rig.at(PAN, 0.5), -1.0));
    assert!(close(rig.at(PAN, 1.5), 0.5));
    assert!(close(rig.at(PAN, 3.0), -1.0));
}

#[test]
fn a_hand_on_a_knob_is_unsaved_work() {
    let folder = aoto_cases::Folder::new("knob-quit");
    let path = folder.join("song.aoto");
    drop(std::fs::remove_file(&path));
    let mut rig = Rig::armed(4.0);
    let save = |rig: &mut Rig| {
        let path = Some(path.clone());
        let request = Request::Save {
            path,
            overwrite: None,
            expected: Expected::NOTHING,
        };
        rig.app.execute(&request).expect("save")
    };
    let quit = |discard| Request::Quit {
        discard,
        expected: Expected::NOTHING,
    };
    // 掴んだまま保存し、同じ値のまま動かす: 文書は変わらないが、書くものがある。
    rig.turn_now("a", 0.5);
    rig.play(100);
    assert!(!save(&mut rig).dirty);
    let view = rig.turn_now("a", 0.5);
    drop(std::fs::remove_file(&path));
    assert!(view.dirty);
    assert!(rig.app.execute(&quit(false)).is_err());
    rig.play(100);
    let view = rig.release("a");
    assert!(view.dirty);
    rig.turn_now("a", 0.6);
    rig.app.execute(&quit(true)).expect("discarded");
    rig.app.leave();
    assert!(!close(rig.at(PAN, 0.4), 0.6), "捨てると言ったもの");
}

/// 放したと言わずにいなくなった相手の手も、いつまでも残らない。
#[test]
fn a_hand_that_never_says_it_let_go_is_let_go() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    rig.turn_now("a", 0.5);
    assert_eq!(rig.play(LET_GO_HELD_MS - 200).len(), 0);
    assert_eq!(rig.play(400).len(), 1);
    assert!(close(rig.at(PAN, 1.2), 0.5));
}

/// 動かしてから届くまでのあいだに、時計が直される。その動きの場所は分からなくなるが、順も、続きも、線も失わない。
#[test]
fn a_wall_clock_that_jumps_on_the_way_keeps_the_order_and_the_rest() {
    for skew in [-3_600_000_i64, -400, -100, 100, 400, 3_600_000] {
        let mut rig = Rig::armed(4.0);
        rig.play(480); // 1 拍め
        rig.turn_now("a", 0.5);
        rig.play(250); // 1.5 拍
        let before = rig.now();
        rig.deck.0.lock().expect("stage").skew = skew;
        // 直される前と後の動きが、1 つの依頼に入る。
        let moves = [(before, 0.4), (rig.now(), 0.2)];
        rig.hand("a", HandGrip::Held, MixParam::Pan, &moves);
        rig.play(250); // 2 拍
        rig.turn_now("a", -0.5);
        rig.play(250);
        rig.release("a");
        assert!(close(rig.at(PAN, 0.9), 0.0), "{skew}");
        assert!(close(rig.at(PAN, 1.8), 0.2), "{skew}");
        assert!(close(rig.at(PAN, 2.2), -0.5), "{skew}");
        assert!(close(rig.at(PAN, 3.0), 0.0), "{skew}");
    }
}

/// 触っているあいだに、時計が直される。
#[test]
fn a_wall_clock_that_jumps_neither_moves_nor_loses_the_line() {
    for skew in [-3_600_000_i64, -400, -100, -5, 5, 100, 400, 3_600_000] {
        for loose in [false, true] {
            let mut rig = Rig::armed(4.0);
            rig.play(480); // 1 拍め
            let grip = if loose {
                HandGrip::Loose
            } else {
                HandGrip::Held
            };
            let go = |rig: &mut Rig, value: f32| {
                let now = rig.now();
                rig.hand("a", grip, MixParam::Pan, &[(now, value)]);
            };
            go(&mut rig, 0.5);
            rig.play(250); // 1.5 拍
            rig.deck.0.lock().expect("stage").skew = skew;
            go(&mut rig, 0.2);
            rig.play(250); // 2 拍
            go(&mut rig, -0.5);
            rig.play(250); // 2.5 拍
            if loose {
                rig.play(LET_GO_MS);
            } else {
                rig.release("a");
            }
            let why = format!("{skew} {loose}");
            assert!(close(rig.at(PAN, 0.9), 0.0), "{why}");
            assert!(close(rig.at(PAN, 1.2), 0.5), "{why}");
            assert!(close(rig.at(PAN, 1.8), 0.2), "{why}");
            assert!(close(rig.at(PAN, 2.2), -0.5), "{why}");
            let project = rig.project();
            let clip = project.tracks[0].clips[0].as_ref().expect("clip");
            let points = &clip.envelope(PAN.into()).expect("line").points;
            assert!(
                points.windows(2).all(|own| own[0].beat < own[1].beat),
                "{why}"
            );
            assert!(
                points.iter().all(|own| (0.0..4.0).contains(&own.beat)),
                "{why}"
            );
        }
    }
}

/// 割り当てたつまみを、16 ms ごとではなく、まとめて 300 ms ぶん当てても、動かしたとおりに書く。
#[test]
fn a_mapped_controller_writes_every_value_it_passed() {
    let mut rig = Rig::new(4.0);
    rig.map_pan();
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(500); // 1 拍め
    let mut midi = Midi::default();
    midi.send(&mut rig, 64, true); // つかむ (真ん中)
    for step in 0..30_u8 {
        rig.play(10);
        midi.send(&mut rig, if step < 15 { 100 } else { 20 }, step == 29);
    }
    rig.play(LET_GO_MS + 100);
    // 1.0 から 1.3 拍が 100 (パン 0.57)、1.6 拍までが 20 (パン -0.69)。
    assert!(rig.at(PAN, 1.2).is_some_and(|own| own > 0.5));
    assert!(rig.at(PAN, 1.5).is_some_and(|own| own < -0.6));
}

/// LFO が同じつまみを揺らしているあいだに書いても、線に残るのは、手の値だけ。LFO がないときと、点まで同じ。もう線のあるところへ
/// 上から書いても。
#[test]
fn an_lfo_on_the_same_knob_never_gets_into_the_written_line() {
    let written = |sways: bool, lined: bool| {
        let mut rig = Rig::armed(4.0);
        if lined {
            rig.run(Command::EnvelopeSet {
                track: 1.into(),
                scene: 1.into(),
                target: "track_mix/pan".parse().expect("target"),
                points: ["0:-0.8:linear", "3:0.8:linear"]
                    .map(|own| own.parse().expect("point"))
                    .into(),
            });
        }
        if sways {
            rig.run(Command::LfoAdd {
                track: 1.into(),
                shape: aoto_core::LfoShape::Square,
                rate: aoto_core::LfoRate::Hz(20.0),
            });
            rig.run(Command::LfoSetDepth {
                track: 1.into(),
                lfo: 1.into(),
                target: "track_mix/pan".parse().expect("target"),
                depth: 0.4,
            });
        }
        rig.play(100);
        for value in [0.5, 0.25, -0.5] {
            rig.turn_now("a", value);
            rig.play(150);
        }
        rig.release("a");
        rig.play(100);
        let track = &rig.project().tracks[0];
        let clip = track.clips[0].as_ref().expect("clip");
        (clip.envelopes.clone(), track.strip.pan)
    };
    for lined in [false, true] {
        let (lines, pan) = written(true, lined);
        assert_eq!(lines.len(), 1);
        // 書いたところの前後には、前の線が残っている。
        let last = lines[0].points.last().expect("point");
        assert_eq!(close(last.value.number().map(f64::from), 0.8), lined);
        assert_eq!((lines, pan), written(false, lined), "{lined}");
    }
}
