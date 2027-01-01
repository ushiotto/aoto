//! 2 度めの見直しで見つかった場合 (#193) と、そのとき変異が生き残った場合。番号は、2 度めの指摘の順。

use aoto_core::Host;

use super::rig::*;

fn launch(scene: usize) -> Command {
    Command::ClipLaunch {
        track: 1.into(),
        scene: scene.into(),
    }
}

/// ブロックを鳴らすだけで、見回らない。
fn unattended(rig: &mut Rig, ms: u64) {
    (0..ms / BLOCK_MS).for_each(|_| rig.block());
}

fn sounding(rig: &Rig) -> f64 {
    rig.sounded().expect("playing").elapsed
}

fn pan_points(rig: &Rig, scene: usize) -> Vec<(f64, ParamValue)> {
    let clip = rig.clip(scene);
    let line = clip.envelope(PAN).expect("line");
    let own = line.points.iter();
    own.map(|own| (own.beat, own.value)).collect()
}

/// 指摘 1: 音が少しだけ途切れても、そのあとの動きは、エンジンが鳴らしているところ。前の動きは、前のまま。
#[test]
fn after_a_short_dropout_the_engine_is_right_and_the_clock_is_not() {
    let mut rig = Rig::armed(4.0);
    rig.play(300);
    let first = sounding(&rig);
    rig.turn_now("a", 0.5);
    rig.play(100);
    rig.deck.0.lock().expect("stage").stalled += 100;
    rig.play(50);
    let second = sounding(&rig);
    rig.turn_now("a", -0.5);
    rig.play(100);
    let end = sounding(&rig);
    rig.release("a");
    let near = |beat: f64, value: f64| {
        assert!(close(rig.at(PAN, beat), value), "{beat}: {value}");
    };
    near(first - 0.03, 0.0);
    near(first + 0.03, 0.5);
    near(second - 0.03, 0.5);
    near(second + 0.03, -0.5);
    near(end - 0.03, -0.5);
    near(end + 0.03, 0.0);
}

/// 指摘 1: 時計が、音より少しずつ速く進む。ずれは、溜まらない。
#[test]
fn a_clock_that_runs_fast_does_not_carry_the_moves_away() {
    let mut rig = Rig::armed(4.0);
    rig.play(100);
    for step in 0..60_u8 {
        rig.deck.0.lock().expect("stage").stalled += 2;
        let own = sounding(&rig);
        let value = if step % 2 == 0 { 0.5 } else { -0.5 };
        rig.turn_now("a", value);
        assert_eq!(rig.refused(), None, "{step}");
        rig.play(20);
        if step == 59 {
            rig.release("a");
            // ずれてよいのは、ブロック 1 つと 5 ms (0.03 拍) まで。
            assert!(close(rig.at(PAN, own + 0.035), f64::from(value)), "{own}");
            let ends = pan_points(&rig, 0).last().expect("points").0;
            assert!((ends - sounding(&rig)).abs() < 0.035, "{ends}");
        }
    }
}

/// 指摘 2: 放したことが、次の起動のあとに届く。終わりは、放した時刻。
#[test]
fn a_release_told_after_the_next_launch_ends_where_the_hand_let_go() {
    let mut rig = Rig::armed(4.0);
    rig.play(1_480); // 3 拍
    rig.turn_now("a", 0.5);
    rig.run(launch(2));
    rig.play(100); // 3.2 拍
    let at = rig.now();
    rig.play(500); // B の 100 ms
    assert_eq!(rig.lines(), [], "もっと早い終わりが、まだ届くかもしれない");
    rig.hand("a", HandGrip::Released { at }, MixParam::Pan, &[]);
    assert_eq!(rig.lines(), [(0, PAN)]);
    assert!(close(rig.at(PAN, 3.1), 0.5));
    assert!(close(rig.at(PAN, 3.3), 0.0), "{:?}", pan_points(&rig, 0));
    assert!(close(rig.at(PAN, 0.4), 0.0));
}

/// 指摘 2: 見回りが遅れても、黙った手の終わりは、黙ったとき。
#[test]
fn a_silence_noticed_after_the_next_launch_ends_when_it_fell_silent() {
    let mut rig = Rig::armed(4.0);
    rig.play(980); // 2 拍
    let now = rig.now();
    rig.hand("a", HandGrip::Loose, MixParam::Pan, &[(now, 0.5)]);
    rig.run(launch(2));
    unattended(&mut rig, 1_200);
    rig.play(LATE_MS + 100);
    assert_eq!(rig.lines(), [(0, PAN)]);
    // 800 ms は、1.6 拍。
    assert!(close(rig.at(PAN, 3.55), 0.5));
    assert!(close(rig.at(PAN, 3.65), 0.0), "{:?}", pan_points(&rig, 0));
}

/// 指摘 2: 終わった起動の動きは、続きとしてなら、遅れて届いても書く。待つのは、決まった長さまで。
#[test]
fn a_late_move_still_joins_the_pass_of_its_launch() {
    let mut rig = Rig::armed(4.0);
    rig.play(1_480); // 3 拍
    rig.turn_now("a", 0.5);
    rig.run(launch(2));
    rig.play(100); // 3.2 拍
    let moved = rig.now();
    rig.play(500);
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(moved, -0.5)]);
    assert_eq!(rig.refused(), None);
    rig.play(LATE_MS - 100);
    assert_eq!(rig.lines(), []);
    rig.play(150);
    assert_eq!(rig.lines(), [(0, PAN)]);
    assert!(close(rig.at(PAN, 3.1), 0.5));
    assert!(close(rig.at(PAN, 3.9), -0.5));
    // もう書いた。
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(moved + 100, 0.9)]);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Late));
}

