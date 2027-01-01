//! 見直しで見つかった場合 (#193)。番号は、見直しの指摘の順。

use super::rig::*;

/// 手を動かすこと。
type Act = fn(&mut Rig);

fn stop_track() -> Command {
    Command::TrackStop { track: 1.into() }
}

fn launch(scene: usize) -> Command {
    Command::ClipLaunch {
        track: 1.into(),
        scene: scene.into(),
    }
}

fn pan_line(points: &str) -> Command {
    Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: PAN_REF.into(),
        points: points
            .split(' ')
            .map(|own| own.parse().expect("point"))
            .collect(),
    }
}

const PAN_REF: aoto_core::EnvelopeTargetRef = EnvelopeTarget::TrackMix {
    param: MixParam::Pan,
};

/// 指摘 2: 切り替わったあとに届いた、前の起動の動きは、どこにも書かない。
#[test]
fn a_move_that_arrives_after_its_launch_is_over_is_dropped_and_told() {
    let mut rig = Rig::armed(4.0);
    rig.play(1_800);
    rig.run(launch(2));
    rig.play(80); // 1,900 ms
    let moved = rig.now() + 20;
    rig.play(220); // B の 120 ms
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(moved, 0.5)]);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Late));
    rig.play(100);
    rig.release("a");
    assert_eq!(rig.lines().len(), 0);
    // B での動きは、B に。
    rig.turn_now("a", -0.5);
    assert_eq!(rig.refused(), None);
    rig.play(100);
    rig.release("a");
    assert_eq!(rig.lines(), [(1, PAN)]);
}

/// 前の起動の動きと、いまの起動の動きが、1 つの依頼で届く。
#[test]
fn only_the_part_that_belongs_to_the_sounding_launch_is_written() {
    let mut rig = Rig::armed(4.0);
    rig.play(1_800);
    rig.run(launch(2));
    rig.play(400); // B の 220 ms
    let now = rig.now();
    let moves = [(now - 300, 0.9), (now - 100, 0.5), (now, 0.6)];
    rig.hand("a", HandGrip::Held, MixParam::Pan, &moves);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Late));
    rig.play(100);
    rig.release("a");
    assert_eq!(rig.lines(), [(1, PAN)]);
    let clip = rig.clip(1);
    assert!(
        close(value_at(&clip, PAN, 0.05), 0.9),
        "触る前の、つまみの値"
    );
    assert!(close(value_at(&clip, PAN, 0.35), 0.5));
    assert!(close(value_at(&clip, PAN, 0.5), 0.6));
}

/// 指摘 3: 止まったら、次の起動がなくても、そこまで。
#[test]
fn nothing_is_written_after_the_track_stopped() {
    for tended in [true, false] {
        let mut rig = Rig::armed(4.0);
        rig.play(980); // 2 拍め
        rig.turn_now("a", 0.5);
        rig.run(stop_track());
        if tended {
            rig.play(1_100 + LATE_MS);
        } else {
            // 止まるまでに 1 度も見回らない。
            (0..110).for_each(|_| rig.block());
            rig.play(LATE_MS + 50);
        }
        assert!(close(rig.at(PAN, 0.0), 0.0), "{tended}");
        assert!(close(rig.at(PAN, 1.9), 0.0));
        assert!(close(rig.at(PAN, 3.99), 0.5), "止まるまで");
    }
}

/// 指摘 4: 黙った手は、そこで終わる。そのあとの動きは、別の 1 度。
#[test]
fn a_loose_hand_that_paused_is_two_passes_even_while_another_holds() {
    let mut rig = Rig::armed(4.0);
    rig.turn_now("a", 0.5);
    rig.play(80); // 0.2 拍
    let now = rig.now();
    rig.hand("midi", HandGrip::Loose, MixParam::VolumeDb, &[(now, -6.0)]);
    rig.play(1_500); // 3.2 拍
    let now = rig.now();
    rig.hand("midi", HandGrip::Loose, MixParam::VolumeDb, &[(now, -9.0)]);
    rig.play(50);
    rig.release("a");
    rig.play(LET_GO_MS + 100);
    assert!(close(rig.at(VOLUME, 1.0), -6.0));
    assert!(close(rig.at(VOLUME, 1.7), -6.0));
    assert!(close(rig.at(VOLUME, 2.4), 0.0), "だれも触っていない");
    assert!(close(rig.at(VOLUME, 3.5), -9.0));
}

