//! いくつものノートをまとめて直すコマンド (#267): 1 つずつのコマンドとの一致、断り方、間隔、格子、上限。
//!
//! どの性質も、スロットのクリップと、曲の上のクリップの両方で見る。

#![cfg(test)]

use aoto_core::{
    Clip, ClipRef, Command, CommandError, NewNote, Note, NoteRef, NotesRef, QuantizeGrid, Ref,
    Session, TrackRef, MAX_CLIP_BEATS, MAX_NOTES_PER_CLIP, MAX_PARTS, TICKS_PER_BEAT,
};
use proptest::prelude::*;

const TRACK: TrackRef = Ref::Position(1);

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
        if after == before {
            return; // 何も変えない編集は、段にならない。
        }
        self.run(&Command::Undo);
        assert_eq!(project(&self.session), before);
        self.run(&Command::Redo);
        assert_eq!(project(&self.session), after);
    }

    fn add(&self, notes: Vec<NewNote>) -> Command {
        Command::NotesAdd {
            track: TRACK,
            scene: self.scene,
            notes,
        }
    }

    fn quantize(&self, grid: QuantizeGrid, amount: f64, ends: bool) -> Command {
        Command::NotesQuantize {
            track: TRACK,
            scene: self.scene,
            notes: NotesRef::All,
            grid,
            amount,
            ends,
        }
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

/// まとめて直す編集 1 つ (足す・寄せるのほか) を、どのノートに当てるかだけ残して選んだもの。
#[derive(Debug, Clone, Copy)]
enum Edit {
    Move(f64, i16),
    Stretch(f64),
    Velocity(i16),
    Remove,
    Copy(f64, i16),
}

fn any_edit() -> impl Strategy<Value = Edit> {
    let pitch = || prop_oneof![4 => -3i16..4, 1 => any::<i16>()];
    prop_oneof![
        (shift(), pitch()).prop_map(|(beats, pitch)| Edit::Move(beats, pitch)),
        shift().prop_map(Edit::Stretch),
        prop_oneof![4 => -9i16..10, 1 => any::<i16>()].prop_map(Edit::Velocity),
        Just(Edit::Remove),
        (shift(), pitch()).prop_map(|(beats, pitch)| Edit::Copy(beats, pitch)),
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
            Self::Copy(beats, pitch) => Command::NotesCopy {
                track,
                scene,
                notes,
                beats,
                pitch,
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
            Self::Copy(beats, pitch) => single_add(
                scene,
                new(
                    sum(own.pitch, pitch)?,
                    own.start + beats,
                    own.length,
                    own.velocity,
                ),
            ),
        })
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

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
        let before = other.project().clone();
        let passed = singles.is_some_and(|singles| other.transact(&singles, None, None).is_ok());
        let command = edit.on(stage.scene, notes);
        if passed {
            stage.there_and_back(&command);
            if other.project() != &before {
                other.dispatch(&Command::Undo).expect("undo");
                other.dispatch(&Command::Redo).expect("redo");
            }
            prop_assert_eq!(json(&stage.session), json(&other));
        } else {
            stage.refused(&command);
        }
    }

    /// 足すのも同じ。書いた順に、末尾に並ぶ。
    #[test]
    fn adding_several_notes_is_the_batch_of_adding_each(
        (mut stage, _, _) in chosen(),
        notes in prop::collection::vec(
            prop_oneof![9 => note(), 1 => Just(new(60, 8.0, 1.0, 100)), 1 => Just(new(128, 0.0, 1.0, 100))],
            1..6,
        ),
    ) {
        let singles: Vec<Command> = notes.iter().map(|own| single_add(stage.scene, *own)).collect();
        let mut other = stage.session.clone();
        let passed = other.transact(&singles, None, None).is_ok();
        let command = Command::NotesAdd { track: TRACK, scene: stage.scene, notes };
        if passed {
            stage.run(&command);
            prop_assert_eq!(json(&stage.session), json(&other));
        } else {
            stage.refused(&command);
        }
    }

    /// 並びのどこに 1 つ、ないノートか 2 度めのノートがあっても、何も変わらない。
    #[test]
    fn one_bad_name_anywhere_changes_nothing(
        (mut stage, notes, order) in chosen(),
        edit in prop_oneof![any_edit().prop_map(Some), Just(None)],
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
        let notes = NotesRef::These(named);
        let command = match edit {
            Some(edit) => edit.on(stage.scene, notes),
            None => Command::NotesQuantize {
                track: TRACK,
                scene: stage.scene,
                notes,
                grid: QuantizeGrid::Eighth,
                amount: 1.0,
                ends: false,
            },
        };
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
            // どのノートも、1 つめからの間隔が、始まりも高さも同じ。
            let apart = |notes: &[Note]| -> Vec<(u64, i16)> {
                let from = |own: &Note| (own.start - notes[0].start).to_bits();
                let above = |own: &Note| i16::from(own.pitch) - i16::from(notes[0].pitch);
                notes.iter().map(|own| (from(own), above(own))).collect()
            };
            prop_assert_eq!(apart(&before), apart(stage.notes()));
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

/// 格子の、拍での分数。
const GRIDS: [(&str, u64, u64); 11] = [
    ("1/1", 4, 1),
    ("1/2", 2, 1),
    ("1/4", 1, 1),
    ("1/8", 1, 2),
    ("1/16", 1, 4),
    ("1/32", 1, 8),
    ("1/2t", 4, 3),
    ("1/4t", 2, 3),
    ("1/8t", 1, 3),
    ("1/16t", 1, 6),
    ("1/32t", 1, 12),
];

fn grid() -> impl Strategy<Value = (QuantizeGrid, u64, u64)> {
    prop::sample::select(GRIDS.to_vec()).prop_map(|(name, beats, parts)| {
        let found = QuantizeGrid::ALL.iter().find(|own| own.name() == name);
        (*found.expect("grid"), beats, parts)
    })
}

fn beats(ticks: u64) -> f64 {
    ticks as f64 / TICKS_PER_BEAT as f64
}

/// 格子 (拍での分数つき)、クリップの長さ (tick)、ノートの始まりと長さ (tick)。
type OnTicks = ((QuantizeGrid, u64, u64), u64, Vec<(u64, u64)>);

/// 刻みに対していろいろな長さのクリップ (刻みより短いもの、刻みで割り切れないものを含む) の、tick で書いたノート (始まり、長さ)。
fn on_ticks() -> impl Strategy<Value = OnTicks> {
    grid().prop_flat_map(|grid| {
        let step = TICKS_PER_BEAT * grid.1 / grid.2;
        let length = prop_oneof![
            1 => 1..step,
            2 => step..step * 9,
            1 => (1..9u64).prop_map(move |count| count * step),
        ];
        let notes = length.prop_flat_map(move |length| {
            let start = prop_oneof![4 => 0..length, 1 => Just(length - 1)];
            let start = prop_oneof![
                4 => start,
                1 => (0..9u64).prop_map(move |half| (half * step / 2).min(length - 1)),
            ];
            let notes = prop::collection::vec((start, 1..step * 4), 1..6);
            (Just(length), notes)
        });
        (Just(grid), notes).prop_map(|(grid, (length, notes))| (grid, length, notes))
    })
}

fn stage_of(length: u64, notes: &[(u64, u64)], in_song: bool) -> Stage {
    let notes = notes
        .iter()
        .map(|(start, length)| new(60, beats(*start), beats(*length), 100));
    Stage::new(beats(length), &notes.collect::<Vec<_>>(), in_song)
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 量 1 なら、始まりは、クリップの中でいちばん近い線の、分数をいちばん近い小数にしたもの (ビットまで)。正しい線は、整数で数える。
    /// 終わりも寄せるなら、いちばん近い線で、始まりの次の線より前にはならない。
    #[test]
    fn quantising_lands_on_the_exact_fraction_of_the_nearest_line_inside(
        ((grid, whole, parts), length, notes) in on_ticks(),
        ends in any::<bool>(),
        in_song in any::<bool>(),
    ) {
        let mut stage = stage_of(length, &notes, in_song);
        stage.there_and_back(&stage.quantize(grid, 1.0, ends));
        let step = TICKS_PER_BEAT * whole / parts;
        let nearest = |ticks: u64| (2 * ticks + step) / (2 * step);
        let fraction = |lines: u64| (lines * whole) as f64 / parts as f64;
        for ((start, held), now) in notes.iter().zip(stage.notes()) {
            let line = nearest(*start);
            let line = if line * step < length { line } else { (length - 1) / step };
            prop_assert_eq!(now.start.to_bits(), fraction(line).to_bits(), "{} {}", now.start, line);
            let held = if ends {
                fraction(nearest(start + held).max(line + 1) - line)
            } else {
                beats(*held)
            };
            prop_assert_eq!(now.length.to_bits(), held.to_bits(), "{} {}", now.length, held);
        }
    }

    /// どんな小数の始まりと長さでも: 量 1 は 2 度めに何も変えず、量 0 はビットまで変えない。どの量でも、始まりはクリップの中で、
    /// もとの始まりと線のあいだにあり、空のノートはできない。
    #[test]
    fn quantising_settles_stays_inside_and_never_empties_a_note(
        length in prop_oneof![0.01f64..9.0, Just(MAX_CLIP_BEATS)],
        notes in prop::collection::vec((0.0f64..1.0, prop_oneof![1e-9f64..5.0, Just(MAX_CLIP_BEATS)]), 1..6),
        (grid, _, _) in grid(),
        amount in 0.0f64..1.0,
        ends in any::<bool>(),
        in_song in any::<bool>(),
    ) {
        let notes: Vec<NewNote> = notes
            .iter()
            .map(|(at, held)| new(60, (at * length).min(length.next_down()), *held, 100))
            .collect();
        let stage = Stage::new(length, &notes, in_song);
        let after = |stage: &Stage, amount: f64| {
            let mut stage = stage.clone();
            stage.run(&stage.quantize(grid, amount, ends));
            stage
        };
        let whole = after(&stage, 1.0);
        let twice = after(&whole, 1.0);
        prop_assert_eq!(twice.notes(), whole.notes());
        let none = after(&stage, 0.0);
        prop_assert_eq!(none.notes(), stage.notes());
        let part = after(&stage, amount);
        for ((from, to), now) in stage.notes().iter().zip(whole.notes()).zip(part.notes()) {
            prop_assert!(now.start < length && to.start < length);
            prop_assert!(now.length > 0.0 && to.length > 0.0);
            for (from, to, now) in [(from.start, to.start, now.start), (from.length, to.length, now.length)] {
                prop_assert!(from.min(to) <= now && now <= from.max(to));
                prop_assert!((now - (from + (to - from) * amount)).abs() < 1e-9);
            }
        }
    }
}

/// 刻みで割り切れない長さのクリップでは、終わりに近いノートは、中の最後の線に。刻みより短いクリップでは、頭だけ。
#[test]
fn the_last_line_inside_takes_what_would_leave_the_clip() {
    let starts = |length: f64, at: &[f64], grid: QuantizeGrid| -> Vec<f64> {
        let notes: Vec<NewNote> = at.iter().map(|at| new(60, *at, 0.1, 100)).collect();
        let mut stage = Stage::new(length, &notes, false);
        stage.run(&stage.quantize(grid, 1.0, true));
        stage.notes().iter().map(|own| own.start).collect()
    };
    let quarter = QuantizeGrid::Quarter;
    assert_eq!(starts(3.7, &[2.4, 3.4, 3.6], quarter), [2.0, 3.0, 3.0]);
    assert_eq!(starts(4.0, &[3.4, 3.6], quarter), [3.0, 3.0]);
    assert_eq!(starts(0.9, &[0.0, 0.4, 0.8], quarter), [0.0, 0.0, 0.0]);
    let triplet = QuantizeGrid::EighthTriplet;
    assert_eq!(starts(1.0, &[0.3, 0.9], triplet), [1.0 / 3.0, 2.0 / 3.0]);
}

#[test]
fn the_grids_are_the_listed_ones() {
    let names: Vec<&str> = QuantizeGrid::ALL.iter().map(|own| own.name()).collect();
    assert_eq!(names, GRIDS.map(|own| own.0));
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
            Edit::Copy(1.0, 0),
        ];
        let mut all: Vec<Command> = edits.map(|own| own.on(scene, NotesRef::All)).into();
        all.push(stage.quantize(QuantizeGrid::Eighth, 1.0, false));
        for command in &all {
            let error = stage.refused(command);
            assert_eq!(error, CommandError::NothingToEdit { track, scene });
        }
        for edit in edits {
            let error = stage.refused(&edit.on(scene, NotesRef::These(Vec::new())));
            assert_eq!(error, CommandError::NoNotesNamed);
        }
        let notes = Vec::new();
        let error = stage.refused(&Command::NotesAdd {
            track,
            scene,
            notes,
        });
        assert_eq!(error, CommandError::NoNotesNamed);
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
        (Edit::Copy(1.0, 0), "the copy of note 2: note start"),
    ] {
        let error = stage.refused(&edit.on(scene, NotesRef::All)).to_string();
        assert!(error.contains(named), "{edit:?}: {error}");
    }
    let notes = vec![new(60, 0.0, 1.0, 100), new(60, 0.0, 1.0, 0)];
    let add = Command::NotesAdd {
        track: TRACK,
        scene,
        notes,
    };
    let error = stage.refused(&add).to_string();
    assert!(error.contains("new note 2: velocity"), "{error}");
    for amount in [-0.1, 1.1, f64::NAN, f64::INFINITY] {
        stage.refused(&stage.quantize(QuantizeGrid::Eighth, amount, false));
    }
}

