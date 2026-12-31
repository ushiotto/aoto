//! リターン・グループ・センド: 何が通り、何を断り、消したときに何が残り、ソロとミュートで何が聞こえるか。

#![cfg(test)]

use aoto_core::strategies::{edit, routing};
use aoto_core::{
    ChainError, Command, CommandError, DeviceKind, DeviceSettings, Host, LaunchAction,
    LaunchReport, MixParam, Project, RefusedAdd, RefusedTargets, RoutingError, Session, TrackId,
    TrackRole, MAX_EFFECTS_PER_TRACK, MAX_GROUP_DEPTH, MAX_KEYED_DEVICES, MAX_RETURNS, MAX_TRACKS,
};
use proptest::prelude::*;

fn name() -> String {
    "x".to_owned()
}

fn output(track: usize, group: impl Into<Option<usize>>) -> Command {
    Command::TrackSetOutput {
        track: track.into(),
        group: group.into().map(Into::into),
    }
}

fn send(track: usize, to: usize, level_db: f32) -> Command {
    Command::SendSet {
        track: track.into(),
        to: to.into(),
        level_db,
    }
}

fn pre(track: usize, to: usize, pre: bool) -> Command {
    Command::SendSetPre {
        track: track.into(),
        to: to.into(),
        pre,
    }
}

fn solo(track: usize) -> Command {
    Command::TrackSetSolo {
        track: track.into(),
        soloed: true,
    }
}

fn mute(track: usize) -> Command {
    Command::TrackSetMute {
        track: track.into(),
        muted: true,
    }
}

/// トラック 1・2、グループ 3・4、リターン 5・6。
fn desk(commands: &[Command]) -> Session {
    let mut s = Session::default();
    for command in [
        Command::SceneAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::GroupAdd { name: name() },
        Command::GroupAdd { name: name() },
        Command::ReturnAdd { name: name() },
        Command::ReturnAdd { name: name() },
    ]
    .iter()
    .chain(commands)
    {
        s.dispatch(command).expect("setup");
    }
    s
}

fn id(s: &Session, track: usize) -> TrackId {
    s.project().tracks[track - 1].id
}

fn json(s: &Session) -> String {
    serde_json::to_string(s).expect("json")
}

/// 断られて、何も変わらない。
fn refused(s: &mut Session, command: &Command) -> CommandError {
    let before = json(s);
    let error = s.dispatch(command).expect_err("refused");
    assert_eq!(json(s), before, "{command:?}");
    error
}

/// 行き先が、すべてあって、種類が合っていて、輪がなく、深すぎない。`check_routing` とは別の書き方で確かめる:
/// 行き先のないものから 1 つずつ外していき、全部外せれば輪はない。
fn assert_routed(project: &Project) {
    let role = |id: TrackId| {
        let mut tracks = project.tracks.iter();
        tracks.find(|t| t.id == id).map(|t| t.role)
    };
    let mut left: Vec<_> = project.tracks.iter().collect();
    for track in &left {
        if let Some(group) = track.output {
            assert_eq!(role(group), Some(TrackRole::Group));
            assert_ne!(track.role, TrackRole::Return);
        }
        assert!(track.sends.iter().is_sorted_by(|a, b| a.to < b.to));
        for send in &track.sends {
            assert_eq!(role(send.to), Some(TrackRole::Return));
            MixParam::VolumeDb.check(send.level_db).expect("level");
        }
        for key in track.devices.iter().filter_map(|own| own.settings.key()) {
            assert!(role(key).is_some(), "鍵のトラックがありません");
        }
        if track.role != TrackRole::Track {
            assert!(!track.strip.armed);
            assert!(track.role.has_clips() || track.clips.is_empty());
            assert!(track.devices.len() <= MAX_EFFECTS_PER_TRACK);
        }
    }
    while !left.is_empty() {
        let before = left.len();
        let waiting = left.clone();
        left.retain(|track| {
            let mut to = track.output.iter().chain(track.sends.iter().map(|s| &s.to));
            to.any(|to| waiting.iter().any(|other| other.id == *to))
                || waiting.iter().any(|other| {
                    let mut devices = other.devices.iter();
                    devices.any(|own| own.settings.key() == Some(track.id))
                })
        });
        assert!(left.len() < before, "輪があります: {left:?}");
    }
    for track in &project.tracks {
        let mut depth = usize::from(track.role == TrackRole::Group);
        let mut group = track.output;
        while let Some(id) = group {
            depth += 1;
            let mut tracks = project.tracks.iter();
            group = tracks.find(|t| t.id == id).and_then(|t| t.output);
        }
        assert!(depth <= MAX_GROUP_DEPTH);
    }
    let returns = project.tracks.iter();
    assert!(returns.filter(|t| t.role == TrackRole::Return).count() <= MAX_RETURNS);
    project.validate().expect("valid");
}

