//! いくつものノートをまとめて直すコマンド (#267): 1 つずつのコマンドとの一致、断り方、間隔。
//!
//! どの性質も、スロットのクリップと、曲の上のクリップの両方で見る。

#![cfg(test)]

use aoto_core::{
    Clip, ClipRef, Command, CommandError, Note, NoteRef, NotesRef, Ref, Session, TrackRef,
    MAX_CLIP_BEATS,
};
use proptest::prelude::*;

const TRACK: TrackRef = Ref::Position(1);

/// 置くノート 1 つ。
#[derive(Debug, Clone, Copy)]
struct NewNote {
    pitch: u8,
    start: f64,
    length: f64,
    velocity: u8,
}

/// 拍の刻み (2 の 20 乗分の 1)。この格子の上の数は、足しても引いても丸まらない。
const FINE: f64 = 1.0 / (1u32 << 20) as f64;

/// 見る場所 1 つ。
#[derive(Debug, Clone)]
struct Stage {
    session: Session,
    scene: ClipRef,
}

impl Stage {
    /// 長さ `beats` のクリップに `notes` を並べ、`in_song` なら曲へ写して、そちらを見る。
    fn new(beats: f64, notes: &[NewNote], in_song: bool) -> Self {
        let mut session = Session::default();
        let slot = ClipRef::from(1);
        let mut commands = vec![
            Command::TrackAdd { name: "A".into() },
            Command::SceneAdd { name: "S".into() },
            Command::ClipSet {
                track: TRACK,
                scene: 1.into(),
                name: "riff".into(),
            },
            Command::ClipSetLength {
                track: TRACK,
                scene: slot,
                beats,
            },
        ];
        commands.extend(notes.iter().map(|note| single_add(slot, *note)));
        if in_song {
            commands.push(Command::ArrangeAdd {
                track: TRACK,
                scene: slot,
                start: 0.0.into(),
                length: Some(1.0),
            });
        }
        session.transact(&commands, None, None).expect("stage");
        let song = session.project().tracks[0].song.first();
        let scene = song.map_or(slot, |own| own.clip.id.into());
        Self { session, scene }
    }

    fn clip(&self) -> &Clip {
        let track = &self.session.project().tracks[0];
        match self.scene {
            ClipRef::Clip { clip } => &track.placement(clip).expect("placement").clip,
            ClipRef::Scene(_) => track.clips[0].as_ref().expect("clip"),
        }
    }

    fn notes(&self) -> &[Note] {
        self.clip().notes()
    }

    fn run(&mut self, command: &Command) {
        let done = self.session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }

    /// `command` を断り、何も (履歴も、次に配る ID も) 変えない。
    fn refused(&mut self, command: &Command) -> CommandError {
        let before = json(&self.session);
        let error = self.session.dispatch(command).expect_err("refused");
        assert_eq!(json(&self.session), before, "{command:?} が何かを変えた");
        error
    }

    /// 実行し、Undo 1 回で前と、Redo で後と、1 バイトも違わないことを確かめる。
    fn there_and_back(&mut self, command: &Command) {
        let project = |session: &Session| serde_json::to_string(session.project()).expect("json");
        let before = project(&self.session);
        self.run(command);
        let after = project(&self.session);
        self.run(&Command::Undo);
        assert_eq!(project(&self.session), before);
        self.run(&Command::Redo);
        assert_eq!(project(&self.session), after);
    }

    fn shift(&self, beats: f64, pitch: i16) -> Command {
        Command::NotesMove {
            track: TRACK,
            scene: self.scene,
            notes: NotesRef::All,
            beats,
            pitch,
        }
    }

    fn stretch(&self, beats: f64) -> Command {
        Command::NotesStretch {
            track: TRACK,
            scene: self.scene,
            notes: NotesRef::All,
            beats,
        }
    }
}

/// セッションの全部 (プロジェクト、履歴、次に配る ID、revision)。
fn json(session: &Session) -> String {
    serde_json::to_string(session).expect("json")
}

fn single_add(scene: ClipRef, note: NewNote) -> Command {
    Command::NoteAdd {
        track: TRACK,
        scene,
        pitch: note.pitch,
        start: note.start,
        length: note.length,
        velocity: note.velocity,
    }
}

const fn new(pitch: u8, start: f64, length: f64, velocity: u8) -> NewNote {
    NewNote {
        pitch,
        start,
        length,
        velocity,
    }
}