/// 指摘 2: ほかの依頼は、待っているものも、すぐに書かせる。次のところで動いた手も。どちらも、それぞれの段。
#[test]
fn a_pass_that_waits_is_written_by_the_next_request_and_by_the_next_move() {
    let started = |rig: &mut Rig| {
        rig.play(1_480);
        rig.turn_now("a", 0.5);
        rig.run(launch(2));
        rig.play(600);
        assert_eq!(rig.lines(), []);
    };
    let mut rig = Rig::armed(4.0);
    started(&mut rig);
    rig.run(Command::TempoSet { bpm: 90.0 });
    assert_eq!(rig.lines(), [(0, PAN)]);

    let mut rig = Rig::armed(4.0);
    let start = rig.project();
    started(&mut rig);
    rig.turn_now("a", -0.5);
    assert_eq!(rig.lines(), [(0, PAN)]);
    let mut first = start.clone();
    first.tracks[0].clips[0] = Some(rig.clip(0));
    first.tracks[0].strip = rig.project().tracks[0].strip;
    rig.play(100);
    rig.release("a");
    assert_eq!(rig.lines(), [(0, PAN), (1, PAN)]);
    let end = rig.project();
    rig.run(Command::Undo);
    let project = rig.project();
    assert!(close(
        Some(project.tracks[0].strip.get(MixParam::Pan).into()),
        0.5
    ));
    assert_eq!(rig.lines(), [(0, PAN)]);
    rig.run(Command::Undo);
    assert_eq!(rig.project(), start);
    rig.run(Command::Redo);
    rig.run(Command::Redo);
    assert_eq!(rig.project(), end);
}

/// 指摘 3 と 4: 手の動きを添えられるのは、つまみを動かすコマンドだけで、同じつまみは 1 度だけ。どれも、何かが変わる前に断る。
#[test]
fn a_touch_that_names_a_knob_twice_or_something_else_is_refused() {
    let mut rig = Rig::armed(4.0);
    rig.play(400);
    let now = rig.now();
    let own = |command, ago, value: f32| HandMove {
        command,
        at: now - ago,
        value: value.into(),
    };
    let touch = |commands: Vec<Command>, moves| Request::Touch {
        gesture: "a".into(),
        grip: HandGrip::Held,
        commands,
        moves,
        expected: Expected::NOTHING,
    };
    let id = rig.project().tracks[0].id;
    let by_id = Command::TrackSetMix {
        track: Ref::Id { id },
        param: MixParam::Pan,
        value: 0.0,
    };
    let requests = [
        touch(
            vec![turn(MixParam::Pan, 0.8), turn(MixParam::Pan, 0.0)],
            vec![own(1, 300, 0.8), own(2, 150, 0.0)],
        ),
        // 指し方が違っても、同じつまみ。
        touch(
            vec![
                turn(MixParam::Pan, 0.8),
                turn(MixParam::VolumeDb, -3.0),
                by_id,
            ],
            Vec::new(),
        ),
        touch(
            vec![Command::TempoSet { bpm: 90.0 }, turn(MixParam::Pan, 0.8)],
            vec![own(2, 100, 0.8)],
        ),
        touch(vec![launch(2)], Vec::new()),
    ];
    let before = rig.app.document().session().clone();
    for request in &requests {
        let refused = rig.app.execute(request);
        assert!(refused.is_err(), "{request:?}");
        assert_eq!(rig.app.document().session(), &before);
    }
    assert_eq!((rig.hands(), rig.refused()), (0, None));
}

/// 指摘 5: 掴んでいるあいだに、だれかが同じ線を直した。値と、手が書いたものは、1 段のまま。どの段でも、そのときの状態に戻る。
#[test]
fn a_line_edited_under_the_hand_leaves_the_touch_one_step() {
    let mut rig = Rig::armed(4.0);
    let start = rig.project();
    rig.play(400);
    rig.turn_now("a", 0.8);
    rig.run(Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: EnvelopeTarget::TrackMix {
            param: MixParam::Pan,
        },
        points: vec!["0:0.1:hold".parse().expect("point")],
    });
    let mut edited = start.clone();
    edited.tracks[0].clips[0] = Some(rig.clip(0));
    rig.play(200);
    rig.release("a");
    let end = rig.project();
    for wanted in [&edited, &start] {
        rig.run(Command::Undo);
        assert_eq!(&rig.project(), wanted);
    }
    for wanted in [&edited, &end] {
        rig.run(Command::Redo);
        assert_eq!(&rig.project(), wanted);
    }
}