proptest! {
    #![proptest_config(aoto_cases::usual(400))]

    /// どんな編集・バッチ・Undo・Redo の並びでも、輪も、宛先のないセンドも、いないグループもできない。
    /// 断ったものは何も変えず、保存して読み直した履歴も検査を通る。
    #[test]
    fn no_sequence_of_edits_makes_a_loop_or_a_dangling_target(
        steps in prop::collection::vec(
            prop_oneof![
                6 => prop::collection::vec(prop_oneof![5 => routing(), 1 => edit()], 1..5),
                2 => Just(vec![Command::Undo]),
                1 => Just(vec![Command::Redo]),
            ],
            0..60,
        )
    ) {
        let mut s = Session::demo();
        for step in &steps {
            let before = s.clone();
            let done = match step.as_slice() {
                [one] => s.dispatch(one),
                many => s.transact(many, None, None),
            };
            if done.is_err() {
                prop_assert_eq!(&s, &before);
            }
            assert_routed(s.project());
        }
        let back: Session = serde_json::from_str(&json(&s)).expect("json");
        back.validate_history().expect("history");
        while s.dispatch(&Command::Undo).is_ok() {
            assert_routed(s.project());
        }
    }
}

#[test]
fn returns_and_groups_have_a_strip_and_effects_but_no_clips_and_no_instrument() {
    let mut s = desk(&[]);
    for bus in [3, 5] {
        let role = s.project().tracks[bus - 1].role;
        for command in [
            Command::ClipSet {
                track: bus.into(),
                scene: 1.into(),
                name: name(),
            },
            Command::ClipLaunch {
                track: bus.into(),
                scene: 1.into(),
            },
            Command::TrackStop { track: bus.into() },
            Command::TrackStopNow { track: bus.into() },
            Command::TrackSetArm {
                track: bus.into(),
                armed: true,
            },
        ] {
            let error = refused(&mut s, &command);
            let track = bus.into();
            assert_eq!(error, CommandError::NoClips { track, role });
        }
        let insert = |position, kind| Command::DeviceInsert {
            track: bus.into(),
            position,
            kind,
            chain: None,
        };
        refused(&mut s, &insert(1, DeviceKind::Instrument));
        refused(&mut s, &insert(2, DeviceKind::Gain));
        for _ in 0..MAX_EFFECTS_PER_TRACK {
            s.dispatch(&insert(1, DeviceKind::Gain)).expect("effect");
        }
        let full = refused(&mut s, &insert(1, DeviceKind::Gain));
        assert_eq!(full, CommandError::Chain(ChainError::Full));
        // 先頭のエフェクトも、バイパスし、動かし、抜ける。
        for command in [
            Command::DeviceSetBypass {
                track: bus.into(),
                device: 1.into(),
                bypassed: true,
            },
            Command::DeviceMove {
                track: bus.into(),
                device: 1.into(),
                position: 2,
                chain: None,
            },
            Command::DeviceRemove {
                track: bus.into(),
                device: 1.into(),
            },
            Command::TrackSetMix {
                track: bus.into(),
                param: MixParam::VolumeDb,
                value: -6.0,
            },
        ] {
            s.dispatch(&command).expect("a strip and a chain");
        }
        assert!(s.project().tracks[bus - 1].devices[0].bypassed);
    }
    // シーンの起動は、クリップのないものを飛ばす。シーンを足しても、スロットはできない。
    s.dispatch(&Command::SceneAdd { name: name() })
        .expect("scene");
    s.dispatch(&Command::SceneLaunch { scene: 1.into() })
        .expect("launch");
    assert_eq!(s.runtime().requests_of(id(&s, 3)), []);
    assert_routed(s.project());
}

