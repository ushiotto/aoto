//! 記録に書く、保存の始まり ([`Entry::Saving`]) と、ファイルにあるかもしれない中身 ([`Origin::also`])。

use std::path::Path;

use aoto_core::{Command, Session};
use aoto_file::recovery::{self, Entry, Journal, JournalError, Landing, Origin};
use aoto_file::{Disk, Identify, Identity};

use crate::faults::Folder;

const SONG: &str = "/somewhere/song.aoto";

fn form(session: &Session) -> String {
    aoto_file::format::encode(session).expect("encode")
}

fn of(bytes: &[u8]) -> Identity {
    Identity::of(bytes)
}

fn origin() -> Origin {
    Origin {
        path: Some(SONG.into()),
        base: Some(of(b"the file")),
        saved: Some(Session::demo().position()),
        also: Vec::new(),
    }
}

fn drag(bpm: f64) -> Entry {
    Entry::Dispatch {
        command: Command::TempoSet { bpm },
        gesture: Some("drag".to_owned()),
    }
}

fn saving(path: &str, bytes: &[u8], live: &Session) -> Entry {
    Entry::Saving {
        path: path.into(),
        writing: of(bytes),
        saved: live.position(),
    }
}

/// `entries` を書いた記録と、それを当てたセッション。
fn written(path: &Path, entries: &[Entry]) -> Session {
    let mut live = Session::demo();
    let mut journal = Journal::create(&Disk, path, &origin(), &live).expect("create");
    for entry in entries {
        match entry {
            Entry::Dispatch { command, gesture } => live
                .dispatch_with(command, None, gesture.as_deref())
                .expect("an edit"),
            _ => live.end_gesture_with(|_| Ok::<_, ()>(())).expect("ended"),
        }
        journal.append(&Disk, entry).expect("append");
    }
    live
}

#[test]
fn a_file_with_what_a_save_was_writing_is_ours_and_any_other_is_not() {
    let folder = Folder::new("saving");
    let path = folder.dir.join("a.journal");
    let mut live = Session::demo();
    let edit = Command::TempoSet { bpm: 100.0 };
    live.dispatch(&edit).expect("an edit");
    let first = live.position();
    let entries = [
        drag(100.0),
        saving(SONG, b"first", &live),
        saving("/somewhere/other.aoto", b"elsewhere", &live),
    ];
    written(&path, &entries);
    let read = recovery::read(&path).expect("read").origin;
    let settled = |content: Option<&[u8]>| {
        let mut own = read.clone();
        own.settle_on(content.map(of)).then_some(own)
    };
    let same = settled(Some(b"the file")).expect("where it began");
    assert_eq!(same, read);
    let own = settled(Some(b"first")).expect("what the save wrote");
    assert_eq!((own.base, own.saved), (Some(of(b"first")), Some(first)));
    // 電源が切れて前の中身が戻っても、この文書のもの。
    let mut back = own;
    assert!(back.settle_on(Some(of(b"the file"))));
    assert_eq!((back.base, back.saved), (read.base, read.saved));
    // 別の場所への保存は、この場所のファイルのことを、何も言わない。
    assert_eq!(settled(Some(b"elsewhere")), None);
    assert_eq!(settled(Some(b"somebody's")), None);
    assert_eq!(settled(None), None);
}

/// 保存の始まりで、ジェスチャーは終わる: そのあとの同じ合言葉の編集は、当て直しても、別の段になる。
#[test]
fn a_gesture_ends_where_a_save_began_and_a_save_is_no_edit() {
    let folder = Folder::new("saving-gesture");
    let path = folder.dir.join("a.journal");
    let entries = [
        drag(100.0),
        saving(SONG, b"first", &Session::demo()),
        drag(101.0),
    ];
    let live = written(&path, &entries);
    let read = recovery::read(&path).expect("read");
    assert_eq!(form(&read.session), form(&live));
    assert_eq!(read.session.undo_depth(), Session::demo().undo_depth() + 2);
    let outline = recovery::outline(&path, &mut u64::MAX.clone()).expect("outline");
    assert_eq!((read.entries, outline.entries), (2, Some(2)));
}

#[test]
fn a_torn_or_damaged_line_of_a_save_says_nothing_about_the_file() {
    let folder = Folder::new("saving-torn");
    let path = folder.dir.join("a.journal");
    written(&path, &[drag(100.0)]);
    let whole = std::fs::read(&path).expect("read").len();
    written(
        &path,
        &[drag(100.0), saving(SONG, b"first", &Session::demo())],
    );
    let bytes = std::fs::read(&path).expect("read");
    for cut in whole + 1..bytes.len() {
        std::fs::write(&path, &bytes[..cut]).expect("cut");
        let mut read = recovery::read(&path).expect("the edits are whole");
        assert_eq!((read.entries, read.torn), (1, true), "{cut}");
        assert!(!read.origin.settle_on(Some(of(b"first"))), "{cut}");
    }
    // うしろに行があれば、書きかけではない。
    let mut damaged = bytes.clone();
    damaged[whole + 80] ^= 1;
    damaged.extend_from_slice(b"more\n");
    std::fs::write(&path, damaged).expect("damage");
    let error = recovery::read(&path).expect_err("damaged");
    assert!(matches!(error, JournalError::Damaged { .. }), "{error}");
}

/// 確かめられなかった保存がいくつ続いても、先頭の行は、読める長さに収まる。
#[test]
fn what_the_file_may_hold_stays_within_the_first_line() {
    let folder = Folder::new("saving-many");
    let path = folder.dir.join("a.journal");
    let mut own = origin();
    for save in 0..1_000_u32 {
        own.may_hold(Landing {
            content: Some(of(&save.to_be_bytes())),
            saved: None,
        });
    }
    own.path = Some(format!("/{}", "長い".repeat(300)).into());
    Journal::create(&Disk, &path, &own, &Session::demo()).expect("create");
    let mut read = recovery::outline(&path, &mut 0).expect("outline").origin;
    assert_eq!(read, own);
    assert!(read.settle_on(Some(of(&999_u32.to_be_bytes()))));
}

/// 保存の始まりを知らなかった aoto の記録 (`tests/fixtures/journals/`) も、同じに読める。
#[test]
fn a_journal_from_before_the_line_is_still_read() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/journals");
    for (name, path) in [("song", Some(SONG)), ("untitled", None)] {
        let journal = fixtures.join(format!("{name}.journal"));
        let read = recovery::read(&journal).expect("read");
        let expected = Origin {
            path: path.map(Into::into),
            base: path.map(|_| of(b"the file")),
            ..origin()
        };
        assert_eq!(read.origin, expected);
        assert_eq!((read.entries, read.torn), (3, false));
        let project = read.session.project();
        assert!((project.tempo_at_start() - 102.0).abs() < f64::EPSILON);
        assert_eq!(project.tracks.last().expect("a track").name, "Lead");
        // 確かめられなかった保存がなければ、先頭の行の形は、いまも同じ。
        let copy = Folder::new("saving-old");
        let copy = (copy.dir.join("a.journal"), copy);
        Journal::create(&Disk, &copy.0, &read.origin, &Session::demo()).expect("create");
        let first = std::fs::read_to_string(&copy.0).expect("text");
        assert!(!first.lines().next().expect("a line").contains("also"));
    }
}