/// 8 拍のクリップに置けるノート。端の値も出る。始まりと長さは、[`FINE`] の格子の上。
fn note() -> impl Strategy<Value = NewNote> {
    let pitch = prop_oneof![4 => 40u8..90, 1 => prop::sample::select(vec![0u8, 1, 126, 127])];
    let velocity = prop_oneof![4 => 30u8..100, 1 => prop::sample::select(vec![1u8, 2, 126, 127])];
    let start = prop_oneof![3 => (0u32..32).prop_map(|step| step << 18), 2 => 0u32..8 << 20];
    let length = prop_oneof![3 => (1u32..9).prop_map(|step| step << 18), 2 => 1u32..4 << 20];
    (pitch, start, length, velocity).prop_map(|(pitch, start, length, velocity)| {
        new(
            pitch,
            f64::from(start) * FINE,
            f64::from(length) * FINE,
            velocity,
        )
    })
}

/// 差に書く拍。[`FINE`] の格子の上。
fn shift() -> impl Strategy<Value = f64> {
    prop_oneof![
        3 => (-8i32..9).prop_map(|step| step << 18),
        2 => -(1i32 << 20)..1 << 20,
        1 => Just(0),
    ]
    .prop_map(|step| f64::from(step) * FINE)
}

/// 8 拍のクリップと、その中の、番号と ID を混ぜて好きな順に書いたノート。
fn chosen() -> impl Strategy<Value = (Stage, NotesRef, Vec<usize>)> {
    (prop::collection::vec(note(), 1..9), any::<bool>())
        .prop_flat_map(|(notes, in_song)| {
            let all: Vec<usize> = (0..notes.len()).collect();
            let some = prop::sample::subsequence(all.clone(), 1..=all.len()).prop_shuffle();
            let by_id = prop::collection::vec(any::<bool>(), notes.len());
            (
                Just(Stage::new(8.0, &notes, in_song)),
                some,
                by_id,
                prop::bool::weighted(0.1),
            )
        })
        .prop_map(|(stage, some, by_id, all)| {
            if all {
                let every = (0..stage.notes().len()).collect();
                return (stage, NotesRef::All, every);
            }
            let named = |index: &usize| -> NoteRef {
                if by_id[*index] {
                    stage.notes()[*index].id.into()
                } else {
                    (index + 1).into()
                }
            };
            let refs = NotesRef::These(some.iter().map(named).collect());
            let mut order = some;
            order.sort_unstable();
            (stage, refs, order)
        })
}

/// まとめて直す編集 1 つを、どのノートに当てるかだけ残して選んだもの。
#[derive(Debug, Clone, Copy)]
enum Edit {
    Move(f64, i16),
    Stretch(f64),
    Velocity(i16),
    Remove,
}

fn any_edit() -> impl Strategy<Value = Edit> {
    let pitch = || prop_oneof![4 => -3i16..4, 1 => any::<i16>()];
    prop_oneof![
        (shift(), pitch()).prop_map(|(beats, pitch)| Edit::Move(beats, pitch)),
        shift().prop_map(Edit::Stretch),
        prop_oneof![4 => -9i16..10, 1 => any::<i16>()].prop_map(Edit::Velocity),
        Just(Edit::Remove),
    ]
}

impl Edit {
    fn on(self, scene: ClipRef, notes: NotesRef) -> Command {
        let track = TRACK;
        match self {
            Self::Move(beats, pitch) => Command::NotesMove {
                track,
                scene,
                notes,
                beats,
                pitch,
            },
            Self::Stretch(beats) => Command::NotesStretch {
                track,
                scene,
                notes,
                beats,
            },
            Self::Velocity(by) => Command::NotesVelocity {
                track,
                scene,
                notes,
                by,
            },
            Self::Remove => Command::NotesRemove {
                track,
                scene,
                notes,
            },
        }
    }

