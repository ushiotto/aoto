//! トラックを動かす・複製する (#369): グループの中身、写しが指すもの、写さないもの、再生、取り消し、断り方。

#![cfg(test)]

use std::collections::BTreeMap;

use aoto_core::strategies::{any_command, track_places};
use aoto_core::{Command, CommandError, DeviceKind, Project, Session, Track, TrackId};
use proptest::prelude::*;
use serde_json::{json, Value};

fn command(value: Value) -> Command {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{value}: {error}"))
}

fn run(session: &mut Session, commands: Vec<Value>) {
    for own in commands {
        let done = session.dispatch(&command(own.clone()));
        done.unwrap_or_else(|error| panic!("{own}: {error}"));
    }
}

/// 1 `one` (3 の中)、2 `two`、3 グループ `outer`、4 リターン `space`、5 グループ `inner` (3 の中)、6 `six` (5 の中)。
/// 6 のコンプレッサーは 1 を鍵にし、2 のは 6 を鍵にする。1 と 6 は 4 へ送る。
fn stage() -> Session {
    let mut session = Session::default();
    let note = |track: usize, start: f64| {
        json!({"type": "note_add", "track": track, "scene": 1, "pitch": 60, "start": start,
            "length": 1.0, "velocity": 100})
    };
    let keyed = |track: usize, from: usize| {
        [
            json!({"type": "device_insert", "track": track, "position": 6, "kind": "compressor"}),
            json!({"type": "device_set_key", "track": track, "device": 6, "source": from}),
        ]
    };
    let mut commands = vec![
        json!({"type": "scene_add", "name": "A"}),
        json!({"type": "scene_add", "name": "B"}),
        json!({"type": "track_add", "name": "one"}),
        json!({"type": "track_add", "name": "two"}),
        json!({"type": "group_add", "name": "outer"}),
        json!({"type": "return_add", "name": "space"}),
        json!({"type": "group_add", "name": "inner"}),
        json!({"type": "track_add", "name": "six"}),
        json!({"type": "track_set_output", "track": 1, "group": 3}),
        json!({"type": "track_set_output", "track": 5, "group": 3}),
        json!({"type": "track_set_output", "track": 6, "group": 5}),
        json!({"type": "send_set", "track": 1, "to": 4, "level_db": -6.0}),
        json!({"type": "send_set", "track": 6, "to": 4, "level_db": -9.0}),
        json!({"type": "clip_set", "track": 1, "scene": 1, "name": "a"}),
        json!({"type": "clip_set", "track": 1, "scene": 2, "name": "b"}),
        json!({"type": "clip_set", "track": 6, "scene": 1, "name": "c"}),
        note(1, 0.0),
        note(1, 2.0),
        note(6, 1.0),
        json!({"type": "clip_set_follow", "track": 1, "scene": 1, "count": 1, "unit": "loops",
            "a": {"type": "clip", "clip": 2}, "chance_a": 100, "b": {"type": "nothing"}, "chance_b": 0}),
        json!({"type": "arrange_add", "track": 1, "scene": 1, "start": 0.0, "length": 6.0}),
        json!({"type": "lfo_add", "track": 1, "shape": "sine", "rate": {"beats": 4.0}}),
        json!({"type": "mapping_add", "source": {"input": null, "channel": 1, "control": {"cc": 7}},
            "target": {"type": "track_mix", "track": 1, "param": "pan"}}),
        json!({"type": "track_set_arm", "track": 1, "armed": true}),
        json!({"type": "track_set_solo", "track": 6, "soloed": true}),
    ];
    commands.extend(keyed(6, 1));
    commands.extend(keyed(2, 6));
    run(&mut session, commands);
    session
}

fn names(session: &Session) -> Vec<&str> {
    let tracks = session.project().tracks.iter();
    tracks.map(|own| own.name.as_str()).collect()
}

fn shift(track: usize, position: usize) -> Command {
    Command::TrackMove {
        track: track.into(),
        position,
    }
}

fn duplicate(track: usize) -> Command {
    Command::TrackDuplicate {
        track: track.into(),
    }
}

/// 1 段で効き、ファイルに書けて、Undo と Redo で 1 バイトも違わない。
fn one_step(session: &mut Session, command: &Command) {
    let before = session.project().clone();
    let depth = session.undo_depth();
    let done = session.dispatch(command);
    done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert_eq!(session.undo_depth(), depth + 1);
    session.project().validate().expect("a valid project");
    let after = session.project().clone();
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(*session.project(), before);
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(*session.project(), after);
}