#[test]
fn outputs_go_to_groups_and_sends_to_returns_and_neither_can_loop() {
    let mut s = desk(&[
        output(1, 3),
        output(3, 4),
        send(1, 5, -6.0),
        send(5, 6, 0.0),
    ]);
    let ids: Vec<TrackId> = (1..=6).map(|track| id(&s, track)).collect();
    for (command, expected) in [
        (output(4, 3), RoutingError::Loop(ids[3])),
        (output(3, 3), RoutingError::Loop(ids[2])),
        (output(2, 1), RoutingError::NotAGroup(ids[0])),
        (output(2, 5), RoutingError::NotAGroup(ids[4])),
        (output(5, 3), RoutingError::ReturnIntoGroup),
        (send(1, 2, 0.0), RoutingError::NotAReturn(ids[1])),
        (send(1, 3, 0.0), RoutingError::NotAReturn(ids[2])),
        (send(5, 5, 0.0), RoutingError::Loop(ids[4])),
        (send(6, 5, 0.0), RoutingError::Loop(ids[5])),
        (
            pre(2, 5, true),
            RoutingError::NoSuchSend {
                from: ids[1],
                to: ids[4],
            },
        ),
        (
            Command::SendRemove {
                track: 2.into(),
                to: 5.into(),
            },
            RoutingError::NoSuchSend {
                from: ids[1],
                to: ids[4],
            },
        ),
    ] {
        assert_eq!(refused(&mut s, &command), CommandError::Routing(expected));
    }
    refused(&mut s, &send(1, 5, 6.1));
    refused(&mut s, &send(1, 5, f32::NAN));
    // 量を変えても、前からかあとからかは残る。もう一度足しても、宛先 1 つにつき 1 つ。
    for command in [pre(1, 5, true), send(1, 5, 3.0)] {
        s.dispatch(&command).expect("send");
    }
    let sends = &s.project().tracks[0].sends;
    assert_eq!(sends.len(), 1);
    assert!(sends[0].pre && sends[0].level_db == 3.0);
}

#[test]
fn the_limits_are_refused_at_exactly_one_more() {
    let mut s = Session::default();
    for _ in 0..MAX_RETURNS {
        s.dispatch(&Command::ReturnAdd { name: name() })
            .expect("return");
    }
    assert_eq!(
        refused(&mut s, &Command::ReturnAdd { name: name() }),
        CommandError::Routing(RoutingError::TooManyReturns)
    );
    let first = MAX_RETURNS + 1;
    for depth in 0..=MAX_GROUP_DEPTH {
        s.dispatch(&Command::GroupAdd { name: name() })
            .expect("group");
        if (1..MAX_GROUP_DEPTH).contains(&depth) {
            s.dispatch(&output(first + depth - 1, first + depth))
                .expect("nest");
        }
    }
    // 8 段の外側にも、内側にも、もう 1 段は足せない。
    let last = first + MAX_GROUP_DEPTH;
    let deep = CommandError::Routing(RoutingError::TooDeep);
    assert_eq!(refused(&mut s, &output(last - 1, last)), deep);
    assert_eq!(refused(&mut s, &output(last, first)), deep);
    while s.project().tracks.len() < MAX_TRACKS {
        s.dispatch(&Command::TrackAdd { name: name() })
            .expect("track");
    }
    s.dispatch(&output(MAX_TRACKS, first))
        .expect("a track is not a level");
    refused(&mut s, &Command::GroupAdd { name: name() });
    refused(&mut s, &Command::TrackAdd { name: name() });
}

/// 画面に見せる「足せない役割」が、足してみた結果とぴったり同じ。
fn assert_refused_adds_agree(s: &Session) -> Vec<TrackRole> {
    let adds = [
        (TrackRole::Track, Command::TrackAdd { name: name() }),
        (TrackRole::Audio, Command::AudioTrackAdd { name: name() }),
        (TrackRole::Return, Command::ReturnAdd { name: name() }),
        (TrackRole::Group, Command::GroupAdd { name: name() }),
    ];
    let tried = adds.into_iter().filter_map(|(role, add)| {
        let why = s.clone().dispatch(&add).err()?;
        let reason = why.to_string();
        Some(RefusedAdd { role, reason, why })
    });
    let listed = s.project().refused_adds();
    assert_eq!(listed, tried.collect::<Vec<_>>());
    listed.into_iter().map(|one| one.role).collect()
}

#[test]
fn the_refused_adds_are_the_ones_the_commands_refuse_with_the_same_words() {
    let mut s = Session::default();
    for _ in 1..MAX_RETURNS {
        s.dispatch(&Command::ReturnAdd { name: name() })
            .expect("return");
    }
    assert_eq!(assert_refused_adds_agree(&s), []);
    s.dispatch(&Command::ReturnAdd { name: name() })
        .expect("the last return");
    assert_eq!(assert_refused_adds_agree(&s), [TrackRole::Return]);
    while s.project().tracks.len() < MAX_TRACKS {
        s.dispatch(&Command::GroupAdd { name: name() })
            .expect("group");
    }
    assert_eq!(
        assert_refused_adds_agree(&s),
        [
            TrackRole::Track,
            TrackRole::Audio,
            TrackRole::Return,
            TrackRole::Group
        ]
    );
}

