//! ノートの形を変えるコマンド (`notes-transform`、#281): 軸、反対の変え方で戻ること、断り方。

#![cfg(test)]

use aoto_core::{
    Beats, ClipRef, Command, CommandError, NewNote, Note, NoteTransform, NotesRef, Ref, Session,
    TrackRef, ValueError, MAX_CLIP_BEATS, TICKS_PER_BEAT,
};
use proptest::prelude::*;

const TRACK: TrackRef = Ref::Position(1);

/// ノートの、音程・始まり・長さ (時間は tick)。
type OnTicks = (u8, u64, u64);

fn beats(ticks: u64) -> f64 {
    ticks as f64 / TICKS_PER_BEAT as f64
}

fn ticks(beats: f64) -> u64 {
    Beats::from_f64(beats).expect("beats").ticks()
}

const fn new(pitch: u8, start: f64, length: f64) -> NewNote {
    NewNote {
        pitch,
        start,
        length,
        velocity: 100,
    }
}

/// 長さ `length` 拍のクリップ 1 つに、`notes` を並べたもの。
fn stage(length: f64, notes: Vec<NewNote>) -> (Session, ClipRef) {
    let (mut session, scene) = (Session::default(), ClipRef::from(1));
    let commands = [
        Command::TrackAdd { name: "A".into() },
        Command::SceneAdd { name: "S".into() },
        Command::ClipSet {
            track: TRACK,
            scene: 1.into(),
            name: "riff".into(),
        },
        Command::ClipSetLength {
            track: TRACK,
            scene,
            beats: length,
        },
        Command::NotesAdd {
            track: TRACK,
            scene,
            notes,
        },
    ];
    session.transact(&commands, None, None).expect("stage");
    (session, scene)
}

fn notes(session: &Session) -> &[Note] {
    let clip = session.project().tracks[0].clips[0].as_ref();
    clip.expect("clip").notes()
}

fn change(scene: ClipRef, notes: NotesRef, how: NoteTransform) -> Command {
    Command::NotesTransform {
        track: TRACK,
        scene,
        notes,
        how,
    }
}

/// 選んだノート (`chosen` の印) の番号の並び。
fn these(chosen: &[bool]) -> NotesRef {
    let numbers = (1..).zip(chosen).filter(|(_, own)| **own);
    NotesRef::These(numbers.map(|(number, _)| Ref::Position(number)).collect())
}

/// どんな tick の上のノートと、選んだ印 (少なくとも 1 つ)。
fn on_ticks() -> impl Strategy<Value = (Vec<OnTicks>, Vec<bool>)> {
    let time = |most: u64| prop_oneof![1 => 0..most, 1 => (0..most / 1_209_600).prop_map(|own| own * 1_209_600)];
    let one = (
        0u8..128,
        time(TICKS_PER_BEAT * 64),
        time(TICKS_PER_BEAT * 8),
    )
        .prop_map(|(pitch, start, length)| (pitch, start, length.max(1)));
    prop::collection::vec((one, any::<bool>()), 1..9).prop_map(|both| {
        let (notes, mut chosen): (Vec<_>, Vec<_>) = both.into_iter().unzip();
        chosen[0] = true;
        (notes, chosen)
    })
}

fn placed(notes: &[OnTicks]) -> Vec<NewNote> {
    let one = |(pitch, start, length): &OnTicks| new(*pitch, beats(*start), beats(*length));
    notes.iter().map(one).collect()
}

/// いまのノートを、もとの書き方で。
fn as_ticks(session: &Session) -> Vec<OnTicks> {
    let one = |own: &Note| (own.pitch, ticks(own.start), ticks(own.length));
    notes(session).iter().map(one).collect()
}