/// 指摘 6 は「断られた保存は、手も、履歴も変えない」だった。いまは、始まってから断られた保存は、触っているつまみを、そこまでで書いて
/// 終わらせる: これから書くものを、先に記録に書き留めるので (#523)。動かし続ければ、次の 1 度になる。
#[test]
fn a_save_refused_after_it_began_writes_the_hand_and_the_line_can_be_undone() {
    let path = scratch("taken");
    std::fs::write(&path, "somebody's").expect("write");
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    let before = rig.project();
    rig.turn_now("a", 0.5);
    rig.play(100);
    let save = Request::Save {
        path: Some(path.to_path_buf()),
        overwrite: None,
        expected: Expected::NOTHING,
    };
    assert!(rig.app.execute(&save).is_err());
    assert_eq!(rig.hands(), 0);
    assert!(rig.app.document().dirty());
    assert!(close(rig.at(PAN, 1.1), 0.5), "保存を頼むまでの線");
    // 書いた線は、画面に知らせる。
    assert_eq!(rig.app.tend_writing().len(), 1);
    rig.run(Command::Undo);
    assert_eq!(rig.project(), before);
    rig.run(Command::Redo);
    std::fs::remove_file(&path).expect("out of the way");
    rig.turn_now("a", 0.7);
    rig.play(50);
    rig.app.execute(&save).expect("save");
    let saved = aoto_file::load(&path).expect("load");
    assert_eq!(saved.project(), &rig.project());
    assert_eq!(rig.hands(), 0);
}

/// 指摘 7: 書いた線を変えるコマンドは、まとめた依頼の中でも、その線を見ていなければ断る。
#[test]
fn a_batch_must_have_seen_the_line_each_of_its_commands_meets() {
    let mut rig = Rig::armed(4.0);
    rig.run(Command::SceneAdd { name: "C".into() });
    let view = rig.turn_now("a", 0.5);
    rig.play(300);
    let seen = Expected::seen(view.document, view.revision);
    let batch = |commands| Request::Batch {
        commands,
        expected: seen,
        gesture: None,
    };
    // 触っているあいだ: 1 つめが線を書かせ、2 つめが、その線を変える。
    let own = rig.app.document().session().clone();
    let request = batch(vec![Command::TempoSet { bpm: 90.0 }, pan_line("0:-1")]);
    assert!(rig.app.execute(&request).is_err());
    assert_eq!(rig.app.document().session(), &own);
    assert_eq!(rig.hands(), 1);
    rig.release("a");
    // 書いたあと: 動かした先の線も、同じ線。
    let own = rig.app.document().session().clone();
    let request = batch(vec![
        Command::ClipMove {
            track: 1.into(),
            scene: 1.into(),
            to_track: 1.into(),
            to_scene: 3.into(),
        },
        Command::EnvelopeClear {
            track: 1.into(),
            scene: 3.into(),
            target: PAN_REF.into(),
        },
    ]);
    assert!(rig.app.execute(&request).is_err());
    assert_eq!(rig.app.document().session(), &own);
    // 線に触らないものは、通る。
    let request = batch(vec![Command::TempoSet { bpm: 90.0 }]);
    rig.app.execute(&request).expect("it changes no line");
}

/// 指摘 8: 動かしてすぐ放しても、1 つの動き。
#[test]
fn a_move_and_a_release_in_the_same_millisecond_is_a_move() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    rig.turn_now("a", 0.5);
    rig.release("a");
    assert_eq!(rig.lines(), [(0, PAN)]);
    let clip = rig.clip(0);
    let points = &clip.envelope(PAN.into()).expect("line").points;
    let own: Vec<f64> = points.iter().map(|own| own.beat).collect();
    let values: Vec<ParamValue> = points.iter().map(|own| own.value).collect();
    assert_eq!(values, [0.0_f32, 0.5, 0.0].map(ParamValue::Number));
    // 触っていたのは、1 ms (1/500 拍)。
    assert!(
        (own[1] - 1.0).abs() < 0.03 && (own[2] - own[1] - 0.002).abs() < 1e-6,
        "{own:?}"
    );
    assert_eq!(rig.refused(), None);
}