/// 画面に見せる「つなげない行き先」が、つないでみた結果とぴったり同じ: 載っているものは、その文のとおりに断られ、
/// 載っていないものは通る。
fn assert_refusals_agree(s: &Session) {
    let project = s.project();
    let listed = project.refused_routes();
    let of = |role| project.tracks.iter().filter(move |t| t.role == role);
    for track in &project.tracks {
        let mine = listed.iter().find(|routes| routes.track == track.id);
        let try_all = |targets: Vec<TrackId>, make: &dyn Fn(TrackId) -> Command| {
            let tried = targets.into_iter().filter_map(|to| {
                let error = s.clone().dispatch(&make(to)).err()?;
                Some((to, error.to_string()))
            });
            tried.collect::<Vec<_>>()
        };
        let flat = |refused: Option<&Vec<RefusedTargets>>| {
            let refused = refused.into_iter().flatten();
            let mut all: Vec<_> = refused
                .inspect(|one| assert_eq!(one.reason, one.why.to_string()))
                .flat_map(|one| one.to.iter().map(|to| (*to, one.reason.clone())))
                .collect();
            all.sort();
            all
        };
        let groups = of(TrackRole::Group).map(|t| t.id).collect();
        let outputs = try_all(groups, &|to| Command::TrackSetOutput {
            track: track.id.into(),
            group: Some(to.into()),
        });
        assert_eq!(flat(mine.map(|routes| &routes.outputs)), outputs);
        let returns = of(TrackRole::Return).map(|t| t.id).collect();
        let sends = try_all(returns, &|to| Command::SendSet {
            track: track.id.into(),
            to: to.into(),
            level_db: 0.0,
        });
        assert_eq!(flat(mine.map(|routes| &routes.sends)), sends);
        assert!(mine.is_none_or(|routes| !routes.outputs.is_empty() || !routes.sends.is_empty()));
    }
    let mut keys = project.refused_keys().into_iter();
    let tracks = project.tracks.iter();
    let hosts = tracks.map(|track| (Host::Track(track.id), &track.devices));
    for (host, devices) in hosts.chain([(Host::Master, &project.master.devices)]) {
        let devices = devices.iter();
        for device in devices.filter(|own| own.kind() == DeviceKind::Compressor) {
            let listed = keys.next().expect("every compressor");
            assert_eq!(listed.device, device.id);
            let mut flat: Vec<_> = listed
                .sources
                .iter()
                .inspect(|one| assert_eq!(one.reason, one.why.to_string()))
                .flat_map(|one| one.to.iter().map(|to| (*to, one.reason.clone())))
                .collect();
            flat.sort();
            let mut tried: Vec<_> = project
                .tracks
                .iter()
                .filter_map(|from| {
                    let error = s.clone().dispatch(&Command::DeviceSetKey {
                        track: host.into(),
                        device: device.id.into(),
                        source: Some(from.id.into()),
                    });
                    Some((from.id, error.err()?.to_string()))
                })
                .collect();
            tried.sort();
            assert_eq!(flat, tried);
        }
    }
    assert_eq!(keys.next(), None);
}

#[test]
fn the_refused_routes_are_the_ones_the_commands_refuse_with_the_same_words() {
    let s = desk(&[output(1, 3), output(3, 4), send(5, 6, -6.0)]);
    let routes = s.project().refused_routes();
    let [inner, outer, room, hall] = [3, 4, 5, 6].map(|track| id(&s, track));
    let of = |track: TrackId| {
        routes
            .iter()
            .find(|one| one.track == track)
            .expect("listed")
    };
    // トラックは、どこへでもつなげるので、載らない。
    assert_eq!(routes.len(), 4);
    let itself = CommandError::from(RoutingError::Loop(outer));
    assert_eq!(
        of(outer).outputs,
        [RefusedTargets {
            reason: itself.to_string(),
            why: itself,
            to: vec![inner, outer]
        }]
    );
    assert_eq!(of(inner).outputs[0].to, [inner]);
    assert_eq!(of(inner).sends, []);
    assert_eq!(
        of(room).outputs[0].reason,
        RoutingError::ReturnIntoGroup.to_string()
    );
    assert_eq!(of(room).sends[0].to, [room]);
    assert_eq!(of(hall).sends[0].to, [room, hall]);
    assert_refusals_agree(&s);

    // 上限の 8 段と、その外のグループ。
    let mut deep = Session::default();
    for own in 1..=MAX_GROUP_DEPTH + 1 {
        deep.dispatch(&Command::GroupAdd { name: name() })
            .expect("group");
        if (2..=MAX_GROUP_DEPTH).contains(&own) {
            deep.dispatch(&output(own - 1, own)).expect("nest");
        }
    }
    let last = deep.project().refused_routes().pop().expect("the last");
    let [too_deep, itself] = last.outputs.as_slice() else {
        panic!("{last:?}");
    };
    assert_eq!(too_deep.reason, RoutingError::TooDeep.to_string());
    // 9 段めになるのは、いちばん内側のグループに入れたときだけ。
    assert_eq!(too_deep.to, [id(&deep, 1)]);
    assert_eq!(itself.to, [id(&deep, MAX_GROUP_DEPTH + 1)]);
    assert_refusals_agree(&deep);

    // グループのないプロジェクトでも、リターンから自分へは送れない。
    let mut lone = Session::default();
    lone.dispatch(&Command::ReturnAdd { name: name() })
        .expect("return");
    let routes = lone.project().refused_routes();
    assert_eq!(routes[0].outputs, []);
    assert_eq!(routes[0].sends[0].to, [id(&lone, 1)]);
}

