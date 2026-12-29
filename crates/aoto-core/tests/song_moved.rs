//! 曲の配置の場所の書き換え (#49): 段は中身を持たず、同じ合言葉ならまとまり、書き換えられた履歴は断る。
//!
//! 動かした結果そのものは `song.rs` の模型が、まとめた段の違いは `difference/tests.rs` の手の列が見る。

#![cfg(test)]

use aoto_core::{
    ClipId, Command, EnvelopePoint, ParamValue, Placement, PlacementsRef, PointShape, Session,
};
use serde_json::{json, Value};

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn add(track: usize, start: f64) -> Command {
    Command::ArrangeAdd {
        track: track.into(),
        scene: 1.into(),
        start: start.into(),
        length: Some(2.0),
    }
}

fn shift(placement: ClipId, track: usize, start: f64, to: Option<usize>) -> Command {
    Command::ArrangeMove {
        track: track.into(),
        placement: placement.into(),
        start: start.into(),
        to_track: to.map(Into::into),
    }
}

fn all_by(beats: f64, tracks: i32) -> Command {
    Command::PlacementsMove {
        placements: PlacementsRef::All,
        beats,
        tracks,
    }
}

/// 音源のトラック 2 本と、オーディオトラック。1 本めの曲に、`notes` 個のノートと、このトラックのデバイスの線のあるクリップが、0 拍と 4 拍に。
fn stage(notes: u32) -> Session {
    let mut session = Session::default();
    let name = |own: &str| own.to_owned();
    run(
        &mut session,
        &[
            Command::TrackAdd { name: name("A") },
            Command::TrackAdd { name: name("B") },
            Command::AudioTrackAdd { name: name("C") },
            Command::SceneAdd { name: name("S") },
        ],
    );
    for track in [1usize, 2] {
        let clip = Command::ClipSet {
            track: track.into(),
            scene: 1.into(),
            name: name("riff"),
        };
        run(&mut session, &[clip]);
    }
    for number in 0..notes {
        let note = Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 60,
            start: f64::from(number % 64) / 32.0,
            length: 0.25,
            velocity: 90,
        };
        run(&mut session, &[note]);
    }
    let line = Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: "device_param/5/gain_db".parse().expect("a target"),
        points: vec![EnvelopePoint {
            beat: 0.0,
            value: ParamValue::Number(-6.0),
            shape: PointShape::Linear,
        }],
    };
    run(&mut session, &[line, add(1, 0.0), add(1, 4.0)]);
    session
}

fn song(session: &Session, track: usize) -> &[Placement] {
    &session.project().tracks[track - 1].song
}

fn spans(session: &Session, track: usize) -> Vec<(f64, f64, f64)> {
    let song = song(session, track).iter();
    song.map(|own| (own.start.to_f64(), own.end.to_f64(), own.offset.to_f64()))
        .collect()
}

fn json_of(session: &Session) -> Value {
    serde_json::to_value(session).expect("json")
}

/// 直前の段の、変更の種類。
fn kinds(session: &Session) -> Vec<String> {
    let json = json_of(session);
    let step = json["history"]["undo"].as_array().expect("steps").last();
    let changes = step.expect("a step")["changes"]
        .as_array()
        .expect("changes");
    let kinds = changes
        .iter()
        .map(|own| own["type"].as_str().expect("a type"));
    kinds.map(ToOwned::to_owned).collect()
}

/// Undo で `before` に、Redo でいまの姿に、JSON まで同じに戻る。履歴も、端から端まで通る。
fn there_and_back(session: &mut Session, before: &Value) {
    session.validate_history().expect("a history that holds");
    let after = serde_json::to_value(session.project()).expect("json");
    for _ in 0..2 {
        run(session, &[Command::Undo]);
        assert_eq!(
            &serde_json::to_value(session.project()).expect("json"),
            before
        );
        run(session, &[Command::Redo]);
        assert_eq!(
            serde_json::to_value(session.project()).expect("json"),
            after
        );
    }
}