/// 指摘 7: 放したという知らせが、2 度届いても、何も変わらない。
#[test]
fn a_second_release_is_harmless() {
    let mut rig = Rig::armed(4.0);
    rig.play(400);
    rig.turn_now("a", 0.5);
    rig.play(100);
    let at = rig.now();
    let grip = HandGrip::Released { at };
    rig.hand("a", grip, MixParam::Pan, &[]);
    let own = rig.app.document().session().clone();
    rig.app.tend_writing();
    // ほかの手が触っていても。
    rig.hand("b", HandGrip::Held, MixParam::Pan, &[]);
    rig.play(100);
    rig.hand("a", grip, MixParam::Pan, &[]);
    assert_eq!(rig.app.document().session().project(), own.project());
    assert_eq!(rig.app.document().session().revision(), own.revision());
    assert_eq!(rig.app.tend_writing().len(), 0);
    rig.turn_now("b", 0.2);
    rig.hand("a", grip, MixParam::Pan, &[]);
    assert_eq!(rig.hands(), 1, "放したのは、その手だけ");
}

/// 指摘 8: 収まる動きは、すべて書く。
#[test]
fn as_many_moves_as_fit_are_written_without_a_word() {
    let mut rig = Rig::armed(16.0);
    rig.play(5_000);
    let now = rig.now();
    let every: Vec<(u64, f32)> = (0..4_093_u64)
        .map(|own| (now - 4_092 + own, if own % 2 == 0 { 0.5 } else { -0.5 }))
        .collect();
    rig.hand("a", HandGrip::Held, MixParam::Pan, &every);
    rig.play(20);
    rig.release("a");
    assert_eq!(rig.refused(), None);
    assert_eq!(pan_points(&rig, 0).len(), 4_095);
}

/// 指摘 9: 遅れて 1 つずつ届いた動きも、1 度の動き。溜まらない。
#[test]
fn moves_told_one_by_one_long_after_are_one_pass() {
    let mut rig = Rig::armed(8.0);
    rig.play(1_480);
    rig.turn_now("a", 0.5);
    let now = rig.now();
    for ago in (873..=1_000_u64).rev() {
        let value = if ago % 2 == 0 { -3.0 } else { -6.0 };
        let moves = [(now - ago, value)];
        rig.hand("midi", HandGrip::Loose, MixParam::VolumeDb, &moves);
        rig.app.tend_writing();
    }
    assert_eq!(rig.refused(), None);
    rig.play(LATE_MS - 50);
    assert_eq!(rig.lines(), []);
    assert_eq!(rig.play(100).len(), 1, "ほかの手が掴んでいても書く");
    assert_eq!(rig.lines(), [(0, VOLUME)]);
    rig.release("a");
    assert_eq!(rig.app.tend_writing().len(), 1);
}

/// 指摘 9: 掴んだままの手があっても、黙っては動く手のものは、そのたびに書く。
#[test]
fn what_has_ended_is_written_while_another_hand_holds() {
    let mut rig = Rig::armed(16.0);
    rig.turn_now("a", 0.5);
    for burst in 1..=5_u8 {
        let now = rig.now();
        let moves = [(now, -f32::from(burst))];
        rig.hand("midi", HandGrip::Loose, MixParam::VolumeDb, &moves);
        assert_eq!(rig.play(LET_GO_MS + 100).len(), 1, "{burst}");
    }
    assert_eq!(rig.hands(), 1);
}

/// 割り当てたつまみの先がいくつあっても、書くのは 1 つの編集で、知らせも 1 つ。
#[test]
fn many_knobs_of_one_hand_are_one_edit_and_one_message() {
    let mut rig = Rig::armed(4.0);
    rig.play(400);
    let now = rig.now();
    let commands = vec![turn(MixParam::Pan, 0.5), turn(MixParam::VolumeDb, -6.0)];
    let at = |command, at, value: f32| HandMove {
        command,
        at,
        value: value.into(),
    };
    // 片方は、先に端に届いて、動かなくなる。
    let touch = |moves| Request::Touch {
        gesture: "knob".into(),
        grip: HandGrip::Loose,
        commands: commands.clone(),
        moves,
        expected: Expected::NOTHING,
    };
    let before = rig.project();
    let request = touch(vec![at(1, now, 0.5), at(2, now, -3.0)]);
    rig.app.execute(&request).expect("touch");
    rig.play(300);
    let request = touch(vec![at(2, now + 300, -6.0)]);
    rig.app.execute(&request).expect("touch");
    assert_eq!(rig.play(LET_GO_MS - 100).len(), 0);
    let revision = rig.app.document().session().revision().get();
    let told = rig.play(200);
    assert_eq!(told.len(), 1);
    assert!(matches!(&told[0].1, Request::Batch { commands, .. } if commands.len() == 2));
    assert_eq!(rig.app.document().session().revision().get(), revision + 1);
    // 終わりは、それぞれのもの。
    assert!(close(rig.at(PAN, 2.35), 0.5) && close(rig.at(PAN, 2.5), 0.0));
    assert!(close(rig.at(VOLUME, 2.95), -6.0) && close(rig.at(VOLUME, 3.1), 0.0));
    rig.run(Command::Undo);
    assert_eq!(rig.project(), before);
}

/// フォローアクションで移ったことに、あとで気づいても、終わりは、移ったところ。
#[test]
fn a_follow_action_noticed_late_still_ends_at_its_turn() {
    let mut rig = Rig::new(2.0);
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
    rig.run(launch(1));
    rig.play(700);
    rig.turn_now("a", 0.5);
    unattended(&mut rig, 520); // 移って 220 ms
    rig.play(LATE_MS + 100);
    assert_eq!(rig.lines(), [(0, PAN)]);
    let points = pan_points(&rig, 0);
    assert!(points[0].0 < 1e-9 && points.len() == 2, "{points:?}");
    assert!(close(rig.at(PAN, 1.3), 0.0) && close(rig.at(PAN, 1.99), 0.5));
}