proptest! {
    #![proptest_config(aoto_cases::usual(32))]

    #[test]
    fn the_refused_routes_agree_with_the_commands_in_any_project(
        edits in prop::collection::vec(routing(), 1..40),
    ) {
        let mut s = desk(&[]);
        for edit in &edits {
            let _ = s.dispatch(edit);
        }
        assert_refusals_agree(&s);
    }
}

/// リターンを消すとそこへのセンドが、グループを消すと中身が消える。Undo で、順番も含めてすべて戻り、Redo で同じに消える。
#[test]
fn removing_a_return_or_a_group_takes_its_sends_or_members_and_undo_brings_all_back() {
    let mut s = desk(&[
        output(1, 3),
        output(3, 4),
        send(1, 5, -6.0),
        send(2, 5, -3.0),
        send(2, 6, -9.0),
        send(4, 5, 0.0),
        send(6, 5, 1.0),
    ]);
    let full = s.project().clone();
    let remove = |track: usize| Command::TrackRemove {
        track: track.into(),
    };
    s.dispatch(&remove(5)).expect("remove the return");
    let gone = full.tracks[4].id;
    assert_eq!(s.project().tracks.len(), 5);
    assert!(s.project().tracks.iter().all(|t| t.send_to(gone).is_none()));
    assert_eq!(
        s.project().tracks[1].sends.len(),
        1,
        "ほかのセンドは残ります"
    );
    let without = s.project().clone();
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project(), &full);
    s.dispatch(&Command::Redo).expect("redo");
    assert_eq!(s.project(), &without);
    s.dispatch(&Command::Undo).expect("undo");

    s.dispatch(&remove(4)).expect("remove the outer group");
    let left: Vec<TrackId> = s.project().tracks.iter().map(|t| t.id).collect();
    assert_eq!(left, [1, 4, 5].map(|index| full.tracks[index].id));
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project(), &full);
}

#[test]
fn a_gesture_on_one_send_is_one_step_and_other_sends_and_the_switch_are_not() {
    let mut s = desk(&[send(1, 5, 0.0), send(1, 6, 0.0)]);
    let start = s.undo_depth();
    for (command, depth) in [
        (send(1, 5, -1.0), 1),
        (send(1, 5, -2.0), 1),
        (send(1, 6, -2.0), 2),
        (pre(1, 6, true), 3),
        (send(1, 5, -3.0), 4),
    ] {
        s.dispatch_with(&command, None, Some("a")).expect("edit");
        assert_eq!(s.undo_depth() - start, depth, "{command:?}");
    }
}

/// どの道が開いているか: (トラックの番号, 出力, センドごと)。
type Open<'a> = (usize, bool, &'a [bool]);