#[test]
fn a_step_that_only_moves_does_not_hold_the_contents() {
    let bytes = |notes: u32, command: &dyn Fn(&Session) -> Command| {
        let mut session = stage(notes);
        let command = command(&session);
        let held = session.history_bytes();
        let before = serde_json::to_value(session.project()).expect("json");
        run(&mut session, &[command]);
        let step = session.history_bytes() - held;
        there_and_back(&mut session, &before);
        (step, kinds(&session))
    };
    let first = |session: &Session| song(session, 1)[0].clip.id;
    let commands: [&dyn Fn(&Session) -> Command; 5] = [
        &|session| shift(first(session), 1, 1.0, None),
        &|session| Command::ArrangeTrim {
            track: 1.into(),
            placement: first(session).into(),
            start: 0.5.into(),
            end: 3.0.into(),
        },
        &|session| Command::ArrangeOffset {
            track: 1.into(),
            placement: first(session).into(),
            beats: 1.0,
        },
        // 重なりながらずれる: 前の 1 つの行き先に、後の 1 つがまだいる。
        &|_| all_by(4.0, 0),
        &|_| all_by(0.5, 0),
    ];
    for command in commands {
        let (few, kinds) = bytes(1, command);
        assert_eq!(kinds, ["song_moved"]);
        assert_eq!(bytes(1_000, command).0, few);
    }
    // 別のトラックへ: 先にない線だけが、段に入る。
    let away: &dyn Fn(&Session) -> Command = &|_| all_by(0.0, 1);
    let (few, kinds) = bytes(1, away);
    assert_eq!(kinds, ["envelope", "envelope", "song_moved"]);
    assert_eq!(bytes(1_000, away).0, few);
}

#[test]
fn only_what_is_cut_below_is_held_whole() {
    let mut session = stage(4);
    run(&mut session, &[add(2, 1.0)]);
    let before = serde_json::to_value(session.project()).expect("json");
    let moved = song(&session, 1)[0].clip.id;
    run(&mut session, &[shift(moved, 1, 0.0, Some(2))]);
    assert_eq!(kinds(&session), ["envelope", "song", "song_moved"]);
    assert_eq!(spans(&session, 1), [(4.0, 6.0, 0.0)]);
    assert_eq!(spans(&session, 2), [(0.0, 2.0, 0.0), (2.0, 3.0, 1.0)]);
    assert_eq!(song(&session, 2)[0].clip.envelopes, []);
    assert_eq!(song(&session, 2)[0].clip.id, moved);
    there_and_back(&mut session, &before);
}

#[test]
fn two_that_change_places_in_a_batch_are_one_small_step() {
    let mut session = stage(1_000);
    let before = serde_json::to_value(session.project()).expect("json");
    let [first, second] = [0, 1].map(|at| song(&session, 1)[at].clip.id);
    let held = session.history_bytes();
    let turns = [
        shift(first, 1, 8.0, None),
        shift(second, 1, 0.0, None),
        shift(first, 1, 4.0, None),
    ];
    session.transact(&turns, None, None).expect("a batch");
    assert_eq!(kinds(&session), ["song_moved"]);
    assert!(session.history_bytes() - held < 1_000);
    assert_eq!(song(&session, 1)[0].clip.id, second);
    there_and_back(&mut session, &before);
}

