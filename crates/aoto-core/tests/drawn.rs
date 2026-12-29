//! つまみの動きを書いた線は、触り始めてからのつまみの書き換えと合わせて、Undo の 1 段になる ([`Session::draw`])。

#![cfg(test)]

use std::collections::BTreeMap;

use aoto_core::{Command, CommandError, Drawn, EnvelopeTarget, MixParam, Position, Session};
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

fn lines(own: impl IntoIterator<Item = (Command, Position)>) -> Vec<Drawn> {
    let own = own.into_iter();
    own.map(|(command, since)| Drawn { command, since })
        .collect()
}

#[derive(Debug, Clone)]
enum Step {
    Turn(usize, u8, Option<u8>),
    Both(u8, Option<u8>),
    /// どのつまみの線を、何段か前の位置から。
    Draw(Vec<(usize, usize)>, u8),
    /// だれかが線を直した。
    Line(usize, u8),
    Rename(u8),
}

fn step() -> impl Strategy<Value = Step> {
    let key = || prop::option::of(0_u8..2);
    let ago = || 0_usize..6;
    let knobs = prop_oneof![
        2 => (0_usize..2, ago()).prop_map(|own| vec![own]),
        1 => (ago(), ago()).prop_map(|(a, b)| vec![(0, a), (1, b)]),
    ];
    prop_oneof![
        6 => (0_usize..2, 0_u8..5, key()).prop_map(|(knob, value, key)| Step::Turn(knob, value, key)),
        2 => (0_u8..5, key()).prop_map(|(value, key)| Step::Both(value, key)),
        3 => (knobs, 0_u8..5).prop_map(|(knobs, value)| Step::Draw(knobs, value)),
        2 => (0_usize..2, 0_u8..5).prop_map(|(knob, value)| Step::Line(knob, value)),
        1 => (0_u8..3).prop_map(Step::Rename),
    ]
}

/// 変わりうるもの 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Value(usize),
    Line(usize),
    Name,
}

/// すべての値を、文字で。
type State = BTreeMap<Part, String>;

fn state(session: &Session) -> State {
    let track = &session.project().tracks[0];
    let clip = track.clips[0].as_ref().expect("clip");
    let mut own = State::from([(Part::Name, track.name.clone())]);
    for (knob, param) in PARAMS.into_iter().enumerate() {
        own.insert(Part::Value(knob), track.strip.get(param).to_string());
        let line = clip.envelope(EnvelopeTarget::TrackMix { param });
        let line = line.map(|own| own.points[0].value);
        own.insert(Part::Line(knob), format!("{line:?}"));
    }
    own
}

/// 単純な履歴: 段ごとに、変えたものと、変える前の値。
struct Model {
    start: State,
    /// 段のあとの位置と、変えたものの、変えたあとの値。
    steps: Vec<(Position, State)>,
}

impl Model {
    /// 段を、頭から `count` 個当てた状態。
    fn after(&self, count: usize) -> State {
        let mut own = self.start.clone();
        for (_, step) in &self.steps[..count] {
            own.extend(step.clone());
        }
        own
    }

    /// いちばん新しい段から、いちばん古い段まで 1 つずつ戻り、1 つずつやり直す。どこでも、段を頭から当てた状態と同じ。
    fn check(&self, session: &Session) -> Result<(), TestCaseError> {
        let mut own = session.clone();
        let count = self.steps.len();
        prop_assert_eq!(state(&own), self.after(count));
        prop_assert_eq!(own.undo_depth(), count + SETUP);
        for left in (0..count).rev() {
            own.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(state(&own), self.after(left), "{} 段に戻る", left);
        }
        for done in 1..=count {
            own.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(state(&own), self.after(done), "{} 段までやり直す", done);
        }
        prop_assert_eq!(own.project(), session.project());
        prop_assert_eq!(own.position(), session.position());
        Ok(())
    }
}