/// 「1 小節で止まる」の長さは、始まったところの小節 (4 拍)。鳴っている途中で 3/4 になっても、書くのは、止まるところまで。
#[test]
fn a_pass_ends_at_the_bars_where_its_clip_began() {
    let mut rig = Rig::new(8.0);
    rig.run(Command::SignatureChangeSet {
        at: 2.0.into(),
        numerator: 3,
        denominator: 4,
    });
    rig.run(Command::ClipSetFollow {
        track: 1.into(),
        scene: 1.into(),
        count: 1,
        unit: aoto_core::FollowUnit::Bars,
        a: aoto_core::FollowDeed::Stop,
        chance_a: 100,
        b: aoto_core::FollowDeed::Nothing,
        chance_b: 0,
    });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(launch(1));
    rig.play(1_600);
    rig.turn_now("a", 0.5);
    // 120 BPM: 止まるのは 2,000 ms。それを、だれも見ていない。
    unattended(&mut rig, 600);
    rig.play(LATE_MS + 100);
    assert_eq!(rig.lines(), [(0, PAN)]);
    assert!(close(rig.at(PAN, 3.0), 0.0) && close(rig.at(PAN, 3.98), 0.5));
    assert!(close(rig.at(PAN, 4.1), 0.0), "{:?}", pan_points(&rig, 0));
}

/// 拍子が変わったあとで始まったクリップの「1 小節」は、始まったところの 3 拍: 曲の頭の 4 拍でも、いま鳴っているところの 4 拍でもない。
#[test]
fn a_pass_that_begins_after_a_change_ends_at_the_bars_there() {
    let mut rig = Rig::new(8.0);
    for (at, numerator) in [(2.0, 3), (4.0, 4)] {
        rig.run(Command::SignatureChangeSet {
            at: at.into(),
            numerator,
            denominator: 4,
        });
    }
    rig.run(Command::ClipSetFollow {
        track: 1.into(),
        scene: 1.into(),
        count: 1,
        unit: aoto_core::FollowUnit::Bars,
        a: aoto_core::FollowDeed::Stop,
        chance_a: 100,
        b: aoto_core::FollowDeed::Nothing,
        chance_b: 0,
    });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::TransportStart);
    rig.play(700);
    // 120 BPM: 次の小節の頭は、2 拍め (1,000 ms)。止まるのは 5 拍め (2,500 ms)。
    rig.run(launch(1));
    rig.play(1_400);
    rig.turn_now("a", 0.5);
    unattended(&mut rig, 600);
    rig.play(LATE_MS + 100);
    assert_eq!(rig.lines(), [(0, PAN)]);
    let points = pan_points(&rig, 0);
    assert!(close(rig.at(PAN, 2.0), 0.0), "{points:?}");
    assert!(close(rig.at(PAN, 2.98), 0.5), "{points:?}");
    assert!(close(rig.at(PAN, 3.1), 0.0), "{points:?}");
}

/// テンポを変えたら、そのあとの動きの場所は、新しいテンポで決まる。
#[test]
fn after_a_change_of_tempo_the_moves_follow_the_new_one() {
    let mut rig = Rig::armed(8.0);
    rig.play(300);
    rig.turn_now("a", 0.2);
    rig.run(Command::TempoSet { bpm: 240.0 });
    unattended(&mut rig, 50);
    rig.app.tend_writing();
    let mut wanted = Vec::new();
    for value in [0.5, -0.5] {
        // 報告と報告のあいだの動きは、数えて決まる。
        unattended(&mut rig, 100);
        let (at, beat) = (rig.now(), sounding(&rig));
        unattended(&mut rig, 100);
        rig.hand("a", HandGrip::Held, MixParam::Pan, &[(at, value)]);
        wanted.push((beat, value));
    }
    rig.release("a");
    let points = pan_points(&rig, 0);
    for (beat, value) in wanted {
        let own = points.iter().find(|own| own.1 == ParamValue::Number(value));
        let own = own.expect("written").0;
        assert!((own - beat).abs() < 0.05, "{own} is not {beat}: {points:?}");
    }
}

/// はっきり先の時刻の動きは、いつのことか分からない。少しだけ先なら、いま。
#[test]
fn a_move_from_the_future_is_not_believed() {
    for (ahead, refused) in [
        (5_000, Some(WriteRefusalReason::Late)),
        (200, Some(WriteRefusalReason::Late)),
        (100, None),
    ] {
        let mut rig = Rig::armed(4.0);
        rig.play(400);
        let at = rig.now() + ahead;
        rig.hand("a", HandGrip::Held, MixParam::Pan, &[(at, 0.5)]);
        assert_eq!(rig.refused(), refused, "{ahead}");
    }
}