/// 指摘 9: まとめて当てた動きも、最後の値だけでなく、通った値をすべて書く。
#[test]
fn a_controller_that_went_and_came_back_in_one_batch_is_written() {
    let mut rig = Rig::new(4.0);
    rig.map_pan();
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(launch(1));
    rig.play(500); // 1 拍め
    let mut midi = Midi::default();
    midi.send(&mut rig, 64, true); // つかむ
    rig.play(50);
    midi.send(&mut rig, 100, false);
    rig.play(100);
    midi.send(&mut rig, 64, true);
    rig.play(LET_GO_MS + 100);
    assert!(rig.at(PAN, 1.2).is_some_and(|own| own > 0.5));
    assert!(close(rig.at(PAN, 1.4), 0.0));
}

/// 指摘 9: 2 つの値を一緒に動かす手でも、戻ってきたほうの動きを落とさない。
#[test]
fn both_axes_keep_what_they_passed() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    let now = rig.now();
    let at = |command, ago, value: f32| HandMove {
        command,
        at: now - ago,
        value: value.into(),
    };
    let touch = |grip, moves| Request::Touch {
        gesture: "a".into(),
        grip,
        commands: vec![turn(MixParam::VolumeDb, -6.0), turn(MixParam::Pan, 0.0)],
        moves,
        expected: Expected::NOTHING,
    };
    let moves = vec![
        at(1, 300, -3.0),
        at(1, 0, -6.0),
        at(2, 300, 0.0),
        at(2, 200, 0.8),
        at(2, 0, 0.0),
    ];
    let request = touch(HandGrip::Held, moves);
    rig.app.execute(&request).expect("touch");
    rig.play(20);
    rig.release("a");
    assert!(close(rig.at(PAN, 0.8), 0.8));
    assert!(close(rig.at(PAN, 1.02), 0.0));
    assert!(close(rig.at(VOLUME, 0.8), -3.0));
}

/// 指摘 10: 手 1 つの値と線は、どう送っても、Undo の 1 段。
#[test]
fn the_values_and_their_line_are_one_step_however_they_were_sent() {
    // 送り方と、手の数。
    let sent: [(usize, Act); 4] = [
        (1, |rig| {
            rig.run(turn(MixParam::Pan, 0.5));
        }),
        // 合言葉のない依頼を、続けて。
        (1, |rig| {
            rig.run(turn(MixParam::Pan, 0.5));
            rig.play(100);
            rig.run(turn(MixParam::VolumeDb, -3.0));
            rig.play(100);
            rig.run(turn(MixParam::Pan, 0.2));
        }),
        // 2 つの手が、代わる代わる。
        (2, |rig| {
            for step in 0..6_u8 {
                let (now, value) = (rig.now(), f32::from(step) / 10.0);
                rig.hand("a", HandGrip::Held, MixParam::Pan, &[(now, value)]);
                rig.hand("b", HandGrip::Loose, MixParam::VolumeDb, &[(now, -value)]);
                rig.play(50);
            }
            rig.release("a");
        }),
        (1, |rig| {
            let commands = vec![turn(MixParam::Pan, 0.5), turn(MixParam::VolumeDb, -4.0)];
            let batch = Request::Batch {
                commands,
                expected: Expected::NOTHING,
                gesture: None,
            };
            rig.app.execute(&batch).expect("batch");
        }),
    ];
    for (index, (hands, send)) in sent.into_iter().enumerate() {
        let mut rig = Rig::armed(4.0);
        rig.play(480);
        let before = rig.project();
        send(&mut rig);
        rig.play(LET_GO_MS + 100);
        assert_eq!(rig.hands(), 0, "{index}");
        assert!(rig.at(PAN, 1.05).is_some(), "{index}");
        let after = rig.project();
        (0..hands).for_each(|_| drop(rig.run(Command::Undo)));
        assert_eq!(rig.project(), before, "{index}");
        (0..hands).for_each(|_| drop(rig.run(Command::Redo)));
        assert_eq!(rig.project(), after, "{index}");
    }
}

/// 指摘 11: 80 ms ごとに行き来する音量が、次の周でも、同じ大きさで鳴る。
#[test]
fn jumps_far_apart_sound_like_jumps_again() {
    let mut rig = Rig::armed(4.0);
    rig.play(1_980); // 次の周の頭まで
    let first = rig.deck.0.lock().expect("stage").out.len();
    for step in 0..200_u64 {
        if step % 8 == 0 {
            let value = if step % 16 == 0 { 0.0 } else { -30.0 };
            let now = rig.now();
            rig.hand("a", HandGrip::Held, MixParam::VolumeDb, &[(now, value)]);
        }
        rig.block();
    }
    rig.release("a");
    let second = rig.deck.0.lock().expect("stage").out.len();
    rig.play(2_000);
    let worst = rig.worst_difference(first, second, |block| (1..=2).contains(&(block % 8)));
    // 段の前後のブロック 2 つを除けば、同じ大きさ。
    assert!(worst < 0.5, "{worst} dB");
}