/// 反対の変え方。
const fn back(how: NoteTransform) -> NoteTransform {
    match how {
        NoteTransform::Double => NoteTransform::Halve,
        NoteTransform::Halve => NoteTransform::Double,
        NoteTransform::Reverse => NoteTransform::Reverse,
        NoteTransform::Invert => NoteTransform::Invert,
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どの変え方も、決まりを整数で書いたとおり。選んでいないノートは変わらない。
    #[test]
    fn every_kind_is_the_rule_written_in_whole_ticks(
        (own, chosen) in on_ticks(),
        how in prop::sample::select(NoteTransform::ALL.to_vec()),
    ) {
        let picked: Vec<OnTicks> = own.iter().zip(&chosen).filter(|(_, own)| **own).map(|(own, _)| *own).collect();
        let first = picked.iter().map(|own| own.1).min().expect("first");
        let last = picked.iter().map(|own| own.1 + own.2).max().expect("last");
        let low = picked.iter().map(|own| own.0).min().expect("low");
        let high = picked.iter().map(|own| own.0).max().expect("high");
        let half = |ticks: u64| ticks / 2 + ticks % 2;
        let expected: Vec<OnTicks> = own.iter().zip(&chosen).map(|(own, chosen)| {
            let (pitch, start, length) = *own;
            match how {
                _ if !chosen => *own,
                NoteTransform::Double => (pitch, start * 2 - first, length * 2),
                NoteTransform::Halve => (pitch, first + half(start - first), half(length)),
                NoteTransform::Reverse => (pitch, first + last - start - length, length),
                NoteTransform::Invert => (low + (high - pitch), start, length),
            }
        }).collect();
        let (mut session, scene) = stage(MAX_CLIP_BEATS, placed(&own));
        session.dispatch(&change(scene, these(&chosen), how)).expect("transform");
        prop_assert_eq!(as_ticks(&session), expected);
    }

    /// 2 倍にして半分、2 度の逆順、2 度の反転は、ビットまでもとのノート。半分にして 2 倍も、割り切れるなら同じ。
    /// どれも Undo 1 回で戻る。
    #[test]
    fn the_opposite_kind_gives_the_same_notes_to_the_bit(
        (own, chosen) in on_ticks(),
        how in prop::sample::select(NoteTransform::ALL.to_vec()),
    ) {
        let even = |own: &OnTicks| (own.0, own.1 / 2 * 2, (own.2 / 2 * 2).max(2));
        let own: Vec<OnTicks> = if how == NoteTransform::Halve { own.iter().map(even).collect() } else { own };
        let (mut session, scene) = stage(MAX_CLIP_BEATS, placed(&own));
        let before = notes(&session).to_vec();
        session.dispatch(&change(scene, these(&chosen), how)).expect("there");
        let there = notes(&session).to_vec();
        session.dispatch(&change(scene, these(&chosen), back(how))).expect("back");
        prop_assert_eq!(notes(&session), &before[..]);
        if there != before {
            session.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(notes(&session), &there[..]);
            session.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(notes(&session), &before[..]);
        }
    }

    /// tick に乗らない小数でも、行って戻ると、同じ tick。何度くり返しても、ずれは積もらない。
    #[test]
    fn notes_between_the_ticks_do_not_drift(
        own in prop::collection::vec((0u8..128, 0.0f64..64.0, 1e-9f64..8.0), 1..9),
        how in prop::sample::select(vec![NoteTransform::Double, NoteTransform::Reverse, NoteTransform::Invert]),
        times in 1usize..5,
    ) {
        let own = own.into_iter().map(|(pitch, start, length)| new(pitch, start, length));
        let (mut session, scene) = stage(MAX_CLIP_BEATS, own.collect());
        let before: Vec<OnTicks> = as_ticks(&session).into_iter().map(|own| (own.0, own.1, own.2.max(1))).collect();
        for _ in 0..times {
            session.dispatch(&change(scene, NotesRef::All, how)).expect("there");
            session.dispatch(&change(scene, NotesRef::All, back(how))).expect("back");
        }
        let after: Vec<OnTicks> = as_ticks(&session).into_iter().map(|own| (own.0, own.1, own.2.max(1))).collect();
        prop_assert_eq!(after, before);
    }

    /// 1 つでもクリップの外に出るなら、全体を断り、何も変えない。出ないなら、通る。
    #[test]
    fn one_note_outside_refuses_the_whole(
        (own, chosen) in on_ticks(),
        length in 1u64..130,
        how in prop::sample::select(NoteTransform::ALL.to_vec()),
    ) {
        let end = length * TICKS_PER_BEAT;
        let own: Vec<OnTicks> = own.iter().map(|own| (own.0, own.1.min(end - 1), own.2)).collect();
        let (mut wide, scene) = stage(MAX_CLIP_BEATS, placed(&own));
        wide.dispatch(&change(scene, these(&chosen), how)).expect("wide");
        let fits = as_ticks(&wide).iter().all(|own| own.1 < end);
        let (mut session, scene) = stage(length as f64, placed(&own));
        let before = serde_json::to_string(&session).expect("json");
        let done = session.dispatch(&change(scene, these(&chosen), how));
        prop_assert_eq!(done.is_ok(), fits, "{:?}", done);
        if !fits {
            prop_assert_eq!(serde_json::to_string(&session).expect("json"), before);
        }
    }
}

#[test]
fn the_axis_is_the_first_start_the_whole_span_and_the_outer_pitches() {
    let own = || vec![new(60, 1.0, 0.5), new(64, 1.5, 1.0), new(69, 3.0, 1.0)];
    let after = |how| {
        let (mut session, scene) = stage(8.0, own());
        session
            .dispatch(&change(scene, NotesRef::All, how))
            .expect("transform");
        let one = |own: &Note| (own.pitch, own.start, own.length);
        notes(&session).iter().map(one).collect::<Vec<_>>()
    };
    let double = [(60, 1.0, 1.0), (64, 2.0, 2.0), (69, 5.0, 2.0)];
    let halve = [(60, 1.0, 0.25), (64, 1.25, 0.5), (69, 2.0, 0.5)];
    let reverse = [(60, 3.5, 0.5), (64, 2.5, 1.0), (69, 1.0, 1.0)];
    let invert = [(69, 1.0, 0.5), (65, 1.5, 1.0), (60, 3.0, 1.0)];
    assert_eq!(after(NoteTransform::Double), double);
    assert_eq!(after(NoteTransform::Halve), halve);
    assert_eq!(after(NoteTransform::Reverse), reverse);
    assert_eq!(after(NoteTransform::Invert), invert);
}

#[test]
fn a_refusal_names_the_note_that_would_leave() {
    let (mut session, scene) = stage(4.0, vec![new(60, 0.0, 1.0), new(62, 2.0, 1.0)]);
    let all = change(scene, NotesRef::All, NoteTransform::Double);
    let error = session.dispatch(&all).expect_err("refused");
    let CommandError::InvalidValue(ValueError::Note { number, why, .. }) = error else {
        panic!("{error}");
    };
    assert_eq!((number, *why), (2, ValueError::NoteStart));
}

/// tick に乗らない値も、動かないところ (2 倍の軸、逆順の長さ、反転の時間) では、ビットまでそのまま。
#[test]
fn a_value_that_does_not_move_keeps_its_bits() {
    let (start, length) = (0.123_456_789_123, 0.765_432_198_765);
    let grid = |beats: f64| self::beats(ticks(beats)).to_bits();
    assert!(grid(start) != start.to_bits() && grid(length) != length.to_bits());
    for (how, moves) in [
        (NoteTransform::Double, [false, true]),
        (NoteTransform::Halve, [false, true]),
        (NoteTransform::Reverse, [true, false]),
        (NoteTransform::Invert, [false, false]),
    ] {
        let own = vec![new(60, start, length), new(64, 2.0, 1.0)];
        let (mut session, scene) = stage(8.0, own);
        let all = change(scene, NotesRef::All, how);
        session.dispatch(&all).expect("transform");
        let now = &notes(&session)[0];
        let moved = [(now.start, start), (now.length, length)];
        let moved = moved.map(|(now, was)| now.to_bits() != was.to_bits());
        assert_eq!(moved, moves, "{how}");
    }
}
