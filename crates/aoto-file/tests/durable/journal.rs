//! 復旧用の記録 ([`aoto_file::recovery`]) は、どこで止まっても、最後に書き留めた状態をちょうど作り直す。
//!
//! 「アプリが落ちる」は、書き手をそのまま捨てること (後始末なし) と、決めた操作で止まるファイルシステム
//! ([`faults::Faulty`]) で表す。「書いている途中で電源が切れる」は、記録のファイルを途中の長さで切ることで表す。

use std::path::Path;

use crate::faults::{session, Fault, Faulty, Folder};
use aoto_core::strategies::{any_command, batch, gesture};
use aoto_core::{Beats, Command, CommandClass, Session};
use aoto_file::recovery::{self, Entry, Journal, JournalError, Origin, Outline};
use aoto_file::{Disk, Identify, Identity};
use aoto_props::Op;
use proptest::prelude::*;

/// 保存される形 (プロジェクト・履歴・revision・次に配る ID・続いているジェスチャー)。
fn saved_form(session: &Session) -> String {
    aoto_file::format::encode(session).expect("encode")
}

fn origin() -> Origin {
    Origin {
        path: Some("/somewhere/song.aoto".into()),
        base: Some(Identity::of(b"the file")),
        saved: Some(Session::demo().position()),
        also: Vec::new(),
    }
}

fn tempo(bpm: f64) -> Entry {
    Entry::Dispatch {
        command: Command::TempoSet { bpm },
        gesture: None,
    }
}

/// 編集を、セッションと記録の両方に当てる。
fn record(journal: &mut Journal, live: &mut Session, entry: &Entry) {
    match entry {
        Entry::Dispatch { command, gesture } => {
            live.dispatch_with(command, None, gesture.as_deref())
        }
        Entry::Batch { commands, gesture } => live.transact(commands, None, gesture.as_deref()),
        Entry::Draw { lines } => live.draw(lines),
        Entry::Perform { performed, lines } => live.perform(performed, lines).map(|_| ()),
        Entry::Noted { noted } => live.note(noted).map(|_| ()),
        Entry::Draft { .. } | Entry::DraftNotes { .. } | Entry::Saved { .. } => Ok(()),
        Entry::Saving { .. } => live.end_gesture_with(|_| Ok(())),
    }
    .expect("edit");
    journal.append(&Disk, entry).expect("append");
}

/// デモの 1 つめのクリップに、パンの線を書く。
fn drawn(since: u64, value: u8) -> Entry {
    let since = serde_json::from_value(since.into()).expect("a position");
    let command = Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: aoto_core::EnvelopeTarget::TrackMix {
            param: aoto_core::MixParam::Pan,
        },
        points: vec![format!("0:0.{value}").parse().expect("point")],
    };
    Entry::Draw {
        lines: vec![aoto_core::Drawn { command, since }],
    }
}

/// デモの 1 つめのトラックの曲に、シーン `scene` のクリップを並べる。3 つめは、もう消えたものの写しから。
///
/// `since` があれば、その位置からあとのパンの動きを、曲の線にする。
fn performed(start: u32, length: u32, scene: usize, since: Option<u64>) -> Entry {
    let demo = Session::demo();
    let track = &demo.project().tracks[0];
    let slots = track.clips.iter().flatten();
    let own = slots.clone().nth(scene % slots.count()).expect("a clip");
    let gone = own.id.get() + 1_000_000;
    let clip = aoto_core::PerformedClip {
        id: if scene == 2 {
            aoto_core::ClipId::from_number(gone)
        } else {
            own.id
        },
        offset: Beats::from_f64(0.5).expect("beats"),
        kept: (scene == 2).then(|| Box::new(own.clone())),
    };
    let [start, end] = [start, start + length].map(|at| Beats::from_f64(at.into()).expect("beats"));
    let stretches = vec![aoto_core::PerformedStretch {
        start,
        end,
        clip: Some(clip),
    }];
    Entry::Perform {
        performed: vec![aoto_core::Performed {
            track: track.id,
            stretches,
        }],
        lines: since.map(song_line).into_iter().collect(),
    }
}

fn song_line(since: u64) -> aoto_core::Drawn {
    let command = Command::EnvelopeSet {
        track: 1.into(),
        scene: aoto_core::LineHome::Song,
        target: aoto_core::EnvelopeTarget::TrackMix {
            param: aoto_core::MixParam::Pan,
        },
        points: vec![format!("{since}:0.5").parse().expect("point")],
    };
    let since = serde_json::from_value(since.into()).expect("a position");
    aoto_core::Drawn { command, since }
}