/// クリップ 1 つのノートの上限と、文書の全体の上限は、足すときも写すときも守られる。消すのは、いつでもできる。
#[test]
fn the_limits_hold_for_several_notes_at_once() {
    let many = |count: usize| vec![new(60, 0.0, 1.0, 100); count];
    let copy = Edit::Copy(0.0, 0);
    for in_song in [false, true] {
        let mut stage = Stage::new(4.0, &many(MAX_NOTES_PER_CLIP / 2), in_song);
        stage.refused(&stage.add(many(MAX_NOTES_PER_CLIP / 2 + 1)));
        stage.run(&copy.on(stage.scene, NotesRef::All));
        assert_eq!(stage.notes().len(), MAX_NOTES_PER_CLIP);
        stage.refused(&copy.on(stage.scene, NotesRef::These(vec![1.into()])));
        stage.refused(&stage.add(many(1)));
    }
    // 1 行めに空のクリップ、2 行めに満ちたクリップ。満ちたほうを、全体の上限の手前まで曲に並べる。
    for in_song in [false, true] {
        let mut stage = Stage::new(4.0, &[], in_song);
        let place = |start: usize| Command::ArrangeAdd {
            track: TRACK,
            scene: 2.into(),
            start: (start as f64).into(),
            length: Some(1.0),
        };
        let full = MAX_PARTS / MAX_NOTES_PER_CLIP;
        let mut commands = vec![
            Command::SceneAdd { name: "T".into() },
            Command::ClipSet {
                track: TRACK,
                scene: 2.into(),
                name: "full".into(),
            },
            Command::NotesAdd {
                track: TRACK,
                scene: 2.into(),
                notes: many(MAX_NOTES_PER_CLIP),
            },
        ];
        commands.extend((1..full).map(place));
        stage.session.transact(&commands, None, None).expect("fits");
        let left = MAX_PARTS - full * MAX_NOTES_PER_CLIP;
        let over = CommandError::TooManyParts {
            found: MAX_PARTS + 1,
        };
        assert_eq!(stage.refused(&stage.add(many(left + 1))), over);
        stage.run(&stage.add(many(left)));
        let one = copy.on(stage.scene, NotesRef::These(vec![1.into()]));
        assert_eq!(stage.refused(&one), over);
        stage.run(&Edit::Remove.on(stage.scene, NotesRef::All));
    }
}