/// 指摘 12: 遅れて届いた長い動きも、それぞれの時刻のところに書く。書ききれなければ、言う。
#[test]
fn a_long_trail_told_at_once_is_not_squeezed_into_one_place() {
    let mut rig = Rig::armed(16.0);
    rig.play(5_480); // 11 拍
    let now = rig.now();
    let trail = |step: u64| -> Vec<(u64, f32)> {
        let value = |at: u64| {
            if (at / step).is_multiple_of(2) {
                0.0
            } else {
                0.5
            }
        };
        let ago = (0..5_000)
            .rev()
            .step_by(usize::try_from(step).expect("small"));
        ago.map(|ago| (now - ago, value(ago))).collect()
    };
    rig.hand("a", HandGrip::Held, MixParam::Pan, &trail(2));
    rig.release("a");
    assert_eq!(rig.refused(), None);
    let clip = rig.clip(0);
    let points = &clip.envelope(PAN.into()).expect("line").points;
    assert!(points.len() > 2_400, "{}", points.len());
    assert!(close(Some(points[1].beat), 1.0), "{:?}", points[1]);

    let mut rig = Rig::armed(16.0);
    rig.play(5_480);
    let every: Vec<(u64, f32)> = trail(1);
    rig.hand("a", HandGrip::Held, MixParam::Pan, &every);
    rig.release("a");
    assert_eq!(rig.refused(), Some(WriteRefusalReason::TooManyPoints));
    let clip = rig.clip(0);
    let points = &clip.envelope(PAN.into()).expect("line").points;
    assert!(points.len() > 4_000, "{}", points.len());

    // 覚えているより前のことは、書けない。
    let mut rig = Rig::armed(4.0);
    rig.play(REMEMBERED_MS + 1_000);
    let now = rig.now();
    let moves = [(now - REMEMBERED_MS - 500, 0.9), (now - 200, 0.5)];
    rig.hand("a", HandGrip::Held, MixParam::Pan, &moves);
    rig.release("a");
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Late));
    let clip = rig.clip(0);
    let points = &clip.envelope(PAN.into()).expect("line").points;
    let peak = |own: &aoto_core::EnvelopePoint| own.value == ParamValue::Number(0.9);
    assert!(
        points
            .iter()
            .filter(|own| own.beat > 0.0)
            .filter(|own| peak(own))
            .count()
            <= 1
    );
}

/// 残り 1 つの線に、2 つの先を一緒に書く。
#[test]
fn two_targets_for_the_last_envelope_of_a_clip_are_told_apart() {
    let mut rig = Rig::new(4.0);
    rig.fill_envelopes(1);
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(launch(1));
    rig.play(100);
    let now = rig.now();
    let at = |command, value: f32| HandMove {
        command,
        at: now,
        value: value.into(),
    };
    let request = Request::Touch {
        gesture: "a".into(),
        grip: HandGrip::Held,
        commands: vec![turn(MixParam::Pan, 0.5), turn(MixParam::VolumeDb, -6.0)],
        moves: vec![at(1, 0.5), at(2, -6.0)],
        expected: Expected::NOTHING,
    };
    rig.app.execute(&request).expect("touch");
    let full = (WriteRefusalReason::TooManyEnvelopes, Some(VOLUME));
    assert_eq!(rig.refusals(), [full]);
    rig.play(100);
    rig.release("a");
    assert_eq!(rig.refusals(), [full]);
    assert!(rig.at(PAN, 0.5).is_some());
    assert!(rig.at(VOLUME, 0.5).is_none());
}

/// 放したことは、時刻がどれだけおかしくても届く。
#[test]
fn a_release_with_an_impossible_time_still_lets_go() {
    for off in [-3_600_000_i64, 3_600_000] {
        let mut rig = Rig::armed(4.0);
        rig.play(480);
        rig.turn_now("a", 0.5);
        rig.play(250);
        let at = rig.now().saturating_add_signed(off);
        rig.hand("a", HandGrip::Released { at }, MixParam::Pan, &[]);
        assert_eq!(rig.hands(), 0, "{off}");
        let clip = rig.clip(0);
        let points = &clip.envelope(PAN.into()).expect("line").points;
        assert!(
            points
                .iter()
                .any(|own| own.value == ParamValue::Number(0.5)),
            "{off}"
        );
        assert!(close(rig.at(PAN, 1.6), 0.0), "{off}");
    }
}