/// 線の先が、発ったトラックから同じ段で消えても、着いたトラックにあれば、線は残る。
#[test]
fn a_line_whose_target_leaves_the_old_track_in_the_same_batch_stays() {
    let mut session = stage(4);
    let send = |track: usize| Command::SendSet {
        track: track.into(),
        to: 4.into(),
        level_db: -6.0,
    };
    let line = Command::EnvelopeSet {
        track: 1.into(),
        scene: song(&session, 1)[0].clip.id.into(),
        target: "send_level/4".parse().expect("a target"),
        points: vec![EnvelopePoint {
            beat: 0.0,
            value: ParamValue::Number(-3.0),
            shape: PointShape::Linear,
        }],
    };
    let name = "R".to_owned();
    run(
        &mut session,
        &[Command::ReturnAdd { name }, send(1), send(2), line],
    );
    let before = serde_json::to_value(session.project()).expect("json");
    let moved = song(&session, 1)[0].clip.id;
    let remove = Command::SendRemove {
        track: 1.into(),
        to: 4.into(),
    };
    let turns = [
        shift(moved, 1, 8.0, Some(2)),
        remove,
        shift(moved, 2, 0.0, None),
    ];
    session.transact(&turns, None, None).expect("a batch");
    assert_eq!(session.unjoined_steps(), 0);
    assert_eq!(song(&session, 2)[0].clip.envelopes.len(), 1);
    there_and_back(&mut session, &before);
}

#[test]
fn moves_with_one_gesture_are_one_step() {
    let mut session = stage(4);
    let before = serde_json::to_value(session.project()).expect("json");
    let depth = session.undo_depth();
    for beats in [0.5, 1.0, -0.25] {
        let moved = session.dispatch_with(&all_by(beats, 0), None, Some("keys"));
        moved.expect("a move");
    }
    assert_eq!(session.undo_depth(), depth + 1);
    assert_eq!(spans(&session, 1), [(1.25, 3.25, 0.0), (5.25, 7.25, 0.0)]);
    there_and_back(&mut session, &before);
    // 動くものが違えば、合言葉が同じでも、別の段。
    let [first, second] = [0, 1].map(|at| song(&session, 1)[at].clip.id);
    let turns = [
        all_by(0.25, 0),
        shift(first, 1, 0.0, None),
        shift(second, 1, 8.0, None),
    ];
    for command in turns {
        let moved = session.dispatch_with(&command, None, Some("other"));
        moved.expect("a move");
    }
    assert_eq!(session.undo_depth(), depth + 4);
}

type Spoil<'a> = &'a dyn Fn(&mut Value);

/// 手で書き換えた履歴は、開くときに断られ、Undo しても何も変えない。
#[test]
fn a_move_that_does_not_fit_what_is_there_is_refused() {
    let mut session = stage(1);
    run(&mut session, &[all_by(1.0, 0)]);
    let tracks: Vec<Value> = json_of(&session)["project"]["tracks"]
        .as_array()
        .expect("tracks")
        .iter()
        .map(|own| own["id"].clone())
        .collect();
    let spoiled: [(&str, Spoil<'_>); 8] = [
        ("not where it was recorded", &|moved| {
            moved[0]["after"]["start"] = json!(0.5);
        }),
        ("not where it was recorded", &|moved| {
            moved[0]["after"]["offset"] = json!(1.0);
        }),
        ("not where it was recorded", &|moved| {
            moved[0]["after"]["track_id"] = tracks[1].clone();
        }),
        ("moves twice", &|moved| moved[1] = moved[0].clone()),
        ("is not there", &|moved| moved[0]["clip_id"] = json!(1)),
        ("before the placement in front of it ends", &|moved| {
            moved[0]["before"] = moved[1]["before"].clone();
        }),
        ("cannot be on", &|moved| {
            moved[0]["before"]["track_id"] = tracks[2].clone();
        }),
        ("at least", &|moved| {
            moved[0]["before"]["end"] = moved[0]["before"]["start"].clone();
        }),
    ];
    for (why, spoil) in spoiled {
        let mut json = json_of(&session);
        let steps = json["history"]["undo"].as_array_mut().expect("steps");
        let step = steps.last_mut().expect("a step");
        spoil(&mut step["changes"][0]["moved"]);
        let mut read: Session = serde_json::from_value(json).expect("the same shape");
        let invalid = read.validate_history().expect_err(why).to_string();
        assert!(invalid.contains(why), "{why}: {invalid}");
        let before = read.project().clone();
        read.dispatch(&Command::Undo).expect_err(why);
        assert_eq!(read.project(), &before);
    }
}