/// 指し方と、足すノートは、CLI の書き方でも JSON でも往復する。省ける値は、決まった値になる。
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
    let note: NewNote = "60:0.5:0.25".parse().expect("note");
    assert_eq!(note, new(60, 0.5, 0.25, 100));
    assert_eq!(note.to_string().parse(), Ok(note));
    let json = r#"{"pitch":60,"start":0.5,"length":0.25}"#;
    assert_eq!(serde_json::from_str::<NewNote>(json).expect("json"), note);
    for wrong in ["60", "60:0", "60:0:1:100:1", "x:0:1", "300:0:1"] {
        wrong.parse::<NewNote>().expect_err(wrong);
    }
    let json = r#"{"type":"notes_quantize","track":1,"scene":1,"notes":"all","grid":"1/8t"}"#;
    let quantize = Stage::new(4.0, &[], false).quantize(QuantizeGrid::EighthTriplet, 1.0, false);
    assert_eq!(
        serde_json::from_str::<Command>(json).expect("json"),
        quantize
    );
}

/// 選んだノートを、同じ合言葉で続けて動かし、通った数を返す。名指しの順は、送るたびに替わる。
fn run_of_moves(
    stage: &mut Stage,
    ids: &[NoteRef],
    steps: &[(f64, i16, usize)],
    key: Option<&str>,
) -> usize {
    let mut done = 0;
    for (beats, pitch, turn) in steps {
        let mut notes = ids.to_vec();
        notes.rotate_left(turn % ids.len());
        if turn % 2 == 1 {
            notes.reverse();
        }
        let command = Command::NotesMove {
            track: TRACK,
            scene: stage.scene,
            notes: NotesRef::These(notes),
            beats: *beats,
            pitch: *pitch,
        };
        done += usize::from(stage.session.dispatch_with(&command, None, key).is_ok());
    }
    done
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 選んだノートを続けて動かした 1 段は、まとめないで動かしたのと同じところへ行き、Undo 1 回で始まりへ、Redo 1 回で終わりへ、
    /// ビットまで戻る。名指しの順が送るたびに違っても同じ。
    #[test]
    fn moving_the_same_notes_on_and_on_is_one_step(
        (mut stage, _, order) in chosen(),
        steps in prop::collection::vec((prop::sample::select(vec![0.0, 0.25, 1.0 / 3.0]), 0i16..2, 0usize..9), 1..6),
    ) {
        let ids: Vec<NoteRef> = order.iter().map(|own| stage.notes()[*own].id.into()).collect();
        // どこへでも動ける場所へ。
        stage.run(&Command::ClipSetLength { track: TRACK, scene: stage.scene, beats: 64.0 });
        let project = |stage: &Stage| serde_json::to_string(stage.session.project()).expect("json");
        let (before, depth) = (project(&stage), stage.session.undo_depth());
        let mut apart = stage.clone();
        // 音の高さの端では断られる。断られたものは、続きを切らない。
        let done = run_of_moves(&mut apart, &ids, &steps, None);
        prop_assert_eq!(run_of_moves(&mut stage, &ids, &steps, Some("notes")), done);
        prop_assume!(done > 0);
        let after = project(&stage);
        prop_assert_eq!(&after, &project(&apart));
        prop_assert_eq!(stage.session.undo_depth(), depth + usize::from(after != before));
        prop_assume!(after != before);
        // 保存して開いた履歴でも同じ。
        let mut stage = Stage { session: serde_json::from_str(&json(&stage.session)).expect("session"), scene: stage.scene };
        stage.run(&Command::Undo);
        prop_assert_eq!(&project(&stage), &before);
        stage.run(&Command::Redo);
        prop_assert_eq!(&project(&stage), &after);
    }
}

