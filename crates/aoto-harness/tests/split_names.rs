//! 分けた曲を開き直しても、ハットの雑音が変わらないこと (#408)。ハットの雑音は、ノートの名前を種にする。

#![cfg(test)]

use aoto_core::{Command, Generation, Instrument, ParamId, Session};
use aoto_engine::plan::Planner;
use aoto_engine::{Engine, Play};
use aoto_file::format::{decode, encode};
use serde_json::{json, Value};

const RATE: u32 = 48_000;
/// 5 秒ほど。174 BPM で 14 拍あまり。
const FRAMES: usize = 240_000;

/// `planner` で作った計画で、曲を頭から鳴らした音。エンジンは毎回新しいので、計画の写しを渡す (履歴の置き場は、はじめのエンジンだけのもの)。
fn heard(planner: &mut Planner, session: &Session) -> Vec<f32> {
    let mut playing = session.clone();
    playing
        .dispatch(&Command::TransportStart)
        .expect("play the song");
    let plan = planner.plan(Generation::FIRST, playing.project(), playing.runtime());
    let mut out = vec![0.0; FRAMES * 2];
    Engine::playing(RATE, Play::Song).render(&plan.expect("room").clone(), &mut out);
    out
}

/// 違う最初のサンプル。同じなら、ない。
fn differs(a: &[f32], b: &[f32]) -> Option<usize> {
    a.iter()
        .zip(b)
        .position(|(a, b)| a.to_bits() != b.to_bits())
}

#[test]
fn a_split_hat_sounds_the_same_after_its_left_part_goes_and_the_file_is_opened_again() {
    let (track, scene) = (1.into(), 1.into());
    let note = |start| Command::NoteAdd {
        track,
        scene: 1.into(),
        pitch: 60,
        start,
        length: 0.25,
        velocity: 110,
    };
    let mut session = Session::default();
    let run = |session: &mut Session, commands: &[Command]| {
        for command in commands {
            session.dispatch(command).expect("edit");
        }
    };
    let place = |start: f64| Command::ArrangeSplit {
        track,
        placement: 1.into(),
        at: start.into(),
    };
    let commands = [
        Command::TrackAdd { name: "h".into() },
        Command::tune(1, ParamId::Instrument, Instrument::Hat),
        Command::SceneAdd { name: "s".into() },
        Command::ClipSet {
            track,
            scene,
            name: "c".into(),
        },
        note(0.0),
        note(1.5),
        Command::ArrangeAdd {
            track,
            scene: 1.into(),
            start: 0.0.into(),
            length: Some(12.0),
        },
    ];
    run(&mut session, &commands);

    let mut planner = Planner::new(RATE);
    let whole = heard(&mut planner, &session);
    run(&mut session, &[place(4.0)]);
    assert_eq!(
        differs(&heard(&mut planner, &session), &whole),
        None,
        "split"
    );
    let remove = Command::ArrangeRemove {
        track,
        placement: 1.into(),
    };
    run(&mut session, &[remove]);
    let right = heard(&mut planner, &session);
    assert!(right.iter().any(|own| own.abs() > 0.1), "鳴っている");

    let opened = decode(&encode(&session).expect("save")).expect("open");
    let again = heard(&mut Planner::new(RATE), &opened);
    assert_eq!(differs(&again, &right), None);

    // 名前のないファイル (分けた段も残っていない、版 44 のもの) では、雑音が違う: 名前が決めている。
    let mut old: Value = serde_json::from_str(&encode(&session).expect("save")).expect("json");
    old["payload"]["history"]["undo"] = json!([]);
    let notes = "/payload/project/tracks/0/song/0/clip/notes";
    for note in old
        .pointer_mut(notes)
        .and_then(Value::as_array_mut)
        .expect("notes")
    {
        let note = note.as_object_mut().expect("a note");
        note.remove("stem").expect("a name");
    }
    let nameless = decode(&old.to_string()).expect("open");
    let other = heard(&mut Planner::new(RATE), &nameless);
    assert!(differs(&other, &right).is_some());
}