/// [`session`] の段の数。
const SETUP: usize = 3;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn a_line_and_the_turns_of_its_knob_are_one_step(steps in prop::collection::vec(step(), 1..25)) {
        let mut session = session();
        let origin = session.position();
        let mut model = Model { start: state(&session), steps: Vec::new() };
        for step in steps {
            let gesture = |key: Option<u8>| key.map(|key| format!("g{key}"));
            // 線にしたつまみと、触り始めの位置。
            let mut drawn = Vec::new();
            let touched = match &step {
                Step::Turn(knob, ..) => vec![Part::Value(*knob)],
                Step::Both(..) => vec![Part::Value(0), Part::Value(1)],
                Step::Line(knob, _) => vec![Part::Line(*knob)],
                Step::Rename(_) => vec![Part::Name],
                Step::Draw(knobs, ..) => knobs.iter().map(|own| Part::Line(own.0)).collect(),
            };
            let (before, position) = (state(&session), session.position());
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
                Step::Rename(name) => {
                    let name = format!("n{name}");
                    session.dispatch(&Command::TrackRename { track: 1.into(), name }).expect("name");
                }
                Step::Draw(knobs, value) => {
                    for (knob, ago) in knobs {
                        let from = model.steps.len().checked_sub(ago + 1);
                        drawn.push((knob, from.map_or(origin, |from| model.steps[from].0)));
                    }
                    let own = drawn.iter().map(|(knob, since)| (line(*knob, f32::from(value) / 10.0), *since));
                    session.draw(&lines(own)).expect("draw");
                }
            }
            let now = state(&session);
            // 何も変えず、集めるものもなければ、段は増えない。
            if session.position() == position {
                prop_assert_eq!(&now, &before);
                model.check(&session)?;
                continue;
            }
            // 同じ線を書き直しても、線はこの段のものにならない。
            let changed = |part: &Part, value: &String| touched.contains(part) && before.get(part) != Some(value);
            let mut own: State = now.into_iter().filter(|(part, value)| changed(part, value)).collect();
            // 線にしたつまみの、触り始めてからの値は、この段のものになる。
            for (knob, since) in &drawn {
                let mut back = model.steps.len();
                while back > 0 && model.steps[back - 1].0 != *since && !model.steps[back - 1].1.contains_key(&Part::Name) {
                    back -= 1;
                    if let Some(value) = model.steps[back].1.remove(&Part::Value(*knob)) {
                        own.entry(Part::Value(*knob)).or_insert(value);
                    }
                }
            }
            // 何も残らなかった段は、もうない。合言葉でまとまった段は、1 つの段。
            if !drawn.is_empty() {
                model.steps.retain(|(_, step)| !step.is_empty());
                // 触っていたあいだに動いて、はじめの値に戻ったつまみは、段のものにならない。
                let from = model.after(model.steps.len());
                own.retain(|part, value| from.get(part) != Some(value));
            }
            if session.undo_depth() == SETUP + model.steps.len() && !drawn.is_empty() {
                // 集めたつまみが、触る前の値に戻っていて、線も変わらなかった。段は残らず、あいだの段は、新しい位置になる。
                if let Some(last) = model.steps.last_mut() {
                    last.0 = session.position();
                } else {
                    prop_assert_eq!(session.position(), origin);
                }
                model.check(&session)?;
                continue;
            }
            if session.undo_depth() == SETUP + model.steps.len() {
                own = model.steps.pop().expect("a step").1.into_iter().chain(own).collect();
            }
            model.steps.push((session.position(), own));
            model.check(&session)?;
        }
    }
}

/// つまみを掴んでいるあいだに、だれかが同じ線を直した: 値は、書いた線と一緒に戻り、直した線は自分の段のまま。
#[test]
fn a_line_edited_by_hand_during_the_touch_stays_a_step_of_its_own() {
    let mut session = session();
    let since = session.position();
    let mut states = vec![state(&session)];
    session.dispatch(&turn(0, 0.8)).expect("turn");
    session.dispatch(&line(0, 0.1)).expect("line");
    session.draw(&lines([(line(0, 0.8), since)])).expect("draw");
    let end = state(&session);
    // 直した線だけがあって、値は触る前。
    let mut edited = states[0].clone();
    edited.insert(Part::Line(0), end[&Part::Line(0)].replace("0.8", "0.1"));
    states.extend([edited, end]);
    for own in states.iter().rev().skip(1) {
        session.dispatch(&Command::Undo).expect("undo");
        assert_eq!(&state(&session), own);
    }
    for own in &states[1..] {
        session.dispatch(&Command::Redo).expect("redo");
        assert_eq!(&state(&session), own);
    }
}

/// 触って、はじめの値に戻し、線も変わらなかった: 段は残らない。触る前からある段は、番号もそのまま (保存した位置のまま)。
/// 触っていたあいだの段は、値の抜けた違う状態になったので、新しい番号になる。
#[test]
fn a_touch_that_comes_back_leaves_no_step_and_numbers_only_what_it_changed() {
    let mut session = session();
    session.dispatch(&line(0, 0.5)).expect("line");
    let since = session.position();
    let start = session.project().clone();
    session.dispatch(&turn(0, 0.8)).expect("turn");
    session.dispatch(&turn(0, 0.0)).expect("back");
    session.draw(&lines([(line(0, 0.5), since)])).expect("draw");
    assert_eq!(session.position(), since);
    assert_eq!(session.project(), &start);

    session.dispatch(&turn(0, 0.8)).expect("turn");
    session.dispatch(&turn(1, 3.0)).expect("another knob");
    let other = session.position();
    session.dispatch(&turn(0, 0.0)).expect("back");
    session.draw(&lines([(line(0, 0.5), since)])).expect("draw");
    assert_ne!(session.position(), other);
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(session.position(), since);
    assert_eq!(session.project(), &start);
}

#[test]
fn turns_of_a_long_touch_leave_one_change_for_each_knob() {
    let mut session = session();
    let since = session.position();
    let before = session.project().clone();
    for value in 0..2_000_u16 {
        let value = f32::from(value) / 2_000.0;
        session.dispatch(&turn(0, value)).expect("turn");
    }
    let long = session.history_bytes();
    session.draw(&lines([(line(0, 0.5), since)])).expect("draw");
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
        let refused = session.draw(&lines([(line(0, 0.5), since), (command, since)]));
        assert_eq!(refused, Err(CommandError::NotAnEdit));
    }
    assert!(session.draw(&lines([(line(0, 9.0), since)])).is_err());
    assert_eq!(session.draw(&[]), Err(CommandError::EmptyBatch));
    assert_eq!(session, before);
}