#[test]
fn a_track_moves_alone_and_stays_in_its_group() {
    let mut session = stage();
    let outer = session.project().tracks[2].id;
    one_step(&mut session, &shift(1, 4));
    assert_eq!(
        names(&session),
        ["two", "outer", "space", "one", "inner", "six"]
    );
    assert_eq!(session.project().tracks[3].output, Some(outer));
    one_step(&mut session, &shift(6, 1));
    assert_eq!(
        names(&session),
        ["six", "two", "outer", "space", "one", "inner"]
    );
}

/// 離れて並んでいた中身は、入れ子も、いまの並びのまま 1 つながりになる。
#[test]
fn a_group_moves_with_everything_in_it() {
    for (position, order) in [
        (1, ["one", "outer", "inner", "six", "two", "space"]),
        (2, ["two", "one", "outer", "inner", "six", "space"]),
        (3, ["two", "space", "one", "outer", "inner", "six"]),
    ] {
        let mut session = stage();
        one_step(&mut session, &shift(3, position));
        assert_eq!(names(&session), order);
    }
    let mut session = stage();
    one_step(&mut session, &shift(5, 1));
    assert_eq!(
        names(&session),
        ["inner", "six", "one", "two", "outer", "space"]
    );
}

#[test]
fn a_move_to_the_same_order_is_no_edit() {
    let mut session = stage();
    let (depth, before) = (session.undo_depth(), session.project().clone());
    for own in [shift(2, 2), shift(5, 5)] {
        session.dispatch(&own).expect("the same place");
        assert_eq!(session.undo_depth(), depth);
        assert_eq!(*session.project(), before);
    }
}

#[test]
fn a_place_or_a_track_that_is_not_there_is_refused() {
    let mut session = stage();
    let before = session.project().clone();
    for (own, last) in [(shift(1, 0), 6), (shift(1, 7), 6), (shift(3, 4), 3)] {
        let error = session.dispatch(&own).expect_err("no such place");
        let expected =
            matches!(error, CommandError::NoSuchTrackPlace { last: found, .. } if found == last);
        assert!(expected, "{own:?}: {error}");
    }
    for own in [shift(9, 1), duplicate(9)] {
        let error = session.dispatch(&own).expect_err("no such track");
        assert!(matches!(error, CommandError::NoSuchTrack(_)), "{error}");
    }
    assert_eq!(*session.project(), before);
}

/// グループの写しは、すぐうしろに 1 つながりで並ぶ。写したものどうしは写しを指し、写していないものは、もとのまま指す。
#[test]
fn a_copied_group_points_into_itself_and_the_rest_stays() {
    let mut session = stage();
    one_step(&mut session, &duplicate(3));
    let six = ["one", "two", "outer", "space", "inner", "six"];
    let copies = ["one", "outer", "inner", "six"];
    assert_eq!(names(&session), [&six[..], &copies[..]].concat());
    let tracks = &session.project().tracks;
    let id = |number: usize| tracks[number - 1].id;
    assert_eq!(tracks[6].output, Some(id(8)));
    assert_eq!(tracks[7].output, None);
    assert_eq!(tracks[8].output, Some(id(8)));
    assert_eq!(tracks[9].output, Some(id(9)));
    // センドは、写していないリターンへ。鍵は、写したトラックへ。外から聞いていた鍵は、もとのまま。
    assert_eq!(tracks[6].sends[0].to, id(4));
    assert_eq!(tracks[9].devices[5].settings.key(), Some(id(7)));
    assert_eq!(tracks[1].devices[5].settings.key(), Some(id(6)));
    // ソロは写し、アームは写さない。割り当ては、増えない。
    assert!(tracks[9].strip.soloed && tracks[0].strip.armed && !tracks[6].strip.armed);
    assert_eq!(session.project().mappings.len(), 1);
}

/// リターンの写しには、まだ誰も送らない。
#[test]
fn nobody_sends_to_the_copy_of_a_return() {
    let mut session = stage();
    one_step(&mut session, &duplicate(4));
    let copy = session.project().tracks[4].id;
    let mut sends = session.project().tracks.iter().flat_map(|own| &own.sends);
    assert!(sends.all(|own| own.to != copy));
}