/// 強さの欄の矢印: 同じノートの強さを、同じ合言葉で続けて変えると 1 段。1 つでも、いくつでも。
#[test]
fn changing_the_strength_of_the_same_notes_on_and_on_is_one_step() {
    let note = |pitch| new(pitch, 0.0, 0.25, 100);
    let mut stage = Stage::new(8.0, &[note(60), note(62)], false);
    let start = stage.session.undo_depth();
    let (track, scene) = (TRACK, stage.scene);
    let ids: Vec<NoteRef> = stage.notes().iter().map(|own| own.id.into()).collect();
    for (index, by) in [1, 10, -3].into_iter().enumerate() {
        let notes = NotesRef::These(ids.clone());
        let several = Command::NotesVelocity {
            track,
            scene,
            notes,
            by,
        };
        stage
            .session
            .dispatch_with(&several, None, Some("louds"))
            .expect("several");
        assert_eq!(stage.session.undo_depth(), start + 1, "{index}");
    }
    for velocity in [109, 110] {
        let one = Command::NoteSetVelocity {
            track,
            scene,
            note: ids[0],
            velocity,
        };
        stage
            .session
            .dispatch_with(&one, None, Some("loud"))
            .expect("one");
        assert_eq!(stage.session.undo_depth(), start + 2);
    }
    let strengths = |stage: &Stage| {
        stage
            .notes()
            .iter()
            .map(|own| own.velocity)
            .collect::<Vec<_>>()
    };
    assert_eq!(strengths(&stage), [110, 108]);
    stage.run(&Command::Undo);
    assert_eq!(strengths(&stage), [108, 108]);
    stage.run(&Command::Undo);
    assert_eq!(strengths(&stage), [100, 100]);
}

