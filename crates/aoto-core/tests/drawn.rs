//! つまみの動きを書いた線は、触り始めてからのつまみの書き換えと合わせて、Undo の 1 段になる ([`Session::draw`])。

#![cfg(test)]

use aoto_core::{Command, CommandError, EnvelopeTarget, MixParam, Position, Project, Session};
use proptest::prelude::*;

fn session() -> Session {
    let mut session = Session::default();
    for command in [
        Command::SceneAdd { name: "A".into() },
        Command::TrackAdd { name: "T".into() },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "c".into(),
        },
    ] {
        session.dispatch(&command).expect("setup");
    }
    session
}

const PARAMS: [MixParam; 2] = [MixParam::Pan, MixParam::VolumeDb];

fn turn(knob: usize, value: f32) -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param: PARAMS[knob],
        value,
    }
}

fn line(knob: usize, value: f32) -> Command {
    Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: EnvelopeTarget::TrackMix {
            param: PARAMS[knob],
        },
        points: vec![format!("0:{value}").parse().expect("point")],
    }
}

#[derive(Debug, Clone)]
enum Step {
    Turn(usize, u8, Option<u8>),
    Both(u8, Option<u8>),
    /// 何段か前の位置から。
    Draw(usize, u8, usize),
    /// だれかが線を直した。
    Line(usize, u8),
    Rename,
}

fn step() -> impl Strategy<Value = Step> {
    let key = || prop::option::of(0_u8..2);
    prop_oneof![
        6 => (0_usize..2, 0_u8..5, key()).prop_map(|(knob, value, key)| Step::Turn(knob, value, key)),
        2 => (0_u8..5, key()).prop_map(|(value, key)| Step::Both(value, key)),
        3 => (0_usize..2, 0_u8..5, 0_usize..6).prop_map(|(knob, value, ago)| Step::Draw(knob, value, ago)),
        1 => (0_usize..2, 0_u8..5).prop_map(|(knob, value)| Step::Line(knob, value)),
        1 => Just(Step::Rename),
    ]
}

/// 編集 1 つのあとの、単純な記録: 位置と、中身と、手がしたことか。
struct Known {
    position: Position,
    project: Project,
    by_hand: bool,
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn a_line_and_the_turns_since_the_touch_are_one_step(steps in prop::collection::vec(step(), 1..25)) {
        let mut session = session();
        let known = |session: &Session, by_hand| Known {
            position: session.position(),
            project: session.project().clone(),
            by_hand,
        };
        let mut all = vec![known(&session, false)];
        for step in steps {
            let gesture = |key: Option<u8>| key.map(|key| format!("g{key}"));
            match step {
                Step::Turn(knob, value, key) => {
                    let command = turn(knob, f32::from(value) / 10.0);
                    session.dispatch_with(&command, None, gesture(key).as_deref()).expect("turn");
                }
                Step::Both(value, key) => {
                    let both = [turn(0, f32::from(value) / 10.0), turn(1, f32::from(value))];
                    session.transact(&both, None, gesture(key).as_deref()).expect("turn");
                }
                Step::Line(knob, value) => session.dispatch(&line(knob, f32::from(value) / 10.0)).expect("line"),
                Step::Rename => session.dispatch(&Command::TrackRename { track: 1.into(), name: "n".into() }).expect("name"),
                Step::Draw(knob, value, ago) => {
                    let from = all.len().saturating_sub(ago + 1);
                    let since = all[from].position;
                    session.draw(&line(knob, f32::from(value) / 10.0), since).expect("draw");
                    // 触り始めからあとの、手がしたことだけのところまで戻る。
                    let hands = all[from + 1..].iter().rev().take_while(|own| own.by_hand).count();
                    let back = &all[all.len() - 1 - hands];
                    let after = session.clone();
                    let mut undone = session.clone();
                    undone.dispatch(&Command::Undo).expect("undo");
                    prop_assert_eq!(undone.project(), &back.project);
                    prop_assert_eq!(undone.position(), back.position);
                    undone.dispatch(&Command::Redo).expect("redo");
                    prop_assert_eq!(undone.project(), after.project());
                    // 段と段のあいだの状態は、もうどの段でもない。
                    all.truncate(all.len() - hands);
                    all.push(known(&session, hands > 0));
                    continue;
                }
            }
            let by_hand = matches!(step, Step::Turn(..) | Step::Both(..));
            // 合言葉でまとまった段は、1 つの段。
            let mut before = session.clone();
            before.dispatch(&Command::Undo).expect("undo");
            while all.last().is_some_and(|own| own.position != before.position()) {
                all.pop();
            }
            all.push(known(&session, by_hand));
        }
        // 端から端まで戻って、やり直す。
        let end = session.project().clone();
        let mut count = 0;
        while session.dispatch(&Command::Undo).is_ok() {
            count += 1;
        }
        prop_assert_eq!(session.project(), &Project::default());
        for _ in 0..count {
            session.dispatch(&Command::Redo).expect("redo");
        }
        prop_assert_eq!(session.project(), &end);
    }
}

#[test]
fn turns_of_a_long_touch_leave_one_change_for_each_knob() {
    let mut session = session();
    let since = session.position();
    let before = session.project().clone();
    for value in 0..2_000_u16 {
        let value = f32::from(value) / 2_000.0;
        session
            .dispatch(&turn(usize::from(value > 0.5), value))
            .expect("turn");
    }
    let long = session.history_bytes();
    session.draw(&line(0, 0.5), since).expect("draw");
    assert!(session.history_bytes() < long / 100);
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(session.project(), &before);
}

#[test]
fn only_a_line_can_be_drawn() {
    let mut session = session();
    let since = session.position();
    let before = session.clone();
    let wrong = [turn(0, 0.5), Command::Undo, Command::TransportStart];
    for command in wrong {
        assert_eq!(session.draw(&command, since), Err(CommandError::NotAnEdit));
    }
    assert!(session.draw(&line(0, 9.0), since).is_err());
    assert_eq!(session, before);
}