/// 曲のループを折り返しても、クリップの中の位置は続く。
#[test]
fn a_song_loop_shorter_than_the_clip_does_not_disturb_the_line() {
    let mut rig = Rig::new(4.0);
    rig.run(Command::LoopSet {
        start: "0".parse().expect("start"),
        end: "3".parse().expect("end"),
    });
    rig.run(Command::LoopSetEnabled { enabled: true });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(launch(1));
    rig.play(1_300);
    let from = rig.sounded().expect("playing").elapsed;
    rig.turn_now("a", 0.5);
    rig.play(400); // 3 拍で折り返す
    let turned = rig.sounded().expect("playing").elapsed;
    rig.turn_now("a", -0.5);
    rig.play(200);
    let to = rig.sounded().expect("playing").elapsed;
    rig.release("a");
    assert!(to > turned && turned > from, "{from} {turned} {to}");
    assert_eq!(rig.lines(), [(0, PAN)]);
    let at = |beat: f64| rig.at(PAN, beat.rem_euclid(4.0));
    assert!(close(at(from - 0.05), 0.0));
    assert!(close(at(from + 0.05), 0.5));
    assert!(close(at(turned - 0.05), 0.5));
    assert!(close(at(turned + 0.05), -0.5));
    assert!(close(at(to - 0.05), -0.5));
    assert!(close(at(to + 0.05), 0.0));
}

/// 音が途切れたら、鳴り直したところから数え直す。途切れたあいだの動きは、どこでもない。
#[test]
fn after_a_dropout_the_moves_are_where_the_sound_is() {
    let mut rig = Rig::armed(4.0);
    rig.play(480); // 1 拍
    rig.turn_now("a", 0.5);
    rig.play(100); // 1.2 拍
    rig.deck.0.lock().expect("stage").stalled += 600;
    let lost = rig.now() - 300;
    rig.play(50); // 1.3 拍
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(lost, 0.9)]);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Late));
    rig.play(150); // 1.6 拍
    rig.turn_now("a", -0.5);
    rig.play(100); // 1.8 拍
    rig.release("a");
    assert!(close(rig.at(PAN, 1.1), 0.5));
    assert!(
        close(rig.at(PAN, 1.65), -0.5),
        "{:?}",
        rig.clip(0).envelopes
    );
    assert!(close(rig.at(PAN, 1.75), -0.5));
    assert!(close(rig.at(PAN, 1.85), 0.0));
}

/// 位置の読める粒が粗くても、動きの間隔は、手の動いたとおり。
#[test]
fn the_spacing_of_the_moves_is_the_spacing_of_the_hand() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    let start = rig.now();
    for step in 0..12_u64 {
        rig.deck.0.lock().expect("stage").late = step * 7 % 10;
        let value = if step % 2 == 0 { 0.5 } else { -0.5 };
        rig.turn_now("a", value);
        (0..3).for_each(|_| rig.block());
    }
    rig.release("a");
    let clip = rig.clip(0);
    let points = &clip.envelope(PAN.into()).expect("line").points;
    let first = points[1].beat;
    for (step, point) in points[1..].iter().take(12).enumerate() {
        let step = step as u64;
        let late = step * 7 % 10;
        let wanted = first + (step * 30 + late) as f64 / 500.0;
        assert!(
            (point.beat - wanted).abs() < 0.0005,
            "{start} {step}: {} {wanted}",
            point.beat
        );
    }
}

/// 書いた線は、すぐに鳴る: 上書きは残らない。前から線があっても。
#[test]
fn a_line_written_over_a_line_leaves_no_override() {
    let mut rig = Rig::armed(4.0);
    rig.run(pan_line("0:-0.5 2:0.5"));
    let view = rig.turn_now("a", 0.1);
    assert_eq!(view.playhead.overrides.len(), 1);
    rig.play(200);
    let view = rig.release("a");
    assert_eq!(view.playhead.overrides, []);
}