/// 1 つの依頼の中でも、黙っていたあとの動きは、別の 1 度。
#[test]
fn a_silence_within_one_trail_parts_it() {
    let mut rig = Rig::armed(8.0);
    rig.play(1_980);
    let now = rig.now();
    let moves = [(now - 1_500, 0.5), (now - 100, -0.5)];
    rig.hand("a", HandGrip::Loose, MixParam::Pan, &moves);
    rig.play(LET_GO_MS + LATE_MS);
    // 1.0 拍から 1.6 拍ぶんが 0.5 で、3.8 拍までは、触っていない。
    assert!(close(rig.at(PAN, 2.5), 0.5));
    assert!(close(rig.at(PAN, 2.7), 0.0), "{:?}", pan_points(&rig, 0));
    assert!(close(rig.at(PAN, 3.9), -0.5));
}

/// テンポを変えたのと同じあいだに音が途切れても、途切れたあいだの動きは、どこでもない。
#[test]
fn a_dropout_right_after_a_change_of_tempo_is_still_a_dropout() {
    let mut rig = Rig::armed(4.0);
    rig.play(100);
    rig.run(Command::TempoSet { bpm: 100.0 });
    rig.deck.0.lock().expect("stage").stalled += 60;
    let lost = rig.now() - 20;
    rig.block();
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(lost, 0.5)]);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Late));
}

/// 数え直しても、場所は戻らない: 続けて動かしたものが、前の動きより前になって、落ちることはない。
#[test]
fn counting_anew_never_goes_back() {
    let mut rig = Rig::armed(4.0);
    rig.app.tend_writing(); // ここから数えたものが、このあとの遅れで、鳴ったところより先になる
    rig.deck.0.lock().expect("stage").stalled += 4;
    rig.block();
    let turned = rig.now();
    rig.run(Command::TempoSet { bpm: 140.0 });
    rig.block();
    let moves = [(turned, 0.5), (turned + 1, -0.5)];
    rig.hand("a", HandGrip::Held, MixParam::Pan, &moves);
    assert_eq!(rig.refused(), None);
}

/// フォローアクションで止まったことに、あとで気づいても、終わりは、止まったところ。次のクリップはないので、境目からしか分からない。
#[test]
fn a_follow_action_that_stopped_the_track_noticed_late_ends_at_its_turn() {
    let mut rig = Rig::new(2.0);
    rig.run(Command::ClipSetFollow {
        track: 1.into(),
        scene: 1.into(),
        count: 1,
        unit: aoto_core::FollowUnit::Loops,
        a: aoto_core::FollowDeed::Stop,
        chance_a: 100,
        b: aoto_core::FollowDeed::Nothing,
        chance_b: 0,
    });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(launch(1));
    rig.play(700);
    rig.turn_now("a", 0.5);
    unattended(&mut rig, 520); // 止まって 220 ms
    rig.play(LATE_MS + 100);
    assert_eq!(rig.lines(), [(0, PAN)]);
    let points = pan_points(&rig, 0);
    assert!(points[0].0 < 1e-9 && points.len() == 2, "{points:?}");
    assert!(close(rig.at(PAN, 1.3), 0.0) && close(rig.at(PAN, 1.99), 0.5));
}

/// ちょうど移る (止まる) ところで読んだすぐあとに、音が途切れても、終わりは、移ったところ。途切れたぶんを、前のクリップには書かない (#330)。
#[test]
fn a_pass_that_ends_at_the_turn_just_read_does_not_count_the_outage_after_it() {
    for deed in [aoto_core::FollowDeed::Next, aoto_core::FollowDeed::Stop] {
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
        rig.play(900);
        rig.turn_now("a", 0.5);
        rig.play(100);
        assert!(close(rig.sounded().map(|own| own.elapsed), 2.0));
        unattended(&mut rig, 10);
        rig.deck.0.lock().expect("stage").stalled += 71;
        rig.play(LATE_MS + 100);
        assert_eq!(rig.lines(), [(0, PAN)], "{deed:?}");
        for (beat, wanted) in [
            (0.01, 0.0),
            (0.1, 0.0),
            (1.7, 0.0),
            (1.85, 0.5),
            (1.99, 0.5),
        ] {
            assert!(close(rig.at(PAN, beat), wanted), "{deed:?} {beat}");
        }
    }
}

/// 2 つのつまみを一緒に動かす手で、途中で動いて、もとの値に戻ったほうも、鳴っている線から、つまみを取る。
#[test]
fn a_hand_that_came_back_to_the_stored_value_still_overrides_the_line() {
    let mut rig = Rig::armed(4.0);
    rig.run(Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: EnvelopeTarget::TrackMix {
            param: MixParam::Pan,
        },
        points: vec!["0:-0.5:hold".parse().expect("point")],
    });
    rig.play(100);
    let overridden = |rig: &Rig| {
        let session = rig.app.document().session();
        let mut hands = session.runtime().hands();
        hands.any(|own| own.target == PAN)
    };
    assert!(!overridden(&rig));
    let now = rig.now();
    let own = |command, at, value: f32| HandMove {
        command,
        at,
        value: value.into(),
    };
    let request = Request::Touch {
        gesture: "a".into(),
        grip: HandGrip::Held,
        commands: vec![turn(MixParam::Pan, 0.0), turn(MixParam::VolumeDb, -6.0)],
        moves: vec![own(1, now - 10, 0.5), own(1, now, 0.0), own(2, now, -6.0)],
        expected: Expected::NOTHING,
    };
    rig.app.execute(&request).expect("touch");
    assert!(overridden(&rig));
}