#[test]
fn a_run_of_moves_ends_with_other_notes_another_edit_or_another_order_of_changes() {
    let notes = [60, 62, 64].map(|pitch| NewNote {
        pitch,
        start: 0.0,
        length: 0.25,
        velocity: 100,
    });
    let mut stage = Stage::new(8.0, &notes, false);
    let id = |own: usize| -> NoteRef { stage.notes()[own].id.into() };
    let (a, b, c) = (id(0), id(1), id(2));
    let depth = |stage: &Stage| stage.session.undo_depth();
    let start = depth(&stage);
    let key = Some("notes");
    let mut depths = Vec::new();
    // 同じ 2 つを、名指しの順を替えて 2 度。次に、数は同じで違う 2 つ、1 つ多い 3 つ、はじめの 2 つ。
    for own in [&[a, b][..], &[b, a], &[b, c], &[a, b, c], &[a, b]] {
        assert_eq!(run_of_moves(&mut stage, own, &[(0.25, 0, 0)], key), 1);
        depths.push(depth(&stage) - start);
    }
    // 同じノートでも、動かすのと、強さを変えるのは別の段。
    let louder = Command::NotesVelocity {
        track: TRACK,
        scene: stage.scene,
        notes: NotesRef::These(vec![a, b]),
        by: 1,
    };
    stage
        .session
        .dispatch_with(&louder, None, key)
        .expect("louder");
    depths.push(depth(&stage) - start);
    // `batch` は、書いた順に並ぶ。後ろから並べたものは、まとめない (間違ってまとめるより、別の段にする)。
    let one = |note: NoteRef, pitch: u8| Command::NoteMove {
        track: TRACK,
        scene: stage.scene,
        note,
        pitch,
        start: 3.0,
    };
    let batches = [
        [one(a, 70), one(b, 71)],
        [one(b, 72), one(a, 73)],
        [one(b, 74), one(a, 75)],
        // 同じノートを 2 度。段が持つのは前と後の違い (1 つの書き換え) なので、続けば 1 段にまとまる。
        [one(a, 76), one(a, 77)],
        [one(a, 78), one(a, 79)],
    ];
    for batch in &batches {
        stage.session.transact(batch, None, key).expect("batch");
        depths.push(depth(&stage) - start);
    }
    assert_eq!(depths, [1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9]);
    let project = |stage: &Stage| serde_json::to_string(stage.session.project()).expect("json");
    let after = project(&stage);
    for _ in 0..9 {
        stage.run(&Command::Undo);
    }
    assert!(stage.notes().iter().all(|own| own.start == 0.0));
    for _ in 0..9 {
        stage.run(&Command::Redo);
    }
    assert_eq!(project(&stage), after);
}
