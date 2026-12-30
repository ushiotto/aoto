//! MIDI ファイルを読む・置く依頼 (`Request::MidiRead`・`Request::MidiImport`): 置いたノートがファイルのとおりで、1 段で戻ること、
//! 断ったら何も変わらないこと、読んでいるあいだにスロットがなくなったらやめること。

#![cfg(test)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};

use aoto_app::{App, Error, Stopped, Work, Worker};
use aoto_core::{Command, Note, Session};
use aoto_ipc::{Expected, MidiExtra, MidiFit, MidiOrder, Request, View};
use aoto_midifile::{Event, Format, Kind, MidiFile, Track, MAX_BYTES};
use proptest::prelude::*;

struct Queue(Sender<Work>);

impl Worker for Queue {
    fn start(&mut self, work: Work) -> Result<(), String> {
        self.0.send(work).map_err(|error| error.to_string())
    }
}

/// 空のシーン 2 つと、ノートのトラック (1)、オーディオトラック (2)。
struct Desk {
    app: App,
    dir: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Desk {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let own = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoto-midi-{}-{own}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let app = App::new(Session::default(), |_| {});
        let mut desk = Self { app, dir };
        let name = || "T".to_owned();
        for command in [
            Command::SceneAdd { name: name() },
            Command::SceneAdd { name: name() },
            Command::TrackAdd { name: name() },
            Command::AudioTrackAdd { name: name() },
        ] {
            desk.app.execute(&Request::dispatch(command)).expect("made");
        }
        desk
    }

    fn put(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::write(&path, content).expect("written");
        path
    }

    fn notes(&self) -> Vec<Note> {
        let tracks = &self.app.document().session().project().tracks;
        let clip = tracks[0].clips[0].as_ref();
        clip.map_or_else(Vec::new, |clip| clip.notes().to_vec())
    }

    /// 断られて、文書が何も変わらない。返すのは、その理由。
    fn refused(&mut self, request: &Request) -> Error {
        let before = self.app.document().clone();
        let error = self.app.execute(request).expect_err("refused");
        assert_eq!(self.app.document(), &before, "{request:?}");
        error
    }
}

/// 仕事の失敗は、包まれて返る。
fn cause(error: &Error) -> &Error {
    match error {
        Error::Job(inner) => cause(inner),
        other => other,
    }
}

fn import(path: PathBuf, from: usize, track: usize) -> Request {
    Request::MidiImport {
        order: MidiOrder {
            path,
            from,
            channel: None,
            track: track.into(),
            scene: 1.into(),
        },
        expected: Expected::NOTHING,
    }
}

/// 音程・始まり・長さ (tick) のノートのトラックが 1 つのファイル。
fn midi(ppq: u16, notes: &[(u8, u64, u64)]) -> Vec<u8> {
    midi_named("Bass", ppq, notes)
}

fn midi_named(name: &str, ppq: u16, notes: &[(u8, u64, u64)]) -> Vec<u8> {
    let mut events = vec![Event {
        tick: 0,
        kind: Kind::TrackName(name.as_bytes().to_vec()),
    }];
    for &(key, start, length) in notes {
        let (channel, end) = (0, start + length);
        let on = Kind::NoteOn {
            channel,
            key,
            velocity: 90,
        };
        let off = Kind::NoteOff {
            channel,
            key,
            velocity: 0,
        };
        events.push(Event {
            tick: start,
            kind: on,
        });
        events.push(Event {
            tick: end,
            kind: off,
        });
    }
    let bend = Kind::Channel {
        status: 0xe0,
        first: 0,
        second: Some(64),
    };
    events.push(Event {
        tick: 0,
        kind: bend,
    });
    events.sort_by_key(|event| event.tick);
    let end_tick = events.last().map_or(0, |event| event.tick);
    let file = MidiFile {
        format: Format::Single,
        ppq,
        tracks: vec![Track { events, end_tick }],
    };
    let mut content = Vec::new();
    aoto_midifile::write(&mut content, &file, true).expect("encoded");
    content
}