/// 切ってからの動きは、書かない。
#[test]
fn nothing_is_written_after_it_was_disarmed() {
    let mut rig = Rig::armed(4.0);
    rig.play(100);
    let early = rig.now();
    rig.run(Command::EnvelopeArm { armed: false });
    rig.turn_now("a", 0.5);
    rig.play(1_000);
    rig.release("a");
    assert_eq!(rig.app.playhead().playhead.writing, None);
    // 入れる前の動きが、入れたあとに届いても。
    rig.run(Command::EnvelopeArm { armed: true });
    rig.play(20);
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(early, 0.7)]);
    rig.release("a");
    assert_eq!(rig.lines().len(), 0);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Late));
}

/// フォローアクションで移ったら、前のクリップには、移るまで。止まるときも。
#[test]
fn a_follow_action_ends_the_pass_at_its_turn() {
    for (deed, next) in [
        (aoto_core::FollowDeed::Next, true),
        (aoto_core::FollowDeed::Stop, false),
    ] {
        let mut rig = Rig::new(2.0);
        rig.run(Command::ClipSetFollow {
            track: 1.into(),
            scene: 1.into(),
            count: 1,
            unit: aoto_core::FollowUnit::Loops,
            a: deed,
            chance_a: 100,
            b: aoto_core::FollowDeed::Nothing,
            chance_b: 0,
        });
        rig.run(Command::EnvelopeArm { armed: true });
        rig.run(launch(1));
        rig.play(700);
        rig.turn_now("a", 0.5);
        rig.play(1_000);
        assert_eq!(rig.hands(), 0, "{next}");
        assert_eq!(rig.lines(), [(0, PAN)]);
        assert!(close(rig.at(PAN, 0.1), 0.0), "{next}");
        assert!(close(rig.at(PAN, 1.3), 0.0));
        assert!(close(rig.at(PAN, 1.5), 0.5));
        assert!(close(rig.at(PAN, 1.99), 0.5), "{next}");
    }
}

/// 行が移ったら、前のクリップには、行の境目まで。止まるときも。手で起動し直したあと (起動の世代が行と違う) でも。
#[test]
fn a_moved_row_ends_the_pass_at_its_turn() {
    for (deed, again) in [
        (aoto_core::SceneDeed::Next, false),
        (aoto_core::SceneDeed::Next, true),
        (aoto_core::SceneDeed::Stop, true),
    ] {
        let mut rig = Rig::new(2.0);
        rig.run(Command::SceneSetFollow {
            scene: 1.into(),
            count: 7,
            unit: aoto_core::SceneFollowUnit::Beats,
            a: deed,
            chance_a: 100,
            b: aoto_core::SceneDeed::Nothing,
            chance_b: 0,
        });
        rig.run(Command::EnvelopeArm { armed: true });
        rig.run(Command::SceneLaunch { scene: 1.into() });
        rig.play(20);
        if again {
            // 次の小節 (4 拍め) から、頭から。
            rig.run(launch(1));
        }
        // 120 BPM: 7 拍めは 3,500 ms。クリップの 1 拍めにあたる。見回りは、その 20 ms 前と 30 ms あと。
        rig.play(3_160);
        rig.turn_now("a", 0.5);
        rig.play(1_000);
        assert_eq!(rig.hands(), 0, "{deed:?}");
        assert_eq!(rig.lines(), [(0, PAN)], "{deed:?} {again}");
        assert!(close(rig.at(PAN, 0.2), 0.0), "{deed:?} {again}");
        assert!(close(rig.at(PAN, 0.6), 0.5), "{deed:?} {again}");
        assert!(close(rig.at(PAN, 0.98), 0.5), "{deed:?} {again}");
        assert!(close(rig.at(PAN, 1.3), 0.0), "{deed:?} {again}");
    }
}