#[test]
fn a_monitored_track_is_copied_without_its_monitor() {
    let mut session = stage();
    run(
        &mut session,
        vec![
            json!({"type": "audio_track_add", "name": "voice"}),
            json!({"type": "track_set_monitor", "track": 7, "monitor": "auto"}),
        ],
    );
    one_step(&mut session, &duplicate(7));
    let strip = |at: usize| json!(session.project().tracks[at].strip)["monitor"].clone();
    assert_eq!((strip(6), strip(7)), (json!("auto"), json!("off")));
}

/// 全部が入らなければ、1 本も入らない。
#[test]
fn a_copy_that_does_not_fit_changes_nothing() {
    let mut session = stage();
    for _ in 0..55 {
        run(
            &mut session,
            vec![json!({"type": "track_add", "name": "x"})],
        );
    }
    let before = session.project().clone();
    let error = session.dispatch(&duplicate(3)).expect_err("65 tracks");
    assert!(error.to_string().contains("at most 64 tracks"), "{error}");
    assert_eq!(*session.project(), before);
    one_step(&mut session, &duplicate(2));

    let mut session = stage();
    for _ in 0..11 {
        run(
            &mut session,
            vec![json!({"type": "return_add", "name": "x"})],
        );
    }
    let before = session.project().clone();
    session.dispatch(&duplicate(4)).expect_err("13 returns");
    assert_eq!(*session.project(), before);
}

/// 動かしても、鳴っているもの・待っているものは、そのまま。写しは、起動されていない。
#[test]
fn what_plays_goes_on_and_a_copy_starts_silent() {
    let mut session = stage();
    run(
        &mut session,
        vec![json!({"type": "clip_launch", "track": 1, "scene": 1})],
    );
    let own = session.project().tracks[0].id;
    let launch = session.runtime().launch_of(own);
    assert!(launch.is_some());
    session.dispatch(&shift(1, 5)).expect("a move");
    assert_eq!(session.runtime().launch_of(own), launch);
    session.dispatch(&duplicate(5)).expect("a copy");
    assert_eq!(session.runtime().launch_of(own), launch);
    let copy = session.project().tracks[5].id;
    assert_eq!(session.runtime().launch_of(copy), None);
}

/// 中身だけを、ID の順に。
fn contents(project: &Project) -> BTreeMap<TrackId, Track> {
    let tracks = project.tracks.iter();
    tracks.map(|own| (own.id, own.clone())).collect()
}