#[test]
fn mute_and_solo_open_exactly_the_paths_in_the_table() {
    // 1 はグループ 3 の中。1 と 2 とグループ 3 が、リターン 5 へ送る。2 は 6 へも送る。
    let base = [
        output(1, 3),
        send(1, 5, 0.0),
        send(2, 5, 0.0),
        send(2, 6, 0.0),
        send(3, 5, 0.0),
    ];
    let cases: [(&[Command], [Open<'_>; 5]); 8] = [
        (
            &[],
            [
                (1, true, &[true]),
                (2, true, &[true, true]),
                (3, true, &[true]),
                (5, true, &[]),
                (6, true, &[]),
            ],
        ),
        // ミュート: 出力と、あとから送るセンドが閉じ、前から送るセンドは開いたまま。
        (
            &[pre(2, 6, true), mute(2)],
            [
                (1, true, &[true]),
                (2, false, &[false, true]),
                (3, true, &[true]),
                (5, true, &[]),
                (6, true, &[]),
            ],
        ),
        // グループのミュート: 中身のセンドは、グループを通らないので残る。
        (
            &[mute(3)],
            [
                (1, true, &[true]),
                (2, true, &[true, true]),
                (3, false, &[false]),
                (5, true, &[]),
                (6, true, &[]),
            ],
        ),
        // メンバーのソロ: 通っていくグループも開く。ほかのトラックは、前から送るセンドも黙る。
        (
            &[pre(2, 6, true), solo(1)],
            [
                (1, true, &[true]),
                (2, false, &[false, false]),
                (3, true, &[true]),
                (5, true, &[]),
                (6, true, &[]),
            ],
        ),
        // グループのソロ: 中身と、中身のセンド。
        (
            &[solo(3)],
            [
                (1, true, &[true]),
                (2, false, &[false, false]),
                (3, true, &[true]),
                (5, true, &[]),
                (6, true, &[]),
            ],
        ),
        // リターンのソロ: そこへ送る音だけ。グループへの道は、グループがそのリターンへ送るので開く。
        (
            &[solo(5)],
            [
                (1, true, &[true]),
                (2, false, &[true, false]),
                (3, false, &[true]),
                (5, true, &[]),
                (6, false, &[]),
            ],
        ),
        // トラックとリターンのソロ。
        (
            &[solo(2), solo(5)],
            [
                (1, true, &[true]),
                (2, true, &[true, true]),
                (3, false, &[true]),
                (5, true, &[]),
                (6, true, &[]),
            ],
        ),
        // ミュートしたソロも、ソロとして数える。
        (
            &[solo(1), mute(1)],
            [
                (1, false, &[false]),
                (2, false, &[false, false]),
                (3, true, &[true]),
                (5, true, &[]),
                (6, true, &[]),
            ],
        ),
    ];
    for (commands, expected) in cases {
        let s = desk(&[&base[..], commands].concat());
        let heard = s.project().heard();
        for (track, output, sends) in expected {
            let found = &heard[track - 1];
            assert_eq!(
                (found.output, found.sends.as_slice()),
                (output, sends),
                "トラック {track}: {commands:?}"
            );
        }
    }
}

/// リターンがリターンへ送る道も、ソロでたどる。
#[test]
fn soloing_a_return_keeps_the_returns_on_its_way() {
    let chain = [send(1, 5, 0.0), send(5, 6, 0.0)];
    let up = desk(&[&chain[..], &[solo(6)]].concat()).project().heard();
    assert_eq!((up[0].output, &up[0].sends[..]), (false, &[true][..]));
    assert_eq!((up[4].output, &up[4].sends[..]), (false, &[true][..]));
    let down = desk(&[&chain[..], &[solo(5)]].concat()).project().heard();
    assert!(down[4].output && down[4].sends[0] && down[5].output);
}

/// 消えたものは、1 度も起動していなくても、どの役割でも、新しい世代の [`LaunchAction::Cut`] として残る (エンジンが、
/// その音を捨てられるように)。もう 1 度消せば、また新しい世代。受け取るものがなければ、残さない。
#[test]
fn removing_a_strip_of_any_role_is_recorded_even_if_it_never_launched() {
    let mut s = desk(&[output(2, 3), send(1, 5, 0.0)]);
    let ids: Vec<TrackId> = (1..=6).map(|track| id(&s, track)).collect();
    assert_eq!(s.runtime().requests(), []);
    let cut = |s: &Session, id| match s.runtime().requests_of(id) {
        [only] => {
            assert_eq!(only.action, LaunchAction::Cut);
            Some(only.launch)
        }
        none => {
            assert_eq!(none, []);
            None
        }
    };
    // グループ 3 は、メンバーの 2 も連れていく。
    for (track, gone) in [(1, vec![0]), (3, vec![1, 2]), (5, vec![4])] {
        let before: Vec<_> = ids.iter().map(|id| cut(&s, *id)).collect();
        for round in 0..2 {
            let newest = ids.iter().filter_map(|id| cut(&s, *id)).max();
            s.dispatch(&Command::TrackRemove {
                track: track.into(),
            })
            .expect("remove");
            for (at, id) in ids.iter().enumerate() {
                if gone.contains(&at) {
                    assert!(cut(&s, *id) > newest, "{track}: {round}");
                } else {
                    assert_eq!(cut(&s, *id), before[at]);
                }
            }
            s.dispatch(&Command::Undo).expect("undo");
        }
    }
    s.dispatch(&Command::TrackRemove { track: 5.into() })
        .expect("remove");
    s.settle_launches(&LaunchReport::default(), true);
    assert_eq!(cut(&s, ids[4]), None);
}

/// リターンやグループを録音待ちにする変更は、履歴の中にあっても当たらない (検査を通っていないファイルの履歴でも)。
#[test]
fn a_history_cannot_arm_a_return_or_a_group() {
    for track in [3, 5] {
        for back in [false, true] {
            let made = desk(&[mute(track)]);
            let mut file = serde_json::to_value(&made).expect("json");
            let changes = &mut file["history"]["undo"];
            let entry = changes.as_array_mut().expect("undo").pop().expect("mute");
            let mut entry = entry;
            // 「ミュートした」を、「録音待ちにした」(戻すほうなら「やめた」) にする。
            entry["changes"][0]["switch"] = "armed".into();
            entry["changes"][0]["before"] = back.into();
            entry["changes"][0]["after"] = (!back).into();
            file["project"]["tracks"][track - 1]["strip"]["muted"] = false.into();
            let list = if back { "undo" } else { "redo" };
            file["history"][list]
                .as_array_mut()
                .expect("history")
                .push(entry);
            let mut s: Session = serde_json::from_value(file).expect("session");
            let error = s.validate_history().expect_err("validate").to_string();
            assert!(error.contains("armed"), "{error}");
            let step = if back { Command::Undo } else { Command::Redo };
            let error = refused(&mut s, &step).to_string();
            assert!(error.contains("armed"), "{error}");
        }
    }
}

fn compress(track: usize, position: usize) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind: DeviceKind::Compressor,
        chain: None,
    }
}

