//! 分けたノートの名前のあるプロジェクトファイルの形 (#408)。

#![cfg(test)]

use aoto_cases::stored::fixture;

use aoto_core::{Command, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use proptest::prelude::*;
use serde_json::{json, Value};

fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

fn json_of(session: &Session) -> Value {
    serde_json::from_str(&encode(session).expect("encode")).expect("json")
}

/// `file` から、版 47 の、オフでないことの印 (`off`) と、版 48 の、表にする音を選んでいないこと (`table`) を外したもの。
fn before_off(file: &Value) -> Value {
    let bare = file.to_string().replace(",\"off\":false", "");
    let bare = bare.replace(",\"table\":null", "");
    let bare = bare
        .replace(",\"signatures\":[]", "")
        .replace(",\"tempos\":[]", "");
    serde_json::from_str(&bare).expect("json")
}

/// `value` の中の、ノートすべて。
fn each_note(value: &mut Value, see: &mut impl FnMut(&mut Value)) {
    if value.get("pitch").is_some() && value.get("velocity").is_some() {
        return see(value);
    }
    match value {
        Value::Object(fields) => fields.values_mut().for_each(|own| each_note(own, see)),
        Value::Array(items) => items.iter_mut().for_each(|own| each_note(own, see)),
        _ => {}
    }
}

/// `session` を、版 44 の aoto が書いた形にする: ノートの名前がない。
fn as_version_44(session: &Session) -> Value {
    let mut file = before_off(&json_of(session));
    each_note(&mut file, &mut |note| {
        note.as_object_mut().expect("a note").remove("stem");
    });
    file["version"] = json!(44);
    file
}

/// `session` の、名前のあるノートの数 (いまの状態だけ)。
fn named(session: &Session) -> usize {
    let mut project = json!(session.project());
    let mut count = 0;
    each_note(&mut project, &mut |note| {
        count += usize::from(note.get("stem").is_some());
    });
    count
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        session.dispatch(command).expect("edit");
    }
}

fn split(placement: usize, at: f64) -> Command {
    Command::ArrangeSplit {
        track: 1.into(),
        placement: placement.into(),
        at: at.into(),
    }
}

fn remove(placement: usize) -> Command {
    Command::ArrangeRemove {
        track: 1.into(),
        placement: placement.into(),
    }
}

fn add(start: f64, length: f64) -> Command {
    Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: start.into(),
        length: Some(length),
    }
}

/// ノート 2 つのクリップを 1 つ、曲の頭から 16 拍。
fn stage() -> Session {
    let mut session = Session::default();
    let track = 1.into();
    let note = |start| Command::NoteAdd {
        track,
        scene: 1.into(),
        pitch: 60,
        start,
        length: 0.5,
        velocity: 100,
    };
    let commands = [
        Command::TrackAdd { name: "a".into() },
        Command::SceneAdd { name: "s".into() },
        Command::ClipSet {
            track,
            scene: 1.into(),
            name: "c".into(),
        },
        note(0.0),
        note(1.5),
        add(0.0, 16.0),
    ];
    run(&mut session, &commands);
    session
}

fn without_history(mut file: Value) -> Value {
    for side in ["undo", "redo"] {
        file["payload"]["history"][side] = json!([]);
    }
    file
}

/// 履歴に分けた段があれば、左がなくなっていても名前が付く。履歴がなければ、左が同じ中身で残っているときだけ。
#[test]
fn a_file_of_version_44_gets_the_names_that_can_be_known() {
    let mut session = stage();
    run(&mut session, &[split(1, 8.0)]);
    let both = without_history(as_version_44(&session));
    assert_eq!(opens(&both).expect("open").project(), session.project());

    run(&mut session, &[remove(1)]);
    let old = as_version_44(&session);
    assert_eq!(opens(&old).expect("open"), session);
    assert_eq!(named(&session), 2);
    let alone = opens(&without_history(old)).expect("open");
    assert_eq!(named(&alone), 0);
}

/// 分けたあとで両方に足した同じノートは、もとが同じではない: 中身がそろっていても、名前は付かない。
#[test]
fn equal_notes_added_after_the_split_stay_apart() {
    let mut session = stage();
    run(&mut session, &[split(1, 8.0)]);
    let song = &session.project().tracks[0].song;
    let notes: Vec<Command> = song
        .iter()
        .map(|own| Command::NoteAdd {
            track: 1.into(),
            scene: own.clip.id.into(),
            pitch: 72,
            start: 3.0,
            length: 0.5,
            velocity: 100,
        })
        .collect();
    run(&mut session, &notes);
    assert_eq!(named(&session), 2);
    assert_eq!(opens(&as_version_44(&session)).expect("open"), session);
}