/// 行の境目 (何もしない) と、クリップが自分で移る境目を、見回りのあいだに両方越えた。終わったのは、次が始まったところ。
#[test]
fn a_row_that_stayed_does_not_end_the_pass_of_a_clip_that_moved_later() {
    let mut rig = Rig::new(2.0);
    rig.run(Command::SceneSetFollow {
        scene: 1.into(),
        count: 1,
        unit: aoto_core::SceneFollowUnit::Beats,
        a: aoto_core::SceneDeed::Nothing,
        chance_a: 100,
        b: aoto_core::SceneDeed::Nothing,
        chance_b: 0,
    });
    rig.run(Command::ClipSetFollow {
        track: 1.into(),
        scene: 1.into(),
        count: 1,
        unit: aoto_core::FollowUnit::Loops,
        a: aoto_core::FollowDeed::Next,
        chance_a: 100,
        b: aoto_core::FollowDeed::Nothing,
        chance_b: 0,
    });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::SceneLaunch { scene: 1.into() });
    rig.play(400);
    rig.turn_now("a", 0.5);
    rig.app.tend_writing();
    // 0.8 拍から 2.2 拍まで、見回りなし。
    for _ in 0..70 {
        rig.block();
    }
    rig.play(1_000);
    assert_eq!(rig.lines(), [(0, PAN)]);
    assert!(close(rig.at(PAN, 0.5), 0.0));
    assert!(close(rig.at(PAN, 0.95), 0.5));
    assert!(close(rig.at(PAN, 1.9), 0.5));
}

/// 点がいっぱいの線にも、書けるところまで書いて、そう言う。
#[test]
fn a_full_line_says_so_and_keeps_the_rest() {
    let mut rig = Rig::armed(4.0);
    let many: Vec<String> = (0..4_090_u32)
        .map(|at| format!("{}:0.{}:hold", 2.0 + f64::from(at) / 4_000.0, at % 2))
        .collect();
    rig.run(pan_line(&many.join(" ")));
    rig.play(180);
    for step in 0..20_u8 {
        rig.turn_now("a", f32::from(step % 2) / 2.0);
        rig.play(30);
    }
    rig.release("a");
    assert_eq!(rig.refused(), Some(WriteRefusalReason::TooManyPoints));
    let clip = rig.clip(0);
    let points = &clip.envelope(PAN.into()).expect("line").points;
    assert_eq!(points.len(), 4_096);
    assert!(close(rig.at(PAN, 2.500_1), 0.0) || close(rig.at(PAN, 2.500_1), 0.1));
}

/// 文書の全体の中身の上限で書けないときは、そう言う (クリップがなくなった、ではない)。ちょうど入るなら書く。
#[test]
fn a_full_document_says_so_and_writes_nothing() {
    for (room, refused) in [(0, Some(WriteRefusalReason::DocumentFull)), (200, None)] {
        let mut session = Rig::new(4.0).app.document().session().clone();
        // 前からある中身を引いて、`room` だけ残るように、別のトラックの線と、その写しで埋める。
        let parts = |session: &Session| -> usize {
            let clips = session
                .project()
                .tracks
                .iter()
                .flat_map(aoto_core::Track::every_clip);
            clips
                .map(|clip| {
                    clip.notes().len()
                        + clip
                            .envelopes
                            .iter()
                            .map(|own| own.points.len())
                            .sum::<usize>()
                })
                .sum()
        };
        let (track, scene) = (2.into(), 2.into());
        let line = |points: usize| Command::EnvelopeSet {
            track: 2.into(),
            scene: 2.into(),
            target: PAN_REF.into(),
            points: (0..points)
                .map(|index| aoto_core::EnvelopePoint {
                    beat: f64::from(u32::try_from(index).expect("small")) / 1_024.0,
                    value: aoto_core::ParamValue::Number(0.0),
                    shape: aoto_core::PointShape::LINEAR,
                })
                .collect(),
        };
        session
            .dispatch(&Command::NotesClear { track, scene })
            .expect("clear");
        let add = |index: u32| Command::ArrangeAdd {
            track,
            scene,
            start: f64::from(index).into(),
            length: Some(1.0),
        };
        session.dispatch(&line(4_000)).expect("line");
        let copies = (aoto_core::MAX_PARTS - parts(&session)) / 4_000;
        let adds: Vec<Command> = (0..u32::try_from(copies).expect("small"))
            .map(add)
            .collect();
        session.transact(&adds, None, None).expect("fill");
        let rest = aoto_core::MAX_PARTS - parts(&session) - room;
        let last = aoto_core::LineHomeRef::from(session.project().tracks[1].song[0].clip.id);
        let shorter = |points: usize| match line(points) {
            Command::EnvelopeSet {
                track,
                target,
                points,
                ..
            } => Command::EnvelopeSet {
                track,
                scene: last,
                target,
                points,
            },
            other => other,
        };
        // 1 つを空けてから、スロットの線で、残りを合わせる。
        session.dispatch(&shorter(1)).expect("room");
        let filled = rest + 3_999;
        let volume = |points: usize| match shorter(points) {
            Command::EnvelopeSet {
                track,
                scene,
                points,
                ..
            } => Command::EnvelopeSet {
                track,
                scene,
                target: EnvelopeTarget::TrackMix {
                    param: MixParam::VolumeDb,
                },
                points,
            },
            other => other,
        };
        let half = filled / 2;
        session.dispatch(&shorter(1 + half)).expect("half");
        session.dispatch(&volume(filled - half)).expect("the rest");
        assert_eq!(parts(&session), aoto_core::MAX_PARTS - room);
        let mut rig = Rig::of(session);
        rig.run(Command::EnvelopeArm { armed: true });
        rig.run(launch(1));
        rig.play(100);
        let before = rig.clip(0);
        rig.turn_now("a", 0.5);
        rig.play(100);
        rig.release("a");
        rig.play(100);
        assert_eq!(rig.refused(), refused);
        assert_eq!(rig.clip(0) == before, refused.is_some());
    }
}