    /// 同じことをする、1 つずつのコマンド。`u8` に書けない値なら `None` (1 つずつでは頼めない)。
    fn single(self, scene: ClipRef, own: &Note) -> Option<Command> {
        let (track, note) = (TRACK, own.id.into());
        let sum = |value: u8, by: i16| u8::try_from(i32::from(value) + i32::from(by)).ok();
        Some(match self {
            Self::Move(beats, pitch) => Command::NoteMove {
                track,
                scene,
                note,
                pitch: sum(own.pitch, pitch)?,
                start: own.start + beats,
            },
            Self::Stretch(beats) => Command::NoteSetLength {
                track,
                scene,
                note,
                length: own.length + beats,
            },
            Self::Velocity(by) => Command::NoteSetVelocity {
                track,
                scene,
                note,
                velocity: sum(own.velocity, by)?,
            },
            Self::Remove => Command::NoteRemove { track, scene, note },
        })
    }
}

proptest! {
    /// まとめて直すのは、1 つずつのコマンドを、ID で名指しして 1 段にまとめたのと同じ: プロジェクトも、履歴も、配った ID も。
    /// 1 つずつのどれかが通らなければ、まとめても通らない。
    #[test]
    fn an_edit_of_several_notes_is_the_batch_of_the_single_ones(
        (mut stage, notes, order) in chosen(),
        edit in any_edit(),
    ) {
        let mut singles: Option<Vec<Command>> = order
            .iter()
            .map(|index| edit.single(stage.scene, &stage.notes()[*index]))
            .collect();
        if let (Edit::Remove, Some(singles)) = (edit, &mut singles) {
            singles.reverse(); // うしろから消す: 履歴の並びまで同じになる。
        }
        let mut other = stage.session.clone();
        let passed = singles.is_some_and(|singles| other.transact(&singles, None, None).is_ok());
        let command = edit.on(stage.scene, notes);
        if passed {
            stage.there_and_back(&command);
            other.dispatch(&Command::Undo).expect("undo");
            other.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(json(&stage.session), json(&other));
        } else {
            stage.refused(&command);
        }
    }

    /// 並びのどこに 1 つ、ないノートか 2 度めのノートがあっても、何も変わらない。
    #[test]
    fn one_bad_name_anywhere_changes_nothing(
        (mut stage, notes, order) in chosen(),
        edit in any_edit(),
        bad in 0usize..5,
        at in any::<prop::sample::Index>(),
    ) {
        let NotesRef::These(mut named) = notes else { return Ok(()) };
        let (count, twice) = (stage.notes().len(), order[at.index(order.len())]);
        let clip = stage.clip().id.get();
        let elsewhere = serde_json::from_value(serde_json::json!({ "id": clip })).expect("ref");
        let bad: NoteRef = [
            0.into(),
            (count + 1).into(),
            elsewhere,
            (twice + 1).into(),
            stage.notes()[twice].id.into(),
        ][bad];
        named.insert(at.index(named.len() + 1), bad);
        let command = edit.on(stage.scene, NotesRef::These(named));
        // 名指しの誤りか、値が先に範囲の外に出たか。どちらでも、何も変えない。
        stage.refused(&command);
    }

    /// 2 のべきの格子の上なら、動かして戻すとビットまで同じで、ノートどうしの間隔も変わらない。
    #[test]
    fn moving_or_stretching_there_and_back_is_exact_on_binary_beats(
        (mut stage, _, _) in chosen(),
        by in shift(),
        pitch in -5i16..6,
    ) {
        let before = stage.notes().to_vec();
        if stage.session.dispatch(&stage.shift(by, pitch)).is_ok() {
            for pair in before.iter().zip(stage.notes()).collect::<Vec<_>>().windows(2) {
                let [(a, moved_a), (b, moved_b)] = pair else { unreachable!() };
                let apart = |a: &Note, b: &Note| (
                    (b.start - a.start).to_bits(),
                    i16::from(b.pitch) - i16::from(a.pitch),
                );
                prop_assert_eq!(apart(a, b), apart(moved_a, moved_b));
            }
            stage.run(&stage.shift(-by, -pitch));
            prop_assert_eq!(stage.notes(), &before[..]);
        }
        if stage.session.dispatch(&stage.stretch(by)).is_ok() {
            stage.run(&stage.stretch(-by));
            prop_assert_eq!(stage.notes(), &before[..]);
        }
    }

    /// それ以外の数 (3 連符など) では、足すたびに丸まる。1024 拍までのクリップで、行って戻っても 2 の 42 乗分の 1 拍より近い。
    #[test]
    fn elsewhere_the_way_back_is_off_by_rounding_only(
        starts in prop::collection::vec(0.0f64..1024.0, 1..9),
        by in -1024.0f64..1024.0,
        in_song in any::<bool>(),
    ) {
        let notes: Vec<NewNote> = starts.iter().map(|start| new(60, *start, 1.0, 100)).collect();
        let mut stage = Stage::new(MAX_CLIP_BEATS, &notes, in_song);
        let there = stage.session.dispatch(&stage.shift(by, 0));
        // 戻るときに丸めで 0 より前へ出るのも、正しく断られる。
        if there.is_ok() && stage.session.dispatch(&stage.shift(-by, 0)).is_ok() {
            for (start, now) in starts.iter().zip(stage.notes()) {
                prop_assert!((now.start - start).abs() <= (0.5f64).powi(42), "{start} {}", now.start);
            }
        }
    }
}

