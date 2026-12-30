//! MIDI ファイルを書く依頼 (`Request::MidiExport`): 読み直すと同じノートになること、文書を変えないこと、断る・やめると前のファイルが
//! そのまま残ること、頼まれたときのものを書くこと。並べ方は `src/midi_export/tests.rs`。

#![cfg(test)]

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_app::{App, Error, MidiExportError, Work, Worker};
use aoto_core::{ClipRef, Command, NewNote, Session, SongPosition, MAX_NOTES_PER_CLIP};
use aoto_file::ExportError;
use aoto_ipc::{Expected, MidiExportOrder, MidiOrder, MidiWhat, MidiWritten, Request};
use proptest::prelude::*;

/// 音程・始まり・長さ (960 分の 1 拍)。
type Written = (u8, u32, u32);

struct Queue(Sender<Work>);

impl Worker for Queue {
    fn start(&mut self, work: Work) -> Result<(), String> {
        self.0.send(work).map_err(|error| error.to_string())
    }
}

/// シーン 2 つと、ノートのトラック (1)、オーディオトラック (2)。
struct Desk {
    app: App,
    dir: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// ノートごとに違う、1 から 127 のベロシティ。
fn loudness(pitch: u8, length: u32) -> u8 {
    u8::try_from((u32::from(pitch) + length) % 127 + 1).expect("small")
}

fn add(track: usize, notes: &[Written]) -> Command {
    let new = |&(pitch, start, length): &Written| NewNote {
        pitch,
        start: f64::from(start) / 960.0,
        length: f64::from(length) / 960.0,
        velocity: loudness(pitch, length),
    };
    Command::NotesAdd {
        track: track.into(),
        scene: 1.into(),
        notes: notes.iter().map(new).collect(),
    }
}

impl Desk {
    /// `notes` があれば、トラック 1 に置く ([`Self::fill`])。
    fn new(notes: &[Written], beats: f64) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let own = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("aoto-midi-out-{}-{own}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("dir");
        let app = App::new(Session::default(), |_| {});
        let mut desk = Self { app, dir };
        let name = || "Bass".to_owned();
        desk.run(Command::SceneAdd { name: name() });
        desk.run(Command::SceneAdd { name: name() });
        desk.run(Command::TrackAdd { name: name() });
        desk.run(Command::AudioTrackAdd { name: name() });
        if !notes.is_empty() {
            desk.fill(1, notes, beats);
        }
        desk
    }

    /// トラック `track` のシーン 1 に、`beats` 拍の `notes` のクリップ。
    fn fill(&mut self, track: usize, notes: &[Written], beats: f64) {
        self.run(Command::ClipSet {
            track: track.into(),
            scene: 1.into(),
            name: "Bass".to_owned(),
        });
        self.run(Command::ClipSetLength {
            track: track.into(),
            scene: 1.into(),
            beats,
        });
        self.run(add(track, notes));
    }

    fn run(&mut self, command: Command) {
        self.app.execute(&Request::dispatch(command)).expect("made");
    }

    /// 仕事を、ここで進めるまで待たせる。
    fn waiting(&mut self) -> Receiver<Work> {
        let (sender, works) = channel();
        let app = std::mem::replace(&mut self.app, App::new(Session::default(), |_| {}));
        self.app = app.with_worker(Queue(sender));
        works
    }

    fn out(&self) -> PathBuf {
        self.dir.join("out.mid")
    }

    /// `out` のほかには、何も残っていない。
    fn has_only(&self, out: &Path) -> bool {
        let mut found = std::fs::read_dir(&self.dir).expect("list").flatten();
        found.all(|own| own.path() == out)
    }

    /// トラック `track` (1 始まり) の、シーン `scene` (0 始まり) のノート (960 分の 1 拍)。
    fn notes(&self, track: usize, scene: usize) -> Vec<Written> {
        let tracks = &self.app.document().session().project().tracks;
        let clip = tracks[track - 1].clips[scene].as_ref().expect("a clip");
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "小さい正の数"
        )]
        let ticks = |beats: f64| {
            let ticks = (beats * 960.0).round();
            // クリップの終わりで切った長さは、引き算の端数を持つ。
            assert!(
                (ticks / 960.0 - beats).abs() < 1e-9,
                "off the grid: {beats}"
            );
            ticks as u32
        };
        let notes = clip.notes().iter();
        let mut notes: Vec<_> = notes
            .map(|own| {
                let length = ticks(own.length);
                assert_eq!(own.velocity, loudness(own.pitch, length));
                (own.pitch, ticks(own.start), length)
            })
            .collect();
        notes.sort_unstable_by_key(|own| (own.1, own.0));
        notes
    }
}