/// ファイルの名前は、断られるもの (行を分ける字、向きを変える字、長すぎるもの) でも、直して置く。
#[test]
fn a_name_that_could_not_be_typed_is_tidied() {
    let mut desk = Desk::new();
    let written = format!(" Lead\n\u{202e}{}", "音".repeat(200));
    let path = desk.put("a.mid", &midi_named(&written, 96, &[(40, 0, 96)]));
    let read = Request::MidiRead { path: path.clone() };
    let listing = desk.app.execute(&read).expect("read").midi_listing;
    desk.app.execute(&import(path, 1, 1)).expect("placed");
    // 255 バイトに収まる、いちばん長いもの。
    let tidied = format!("Lead  {}", "音".repeat(83));
    assert_eq!(listing.expect("a listing").tracks[0].name, tidied);
    let project = serde_json::to_string(desk.app.document().session().project()).expect("json");
    assert!(project.contains(&format!("\"{tidied}\"")), "{project}");
}

#[test]
fn a_track_becomes_a_clip_and_one_undo_takes_it_back() {
    let mut desk = Desk::new();
    // 同じ音程の、重なる 2 つも、そのまま。
    let path = desk.put(
        "a.mid",
        &midi(96, &[(40, 5, 91), (40, 48, 96), (52, 384, 48)]),
    );
    let before = desk.app.document().session().project().clone();

    let View { midi_listing, .. } = desk
        .app
        .execute(&Request::MidiRead { path: path.clone() })
        .expect("read");
    let listing = midi_listing.expect("a listing");
    assert_eq!(listing.tracks[0].name, "Bass");
    assert_eq!(desk.app.document().session().project(), &before);

    let view = desk.app.execute(&import(path, 1, 1)).expect("placed");
    let placed = view.midi_placed.expect("placed");
    let fit = MidiFit {
        notes: 3,
        ..MidiFit::default()
    };
    assert_eq!((&placed.fit, &listing.tracks[0].fit), (&fit, &fit));
    assert_eq!(placed.extras, [MidiExtra::PitchBend]);
    let notes: Vec<_> = desk
        .notes()
        .iter()
        .map(|own| (own.pitch, own.start * 96.0))
        .collect();
    assert_eq!(notes, [(40, 5.0), (40, 48.0), (52, 384.0)]);
    let project = desk.app.document().session().project();
    let clip = project.tracks[0].clips[0].as_ref().expect("a clip");
    assert_eq!(
        (clip.name.as_str(), clip.length_beats.to_bits()),
        ("Bass", 8.0_f64.to_bits())
    );

    desk.app
        .execute(&Request::dispatch(Command::Undo))
        .expect("undone");
    assert_eq!(
        desk.app.document().session().project().tracks,
        before.tracks
    );
}

#[test]
fn what_cannot_be_placed_changes_nothing_and_says_why() {
    let mut desk = Desk::new();
    let good = desk.put("good.mid", &midi(96, &[(40, 0, 96)]));
    let many: Vec<_> = (0..4_097).map(|at| (40, at * 4, 2)).collect();
    let many = desk.put("many.mid", &midi(96, &many));
    let text = desk.put("text.mid", b"not a MIDI file");
    let large = desk.put("large.mid", &vec![0; MAX_BYTES + 1]);
    // 大きさだけがあって、中身を持たないファイル。読む前に断るので、ほんとうの大きさを言う。
    let huge = desk.dir.join("huge.mid");
    let file = std::fs::File::create(&huge).expect("made");
    file.set_len(1 << 40).expect("sparse");
    let gone = desk.dir.join("gone.mid");
    let folder = desk.dir.clone();
    for (path, from, track, why) in [
        (many, 1, 1, "that is 4097 notes"),
        (text, 1, 1, "invalid MIDI data"),
        (large, 1, 1, "more than the limit of 16777216 bytes"),
        (huge, 1, 1, "1099511627776 bytes is more than"),
        (gone, 1, 1, "No such file"),
        (folder, 1, 1, "not a regular file"),
        (good.clone(), 2, 1, "no track 2"),
        (good.clone(), 1, 2, "audio"),
        (good.clone(), 1, 9, "track 9"),
    ] {
        let error = desk.refused(&import(path, from, track)).to_string();
        assert!(error.contains(why), "{why}: {error}");
    }
    desk.app
        .execute(&import(good.clone(), 1, 1))
        .expect("placed");
    desk.refused(&import(good, 1, 1));
}