/// マスターでも同じ。一緒に送られてきただけで、動いていないつまみは、線のまま。
#[test]
fn a_hand_on_the_master_that_came_back_overrides_its_line_and_one_that_never_moved_does_not() {
    let touched = |moves: Vec<HandMove>| {
        let mut rig = Rig::armed(4.0);
        rig.run(Command::EnvelopeSet {
            track: Host::Master,
            scene: aoto_core::LineHome::Song,
            target: EnvelopeTarget::TrackMix {
                param: MixParam::VolumeDb,
            },
            points: vec!["0:-6:hold".parse().expect("point")],
        });
        rig.play(100);
        let volume_db = rig.project().master.volume_db;
        let request = Request::Touch {
            gesture: "a".into(),
            grip: HandGrip::Held,
            commands: vec![
                turn(MixParam::Pan, 0.25),
                Command::MasterSetVolume { volume_db },
            ],
            moves: moves
                .into_iter()
                .map(|own| HandMove {
                    at: rig.now() - own.at,
                    ..own
                })
                .collect(),
            expected: Expected::NOTHING,
        };
        rig.app.execute(&request).expect("touch");
        rig.by_hand().contains(&Host::Master)
    };
    let own = |command, before: u64, value: f32| HandMove {
        command,
        at: before,
        value: value.into(),
    };
    let there_and_back = vec![own(1, 0, 0.25), own(2, 10, -3.0), own(2, 0, 0.0)];
    assert!(touched(there_and_back));
    assert!(!touched(vec![own(1, 0, 0.25)]));
}

/// 触り続けた手の動きが、次の起動をまたいで 1 度に届く。前の起動の線を書いたときの値は、その段のもの: 次の起動の線だけを
/// 取り消すと、つまみは、そこへ戻る。
#[test]
fn undoing_the_line_of_the_next_launch_keeps_the_knob_where_the_first_left_it() {
    let mut rig = Rig::armed(4.0);
    rig.play(1_600);
    rig.run(launch(2));
    rig.play(200);
    rig.turn_now("a", 0.5);
    unattended(&mut rig, 400);
    let now = rig.now();
    let moves = [(now - 300, 0.25), (now - 100, -0.5)];
    rig.hand("a", HandGrip::Held, MixParam::Pan, &moves);
    rig.play(100);
    assert_eq!(rig.lines(), [(0, PAN)]);
    rig.turn_now("a", 0.75);
    rig.play(100);
    rig.release("a");
    assert_eq!(rig.lines(), [(0, PAN), (1, PAN)]);
    let knob = |rig: &Rig| rig.project().tracks[0].strip.pan;
    rig.run(Command::Undo);
    assert_eq!((rig.lines(), knob(&rig)), (vec![(0, PAN)], -0.5));
    rig.run(Command::Undo);
    assert_eq!((rig.lines(), knob(&rig)), (vec![], 0.0));
}

/// 同じクリップの鳴らし直しをまたいだ動きが、放したことと一緒に届く。前の起動のものも、次の起動のものも、同じ線に残る。
#[test]
fn a_trail_over_a_relaunch_of_the_same_clip_keeps_both_ends() {
    let mut rig = Rig::armed(4.0);
    rig.play(1_600);
    rig.run(launch(1));
    rig.play(200);
    rig.turn_now("a", 0.5); // 3.6 拍
    unattended(&mut rig, 400); // 次の起動の 0.4 拍
    let now = rig.now();
    let moves = [(now - 300, 0.25), (now - 100, -0.5)];
    rig.hand("a", HandGrip::Released { at: now }, MixParam::Pan, &moves);
    rig.play(LATE_MS + 100);
    let points = pan_points(&rig, 0);
    assert!(close(rig.at(PAN, 3.7), 0.5), "{points:?}");
    assert!(close(rig.at(PAN, 3.95), 0.25), "{points:?}");
    assert!(close(rig.at(PAN, 0.3), -0.5), "{points:?}");
}

/// 2 つのつまみに触っているあいだに、クリップの線があと 1 つになる。1 つは書け、もう 1 つは、理由を言って断る。
#[test]
fn a_clip_that_fills_up_under_the_hand_still_takes_what_fits() {
    let mut rig = Rig::new(4.0);
    rig.fill_envelopes(2);
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(launch(1));
    rig.play(100);
    let now = rig.now();
    let own = |command, value: f32| HandMove {
        command,
        at: now,
        value: value.into(),
    };
    let request = Request::Touch {
        gesture: "a".into(),
        grip: HandGrip::Held,
        commands: vec![turn(MixParam::Pan, 0.5), turn(MixParam::VolumeDb, -6.0)],
        moves: vec![own(1, 0.5), own(2, -6.0)],
        expected: Expected::NOTHING,
    };
    rig.app.execute(&request).expect("touch");
    assert_eq!(rig.refusals(), []);
    rig.run(Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: EnvelopeTarget::DeviceParam {
            device: 2.into(),
            param: aoto_core::ParamId::DriveDb,
        },
        points: vec!["0:3:hold".parse().expect("point")],
    });
    rig.play(100);
    rig.release("a");
    let full = (WriteRefusalReason::TooManyEnvelopes, Some(VOLUME));
    assert_eq!(rig.refusals(), [full]);
    assert!(rig.at(PAN, 0.5).is_some() && rig.at(VOLUME, 0.5).is_none());
}