fn clip(track: usize, scene: usize) -> MidiWhat {
    MidiWhat::Clip {
        track: track.into(),
        scene: ClipRef::from(scene),
    }
}

fn export(out: PathBuf, what: MidiWhat) -> Request {
    Request::MidiExport {
        order: MidiExportOrder { out, what },
    }
}

fn cause(error: &Error) -> &Error {
    match error {
        Error::Job(own) => own,
        own => own,
    }
}

const NOTES: [Written; 2] = [(40, 0, 480), (52, 960, 960)];

#[test]
fn an_export_replaces_the_file_and_leaves_the_document_alone() {
    let mut desk = Desk::new(&NOTES, 4.0);
    std::fs::write(desk.out(), b"older").expect("written");
    let before = desk.app.document().clone();
    let view = desk.app.execute(&export(desk.out(), clip(1, 1)));
    let written = view.expect("written").midi_written.expect("a report");
    let wanted = MidiWritten {
        tracks: 1,
        notes: 2,
        ..MidiWritten::default()
    };
    assert_eq!(*written, wanted);
    assert_eq!(desk.app.document(), &before);
    let content = std::fs::read(desk.out()).expect("read");
    assert!(content.starts_with(b"MThd"));
    assert!(desk.has_only(&desk.out()));
}

#[test]
fn what_cannot_be_written_leaves_the_file_alone_and_says_why() {
    let mut desk = Desk::new(&NOTES, 4.0);
    std::fs::write(desk.out(), b"older").expect("written");
    let before = desk.app.document().clone();
    let nowhere = desk.dir.join("no-such-folder/out.mid");
    for (out, what, why) in [
        (desk.out(), clip(1, 2), "scene 2 is empty"),
        (desk.out(), clip(9, 1), "track 9"),
        (desk.out(), MidiWhat::Song, "no note to write"),
        (nowhere, clip(1, 1), "No such file"),
        (desk.dir.clone(), clip(1, 1), "is a folder"),
    ] {
        let error = desk.app.execute(&export(out, what)).expect_err("refused");
        let error = error.to_string();
        assert!(error.contains(why), "{why}: {error}");
        assert_eq!(desk.app.document(), &before);
        assert_eq!(std::fs::read(desk.out()).expect("read"), b"older");
        assert!(desk.has_only(&desk.out()));
    }
}

#[test]
fn the_project_itself_is_never_written_over() {
    let mut desk = Desk::new(&NOTES, 4.0);
    let own = desk.dir.join("song.aoto");
    let save = Request::Save {
        path: Some(own.clone()),
        overwrite: None,
        expected: Expected::NOTHING,
    };
    desk.app.execute(&save).expect("saved");
    let before = std::fs::read(&own).expect("read");
    let error = desk.app.execute(&export(own.clone(), clip(1, 1)));
    let error = error.expect_err("refused");
    let is_over = matches!(
        cause(&error),
        Error::MidiExport(MidiExportError::File(ExportError::OverProject { .. }))
    );
    assert!(is_over, "{error}");
    assert_eq!(std::fs::read(&own).expect("read"), before);
}

#[test]
fn what_is_written_is_the_song_of_the_moment_of_asking() {
    let mut desk = Desk::new(&NOTES, 4.0);
    desk.run(Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: SongPosition::Beats(0.0),
        length: None,
    });
    let still = desk.out();
    desk.app
        .execute(&export(still.clone(), MidiWhat::Song))
        .expect("written");
    let wanted = std::fs::read(&still).expect("read");

    let works = desk.waiting();
    let later = desk.dir.join("later.mid");
    desk.app
        .execute(&export(later.clone(), MidiWhat::Song))
        .expect("begun");
    // 進むあいだに、曲を空にし、文書ごと替える。
    desk.run(Command::ArrangeRemove {
        track: 1.into(),
        placement: aoto_core::PlacementRef::Position(1),
    });
    let fresh = Request::New {
        expected: Expected::NOTHING,
    };
    desk.app.execute(&fresh).expect("new");
    let finished = works.recv().expect("work").run();
    let view = desk.app.execute(finished).expect("written");
    assert_eq!(view.midi_written.expect("a report").notes, 2);
    assert_eq!(std::fs::read(&later).expect("read"), wanted);
}