/// 同じ値を触っただけでも、書くものがあるあいだは、保存していない作業。
#[test]
fn a_touch_that_changes_no_value_is_still_unsaved_work() {
    let path = scratch("dirty");
    let mut rig = Rig::armed(4.0);
    rig.turn_now("a", 0.5);
    rig.release("a");
    let save = Request::Save {
        path: Some(path.to_path_buf()),
        overwrite: None,
        expected: Expected::NOTHING,
    };
    rig.app.execute(&save).expect("save");
    assert!(!rig.app.dirty());
    // 値の変わらない動きだけを、まとめた依頼で。
    let now = rig.now();
    let own = |command, value: f32| HandMove {
        command,
        at: now,
        value: value.into(),
    };
    let request = Request::Touch {
        gesture: "a".into(),
        grip: HandGrip::Held,
        commands: vec![turn(MixParam::Pan, 0.5), turn(MixParam::VolumeDb, 0.0)],
        moves: vec![own(1, 0.5)],
        expected: Expected::NOTHING,
    };
    let view = rig.app.execute(&request).expect("touch");
    assert!(view.dirty);
    assert_eq!(rig.hands(), 1);
}

/// 待たない停止は、鳴っている起動の依頼を消すが、エンジンが受け取るまでは、まだそれが鳴っている (#196): そこまでの動きは書く。
#[test]
fn a_stop_that_does_not_wait_keeps_what_was_moved_before_it() {
    let mut rig = Rig::armed(4.0);
    rig.run(Command::LaunchSetQuantize {
        quantize: aoto_core::LaunchQuantize::None,
    });
    rig.play(300);
    let now = rig.now();
    rig.hand("mouse", HandGrip::Held, MixParam::Pan, &[(now, 0.5)]);
    rig.play(200);
    rig.run(stop_track());
    // 停止を頼んだのと同じブロックで動かした手も、まだ鳴っている起動のもの。
    let now = rig.now();
    rig.hand("mouse", HandGrip::Held, MixParam::Pan, &[(now, 0.9)]);
    rig.play(300 + LATE_MS);
    assert_eq!(rig.hands(), 0);
    assert!(close(rig.at(PAN, 0.8), 0.5), "{:?}", rig.at(PAN, 0.8));
    let end = rig.at(PAN, 1.2);
    assert!(close(end, 0.0), "{end:?}");
}

/// 別の手が同じ値を同じところで触っても、線は変わらず、段もできない。次に動かした手が、それを書いたときも。
#[test]
fn the_same_line_written_by_another_hand_is_no_step_of_its_own() {
    let mut rig = Rig::armed(4.0);
    let depth = |rig: &Rig| rig.app.document().session().undo_depth();
    let (start, untouched) = (depth(&rig), rig.clip(0));
    rig.turn_now("a", 0.5);
    rig.run(turn(MixParam::Pan, 0.5));
    let first = rig.clip(0);
    assert_ne!(first, untouched, "a の線は、もう書いた");
    assert_eq!(depth(&rig), start + 1);
    rig.turn_now("a", 0.0);
    assert_eq!(rig.clip(0), first, "同じ線");
    assert_eq!(depth(&rig), start + 2, "増えたのは、0 にした段だけ");
    rig.run(Command::Undo);
    assert!(close(Some(rig.project().tracks[0].strip.pan.into()), 0.5));
    rig.run(Command::Undo);
    assert_eq!(rig.clip(0), untouched);
}