fn key(track: usize, device: usize, source: impl Into<Option<usize>>) -> Command {
    Command::DeviceSetKey {
        track: track.into(),
        device: device.into(),
        source: source.into().map(Into::into),
    }
}

fn key_of(s: &Session, track: usize, device: usize) -> Option<TrackId> {
    s.project().tracks[track - 1].devices[device - 1]
        .settings
        .key()
}

/// 鍵も、出力とセンドと同じグラフの道: どの 2 つの組み合わせでも、輪になるものは、どちらから先につないでも断る。
#[test]
fn a_key_closes_a_loop_with_every_other_kind_of_path_and_is_refused_by_the_same_rule() {
    let looped =
        |s: &Session, track: usize| CommandError::Routing(RoutingError::Loop(id(s, track)));
    // (先につなぐもの, 断られるもの, 断られるトラック)
    let cases = [
        (vec![], key(1, 2, 1), 1),
        (vec![key(1, 2, 2)], key(2, 2, 1), 2),
        (vec![output(1, 3)], key(1, 2, 3), 1),
        (vec![output(1, 3), output(3, 4)], key(1, 2, 4), 1),
        (vec![key(1, 2, 3)], output(1, 3), 1),
        (vec![key(1, 2, 4), output(3, 4)], output(1, 3), 1),
        (vec![send(1, 5, 0.0)], key(1, 2, 5), 1),
        (vec![key(1, 2, 5)], send(1, 5, 0.0), 1),
        // リターン 6 → リターン 5 → (鍵) トラック 1 → (センド) リターン 6。
        (vec![send(6, 5, 0.0), key(1, 2, 5)], send(1, 6, 0.0), 1),
        // トラック 1 → グループ 3 → (鍵) トラック 2 → (鍵) トラック 1。
        (vec![output(1, 3), key(2, 2, 3)], key(1, 2, 2), 1),
    ];
    for (first, last, track) in cases {
        let mut s = desk(&[compress(1, 2), compress(2, 2), compress(3, 1)]);
        for command in &first {
            s.dispatch(command).expect("the first half is no loop");
        }
        let error = refused(&mut s, &last);
        assert_eq!(error, looped(&s, track), "{first:?} のあとの {last:?}");
        assert_refusals_agree(&s);
    }
    // 輪でないもの: メンバーがグループの鍵、同じ鍵を 2 つに、鍵の鍵。
    let mut s = desk(&[compress(1, 2), compress(2, 2), compress(3, 1), output(1, 3)]);
    for command in [
        key(3, 1, 1),
        key(2, 2, 1),
        send(2, 5, 0.0),
        key(2, 2, 6),
        key(2, 2, 3),
    ] {
        s.dispatch(&command).expect("no loop");
    }
    assert_eq!(key_of(&s, 2, 2), Some(id(&s, 3)));
    s.dispatch(&key(2, 2, None)).expect("its own input");
    assert_eq!(key_of(&s, 2, 2), None);
    assert_routed(s.project());
}