#[test]
fn a_cancelled_or_overtaken_export_leaves_the_file_as_it_is() {
    let mut desk = Desk::new(&NOTES, 4.0);
    let works = desk.waiting();
    let (out, ask) = (desk.out(), export(desk.out(), clip(1, 1)));
    std::fs::write(&out, b"older").expect("written");
    let started = desk.app.execute(&ask).expect("begun").started;
    let job = started.expect("a job");
    desk.app
        .execute(&Request::JobCancel { job: Some(job) })
        .expect("cancelled");
    let finished = works.recv().expect("work").run();
    desk.app.execute(finished).expect_err("cancelled");
    assert_eq!(std::fs::read(&out).expect("read"), b"older");

    // 頼んだあとで、ほかのプログラムが書いた。
    desk.app.execute(&ask).expect("begun");
    std::fs::write(&out, b"someone else's work").expect("written");
    let finished = works.recv().expect("work").run();
    let error = desk.app.execute(finished).expect_err("refused").to_string();
    assert!(error.contains("changed this file"), "{error}");
    assert_eq!(std::fs::read(&out).expect("read"), b"someone else's work");
    assert!(desk.has_only(&out));
}

/// 高さごとに、重ならないように並べる: 重なると、どの終わりがどのノートのものかは、ファイルには書けない。
fn apart(mut notes: Vec<Written>, beats: u32) -> Vec<Written> {
    notes.retain(|own| own.1 < beats * 960);
    notes.sort_unstable();
    notes.dedup_by(|next, own| next.0 == own.0 && own.1 + own.2 > next.1);
    for own in &mut notes {
        own.2 = own.2.min(beats * 960 - own.1);
    }
    notes.sort_unstable_by_key(|own| (own.1, own.0));
    notes
}

/// 16 拍に収まる、`count` 個ほどのノート。`longest` は、いちばん長いノート (960 分の 1 拍)。
fn notes(count: Range<usize>, longest: u32) -> impl Strategy<Value = Vec<Written>> {
    prop::collection::vec((0_u8..128, 0_u32..16 * 960, 1..longest), count)
        .prop_map(|own| apart(own, 16))
}

fn import(path: PathBuf, from: usize, track: usize) -> Request {
    Request::MidiImport {
        order: MidiOrder {
            path,
            from,
            channel: None,
            track: track.into(),
            scene: 2.into(),
        },
        expected: Expected::NOTHING,
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 書いて、読み込むと、同じノートになる (960 分の 1 拍まで)。
    #[test]
    fn a_clip_that_is_exported_is_imported_again(
        notes in prop_oneof![3 => notes(1..60, 4_000), 1 => notes(4_000..5_000, 60)],
    ) {
        let mut desk = Desk::new(&notes[..notes.len().min(MAX_NOTES_PER_CLIP)], 16.0);
        let out = desk.out();
        desk.app.execute(&export(out.clone(), clip(1, 1))).expect("written");
        desk.app.execute(&import(out, 1, 1)).expect("placed");
        prop_assert_eq!(desk.notes(1, 1), desk.notes(1, 0));
        let tracks = &desk.app.document().session().project().tracks;
        let made = tracks[0].clips[1].as_ref().expect("a clip");
        prop_assert_eq!((made.name.as_str(), made.length_beats.to_bits()), ("Bass", 16.0_f64.to_bits()));
    }

    /// 曲も、トラックごとに: 名前も、置いたところも同じ。曲にないトラックは、番号を取らない。
    #[test]
    fn a_song_that_is_exported_is_imported_again_track_by_track(
        tracks in prop::collection::vec((notes(1..40, 4_000), prop::option::weighted(0.8, 0_u32..8)), 1..5),
    ) {
        prop_assume!(tracks.iter().any(|own| own.1.is_some()));
        let mut desk = Desk::new(&[], 16.0);
        // 1 と 2 は、もうある。
        for (number, (notes, bar)) in (3..).zip(&tracks) {
            desk.run(Command::TrackAdd { name: format!("Part {number}") });
            desk.fill(number, notes, 16.0);
            if let Some(bar) = bar {
                desk.run(Command::ArrangeAdd {
                    track: number.into(),
                    scene: 1.into(),
                    start: SongPosition::Beats(f64::from(bar * 4)),
                    length: None,
                });
            }
        }
        let out = desk.out();
        desk.app.execute(&export(out.clone(), MidiWhat::Song)).expect("written");
        // 1 つめは、テンポのトラック。
        let mut from = 2;
        for (number, (_, bar)) in (3..).zip(&tracks) {
            let Some(bar) = bar else { continue };
            desk.app.execute(&import(out.clone(), from, number)).expect("placed");
            from += 1;
            let moved = |own: Written| (own.0, own.1 + bar * 4 * 960, own.2);
            let wanted: Vec<_> = desk.notes(number, 0).into_iter().map(moved).collect();
            prop_assert_eq!(desk.notes(number, 1), wanted);
            let project = desk.app.document().session().project();
            let made = project.tracks[number - 1].clips[1].as_ref().expect("a clip");
            prop_assert_eq!(&made.name, &format!("Part {number}"));
        }
        desk.app.execute(&import(out, from, 1)).expect_err("no more tracks");
    }
}