/// 何を直すかが空なら、理由を言って断る。`all` で指したクリップが空なのは、並びが空なのとは別の理由。
#[test]
fn naming_nothing_is_refused_in_its_own_words() {
    for in_song in [false, true] {
        let mut stage = Stage::new(4.0, &[], in_song);
        let (track, scene) = (TRACK, stage.scene);
        let edits = [
            Edit::Move(0.0, 0),
            Edit::Stretch(0.0),
            Edit::Velocity(0),
            Edit::Remove,
        ];
        for edit in edits {
            let error = stage.refused(&edit.on(scene, NotesRef::All));
            assert_eq!(error, CommandError::NothingToEdit { track, scene });
            let error = stage.refused(&edit.on(scene, NotesRef::These(Vec::new())));
            assert_eq!(error, CommandError::NoNotesNamed);
        }
    }
}

/// 1 つでも範囲の外に出れば、端で止めずに断り、どのノートかを言う。
#[test]
fn a_value_out_of_range_is_refused_and_names_the_note() {
    let notes = [new(60, 0.0, 1.0, 100), new(126, 3.0, 0.5, 5)];
    let mut stage = Stage::new(4.0, &notes, false);
    let scene = stage.scene;
    for (edit, named) in [
        (Edit::Move(1.0, 0), "note 2: note start"),
        (Edit::Move(-0.5, 0), "note 1: note start"),
        (Edit::Move(f64::NAN, 0), "note 1: note start"),
        (Edit::Move(0.0, 2), "note 2: pitch"),
        (Edit::Move(0.0, i16::MIN), "note 1: pitch"),
        (Edit::Stretch(-0.5), "note 2: note length"),
        (Edit::Velocity(28), "note 1: velocity"),
        (Edit::Velocity(-5), "note 2: velocity"),
    ] {
        let error = stage.refused(&edit.on(scene, NotesRef::All)).to_string();
        assert!(error.contains(named), "{edit:?}: {error}");
    }
}

/// 指し方は、CLI の書き方でも JSON でも往復する。省いた差は 0。
#[test]
fn the_words_and_the_json_say_the_same() {
    let words: NotesRef = "1,id:17,3".parse().expect("notes");
    assert_eq!(words.to_string(), "1,id:17,3");
    let json = r#"[1,{"id":17},3]"#;
    assert_eq!(serde_json::to_string(&words).expect("json"), json);
    assert_eq!(serde_json::from_str::<NotesRef>(json).expect("json"), words);
    assert_eq!("all".parse(), Ok(NotesRef::All));
    assert_eq!(NotesRef::All.to_string(), "all");
    assert_eq!(
        serde_json::to_string(&NotesRef::All).expect("json"),
        r#""all""#
    );
    assert_eq!(
        serde_json::from_str::<NotesRef>(r#""all""#).expect("json"),
        NotesRef::All
    );
    assert_eq!("".parse(), Ok(NotesRef::These(Vec::new())));
    for wrong in ["1,", "1, 2", "every", "all,1", "1;2"] {
        let error = wrong.parse::<NotesRef>().expect_err(wrong).to_string();
        assert!(error.contains("separated by commas, or all"), "{error}");
    }
    for wrong in [r#""every""#, r#"{"id":1}"#, "1", r#"["1"]"#] {
        serde_json::from_str::<NotesRef>(wrong).expect_err(wrong);
    }
    let json = r#"{"type":"notes_move","track":1,"scene":1,"notes":"all"}"#;
    let still = Stage::new(4.0, &[], false).shift(0.0, 0);
    assert_eq!(serde_json::from_str::<Command>(json).expect("json"), still);
}