/// ほかの編集が、触っているつまみを終わらせて線を書いても、復旧用の記録から戻るのは、いまの状態そのもの。
#[test]
fn a_line_written_by_another_edit_is_in_the_recovery_record() {
    let dir = aoto_cases::Folder::new("knob-writing");
    let mut rig = Rig::new(4.0);
    let session = rig.app.document().session().clone();
    rig.app = App::with_sound_and_recovery(session, rig.deck.clone(), Ok(&dir.join("recovery")));
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(launch(1));
    rig.play(100);
    rig.turn_now("a", 0.5);
    rig.play(50);
    rig.run(Command::TempoSet { bpm: 90.0 });
    assert!(close(rig.at(PAN, 0.25), 0.5));
    let mut files = std::fs::read_dir(dir.join("recovery"))
        .expect("dir")
        .flatten();
    let own = files.find(|own| own.path().extension().is_some_and(|own| own == "journal"));
    let kept = aoto_file::recovery::read(&own.expect("journal").path()).expect("read");
    assert_eq!(*kept.session.project(), rig.project());
}

/// 同じ手の、前の動きより前の動きは、場所が前の動きと同じところに丸められても、書かずに、そう言う。テンポを変えたすぐあとは、
/// 数え直した場所が戻らないように、数ミリ秒ぶんの時刻が、1 つの場所になる。
#[test]
fn a_move_from_before_the_last_one_is_told_even_where_two_moments_share_a_place() {
    let mut rig = Rig::armed(4.0);
    rig.run(Command::TempoSet { bpm: 140.0 });
    rig.play(10);
    rig.app.tend_writing();
    rig.deck.0.lock().expect("stage").stalled += 4;
    rig.app.tend_writing();
    rig.run(Command::TempoSet { bpm: 100.0 });
    rig.play(10);
    rig.app.tend_writing();
    let now = rig.now();
    let start = rig.sounded().expect("sounds").elapsed;
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(now - 5, 0.5)]);
    assert_eq!(rig.refusals(), []);
    // 0.5 が鳴っている。
    rig.play(300);
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(now - 6, -0.5)]);
    let told = rig.refusals();
    rig.play(100);
    rig.release("a");
    let written = rig.at(PAN, start + 0.25);
    let late = [(WriteRefusalReason::Late, Some(PAN))];
    assert_eq!((told.as_slice(), written), (late.as_slice(), Some(0.5)));
}

/// 止める前の時刻の動きは、同じ起動がまた鳴っていても、どこでもない: 終わった起動で触っていたものは、その続きを待たずに書く。
#[test]
fn a_move_from_before_the_stop_does_not_go_on_with_what_was_touched_after_it() {
    let mut rig = Rig::armed(2.0);
    rig.run(Command::LaunchSetQuantize {
        quantize: aoto_core::LaunchQuantize::None,
    });
    rig.play(100);
    rig.run(Command::TransportStop);
    let stopped = rig.now();
    rig.play(50);
    rig.run(Command::TransportStart);
    rig.play(100);
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(rig.now(), 0.5)]);
    rig.play(100);
    rig.run(launch(2));
    rig.play(100);
    assert_eq!(rig.lines(), []);
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(stopped - 20, -0.5)]);
    assert_eq!(rig.lines(), [(0, PAN)]);
    assert_eq!(rig.refusals(), [(WriteRefusalReason::Late, Some(PAN))]);
}

/// 起動のすぐあとに音が途切れても、途切れる前に鳴っていたところでの動きは、その起動のもの。
#[test]
fn a_move_before_the_sound_broke_off_belongs_to_the_launch_that_had_begun() {
    let mut rig = Rig::armed(4.0);
    rig.run(Command::LaunchSetQuantize {
        quantize: aoto_core::LaunchQuantize::None,
    });
    rig.run(launch(2));
    rig.play(10);
    rig.app.tend_writing();
    let moved = rig.now() - 2;
    rig.deck.0.lock().expect("stage").stalled += 167;
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(moved, 0.5)]);
    assert_eq!(rig.refusals(), []);
    rig.play(100);
    rig.release("a");
    assert_eq!(rig.lines(), [(1, PAN)]);
}

/// 音が途切れたあと、報告を読み直してからの動きは、次のブロックの鳴らすところのもの: 途切れる前に起動が替わっていても。
#[test]
fn a_move_after_the_break_was_noticed_belongs_to_what_sounds_next() {
    let mut rig = Rig::armed(4.0);
    rig.run(Command::TransportStop);
    rig.play(10);
    rig.app.tend_writing();
    rig.run(Command::TransportStart);
    rig.play(10);
    rig.app.tend_writing();
    rig.deck.0.lock().expect("stage").stalled += 60;
    rig.app.tend_writing();
    rig.deck.0.lock().expect("stage").stalled += 4;
    let start = rig.sounded().expect("sounds").elapsed;
    let moved = rig.now() - 1;
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(moved, 0.5)]);
    assert_eq!(rig.refusals(), []);
    rig.play(100);
    rig.release("a");
    assert!(close(rig.at(PAN, start + 0.1), 0.5));
}