const EMPTY: Entry = Entry::Draft {
    performed: Vec::new(),
    lines: Vec::new(),
};

/// いま終えたら `entry` になる演奏の、下書き。
fn draft_of(entry: Entry) -> Entry {
    let Entry::Perform { performed, lines } = entry else {
        panic!("a performance");
    };
    Entry::Draft { performed, lines }
}

/// `draft` を、いまの `live` から写しを取って、`live` に並べたもの。並べられなければ `None`。
fn laid(live: &Session, draft: &Entry, at_draft: &Session) -> Option<Session> {
    let Entry::Draft { performed, lines } = draft else {
        panic!("a draft");
    };
    let mut performed = performed.clone();
    let clips = |own: &Session| -> Vec<aoto_core::Clip> {
        let tracks = own.project().tracks.iter();
        tracks
            .flat_map(|own| own.clips.iter().flatten().cloned())
            .collect()
    };
    let there = clips(at_draft);
    let stretches = performed.iter_mut().flat_map(|own| &mut own.stretches);
    for clip in stretches.filter_map(|own| own.clip.as_mut()) {
        let copy = || {
            there
                .iter()
                .find(|own| own.id == clip.id)
                .cloned()
                .map(Box::new)
        };
        clip.kept = clip.kept.take().or_else(copy);
    }
    let mut own = live.clone();
    own.perform(&performed, lines).is_ok().then_some(own)
}

/// デモの `track` 本め (0 始まり) のトラックに、弾いたノート。`over` なら、シーン `scene` のクリップに重ねる。
fn noted(track: usize, scene: usize, over: bool) -> aoto_core::Noted {
    let demo = Session::demo();
    let project = demo.project();
    let track = &project.tracks[track % project.tracks.len()];
    let row = scene % project.scenes.len();
    let note = |start| aoto_core::NewNote {
        pitch: 61,
        start,
        length: 0.25,
        velocity: 90,
    };
    aoto_core::Noted {
        track: track.id,
        scene: project.scenes[row].id,
        into: track.clips[row].as_ref().filter(|_| over).map(|own| own.id),
        name: "played".to_owned(),
        beats: 4.0,
        notes: vec![note(0.0), note(1.5)],
    }
}

fn any_noted() -> impl Strategy<Value = aoto_core::Noted> {
    (0_usize..4, 0_usize..4, any::<bool>())
        .prop_map(|(track, scene, over)| noted(track, scene, over))
}