/// 名前が、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 44 とは名乗れない。
#[test]
fn a_named_note_needs_version_45() {
    let refused = |file: Value| {
        let mut file = before_off(&file);
        file["version"] = json!(44);
        let error = opens(&file).expect_err("refused");
        assert!(error.contains("split from"), "{error}");
    };
    let mut session = stage();
    run(&mut session, &[split(1, 8.0)]);
    refused(without_history(json_of(&session)));
    let mut undone = session.clone();
    run(&mut undone, &[Command::Undo]);
    assert_eq!(named(&undone), 0);
    refused(json_of(&undone));
    run(&mut session, &[remove(2)]);
    assert_eq!(named(&session), 0);
    refused(json_of(&session));

    let mut plain = before_off(&json_of(&stage()));
    plain["version"] = json!(44);
    assert_eq!(opens(&plain).expect("open"), stage());
}

/// もとの ID が、まだ配っていないもの・ノートでないもの・クリップの中で 2 つめのものなら、断る。
#[test]
fn a_name_that_cannot_be_is_refused() {
    let mut session = stage();
    run(&mut session, &[split(1, 8.0)]);
    let whole = json_of(&session);
    let bare = without_history(whole.clone());
    let next = whole["payload"]["next_id"].clone();
    let track = whole["payload"]["project"]["tracks"][0]["id"].clone();
    let notes = "/payload/project/tracks/0/song/1/clip/notes";
    let other = whole.pointer(&format!("{notes}/1/stem")).cloned();
    for (stem, why) in [
        (next, "not in use yet"),
        (json!(0), "not in use yet"),
        (track, "but that is a"),
        (other.expect("a name"), "two notes of the clip"),
    ] {
        let mut file = bare.clone();
        file.pointer_mut(notes).expect("notes")[0]["stem"] = stem;
        let error = opens(&file).expect_err("refused");
        assert!(error.contains(why), "{error}");
    }
}

#[test]
fn the_sample_holds_names_in_the_state_and_on_both_sides_of_the_history() {
    let sample: Value = serde_json::from_str(&fixture("v45-split.aoto")).expect("json");
    assert_eq!(sample["version"], json!(45));
    for at in ["project", "history/undo", "history/redo"] {
        let mut part = sample.pointer(&format!("/payload/{at}")).cloned();
        let mut count = 0;
        each_note(part.as_mut().expect("a part"), &mut |note| {
            count += usize::from(note.get("stem").is_some());
        });
        assert!(count > 0, "{at}");
    }
}

/// 曲と、その中のノートの編集。
fn edit() -> impl Strategy<Value = Command> {
    let place = || (0u8..64).prop_map(|own| f64::from(own) * 0.5);
    prop_oneof![
        3 => (1usize..6, place()).prop_map(|(own, at)| split(own, at)),
        2 => (place(), 1u8..8).prop_map(|(at, long)| add(at, f64::from(long))),
        2 => (1usize..6).prop_map(remove),
        1 => (1usize..6, place()).prop_map(|(own, start)| Command::ArrangeMove {
            track: 1.into(),
            placement: own.into(),
            start: start.into(),
            to_track: None,
        }),
        1 => (1usize..6, place(), 1u8..8).prop_map(|(own, start, long)| Command::ArrangeTrim {
            track: 1.into(),
            placement: own.into(),
            start: start.into(),
            end: (start + f64::from(long)).into(),
        }),
        1 => Just(Command::Undo),
        1 => Just(Command::Redo),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// はじめからの履歴があれば、版 44 のファイルから、名前はすべて元のとおりに付く (いまの状態にも、履歴のどこにも)。
    #[test]
    fn every_name_comes_back_from_the_whole_history(
        edits in prop::collection::vec((edit(), any::<bool>(), 40u8..90), 1..30),
    ) {
        let mut session = stage();
        for (command, touch, pitch) in edits {
            let _ = session.dispatch(&command);
            let song = session.project().tracks.first().map(|own| &own.song);
            let last = song.and_then(|song| Some(song.last()?.clip.id));
            if let Some(clip) = last.filter(|_| touch) {
                let _ = session.dispatch(&Command::NoteMove {
                    track: 1.into(),
                    scene: clip.into(),
                    note: 1.into(),
                    pitch,
                    start: 0.0,
                });
            }
        }
        let opened = opens(&as_version_44(&session)).map_err(TestCaseError::fail)?;
        prop_assert_eq!(json_of(&opened), json_of(&session));
    }
}