/// 鍵を持てるのはコンプレッサーだけ。ないトラック、ないデバイスも断る。
#[test]
fn only_a_compressor_has_a_key() {
    let mut s = desk(&[compress(1, 2)]);
    s.dispatch(&Command::DeviceInsert {
        track: 1.into(),
        position: 3,
        kind: DeviceKind::Limiter,
        chain: None,
    })
    .expect("a limiter");
    for (device, kind) in [(1, DeviceKind::Instrument), (3, DeviceKind::Limiter)] {
        for source in [Some(2), None] {
            let error = refused(&mut s, &key(1, device, source));
            assert_eq!(error, RoutingError::NoKey(kind).into());
        }
    }
    assert_eq!(
        refused(&mut s, &key(1, 2, 9)),
        CommandError::NoSuchTrack(9.into())
    );
    assert!(matches!(
        refused(&mut s, &key(1, 9, 2)),
        CommandError::NoSuchDevice { .. }
    ));
}

/// 鍵のトラックを消すと、鍵は自分の入力に戻る。グループなら、その中身を指す鍵も (一緒に消えるものどうしの鍵も)。Undo で戻る。
#[test]
fn removing_the_key_track_gives_the_compressor_its_own_input_and_undo_brings_the_key_back() {
    let mut s = desk(&[
        compress(1, 2),
        compress(1, 3),
        compress(2, 2),
        compress(3, 1),
        compress(5, 1),
        output(1, 3),
        output(2, 3),
        // 一緒に消えるものどうし。
        key(1, 2, 2),
        key(1, 3, 6),
        key(3, 1, 1),
        key(5, 1, 2),
        key(2, 2, 6),
    ]);
    let full = s.project().clone();
    let remove = |track: usize| Command::TrackRemove {
        track: track.into(),
    };
    s.dispatch(&remove(6)).expect("remove a key");
    assert_eq!((key_of(&s, 1, 3), key_of(&s, 2, 2)), (None, None));
    assert_eq!(key_of(&s, 1, 2), Some(id(&s, 2)), "ほかの鍵は残ります");
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project(), &full);
    s.dispatch(&remove(3)).expect("remove the group");
    assert_eq!(s.project().tracks.len(), 3);
    assert_eq!(key_of(&s, 2, 1), None, "中身のトラックを指していた鍵");
    let without = s.project().clone();
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project(), &full);
    s.dispatch(&Command::Redo).expect("redo");
    assert_eq!(s.project(), &without);
    let back: Session = serde_json::from_str(&json(&s)).expect("json");
    assert_eq!(json(&back), json(&s));
    back.validate_history().expect("history");
}

/// ほかのトラックを鍵にするコンプレッサーは、プロジェクト全体で上限まで。鍵を替えるのは、いくつあっても通る。
#[test]
fn a_project_holds_a_limited_number_of_keyed_compressors() {
    let mut s = Session::default();
    for _ in 0..2 + MAX_KEYED_DEVICES / 8 {
        s.dispatch(&Command::TrackAdd { name: name() })
            .expect("track");
    }
    for n in 0..=MAX_KEYED_DEVICES {
        s.dispatch(&compress(2 + n / 8, 2)).expect("compressor");
        if n < MAX_KEYED_DEVICES {
            s.dispatch(&key(2 + n / 8, 2, 1)).expect("key");
        }
    }
    let last = 2 + MAX_KEYED_DEVICES / 8;
    let error = refused(&mut s, &key(last, 2, 1));
    assert_eq!(error, RoutingError::TooManyKeys.into());
    s.dispatch(&key(2, 2, last)).expect("another key");
    assert_refusals_agree(&s);
    s.project().validate().expect("valid");
    // コマンドでは作れない、上限を超えたファイル。
    let mut file = s.project().clone();
    let source = file.tracks[0].id;
    for device in &mut file.tracks[last - 1].devices {
        if let DeviceSettings::Compressor { key, .. } = &mut device.settings {
            *key = Some(source);
        }
    }
    let error = file.validate().expect_err("too many").to_string();
    assert!(error.contains("at most 128 compressors"), "{error}");
}

/// ファイルから来た、ないトラックの鍵と、鍵の輪は断る。
#[test]
fn a_file_with_a_dangling_or_looping_key_is_refused() {
    let s = desk(&[compress(1, 2), compress(2, 2), key(1, 2, 2)]);
    for (from, problem) in [(1, "would feed itself"), (999, "does not exist")] {
        let mut file = serde_json::to_value(s.project()).expect("json");
        let from = if from == 999 { 999 } else { id(&s, 1).get() };
        file["tracks"][1]["devices"][1]["key"] = from.into();
        let forged: Project = serde_json::from_value(file).expect("a project");
        let error = forged.validate().expect_err("refused").to_string();
        assert!(error.contains(problem), "{error}");
    }
}