/// `value` の中の ID を、出てくる順に。並びが先の ID で決まるもの (センド、線・LFO・マクロの先) は、ID の持ち主ではないので見ない。
fn born(value: &Value, out: &mut Vec<u64>) {
    match value {
        Value::Object(map) => {
            out.extend(map.get("id").and_then(Value::as_u64));
            for (key, own) in map {
                if !["targets", "sends", "envelopes", "lines"].contains(&key.as_str()) {
                    born(own, out);
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|own| born(own, out)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// `value` の、ID を書く欄の数を `twins` で読み替え、並びが ID で決まるものを、書いた字の順にそろえる。
fn renamed(value: &Value, key: &str, twins: &BTreeMap<u64, u64>) -> Value {
    let names = [
        "id", "to", "output", "device", "devices", "key", "clip", "stem",
    ];
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(key, own)| (key.clone(), renamed(own, key, twins)))
            .collect(),
        Value::Array(list) => {
            let mut list: Vec<Value> = list.iter().map(|own| renamed(own, key, twins)).collect();
            if ["targets", "sends", "envelopes", "lines"].contains(&key) {
                list.sort_by_key(Value::to_string);
            }
            Value::Array(list)
        }
        Value::Number(number) if names.contains(&key) => {
            let twin = number.as_u64().and_then(|own| twins.get(&own));
            twin.map_or_else(|| value.clone(), |twin| json!(twin))
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => value.clone(),
    }
}

/// アームとモニターを切ったもの。
fn unheard(mut track: Value) -> Value {
    track["strip"]["armed"] = json!(false);
    track["strip"]["monitor"] = json!("off");
    track
}

/// `project` の `at` と、その中身の番号 (0 始まり)。出力を、外へたどって見つける。
fn within(project: &Project, at: usize) -> Vec<usize> {
    let root = project.tracks[at].id;
    let inside = |own: &Track| {
        let mut now = Some(own.id);
        while let Some(id) = now.filter(|id| *id != root) {
            let track = project.tracks.iter().find(|own| own.id == id);
            now = track.and_then(|own| own.output);
        }
        now.is_some()
    };
    let tracks = project.tracks.iter().enumerate();
    tracks
        .filter(|(_, own)| inside(own))
        .map(|(at, _)| at)
        .collect()
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 何が入っていても、動かして変わるのは並びだけ。動くのは指したものとその中身だけで、ほかのものどうしの順は変わらない。
    #[test]
    fn moving_changes_only_the_order(
        before in prop::collection::vec(prop_oneof![1 => any_command(), 3 => track_places()], 0..40),
        track in 1usize..12,
        position in 1usize..12,
    ) {
        let mut session = Session::demo();
        for own in &before {
            let _ = session.dispatch(own);
        }
        let old = session.project().clone();
        prop_assume!(track <= old.tracks.len());
        let block = within(&old, track - 1);
        if session.dispatch(&shift(track, position)).is_err() {
            prop_assert!(position > old.tracks.len() - block.len() + 1);
            prop_assert_eq!(session.project(), &old);
            return Ok(());
        }
        let new = session.project();
        prop_assert_eq!(contents(new), contents(&old));
        let mut order: Vec<usize> = (0..old.tracks.len()).filter(|at| !block.contains(at)).collect();
        order.splice(position - 1..position - 1, block);
        let order: Vec<TrackId> = order.into_iter().map(|at| old.tracks[at].id).collect();
        prop_assert_eq!(new.tracks.iter().map(|own| own.id).collect::<Vec<_>>(), order);
        let rest = Project { tracks: old.tracks.clone(), ..new.clone() };
        prop_assert_eq!(rest, old);
    }

    /// 何が入っていても、写しは、ID を読み替えたもとと同じ (アームとモニターのほかは)。もとのものは、何も変わらない。
    #[test]
    fn a_copy_is_the_original_under_new_ids(
        before in prop::collection::vec(prop_oneof![2 => any_command(), 1 => track_places()], 0..50),
        track in 1usize..12,
    ) {
        let mut session = Session::demo();
        for own in &before {
            let _ = session.dispatch(own);
        }
        let old = session.project().clone();
        prop_assume!(track <= old.tracks.len());
        let block = within(&old, track - 1);
        if session.dispatch(&duplicate(track)).is_err() {
            prop_assert_eq!(session.project(), &old);
            return Ok(());
        }
        let new = session.project();
        new.validate().expect("a valid project");
        let first = block.last().map_or(0, |last| last + 1);
        let mut rest = new.clone();
        let copies: Vec<Track> = rest.tracks.drain(first..first + block.len()).collect();
        prop_assert_eq!(rest, old.clone());
        let originals: Vec<Value> = block.iter().map(|at| json!(old.tracks[*at])).collect();
        let copies: Vec<Value> = copies.iter().map(|own| json!(own)).collect();
        let (mut from, mut to) = (Vec::new(), Vec::new());
        for own in &originals {
            born(own, &mut from);
        }
        for own in &copies {
            born(own, &mut to);
        }
        prop_assert_eq!(from.len(), to.len());
        let twins: BTreeMap<u64, u64> = from.into_iter().zip(to).collect();
        let none = BTreeMap::new();
        for (original, copy) in originals.into_iter().zip(&copies) {
            prop_assert_eq!(renamed(&unheard(original), "", &twins), renamed(copy, "", &none));
        }
    }

    /// 動かす・複製するが混ざっても、端まで戻れて、端まで進め、どこも正しいプロジェクト。断られたら、何も変わらない。
    #[test]
    fn track_edits_undo_validate_and_fail_cleanly(
        commands in prop::collection::vec(prop_oneof![1 => any_command(), 4 => track_places()], 0..40),
    ) {
        let mut session = Session::demo();
        for own in &commands {
            let before = session.project().clone();
            if session.dispatch(own).is_err() {
                prop_assert_eq!(session.project(), &before);
            }
            session.project().validate().expect("a valid project");
        }
        let last = session.project().clone();
        let mut depth = 0;
        while session.dispatch(&Command::Undo).is_ok() {
            depth += 1;
        }
        for _ in 0..depth {
            session.dispatch(&Command::Redo).expect("redo");
        }
        prop_assert_eq!(session.project(), &last);
    }
}

/// 写しで上限を超えるなら、まるごと断る。ちょうど上限までは、写せる。
#[test]
fn a_copy_fills_every_limit_and_never_passes_it() {
    let eight = |kind: &str| -> Vec<Value> {
        let add = json!({"type": "device_insert", "track": 1, "position": 6, "kind": kind});
        vec![add; 8]
    };
    let mut keyed = vec![json!({"type": "track_add", "name": "key"})];
    keyed.extend(eight("compressor"));
    keyed.extend((6..14).map(
        |device| json!({"type": "device_set_key", "track": 1, "device": device, "source": 2}),
    ));
    let mut laid = vec![
        json!({"type": "scene_add", "name": "A"}),
        json!({"type": "clip_set", "track": 1, "scene": 1, "name": "a"}),
    ];
    laid.extend((0..128).map(|at| {
        json!({"type": "arrange_add", "track": 1, "scene": 1, "start": f64::from(at), "length": 1.0})
    }));
    let cases = [
        ("at most 64 tracks", "track_add", vec![], 64 - 1),
        ("TooManyReturns", "return_add", vec![], 12 - 1),
        ("TooManyHistories", "track_add", eight("delay"), 96 / 8 - 1),
        ("TooManyKeys", "track_add", keyed, 128 / 8 - 1),
        (
            "at most 4096 placements",
            "track_add",
            laid,
            4_096 / 128 - 1,
        ),
    ];
    // `name` は、断るわけの中の言葉。
    for (name, add, more, copies) in cases {
        let mut session = Session::default();
        run(&mut session, vec![json!({"type": add, "name": "own"})]);
        run(&mut session, more);
        for at in 0..copies {
            let done = session.dispatch(&duplicate(1));
            done.unwrap_or_else(|error| panic!("{name}, copy {at}: {error}"));
        }
        let (before, depth) = (session.project().clone(), session.undo_depth());
        let refused = session.dispatch(&duplicate(1));
        let why = format!("{refused:?}");
        assert!(
            why.starts_with("Err(") && why.contains(name),
            "{name}: {why}"
        );
        assert_eq!(session.project(), &before, "{name}");
        assert_eq!(session.undo_depth(), depth, "{name}");
        before.validate().expect("valid");
    }
}

/// 中身の途中で上限に届くグループも、まるごと断り、入れかけたものを残さない。
#[test]
fn a_group_that_does_not_fit_whole_leaves_nothing() {
    let mut session = stage();
    while session.project().tracks.len() < 62 {
        run(
            &mut session,
            vec![json!({"type": "track_add", "name": "more"})],
        );
    }
    let (before, depth) = (session.project().clone(), session.undo_depth());
    let refused = format!("{:?}", session.dispatch(&duplicate(3)));
    assert!(refused.contains("at most 64 tracks"), "{refused}");
    assert_eq!(session.project(), &before);
    assert_eq!(session.undo_depth(), depth);
    // 断ったあとも、ID の続きは変わらない。
    run(
        &mut session,
        vec![json!({"type": "track_remove", "track": 62})],
    );
    run(
        &mut session,
        vec![json!({"type": "track_remove", "track": 61})],
    );
    session.dispatch(&duplicate(3)).expect("four fit");
    assert_eq!(session.project().tracks.len(), 64);
}

/// 鍵を持てるデバイスは、どの種類でも、グループの中の鍵が写しを指す。
#[test]
fn every_kind_of_device_takes_its_key_along() {
    let mut keyed = 0;
    for kind in DeviceKind::ALL {
        let mut session = Session::default();
        run(
            &mut session,
            vec![
                json!({"type": "track_add", "name": "one"}),
                json!({"type": "track_add", "name": "two"}),
                json!({"type": "group_add", "name": "group"}),
                json!({"type": "track_set_output", "track": 1, "group": 3}),
                json!({"type": "track_set_output", "track": 2, "group": 3}),
            ],
        );
        let insert = json!({"type": "device_insert", "track": 1, "position": 6, "kind": kind});
        let key = json!({"type": "device_set_key", "track": 1, "device": 6, "source": 2});
        if session.dispatch(&command(insert)).is_err() || session.dispatch(&command(key)).is_err() {
            continue;
        }
        keyed += 1;
        session.dispatch(&duplicate(3)).expect("room for a copy");
        let tracks = &session.project().tracks;
        assert_eq!(
            tracks[0].devices[5].settings.key(),
            Some(tracks[1].id),
            "{kind:?}"
        );
        assert_eq!(
            tracks[3].devices[5].settings.key(),
            Some(tracks[4].id),
            "{kind:?}"
        );
    }
    assert!(keyed > 0);
}