/// 頭出しのすぐあとに音が途切れても、途切れる前の動きは、頭出しした先のもの。
#[test]
fn a_move_after_a_seek_and_before_the_sound_broke_off_is_where_the_seek_went() {
    let mut rig = Rig::armed(4.0);
    rig.run(Command::TransportSeek {
        position: aoto_core::SongPosition::Beats(1.0),
    });
    rig.play(10);
    rig.app.tend_writing();
    let moved = rig.now() - 2;
    rig.deck.0.lock().expect("stage").stalled += 159;
    rig.app.tend_writing();
    rig.play(10);
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(moved, 0.5)]);
    assert_eq!(rig.refusals(), []);
    rig.play(100);
    rig.release("a");
    assert!(close(rig.at(PAN, 1.1), 0.5));
    assert!(close(rig.at(PAN, 0.1), 0.0));
}

/// 止める・動かし直す・頭出しする依頼は、触っているものを、その前に書いて終わらせる。それより前に動いて、あとから届いたものは、書かずに、
/// そう言う。MIDI のつまみの、もう届いて待っていた動きは、その前に当てるので、書く。
#[test]
fn a_move_that_arrives_after_the_stop_that_ended_its_pass_is_told() {
    let seek = Command::TransportSeek {
        position: aoto_core::SongPosition::Beats(1.0),
    };
    for (deed, stops) in [
        (Command::TransportStop, true),
        (Command::TransportToggle, true),
        (Command::TransportStart, false),
        (seek, false),
    ] {
        for wait in [0, 10] {
            let mut rig = Rig::new(4.0);
            rig.run(Command::EnvelopeArm { armed: true });
            rig.run(launch(1));
            rig.play(300);
            rig.turn_now("a", 0.0);
            rig.play(100);
            rig.turn_now("a", 0.5);
            rig.play(50);
            let moved = rig.now();
            rig.play(10);
            rig.run(deed.clone());
            rig.play(wait);
            rig.hand("a", HandGrip::Held, MixParam::Pan, &[(moved, 0.9)]);
            let reason = if stops && wait > 0 {
                WriteRefusalReason::Stopped
            } else {
                WriteRefusalReason::Late
            };
            assert_eq!(rig.refusals(), [(reason, Some(PAN))], "{deed:?}");
            rig.play(1_000);
            // 止める前に届いていたところまで。
            assert!(rig
                .at(PAN, 0.89)
                .is_some_and(|own| (0.49..0.52).contains(&own)));
            assert!(close(rig.at(PAN, 0.96), 0.0));
        }
        for wait in [10, 40, 200] {
            let mut rig = Rig::new(4.0);
            rig.run(Command::MappingAdd {
                source: aoto_core::MapSource {
                    input: None,
                    channel: 1,
                    control: aoto_core::MapControl::Cc(20),
                },
                target: aoto_core::MapTarget::TrackMix {
                    track: 1.into(),
                    param: MixParam::Pan,
                },
            });
            rig.run(Command::EnvelopeArm { armed: true });
            rig.run(launch(1));
            rig.play(300);
            let mut midi = Midi::default();
            midi.send(&mut rig, 64, true);
            rig.play(100);
            midi.send(&mut rig, 96, true);
            rig.play(50);
            midi.send(&mut rig, 120, false);
            rig.play(wait);
            midi.end(&mut rig, deed.clone());
            assert_eq!(rig.refusals(), [], "{deed:?} {wait}");
            // 止めたあとの動きは、書かない。
            rig.play(20);
            midi.send(&mut rig, 10, true);
            rig.play(1_000);
            let highest = f64::from(120_u8) / 127.0 * 2.0 - 1.0;
            assert!(
                close(rig.at(PAN, 0.9 + 0.001), highest),
                "{deed:?} {wait}: {:?}",
                rig.at(PAN, 0.901)
            );
        }
    }
}

/// 途中でテンポの変わる曲で鳴るクリップ。だれも見ていないあいだに変化を越えても、動きは、その時刻に鳴っていた拍に書く。
#[test]
fn a_move_goes_to_the_beat_that_sounded_over_a_change_of_tempo() {
    let slower = aoto_core::TempoChange {
        at: aoto_core::Beats::from_f64(2.0).expect("beats"),
        bpm: aoto_core::Bpm::new(60.0).expect("a tempo"),
    };
    let steady = Rig::new(8.0);
    let song = steady.app.document().session().with_tempos(vec![slower]);
    let mut rig = Rig::of(song.expect("in order"));
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(launch(1));
    let start = rig.now();
    rig.play(800);
    unattended(&mut rig, 700);
    // 120 BPM で 2 拍 (1,000 ms)、そこから 60 BPM: 900 ms は 1.8 拍め、1,400 ms は 2.4 拍め。
    let moves = [(start + 900, 0.25), (start + 1_400, 0.75)];
    rig.hand("a", HandGrip::Held, MixParam::Pan, &moves);
    rig.release("a");
    rig.play(LATE_MS + 100);
    let told = pan_points(&rig, 0);
    for (beat, value) in [(1.8, 0.25), (2.4, 0.75)] {
        let there = told
            .iter()
            .any(|(at, own)| (at - beat).abs() < 0.001 && *own == ParamValue::Number(value));
        assert!(there, "{beat}: {told:?}");
    }
}
