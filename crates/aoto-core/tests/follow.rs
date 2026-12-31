//! フォローアクションの設定 ([`aoto_core::FollowAction`])、選び方の計算 ([`aoto_core::follow`])、
//! エンジンの報告についていく再生の状態 ([`aoto_core::Runtime`])。

#![cfg(test)]

use aoto_core::follow::{draw, follow, Followed};
use aoto_core::strategies::{any_command, any_value};
use aoto_core::{
    ActiveReport, Beats, ClipId, ClipOrigin, Command, CommandError, FollowAction, FollowDeed,
    FollowUnit, LaneReport, Launch, LaunchAction, LaunchMode, LaunchReport, Project, Runtime,
    Session, SlotPhase, TimeSignature, TrackId, TrackRole, MAX_FOLLOW_CHANCE, MAX_FOLLOW_COUNT,
    MIN_FOLLOW,
};
use proptest::prelude::*;

fn run(s: &mut Session, command: Command) {
    s.dispatch(&command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn set(scene: usize, a: FollowDeed<aoto_core::ClipRef>) -> Command {
    Command::ClipSetFollow {
        track: 1.into(),
        scene: scene.into(),
        count: 1,
        unit: FollowUnit::Loops,
        a,
        chance_a: 100,
        b: FollowDeed::Nothing,
        chance_b: 0,
    }
}

fn to(scene: usize) -> FollowDeed<aoto_core::ClipRef> {
    FollowDeed::Clip { clip: scene.into() }
}

fn launch(scene: usize) -> Command {
    Command::ClipLaunch {
        track: 1.into(),
        scene: scene.into(),
    }
}

fn clear(scene: usize) -> Command {
    Command::ClipClear {
        track: 1.into(),
        scene: scene.into(),
    }
}

fn beats(value: f64) -> Beats {
    Beats::from_f64(value).expect("beats")
}

/// トラック 1 本に、クリップ 3 つ (シーン 1〜3)。
fn three() -> Session {
    let mut s = Session::default();
    run(
        &mut s,
        Command::TrackAdd {
            name: "T".to_owned(),
        },
    );
    for scene in 1..=3usize {
        run(
            &mut s,
            Command::SceneAdd {
                name: format!("S{scene}"),
            },
        );
        run(
            &mut s,
            Command::ClipSet {
                track: 1.into(),
                scene: scene.into(),
                name: format!("C{scene}"),
            },
        );
    }
    s
}

fn track(s: &Session) -> TrackId {
    s.project().tracks[0].id
}

fn clip(s: &Session, scene: usize) -> ClipId {
    s.project().tracks[0].clips[scene - 1]
        .as_ref()
        .expect("clip")
        .id
}

fn action(s: &Session, scene: usize) -> Option<FollowAction> {
    let slot = &s.project().tracks[0].clips[scene - 1];
    slot.as_ref().expect("clip").launch.follow
}

/// 世代 `launch` の起動が、`moved` へ移って鳴っているという報告。
fn moved_to(s: &Session, applied: u64, launch: u64, moved: Option<ClipId>) -> LaunchReport {
    LaunchReport {
        row: aoto_core::RowReport::default(),
        applied,
        lanes: vec![LaneReport {
            song: None,
            track: track(s),
            active: Some(ActiveReport {
                launch,
                origin: ClipOrigin::at(beats(4.0)),
                counted: beats(4.0),
                moved,
            }),
            queued: None,
        }],
    }
}

fn shown(s: &Session, report: &LaunchReport) -> Vec<(ClipId, SlotPhase)> {
    let slots = s.runtime().slots(s.project(), report, beats(5.0));
    slots.iter().map(|slot| (slot.clip, slot.phase)).collect()
}

#[test]
fn an_action_is_an_edit_stored_by_clip_id_and_comes_back_with_undo_and_redo() {
    let mut s = three();
    let depth = s.undo_depth();
    run(&mut s, set(1, to(3)));
    let stored = action(&s, 1).expect("an action");
    assert_eq!(stored.a, FollowDeed::Clip { clip: clip(&s, 3) });
    assert_eq!(s.undo_depth(), depth + 1);
    let with = s.project().clone();
    run(&mut s, Command::Undo);
    assert_eq!(action(&s, 1), None);
    run(&mut s, Command::Redo);
    assert_eq!(s.project(), &with);
    run(
        &mut s,
        Command::ClipClearFollow {
            track: 1.into(),
            scene: 1.into(),
        },
    );
    assert_eq!(action(&s, 1), None);
}

#[test]
fn values_that_could_not_happen_are_refused_and_change_nothing() {
    let mut s = three();
    run(&mut s, clear(2));
    let before = s.clone();
    let with = |edit: fn(&mut u16, &mut u8, &mut u8)| {
        let (mut count, mut chance_a, mut chance_b) = (1, 100, 0);
        edit(&mut count, &mut chance_a, &mut chance_b);
        Command::ClipSetFollow {
            track: 1.into(),
            scene: 1.into(),
            count,
            unit: FollowUnit::Loops,
            a: FollowDeed::Next,
            chance_a,
            b: FollowDeed::Nothing,
            chance_b,
        }
    };
    for command in [
        with(|count, _, _| *count = 0),
        with(|count, _, _| *count = MAX_FOLLOW_COUNT + 1),
        with(|_, a, _| *a = 0),
        with(|_, a, _| *a = MAX_FOLLOW_CHANCE + 1),
        with(|_, _, b| *b = MAX_FOLLOW_CHANCE + 1),
        // 空のスロットと、ないクリップ。
        set(1, to(2)),
        set(1, to(9)),
        set(2, FollowDeed::Next),
    ] {
        assert!(s.dispatch(&command).is_err(), "{command:?}");
        assert_eq!(s, before, "{command:?}");
    }
    run(&mut s, with(|count, _, _| *count = MAX_FOLLOW_COUNT));
}

/// 名指ししたクリップを消すか置き換えると、同じ編集の中で「何もしない」になる。Undo 1 回で、どちらも戻る。
/// リターンとグループはクリップを持たないので、フォローアクションも付けられない。名指しの先にもならない。
#[test]
fn a_bus_has_no_clip_to_carry_an_action() {
    let mut s = three();
    let name = || "bus".to_owned();
    run(&mut s, Command::ReturnAdd { name: name() });
    run(&mut s, Command::GroupAdd { name: name() });
    let buses: Vec<(usize, TrackRole)> = s
        .project()
        .tracks
        .iter()
        .zip(1usize..)
        .filter(|(track, _)| !track.role.has_clips())
        .map(|(track, number)| (number, track.role))
        .collect();
    assert_eq!(buses.len(), 2);
    let before = s.clone();
    for (bus, role) in buses {
        let mut follow = set(1, FollowDeed::Next);
        if let Command::ClipSetFollow { track, .. } = &mut follow {
            *track = bus.into();
        }
        let clear = Command::ClipClearFollow {
            track: bus.into(),
            scene: 1.into(),
        };
        for command in [follow, clear] {
            let track = bus.into();
            let refused = Err(CommandError::NoClips { track, role });
            assert_eq!(s.dispatch(&command), refused);
            assert_eq!(s, before);
        }
    }
}

#[test]
fn removing_a_target_turns_the_action_into_nothing_in_the_same_step() {
    let replace = Command::ClipSet {
        track: 1.into(),
        scene: 3.into(),
        name: "new".to_owned(),
    };
    for edit in [clear(3), replace] {
        let mut s = three();
        run(&mut s, set(1, to(3)));
        run(&mut s, set(2, to(1)));
        run(&mut s, set(3, to(3)));
        let before = s.project().clone();
        run(&mut s, edit);
        assert_eq!(action(&s, 1).expect("kept").a, FollowDeed::Nothing);
        assert_eq!(
            action(&s, 2).expect("kept").a,
            FollowDeed::Clip { clip: clip(&s, 1) }
        );
        s.project().validate().expect("valid");
        run(&mut s, Command::Undo);
        assert_eq!(s.project(), &before);
        run(&mut s, Command::Redo);
        run(&mut s, Command::Undo);
        assert_eq!(s.project(), &before);
    }
}

#[test]
fn a_project_that_names_a_clip_elsewhere_is_not_valid() {
    let mut s = three();
    run(&mut s, set(1, to(3)));
    let json = serde_json::to_string(s.project()).expect("json");
    let own = format!("\"clip\":{}", clip(&s, 3).get());
    assert!(json.contains(&own));
    for (from, to) in [
        (own.as_str(), "\"clip\":999"),
        ("\"count\":1,", "\"count\":0,"),
        ("\"chance_a\":100", "\"chance_a\":0"),
    ] {
        let broken: Project = serde_json::from_str(&json.replace(from, to)).expect("read");
        assert!(broken.validate().is_err(), "{from} → {to}");
    }
}

/// 間隔は、クリップの長さがいくつでも下限以上で、ループの倍数。
#[test]
fn a_short_loop_waits_for_enough_rounds_to_reach_the_minimum() {
    let four = TimeSignature::new(4, 4).expect("signature");
    let every = |count, unit, length: Beats| {
        let action = FollowAction {
            count,
            unit,
            a: FollowDeed::Next,
            chance_a: 1,
            b: FollowDeed::Nothing,
            chance_b: 0,
        };
        action.every(length, four)
    };
    assert_eq!(every(3, FollowUnit::Loops, beats(1.5)), beats(4.5));
    assert_eq!(every(2, FollowUnit::Beats, beats(1.5)), beats(2.0));
    assert_eq!(every(2, FollowUnit::Bars, beats(1.5)), beats(8.0));
    assert_eq!(every(1, FollowUnit::Loops, beats(0.25)), MIN_FOLLOW);
    assert_eq!(
        every(1, FollowUnit::Loops, beats(0.1)),
        beats(0.1).ticks_times(3)
    );
    assert_eq!(
        every(4, FollowUnit::Loops, beats(0.1)),
        beats(0.1).ticks_times(4)
    );
    assert_eq!(every(1, FollowUnit::Loops, Beats::ZERO), MIN_FOLLOW);
}

trait Times {
    fn ticks_times(self, by: u64) -> Self;
}

impl Times for Beats {
    fn ticks_times(self, by: u64) -> Self {
        Self::from_ticks(self.ticks() * by)
    }
}

#[test]
fn moves_stay_inside_the_group_and_wrap_around_it() {
    let group = 2..5;
    let from = |own, deed: FollowDeed<ClipId>| follow(deed, own, &group, u64::MAX, |_| None);
    let start = Followed::Start;
    for (deed, expected) in [
        (FollowDeed::Nothing, [Followed::Stay; 3]),
        (FollowDeed::Stop, [Followed::Stop; 3]),
        (FollowDeed::Again, [start(2), start(3), start(4)]),
        (FollowDeed::Next, [start(3), start(4), start(2)]),
        (FollowDeed::Previous, [start(4), start(2), start(3)]),
        (FollowDeed::First, [start(2); 3]),
        (FollowDeed::Last, [start(4); 3]),
        (FollowDeed::Any, [start(4); 3]),
        (FollowDeed::Other, [start(4), start(4), start(3)]),
    ] {
        assert_eq!([2, 3, 4].map(|own| from(own, deed)), expected, "{deed:?}");
    }
    // 自分しかいない組。
    let alone = |deed: FollowDeed<ClipId>| follow(deed, 7, &(7..8), 12_345, |_| None);
    for deed in [FollowDeed::Next, FollowDeed::Previous, FollowDeed::Any] {
        assert_eq!(alone(deed), start(7));
    }
    assert_eq!(alone(FollowDeed::Other), Followed::Stay);
}

#[test]
fn the_choices_are_spread_as_the_chances_say() {
    let s = three();
    let (mut a, mut any, mut other) = (0u32, [0u32; 3], [0u32; 3]);
    let action = FollowAction {
        count: 1,
        unit: FollowUnit::Loops,
        a: FollowDeed::Next,
        chance_a: 25,
        b: FollowDeed::Stop,
        chance_b: 75,
    };
    for step in 0..30_000 {
        let draw = draw(7, track(&s), 1, step);
        a += u32::from(action.choose(draw) == FollowDeed::Next);
        for (deed, counts) in [(FollowDeed::Any, &mut any), (FollowDeed::Other, &mut other)] {
            match follow(deed, 1, &(0..3), draw, |_: ClipId| None) {
                Followed::Start(index) => counts[index] += 1,
                followed => panic!("{followed:?}"),
            }
        }
    }
    assert!((7_000..8_000).contains(&a), "{a}");
    assert!(any.iter().all(|n| (9_500..10_500).contains(n)), "{any:?}");
    assert_eq!(other[1], 0);
    assert!((14_500..15_500).contains(&other[0]), "{other:?}");
}

/// 選ぶ数は、種・トラック・起動・何度めか、のどれが違っても変わる。値そのものも固定する: 変えると、同じ種の演奏が別のものになる。
/// 重み 0 の側は、どんな数でも選ばれない。半々なら、数の上半分と下半分で、ちょうど分かれる。
#[test]
fn a_chance_of_zero_is_never_taken() {
    let action = |chance_a, chance_b| FollowAction {
        count: 1,
        unit: FollowUnit::Loops,
        a: FollowDeed::Next,
        chance_a,
        b: FollowDeed::Stop,
        chance_b,
    };
    let half = 1u64 << 63;
    for number in [0, 1, half - 1, half, u64::MAX] {
        assert_eq!(action(0, 100).choose(number), FollowDeed::Stop);
        assert_eq!(action(0, 1).choose(number), FollowDeed::Stop);
        assert_eq!(action(100, 0).choose(number), FollowDeed::Next);
        let even = if number < half {
            FollowDeed::Next
        } else {
            FollowDeed::Stop
        };
        assert_eq!(action(1, 1).choose(number), even);
    }
}

#[test]
fn a_draw_depends_on_everything_it_names() {
    let one = TrackId::from_number(1);
    let base = draw(0, one, 1, 0);
    assert_eq!(base, draw(0, one, 1, 0));
    for other in [
        draw(1, one, 1, 0),
        draw(0, TrackId::from_number(2), 1, 0),
        draw(0, one, 2, 0),
        draw(0, one, 1, 1),
        draw(0, one, 0, 1),
    ] {
        assert_ne!(base, other);
    }
    assert_eq!(base, PINNED_DRAW);
}

const PINNED_DRAW: u64 = 18_061_167_518_983_823_241;

#[test]
fn the_words_of_the_cli_read_back_as_the_same_deed() {
    for text in [
        "nothing", "again", "stop", "next", "previous", "first", "last", "any", "other", "3",
        "id:9", "clip:17",
    ] {
        let deed: FollowDeed<aoto_core::ClipRef> = text.parse().expect(text);
        assert_eq!(deed.to_string(), text);
    }
    let error = "nex".parse::<FollowDeed<aoto_core::ClipRef>>();
    let error = error.expect_err("unknown").to_string();
    assert!(
        error.contains("previous") && error.contains("\"nex\""),
        "{error}"
    );
}

/// 移った先は、報告で分かったところから、鳴っているクリップとして扱う: toggle はそれを止め、元のクリップは始まる。
#[test]
fn the_state_follows_the_report_and_a_toggle_acts_on_what_sounds() {
    let mut s = three();
    run(&mut s, set(1, FollowDeed::Next));
    for scene in 1..=2usize {
        run(
            &mut s,
            Command::ClipSetLaunchMode {
                track: 1.into(),
                scene: scene.into(),
                mode: LaunchMode::Toggle,
            },
        );
    }
    run(&mut s, launch(1));
    let (one, two) = (clip(&s, 1), clip(&s, 2));
    let report = moved_to(&s, 1, 1, Some(two));
    assert_eq!(shown(&s, &report), [(two, SlotPhase::Playing)]);
    s.settle_launches(&report, false);
    assert_eq!(s.runtime().clip_of(track(&s)), Some(two));
    assert_eq!(s.runtime().launch_of(track(&s)), Some(1));

    let mut off = s.clone();
    run(&mut off, launch(2));
    let last = off.runtime().requests().last().expect("a request").action;
    assert_eq!(last, LaunchAction::Withdraw { launch: 1 });
    assert_eq!(shown(&off, &report), [(two, SlotPhase::Stopping)]);
    let mut on = s.clone();
    run(&mut on, launch(1));
    let last = on.runtime().requests().last().expect("a request").action;
    assert_eq!(last, LaunchAction::Start { clip: one });
}

/// フォローアクションが止めたトラックは、止まったものとして扱う: toggle のクリップは、もう一度押すと始まる。
#[test]
fn a_track_that_its_action_stopped_counts_as_stopped() {
    let mut s = three();
    run(&mut s, set(1, FollowDeed::Stop));
    run(
        &mut s,
        Command::ClipSetLaunchMode {
            track: 1.into(),
            scene: 1.into(),
            mode: LaunchMode::Toggle,
        },
    );
    run(&mut s, launch(1));
    let still = LaunchReport::default();
    s.settle_launches(&still, false);
    assert_eq!(s.runtime().clip_of(track(&s)), Some(clip(&s, 1)));
    let ended = LaunchReport {
        row: aoto_core::RowReport::default(),
        applied: 1,
        lanes: Vec::new(),
    };
    assert_eq!(shown(&s, &ended), []);
    s.settle_launches(&ended, false);
    assert_eq!(s.runtime().playing(), []);
    run(&mut s, launch(1));
    let last = s.runtime().requests().last().expect("a request").action;
    assert_eq!(last, LaunchAction::Start { clip: clip(&s, 1) });
}

/// 起動したクリップを消しても、移った先は鳴り続ける。移った先を消せば終わりで、戻しても鳴り出さない。
#[test]
fn removing_clips_ends_only_what_sounds_and_undo_does_not_restart_it() {
    let mut s = three();
    run(&mut s, set(1, FollowDeed::Next));
    run(&mut s, launch(1));
    let two = clip(&s, 2);
    let report = moved_to(&s, 1, 1, Some(two));
    s.settle_launches(&report, false);

    let mut root = s.clone();
    run(&mut root, clear(1));
    assert_eq!(root.runtime().clip_of(track(&s)), Some(two));
    assert_eq!(shown(&root, &report), [(two, SlotPhase::Playing)]);
    root.settle_launches(&report, false);
    assert_eq!(root.runtime().clip_of(track(&s)), Some(two));

    let mut moved = s.clone();
    run(&mut moved, clear(2));
    assert_eq!(moved.runtime().playing(), []);
    run(&mut moved, Command::Undo);
    assert_eq!(moved.runtime().playing(), []);
    assert_eq!(shown(&moved, &report), []);
    assert_eq!(moved.runtime().returned_at(two), moved.runtime().launches());
    // 消す前の報告を、何度読んでも、戻った同じ ID は生き返らない。読むだけなら、セッションも変わらない。
    let before = moved.clone();
    for _ in 0..3 {
        assert_eq!(moved.runtime_as_of(&report).playing(), []);
        assert_eq!(moved, before);
        moved.settle_launches(&report, false);
        assert_eq!(moved.runtime().playing(), []);
        assert_eq!(moved.runtime_as_of(&report), *moved.runtime());
    }
    // エンジンが受け取ったら、忘れる。
    let taken = moved_to(&s, moved.runtime().launches(), 1, Some(clip(&s, 3)));
    moved.settle_launches(&taken, false);
    assert_eq!(moved.runtime().returned_at(two), 0);
    assert_eq!(moved.runtime().clip_of(track(&s)), Some(clip(&s, 3)));
}

/// 起動したクリップが消えていても、移った先が止まったら、止まったものとして扱う: toggle は、取り下げではなく、起動になる。
#[test]
fn a_moved_clip_whose_source_is_gone_is_forgotten_when_it_stops() {
    let mut s = three();
    run(&mut s, set(1, FollowDeed::Next));
    run(
        &mut s,
        Command::ClipSetLaunchMode {
            track: 1.into(),
            scene: 2.into(),
            mode: LaunchMode::Toggle,
        },
    );
    run(&mut s, launch(1));
    let two = clip(&s, 2);
    let report = moved_to(&s, 1, 1, Some(two));
    s.settle_launches(&report, false);
    run(&mut s, clear(1));
    s.settle_launches(&report, false);
    assert_eq!(s.runtime().clip_of(track(&s)), Some(two));

    let ended = LaunchReport {
        row: aoto_core::RowReport::default(),
        applied: s.runtime().launches(),
        lanes: Vec::new(),
    };
    assert_eq!(s.runtime_as_of(&ended).playing(), []);
    s.settle_launches(&ended, false);
    assert_eq!(s.runtime().playing(), []);
    run(&mut s, launch(2));
    let last = s.runtime().requests().last().expect("a request").action;
    assert_eq!(last, LaunchAction::Start { clip: two });
}

/// 制御側が移ったことを知らないうちに、移った先が消えて戻った: 消す前の報告は、起動したクリップも鳴っていることにしない。
#[test]
fn a_late_report_of_a_removed_clip_ends_the_launch() {
    let mut s = three();
    run(&mut s, set(1, FollowDeed::Next));
    run(&mut s, launch(1));
    let late = moved_to(&s, 1, 1, Some(clip(&s, 2)));
    run(&mut s, clear(2));
    assert_eq!(s.runtime_as_of(&late).playing(), []);
    run(&mut s, Command::Undo);
    assert_eq!(s.runtime_as_of(&late).playing(), []);
    assert_eq!(shown(&s, &late), []);
    s.settle_launches(&late, false);
    assert_eq!(s.runtime().playing(), []);
    // エンジンは、計画を受け取る前に、もう次へ移っていた: それは続く。
    let third = clip(&s, 3);
    let on = moved_to(&s, 1, 1, Some(third));
    s.settle_launches(&on, false);
    assert_eq!(s.runtime().clip_of(track(&s)), Some(third));
}

/// 覚えておくのは、いまあるクリップが戻った世代だけ。何度消しても、いなくなった ID は残らない。
#[test]
fn only_clips_that_are_here_remember_when_they_came_back() {
    let mut s = three();
    run(&mut s, set(1, FollowDeed::Next));
    run(&mut s, launch(1));
    let report = moved_to(&s, 1, 1, Some(clip(&s, 2)));
    let mut gone = Vec::new();
    for _ in 0..50 {
        s.settle_launches(&report, false);
        gone.push(clip(&s, 3));
        let name = "new".to_owned();
        let (track, scene) = (1.into(), 3.into());
        run(&mut s, Command::ClipSet { track, scene, name });
    }
    assert!(gone.iter().all(|clip| s.runtime().returned_at(*clip) == 0));
    assert_eq!(s.runtime().clip_of(track(&s)), Some(clip(&s, 2)));
    // 消えて戻ったものは、流れがなくても覚えている (開き直したときに、鳴り出さないように)。
    let two = clip(&s, 2);
    run(&mut s, clear(2));
    assert_eq!(s.runtime().returned_at(two), 0);
    run(&mut s, Command::Undo);
    s.settle_launches(&report, true);
    assert_eq!(s.runtime().returned_at(two), s.runtime().launches());
}

/// 起動のあとで足したフォローアクションでも、消したあとでも、移りうる印は残る。
#[test]
fn a_launch_that_could_ever_move_stays_marked() {
    let mut s = three();
    run(&mut s, launch(1));
    let marked = |s: &Session| s.runtime().requests()[0].follows;
    assert!(!marked(&s));
    run(&mut s, set(2, FollowDeed::Next));
    assert!(marked(&s));
    run(&mut s, Command::Undo);
    assert!(marked(&s));
    let built = |project: &Project| {
        let first = Launch::Clip {
            track: 1.into(),
            scene: 1.into(),
        };
        Runtime::launching(project, &[first]).expect("launch")
    };
    assert!(!built(s.project()).requests()[0].follows);
    run(&mut s, Command::Redo);
    assert!(built(s.project()).requests()[0].follows);
}

/// 種は再生の状態: プロジェクトも履歴も変えず、新しい文書では、はじめの値に戻る。
#[test]
fn the_seed_belongs_to_playback() {
    let mut s = three();
    let (project, revision) = (s.project().clone(), s.revision());
    run(&mut s, Command::FollowSetSeed { seed: 9 });
    assert_eq!(s.runtime().follow_seed(), 9);
    assert_eq!((s.project(), s.revision()), (&project, revision));
    let json = serde_json::to_string(&s).expect("json");
    let back: Session = serde_json::from_str(&json).expect("session");
    assert_eq!(back.runtime().follow_seed(), aoto_core::DEFAULT_FOLLOW_SEED);
    let gesture = s.dispatch_with(&Command::FollowSetSeed { seed: 1 }, None, Some("g"));
    assert_eq!(gesture, Err(CommandError::GestureNeedsEdit));
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 間隔は、どんなクリップの長さ・拍子でも下限以上で、単位の倍数。
    #[test]
    fn the_interval_never_drops_below_the_minimum(
        count in 1u16..=MAX_FOLLOW_COUNT,
        unit in any_value::<FollowUnit>(),
        length in 1u64..200_000_000,
        (numerator, denominator) in (1u8..=64, prop::sample::select(&[1u8, 2, 4, 8, 16, 32, 64][..])),
    ) {
        let signature = TimeSignature::new(numerator, denominator).expect("signature");
        let action = FollowAction {
            count, unit, a: FollowDeed::Next, chance_a: 1, b: FollowDeed::Nothing, chance_b: 0,
        };
        let every = action.every(Beats::from_ticks(length), signature);
        prop_assert!(every >= MIN_FOLLOW);
        if unit == FollowUnit::Loops {
            prop_assert_eq!(every.ticks() % length, 0);
            prop_assert!(every.ticks() >= length * u64::from(count));
        }
    }

    /// どんなコマンドの列のあとでも、名指しされたクリップは同じトラックにあり、プロジェクトは通る。
    /// 端まで Undo して Redo しても、同じ状態に戻る。
    #[test]
    fn a_named_clip_is_always_on_the_track(commands in prop::collection::vec(any_command(), 0..60)) {
        let mut s = three();
        run(&mut s, set(1, to(3)));
        run(&mut s, set(2, to(3)));
        for command in &commands {
            let _ = s.dispatch(command);
            prop_assert_eq!(s.project().validate(), Ok(()), "{:?}", command);
        }
        let last = s.project().clone();
        let steps = s.undo_depth();
        for _ in 0..steps {
            run(&mut s, Command::Undo);
            prop_assert_eq!(s.project().validate(), Ok(()));
        }
        for _ in 0..steps {
            run(&mut s, Command::Redo);
        }
        prop_assert_eq!(s.project(), &last);
    }
}