#[test]
fn a_slot_that_is_filled_while_the_file_is_read_is_left_alone() {
    let (sender, works) = channel();
    let mut desk = Desk::new();
    let app = std::mem::replace(&mut desk.app, App::new(Session::default(), |_| {}));
    desk.app = app.with_worker(Queue(sender));
    let path = desk.put("a.mid", &midi(96, &[(40, 0, 96)]));
    let started = desk.app.execute(&import(path, 1, 1)).expect("begun");
    assert!(started.started.is_some());
    let own = Command::ClipSet {
        track: 1.into(),
        scene: 1.into(),
        name: "mine".to_owned(),
    };
    desk.app.execute(&Request::dispatch(own)).expect("filled");
    let before = desk.app.document().clone();
    let finished = works.recv().expect("work").run();
    let error = desk.app.execute(finished).expect_err("stopped");
    let why = Stopped::SlotLost;
    assert!(
        matches!(cause(&error), Error::Cancelled { why: own } if *own == why),
        "{error}"
    );
    assert_eq!(desk.app.document(), &before);

    // もう埋まっているスロットには、ファイルを読みはじめもしない。
    desk.refused(&import(desk.dir.join("a.mid"), 1, 1));
    assert!(works.try_recv().is_err());
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// どの分解能の、どのノートも、書いてあるとおりの拍に、同じ順に置かれる。
    #[test]
    fn every_note_lands_where_the_file_says(
        ppq in 1_u16..=32_767,
        notes in prop::collection::vec((0_u8..128, 0_u64..4_000, 1_u64..2_000), 1..40),
    ) {
        let mut desk = Desk::new();
        let mut notes = notes;
        notes.sort_by_key(|own| own.1);
        // 同じ音程が重なると、どのオフがどのオンのものかは、ファイルには書けない。
        notes.dedup_by(|next, own| next.0 == own.0 || own.1 + own.2 > next.1);
        let last = 1_024 * u64::from(ppq);
        notes.retain(|own| own.1 + own.2 <= last);
        prop_assume!(!notes.is_empty());
        let path = desk.put("a.mid", &midi(ppq, &notes));
        desk.app.execute(&import(path, 1, 1)).expect("placed");
        #[expect(clippy::cast_precision_loss, reason = "小さい tick")]
        let beats = |tick: u64| tick as f64 / f64::from(ppq);
        let wanted: Vec<_> = notes.iter().map(|own| (own.0, beats(own.1), beats(own.2))).collect();
        let found: Vec<_> = desk.notes().iter().map(|own| (own.pitch, own.start, own.length)).collect();
        prop_assert_eq!(found, wanted);
    }

    /// どんなバイト列でも、panic しない。断ったら、何も変わらない。
    #[test]
    fn any_bytes_are_placed_or_refused(
        content in prop_oneof![
            prop::collection::vec(any::<u8>(), 0..300),
            (Just(midi(96, &[(40, 0, 96), (41, 96, 96)])), 0_usize..60, any::<u8>()).prop_map(
                |(mut own, at, byte)| {
                    let at = at % own.len();
                    own[at] = byte;
                    own
                }
            ),
        ],
    ) {
        let mut desk = Desk::new();
        let path = desk.put("a.mid", &content);
        let before = desk.app.document().clone();
        match desk.app.execute(&import(path, 1, 1)) {
            Ok(_) => prop_assert!(!desk.notes().is_empty()),
            Err(error) => {
                prop_assert!(!matches!(cause(&error), Error::JobBroke), "a panic");
                prop_assert_eq!(desk.app.document(), &before);
            }
        }
    }
}