fn any_entry() -> impl Strategy<Value = Entry> {
    prop_oneof![
        4 => (any_command(), gesture()).prop_map(|(command, gesture)| Entry::Dispatch { command, gesture }),
        1 => (batch(), gesture()).prop_map(|(commands, gesture)| Entry::Batch { commands, gesture }),
        3 => (0_u64..12, 0_u8..4).prop_map(|(since, value)| drawn(since, value)),
        3 => (0_u32..16, 1_u32..8, 0_usize..3, prop::option::of(0_u64..12))
            .prop_map(|(start, length, scene, since)| performed(start, length, scene, since)),
        3 => (0_u32..16, 1_u32..8, 0_usize..3, prop::option::of(0_u64..12))
            .prop_map(|(start, length, scene, since)| draft_of(performed(start, length, scene, since))),
        1 => Just(EMPTY),
        2 => any_noted().prop_map(|noted| Entry::Noted { noted }),
        2 => any_noted().prop_map(|noted| Entry::DraftNotes { noted }),
        2 => Just(Entry::Saving {
            path: "/somewhere/else.aoto".into(),
            writing: Identity::of(b"elsewhere"),
            saved: Session::demo().position(),
        }),
        2 => (0_u8..3).prop_map(|place| Entry::Saved {
            path: format!("/somewhere/{place}.aoto").into(),
            base: Identity::of(&[place]),
            saved: Session::demo().position(),
        }),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    // 通った編集 (Undo / Redo、ジェスチャー、バッチを含む) を 1 つ書き留めるたびに、記録から作り直した状態は、
    // 履歴も、次に配る ID も、続いているジェスチャーも、いまの状態と 1 バイトも違わない。
    #[test]
    fn after_every_journalled_edit_the_journal_reads_back_exactly_the_current_state(
        entries in prop::collection::vec(any_entry(), 0..24),
    ) {
        let folder = Folder::new("replay");
        let path = folder.dir.join("a.journal");
        let mut live = Session::demo();
        let mut journal = Journal::create(&Disk, &path, &origin(), &live).expect("create");
        let (mut written, mut edits) = (0, 0);
        let mut draft: Option<(Entry, Session)> = None;
        let mut notes: Option<aoto_core::Noted> = None;
        let mut from = origin();
        for entry in &entries {
            let passed = match entry {
                // 済んだ保存は、出どころだけを移す: 状態も、続いているジェスチャーも、そのまま。
                Entry::Saved { path, base, saved } => {
                    from = Origin {
                        path: Some(path.clone()),
                        base: Some(*base),
                        saved: Some(*saved),
                        also: Vec::new(),
                    };
                    true
                }
                Entry::Draft { .. } => {
                    draft = (*entry != EMPTY).then(|| (entry.clone(), live.clone()));
                    notes = None;
                    true
                }
                Entry::DraftNotes { noted } => {
                    (draft, notes) = (None, Some(noted.clone()));
                    true
                }
                Entry::Noted { noted } => live.note(noted).is_ok(),
                Entry::Dispatch { command, gesture } => {
                    let edit = command.class() == CommandClass::Edit;
                    live.dispatch_with(command, None, gesture.as_deref()).is_ok() && edit
                }
                Entry::Batch { commands, gesture } => {
                    live.transact(commands, None, gesture.as_deref()).is_ok()
                }
                Entry::Draw { lines } => live.draw(lines).is_ok(),
                Entry::Perform { performed, lines } => live.perform(performed, lines).is_ok(),
                Entry::Saving { .. } => live.end_gesture_with(|_| Ok::<_, ()>(())).is_ok(),
            };
            if passed {
                journal.append(&Disk, entry).expect("append");
                written += 1;
                let about_a_save = matches!(entry, Entry::Saving { .. } | Entry::Saved { .. });
                edits += u64::from(!entry.is_draft() && !about_a_save);
                if matches!(entry, Entry::Perform { .. } | Entry::Noted { .. }) {
                    (draft, notes) = (None, None);
                }
            }
            let mut read = recovery::read(&path).expect("read");
            prop_assert!(read.session.project().validate().is_ok());
            if let Some(noted) = &notes {
                // 弾いたノートの下書きが残っている: すべての編集のあとに、1 度だけ置いたもの。
                let mut whole = live.clone();
                let placed = whole.note(noted);
                prop_assert_eq!(saved_form(&read.session), saved_form(&whole));
                match (placed, read.notes.take()) {
                    (Err(aoto_core::CommandError::EmptyBatch), found) => prop_assert!(found.is_none()),
                    (Err(_), found) => prop_assert!(found.is_some_and(|own| own.is_err())),
                    (Ok(at), found) => prop_assert_eq!(found, Some(Ok(at))),
                }
                prop_assert_eq!((read.entries, read.torn), (edits, false));
                prop_assert_eq!(outline(&path).expect("outline").entries, Some(edits));
                continue;
            }
            prop_assert!(read.notes.is_none());
            let whole = draft.as_ref().and_then(|(own, at)| laid(&live, own, at));
            if let Some(mut whole) = whole {
                // 下書きが残っている: すべての編集のあとに、最後の下書きだけを並べたもの。
                prop_assert_eq!(saved_form(&read.session), saved_form(&whole));
                let own = read.performance.take().expect("a performance");
                prop_assert_eq!((own.problem, own.lines_left_out), (None, 0));
                // 線は、触り始めてからの同じつまみの編集と合わせて 1 段。だから戻るのは、落ちずに録り終えて戻したところ。
                read.session.dispatch(&Command::Undo).expect("one step");
                whole.dispatch(&Command::Undo).expect("one step");
                prop_assert_eq!(saved_form(&read.session), saved_form(&whole));
                if matches!(&draft, Some((Entry::Draft { lines, .. }, _)) if lines.is_empty()) {
                    prop_assert_eq!(read.session.project(), live.project());
                }
            } else if read.performance.as_ref().is_some_and(|own| own.problem.is_none()) {
                // 先のなくなった線だけをやめて、残りを並べた。
                read.session.dispatch(&Command::Undo).expect("one step");
                prop_assert_eq!(read.session.project(), live.project());
            } else {
                prop_assert_eq!(saved_form(&read.session), saved_form(&live));
            }
            prop_assert_eq!((read.entries, read.torn, &read.origin), (edits, false, &from));
            let listed = outline(&path).expect("outline");
            prop_assert_eq!((listed.entries, listed.origin.path), (Some(edits), from.path.clone()));
        }
        prop_assert_eq!(journal.entries(), written);
    }
}

/// 下書きの線を、もとのつまみの編集と合わせて 1 段にするのは、落ちずに録り終えたときと同じ。編集が下書きの前でも後でも、
/// 1 度の Undo で、触り始める前のつまみに戻る。
#[test]
fn one_undo_takes_back_the_line_of_a_draft_and_the_turns_it_was_drawn_from() {
    let pan = Command::TrackSetMix {
        track: 1.into(),
        param: aoto_core::MixParam::Pan,
        value: 0.565_316_1,
    };
    let turn = Entry::Dispatch {
        command: pan.clone(),
        gesture: None,
    };
    let draft = draft_of(performed(0, 2, 0, Some(0)));
    for entries in [[&draft, &turn], [&turn, &draft]] {
        let folder = Folder::new("turned");
        let path = folder.dir.join("a.journal");
        let demo = Session::demo();
        let mut journal = Journal::create(&Disk, &path, &origin(), &demo).expect("create");
        for entry in entries {
            journal.append(&Disk, entry).expect("append");
        }
        let mut read = recovery::read(&path).expect("read").session;
        let mut live = Session::demo();
        live.dispatch(&pan).expect("a turn");
        assert_ne!(read.project(), live.project());
        let turned = |own: &Session| own.project().tracks[0].strip.pan;
        assert_eq!(turned(&read).to_bits(), turned(&live).to_bits());
        read.dispatch(&Command::Undo).expect("one step");
        assert_eq!(read.project(), demo.project());
    }
}

/// 鳴らしたクリップを、下書きの前にほかのトラックへ動かし、そのあと消しても、下書きを書いたときの中身が戻る。
#[test]
fn a_draft_keeps_a_clip_that_has_moved_to_another_track() {
    let folder = Folder::new("moved");
    let path = folder.dir.join("a.journal");
    let mut live = Session::demo();
    let mut journal = Journal::create(&Disk, &path, &origin(), &live).expect("create");
    let played = performed(0, 4, 1, None);
    let moved = Command::ClipMove {
        track: 1.into(),
        scene: 2.into(),
        to_track: 2.into(),
        to_scene: 1.into(),
    };
    let gone = Command::ClipClear {
        track: 2.into(),
        scene: 1.into(),
    };
    let edit = |command| Entry::Dispatch {
        command,
        gesture: None,
    };
    record(&mut journal, &mut live, &edit(moved));
    let at_draft = live.clone();
    record(&mut journal, &mut live, &draft_of(played.clone()));
    for last in [None, Some(edit(gone))] {
        if let Some(last) = last {
            record(&mut journal, &mut live, &last);
        }
        let expected = laid(&live, &draft_of(played.clone()), &at_draft).expect("laid");
        assert_ne!(expected.project(), live.project());
        let read = recovery::read(&path).expect("read");
        assert_eq!(read.session.project(), expected.project());
    }
}

/// 演奏の途中のどこで落ちても、演奏は 1 度だけ並ぶ: 下書きのまま終わったところでは最後の下書き、終えたあとは、終えたもの。
#[test]
fn wherever_the_journal_ends_a_performance_is_laid_at_most_once() {
    let folder = Folder::new("drafts");
    let path = folder.dir.join("a.journal");
    let mut live = Session::demo();
    let mut journal = Journal::create(&Disk, &path, &origin(), &live).expect("create");
    let first = performed(0, 4, 0, None);
    let whole = performed(0, 8, 0, Some(0));
    let mut expected = vec![live.project().clone()];
    let mut placed = vec![None];
    for (entry, pending) in [
        (tempo(100.0), None),
        (draft_of(first.clone()), Some(&first)),
        (tempo(110.0), Some(&first)),
        (draft_of(whole.clone()), Some(&whole)),
        (whole.clone(), None),
        (draft_of(first.clone()), Some(&first)),
        (EMPTY, None),
    ] {
        record(&mut journal, &mut live, &entry);
        let mut own = live.clone();
        if let Some(Entry::Perform { performed, lines }) = pending {
            own.perform(performed, lines).expect("perform");
        }
        expected.push(own.project().clone());
        placed.push(pending.map(|_| 1));
    }
    let content = std::fs::read(&path).expect("read");
    let lines: Vec<&[u8]> = content.split_inclusive(|byte| *byte == b'\n').collect();
    let cut = folder.dir.join("cut.journal");
    for (index, (expected, placed)) in expected.iter().zip(placed).enumerate() {
        // 行の境と、次の行の途中。どちらも、同じところまで。
        let next = lines
            .get(index + 2)
            .map_or(&[][..], |own| &own[..own.len() / 2]);
        for tail in [&[][..], next] {
            let head = lines[..index + 2].concat();
            std::fs::write(&cut, [&head, tail].concat()).expect("cut");
            let read = recovery::read(&cut).expect("read");
            assert_eq!(read.session.project(), expected, "{index}");
            assert_eq!(
                read.performance.map(|own| own.laying.placed),
                placed,
                "{index}"
            );
        }
    }
}

/// 下書きのあとの編集で、クリップもつまみの先も消えた。クリップは写しから並べ、書けない線だけをやめる。
#[test]
fn a_draft_is_laid_even_when_later_edits_took_away_what_it_names() {
    let folder = Folder::new("gone");
    let path = folder.dir.join("a.journal");
    let mut live = Session::demo();
    let mut journal = Journal::create(&Disk, &path, &origin(), &live).expect("create");
    let device = |live: &Session| {
        live.project().tracks[0]
            .devices
            .last()
            .expect("a device")
            .id
    };
    let add = Command::DeviceInsert {
        track: aoto_core::Host::Track(1.into()),
        position: live.project().tracks[0].devices.len() + 1,
        kind: aoto_core::DeviceKind::Eq,
        chain: None,
    };
    let edit = |command| Entry::Dispatch {
        command,
        gesture: None,
    };
    record(&mut journal, &mut live, &edit(add));
    let id = device(&live);
    let Entry::Perform {
        performed,
        mut lines,
    } = performed(0, 8, 0, Some(0))
    else {
        panic!("a performance");
    };
    let mut gone = lines[0].clone();
    if let Command::EnvelopeSet { target, points, .. } = &mut gone.command {
        let own = live.project().tracks[0].devices.last().expect("a device");
        let mut params = own.kind().params().iter();
        let param = params
            .find(|own| own.descriptor().automation == aoto_core::Automation::Linear)
            .expect("a parameter");
        let value = own.settings.get(*param).expect("a value");
        *target = aoto_core::EnvelopeTarget::DeviceParam {
            device: id.into(),
            param: *param,
        };
        points[0].value = value;
    }
    lines.push(gone);
    // 消える前は、どれも書ける。
    let mut trial = live.clone();
    trial.perform(&performed, &lines).expect("both lines");
    let draft = Entry::Draft { performed, lines };
    record(&mut journal, &mut live, &draft);
    let whole = recovery::read(&path)
        .expect("read")
        .performance
        .expect("laid");
    assert_eq!(
        (whole.lines, whole.lines_left_out, whole.problem),
        (2, 0, None)
    );

    let removed = Command::DeviceRemove {
        track: aoto_core::Host::Track(1.into()),
        device: id.into(),
    };
    record(&mut journal, &mut live, &edit(removed));
    let scene = live.project().tracks[0]
        .clips
        .iter()
        .position(Option::is_some)
        .expect("a clip")
        + 1;
    record(
        &mut journal,
        &mut live,
        &edit(Command::ClipClear {
            track: 1.into(),
            scene: scene.into(),
        }),
    );
    let read = recovery::read(&path).expect("read");
    let own = read.performance.expect("laid");
    assert_eq!((own.lines, own.lines_left_out, own.problem), (1, 1, None));
    assert_eq!((own.laying.placed, own.laying.from_copies), (1, 1));
    read.session.project().validate().expect("valid");
}

#[test]
fn a_journal_cut_anywhere_in_its_last_line_reads_back_the_state_before_that_line() {
    let folder = Folder::new("torn");
    let path = folder.dir.join("a.journal");
    let mut live = Session::demo();
    let mut journal = Journal::create(&Disk, &path, &origin(), &live).expect("create");
    record(&mut journal, &mut live, &tempo(100.0));
    record(&mut journal, &mut live, &tempo(110.0));
    let before = saved_form(&live);
    let kept = std::fs::read(&path).expect("read").len();
    record(&mut journal, &mut live, &tempo(120.0));
    let whole = std::fs::read(&path).expect("read");
    assert_eq!(recovery::read(&path).expect("read").entries, 3);

    let cut = folder.dir.join("cut.journal");
    for length in kept..whole.len() {
        std::fs::write(&cut, &whole[..length]).expect("cut");
        let read = recovery::read(&cut).expect("a torn tail is not a failure");
        assert_eq!(saved_form(&read.session), before, "{length} バイトで切れた");
        assert_eq!((read.entries, read.torn), (2, length > kept), "{length}");
    }
    // 最後の行の中の 1 バイトが化けても、その行は読まない。
    for index in kept..whole.len() - 1 {
        let mut flipped = whole.clone();
        flipped[index] ^= 1;
        std::fs::write(&cut, &flipped).expect("flip");
        let read = recovery::read(&cut).expect("read");
        assert_eq!(
            (saved_form(&read.session), read.entries, read.torn),
            (before.clone(), 2, true),
            "{index}"
        );
    }
    // 最後の行が 2 度現れても、2 度めは読まない (行の番号も SHA-256 に入っている)。
    let lines: Vec<&[u8]> = whole.split_inclusive(|byte| *byte == b'\n').collect();
    let twice = [lines[0], lines[1], lines[2], lines[2]].concat();
    std::fs::write(&cut, twice).expect("twice");
    let read = recovery::read(&cut).expect("read");
    assert_eq!((read.entries, read.torn), (1, true));
}

#[test]
fn a_crash_at_any_step_of_starting_a_journal_leaves_the_whole_old_one_or_the_whole_new_one() {
    // 置くのは、まず「なければ」。前の記録があるので、次に「置き換える」。
    let steps = [
        Op::Create,
        Op::Write,
        Op::Sync,
        Op::Rename,
        Op::Rename,
        Op::SyncDir,
    ];
    let rename = steps
        .iter()
        .rposition(|op| *op == Op::Rename)
        .expect("rename");
    for at in 0..steps.len() {
        for after in [false, true] {
            let what = format!("操作 {at} の{}で止まった", if after { "後" } else { "前" });
            let folder = Folder::new("journal-crash");
            let path = folder.dir.join("a.journal");
            let mut old = Session::demo();
            let mut journal = Journal::create(&Disk, &path, &origin(), &old).expect("create");
            record(&mut journal, &mut old, &tempo(100.0));
            drop(journal);

            let new = session(150.0);
            let files = Faulty::new(Fault::Crash { at, after });
            Journal::create(&files, &path, &origin(), &new).expect_err(&what);
            assert_eq!(files.log(), steps[..=at], "{what}");

            let read = recovery::read(&path).expect("read");
            let replaced = at > rename || (at == rename && after);
            let expected = if replaced { (&new, 0) } else { (&old, 1) };
            assert_eq!(
                (saved_form(&read.session), read.entries, read.torn),
                (saved_form(expected.0), expected.1, false),
                "{what}"
            );
            // 止まった書きかけが残っていても、次に始める記録は置ける (書きかけを片付けるのは、フォルダを開くとき)。
            Journal::create(&Disk, &path, &origin(), &new).expect("again");
            let litter = folder.names().len() - 1;
            assert_eq!(
                litter,
                usize::from(at < rename || (at == rename && !after))
                    .min(usize::from((at, after) != (0, false))),
                "{what}: {:?}",
                folder.names()
            );
        }
    }
}

#[test]
fn appending_writes_and_syncing_syncs_and_a_failed_append_keeps_the_lines_before_it() {
    let folder = Folder::new("append");
    let path = folder.dir.join("a.journal");
    let mut live = Session::demo();
    let files = Faulty::new(Fault::Full { at: 7 });
    let mut journal = Journal::create(&files, &path, &origin(), &live).expect("create");
    let created = [Op::Create, Op::Write, Op::Sync, Op::Rename, Op::SyncDir];
    assert_eq!(
        files.log(),
        created,
        "記録を始める手順は、保存と同じ: fsync してから置き換え、フォルダを fsync する"
    );
    assert!(!journal.unsynced());

    // 行を足すのは書き込みだけ。fsync は、頼まれたときに 1 度 (足した行がなければ、しない)。
    journal.append(&files, &tempo(100.0)).expect("append");
    live.dispatch(&Command::TempoSet { bpm: 100.0 })
        .expect("tempo");
    assert!(journal.unsynced());
    journal.sync(&files).expect("sync");
    journal.sync(&files).expect("nothing to sync");
    assert_eq!(files.log()[created.len()..], [Op::Write, Op::Sync]);
    assert!(!journal.unsynced() && journal.log_bytes() > 0);
    let before = saved_form(&live);

    // 空きがなくて、行が途中までしか書けなかった。読めるのは、その前まで。
    let error = journal.append(&files, &tempo(110.0)).expect_err("no space");
    assert!(
        matches!(&error, JournalError::Io { source, .. } if source.kind() == std::io::ErrorKind::StorageFull),
        "{error}"
    );
    let read = recovery::read(&path).expect("read");
    assert_eq!(
        (saved_form(&read.session), read.entries, read.torn),
        (before, 1, true)
    );
    // 当て直さずに数えても同じ。書きかけの行は、数えない。
    assert_eq!(outline(&path).expect("outline").entries, Some(1));
}

/// 読む量を限らずに数える。
fn outline(path: &Path) -> Result<Outline, JournalError> {
    let mut budget = u64::MAX;
    recovery::outline(path, &mut budget)
}

fn damaged(path: &Path) -> String {
    match recovery::read(path) {
        Err(error @ JournalError::Damaged { .. }) => error.to_string(),
        other => panic!("壊れた記録を読めてしまいました: {other:?}"),
    }
}

#[test]
fn a_journal_that_is_damaged_or_cannot_be_replayed_is_refused_not_guessed() {
    let folder = Folder::new("damaged");
    let path = folder.dir.join("a.journal");
    let mut journal = Journal::create(&Disk, &path, &origin(), &Session::demo()).expect("create");
    let whole = std::fs::read_to_string(&path).expect("read");
    assert_eq!(outline(&path).expect("outline").origin, origin());

    // 記録を始めたときのセッションが化けている。
    let bad = folder.dir.join("bad.journal");
    std::fs::write(&bad, whole.replacen("174", "175", 1)).expect("write");
    assert!(damaged(&bad).contains("checksum"));
    // aoto の記録ではない。新しい版。先頭の行が欠けている。
    for (content, problem) in [
        (
            whole.replace("aoto-journal", "other-journal"),
            "not an aoto journal",
        ),
        (
            whole.replace("\"version\":1,", "\"version\":2,"),
            "version 2",
        ),
        (whole.chars().take(40).collect(), "cut short"),
        ("not json\n{}\n".to_owned(), "expected"),
    ] {
        std::fs::write(&bad, content).expect("write");
        assert!(
            damaged(&bad).contains(problem),
            "{problem}: {}",
            damaged(&bad)
        );
        assert!(outline(&bad).is_err(), "{problem}");
    }

    // 行はそろっているのに、当て直せない (取り消すものがないのに Undo)。途中まで当てた状態は返さない。
    let undo = Entry::Dispatch {
        command: Command::Undo,
        gesture: None,
    };
    journal.append(&Disk, &tempo(100.0)).expect("append");
    journal.append(&Disk, &undo).expect("append");
    journal.append(&Disk, &undo).expect("append");
    let error = recovery::read(&path).expect_err("replay");
    assert!(
        matches!(error, JournalError::Replay { entry: 3, .. }),
        "{error}"
    );
}

#[test]
fn removing_a_journal_is_flushed_and_removing_a_missing_one_is_fine() {
    let folder = Folder::new("remove");
    let path = folder.dir.join("a.journal");
    drop(Journal::create(&Disk, &path, &origin(), &Session::demo()).expect("create"));
    let files = Faulty::new(Fault::None);
    recovery::remove(&files, &path).expect("remove");
    assert_eq!(
        (files.log(), folder.names()),
        (vec![Op::Remove, Op::SyncDir], Vec::<String>::new())
    );
    recovery::remove(&Disk, &path).expect("already gone");
}

// 独立レビュー (#89) の再現: 途中の行が壊れていても「最後の行が欠けた」と同じに扱い、そこまでの状態で「取り戻せた」と答えていた
// (うしろに、そろった編集の行があるのに)。
#[test]
fn a_damaged_line_with_lines_after_it_is_refused_and_only_the_last_line_may_be_dropped() {
    let folder = Folder::new("middle");
    let path = folder.dir.join("a.journal");
    let mut live = Session::demo();
    let mut journal = Journal::create(&Disk, &path, &origin(), &live).expect("create");
    for bpm in [100.0, 110.0, 120.0] {
        record(&mut journal, &mut live, &tempo(bpm));
    }
    let whole = std::fs::read(&path).expect("read");
    let lines: Vec<&[u8]> = whole.split_inclusive(|byte| *byte == b'\n').collect();
    assert_eq!(lines.len(), 5, "先頭の 2 行と、編集の 3 行");
    let bad = folder.dir.join("bad.journal");

    // 編集の 1 行め・2 行めの、どの 1 バイトが化けても (うしろに行が続いている)、読めたことにしない。
    for line in [2, 3] {
        let start: usize = lines[..line].iter().map(|line| line.len()).sum();
        for index in start..start + lines[line].len() - 1 {
            let mut flipped = whole.clone();
            flipped[index] ^= 1;
            std::fs::write(&bad, &flipped).expect("flip");
            let problem = damaged(&bad);
            assert!(problem.contains("entry"), "{index}: {problem}");
        }
        // 行が途中で切れて、次の行が続いている。
        let mut cut = lines[..line].concat();
        cut.extend_from_slice(&lines[line][..lines[line].len() / 2]);
        cut.push(b'\n');
        cut.extend(lines[line + 1..].concat());
        std::fs::write(&bad, &cut).expect("cut");
        damaged(&bad);
    }
    // 行が入れ替わった記録も、うしろに行が続いているので、読めたことにしない。
    let swapped = [lines[0], lines[1], lines[3], lines[2], lines[4]].concat();
    std::fs::write(&bad, swapped).expect("swap");
    damaged(&bad);

    // 最後の行だけが壊れているなら、その行を落として読む。落としたことは、結果に出る。
    let mut last = whole.clone();
    let index = whole.len() - 3;
    last[index] ^= 1;
    std::fs::write(&bad, &last).expect("flip");
    let read = recovery::read(&bad).expect("a torn last line");
    assert_eq!((read.entries, read.torn), (2, true));
}

// 独立レビュー (#89): 先頭の行の出どころ (どのファイルの、どの中身から続く作業か) が検査の外にあり、
// 場所が別の名前に化けても、そのまま読まれた。
#[test]
fn the_origin_of_a_journal_is_under_its_checksum() {
    let folder = Folder::new("origin");
    let path = folder.dir.join("a.journal");
    let mut live = Session::demo();
    let mut journal = Journal::create(&Disk, &path, &origin(), &live).expect("create");
    record(&mut journal, &mut live, &tempo(100.0));
    let whole = std::fs::read_to_string(&path).expect("read");
    let base = serde_json::to_string(&origin().base).expect("json");
    let other = serde_json::to_string(&Some(Identity::of(b"another file"))).expect("json");
    let bad = folder.dir.join("bad.journal");
    for (from, to) in [
        ("/somewhere/song.aoto", "/elsewhere/song.aoto"),
        (base.as_str(), other.as_str()),
        ("\"saved\":0", "\"saved\":1"),
    ] {
        assert!(whole.contains(from), "{from}");
        std::fs::write(&bad, whole.replacen(from, to, 1)).expect("write");
        assert!(
            outline(&bad).is_err(),
            "{from} → {to}: 化けた出どころを読みました"
        );
        damaged(&bad);
    }
}

/// つまみの線がなかったころの記録も、そのまま読める。線のない演奏は、いまも同じ形で書く。
#[test]
fn a_performance_from_before_its_lines_is_still_read() {
    let entry = performed(0, 4, 0, None);
    let written = serde_json::to_value(&entry).expect("json");
    assert!(written["perform"].get("lines").is_none(), "{written}");
    let read: Entry = serde_json::from_value(written).expect("an older entry");
    assert_eq!(read, entry);
}

/// 名前の決まりができる前の編集も、取り戻せる (#204)。いまの入口は、同じ編集を断る。
#[test]
fn names_from_before_the_rule_are_recovered() {
    let long = "長い\u{1b}".repeat(100);
    let rename = Command::TrackRename {
        track: 1.into(),
        name: long.clone(),
    };
    let scene = Command::SceneAdd { name: long.clone() };
    let mut live = Session::demo();
    live.dispatch(&rename).expect_err("the rule of today");
    let batch = [Command::TempoSet { bpm: 99.0 }, scene.clone()];
    let refused = live
        .transact(&batch, None, None)
        .expect_err("the rule of today");
    assert!(refused.to_string().contains("255 bytes"), "{refused}");
    assert_eq!(saved_form(&live), saved_form(&Session::demo()));

    let folder = Folder::new("old-names");
    let path = folder.dir.join("a.journal");
    let mut journal = Journal::create(&Disk, &path, &origin(), &live).expect("create");
    for entry in [
        Entry::Dispatch {
            command: rename,
            gesture: None,
        },
        Entry::Batch {
            commands: batch.to_vec(),
            gesture: None,
        },
    ] {
        journal.append(&Disk, &entry).expect("append");
    }
    drop(journal);
    let recovered = recovery::read(&path).expect("recovered").session;
    // ファイルとしても開ける。名前を変えれば、決まりのとおりになる。
    let mut opened = aoto_file::format::decode(&saved_form(&recovered)).expect("an old file");
    assert_eq!(opened.project(), recovered.project());
    assert_eq!(opened.project().tracks[0].name, long);
    assert_eq!(opened.project().scenes.last().expect("a scene").name, long);
    let copy = Command::TrackDuplicate { track: 1.into() };
    opened.dispatch(&copy).expect("a copy keeps the name");
    let short = Command::TrackRename {
        track: 1.into(),
        name: "Bass".into(),
    };
    opened.dispatch(&short).expect("a name of today");
    // Undo で、前の長い名前に戻り、Redo で、いまの名前になる。
    opened.dispatch(&Command::Undo).expect("undo");
    assert_eq!(opened.project().tracks[0].name, long);
    opened.dispatch(&Command::Redo).expect("redo");
    assert_eq!(opened.project().tracks[0].name, "Bass");
}
