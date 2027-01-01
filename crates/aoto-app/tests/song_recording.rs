//! 演奏を曲に録る依頼の一生。音声スレッドの印は、テストが手で渡す。

#![cfg(test)]
#![expect(
    clippy::disallowed_types,
    reason = "音声スレッドの側を、テストが App の外から進める"
)]

use std::sync::{Arc, Mutex};

use aoto_app::{App, AudioAsk, Document, Error, Sound};
use aoto_core::{
    Beats, ClipId, ClipOrigin, Command, NewNote, SampleFrame, Session, TakeEnd, TrackId,
};
use aoto_engine::marks::{Marked, Played, PlayedMark};
use aoto_ipc::{
    AudioRefusal, AudioReport, Expected, PerformedNow, PerformedSpan, PerformedTrack, Request,
    SongRecorded, View,
};

const ANY: Expected = Expected::NOTHING;

#[derive(Default)]
struct Device {
    marks: Vec<PlayedMark>,
    /// いまの拍。頼まれて終えるときの、終わりの印の拍になる。
    beat: f64,
    marking: bool,
    refuses: bool,
    published: usize,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Device>>);

impl Sound for Fake {
    fn publish(&mut self, _: &Document) {
        self.0.lock().expect("lock").published += 1;
    }

    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }

    fn start_performance(&mut self, _: &Document) -> Result<(), AudioRefusal> {
        let mut device = self.0.lock().expect("lock");
        if device.refuses {
            return Err(AudioRefusal::needs_app());
        }
        device.marking = true;
        Ok(())
    }

    fn end_performance(&mut self, why: TakeEnd) -> Vec<PlayedMark> {
        let mut device = self.0.lock().expect("lock");
        let mut left = std::mem::take(&mut device.marks);
        if std::mem::take(&mut device.marking) {
            left.push(mark(device.beat, Marked::Ended(why)));
        }
        left
    }

    fn performed(&mut self) -> Vec<PlayedMark> {
        std::mem::take(&mut self.0.lock().expect("lock").marks)
    }
}

fn beats(at: f64) -> Beats {
    Beats::from_f64(at).expect("beats")
}

fn mark(at: f64, what: Marked) -> PlayedMark {
    PlayedMark {
        frame: SampleFrame::ZERO,
        beat: beats(at),
        what,
    }
}

struct Stage {
    app: App,
    device: Fake,
}

impl Stage {
    /// トラックが 1 本、クリップが 2 つ (4 拍、音が 1 つずつ)。
    fn new() -> Self {
        let device = Fake::default();
        let mut own = Self {
            app: App::with_sound(Session::default(), device.clone()),
            device,
        };
        own.edit(Command::TrackAdd {
            name: "Lead".to_owned(),
        });
        for scene in 1..=2_usize {
            let name = scene.to_string();
            own.edit(Command::SceneAdd { name });
            own.edit(Command::ClipSet {
                track: 1.into(),
                scene: scene.into(),
                name: "Loop".to_owned(),
            });
        }
        own
    }

    fn ask(&mut self, request: &Request) -> Result<View, Error> {
        self.app.execute(request)
    }

    fn edit(&mut self, command: Command) -> View {
        self.ask(&dispatch(command)).expect("an edit")
    }

    fn track(&self) -> TrackId {
        self.app.document().session().project().tracks[0].id
    }

    fn clip(&self, scene: usize) -> ClipId {
        let track = &self.app.document().session().project().tracks[0];
        track.clips[scene - 1].as_ref().expect("a clip").id
    }

    fn hear(&self, at: f64, what: Marked) {
        let mut device = self.device.0.lock().expect("lock");
        device.beat = at;
        device.marks.push(mark(at, what));
    }

    fn launch(&self, at: f64, clip: ClipId) {
        let track = self.track();
        let origin = ClipOrigin::at(beats(at));
        let now = Played::Clip {
            clip,
            origin,
            launch: 1,
        };
        self.hear(at, Marked::Source { track, now });
    }

    fn at(&self, beat: f64) {
        self.device.0.lock().expect("lock").beat = beat;
    }

    /// 録り始めて、0 拍から 1 つめのクリップを鳴らしている。
    fn rolling() -> Self {
        let mut own = Self::new();
        let view = own.ask(&START).expect("started");
        assert_eq!(view.song_recording.expect("recording").began, None);
        own.hear(0.0, Marked::Began);
        own.launch(0.0, own.clip(1));
        let (view, told) = own.app.tend_performance().expect("told");
        assert_eq!(told, START);
        let view = view.as_news();
        assert_eq!(view.song_recording.expect("recording").began, Some(0.0));
        assert!(own.app.tend_performance().is_none());
        own
    }

    /// 曲に並んだものの、(始まり, 終わり)。
    fn song(&self) -> Vec<(f64, f64)> {
        let tracks = &self.app.document().session().project().tracks;
        let all = tracks.iter().flat_map(|track| &track.song);
        all.map(|own| (own.start.to_f64(), own.end.to_f64()))
            .collect()
    }
}

const START: Request = Request::SongRecordStart { expected: ANY };
const STOP: Request = Request::SongRecordStop {
    turn: None,
    expected: ANY,
};
const CANCEL: Request = Request::SongRecordCancel {
    turn: None,
    expected: ANY,
};

const fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: ANY,
        gesture: None,
    }
}

fn result(view: View) -> SongRecorded {
    *view.song_recorded.expect("a result")
}

/// 終えると、1 つの編集で並ぶ。Undo 1 回で戻る。
#[test]
fn stopping_lays_the_performance_as_one_edit() {
    let mut stage = Stage::rolling();
    let before = stage.app.document().session().project().clone();
    stage.launch(4.0, stage.clip(2));
    stage.at(8.0);
    let published = stage.device.0.lock().expect("lock").published;
    let view = stage.ask(&STOP).expect("stopped");
    assert!(view.song_recording.is_none());
    assert!(view.dirty);
    let result = result(view);
    assert_eq!((result.end, result.changed), (TakeEnd::Asked, true));
    assert_eq!(result.revision, stage.app.document().session().revision());
    assert_eq!((result.from, result.to), (Some(0.0), Some(8.0)));
    let counts = (result.placed, result.from_copies, result.left_out);
    assert_eq!((counts, result.problem), ((2, 0, 0), None));
    assert_eq!(stage.song(), [(0.0, 4.0), (4.0, 8.0)]);
    assert!(stage.device.0.lock().expect("lock").published > published);
    stage.ask(&dispatch(Command::Undo)).expect("undone");
    assert_eq!(*stage.app.document().session().project(), before);
}

/// ひとりでに終わっても、同じように並び、画面に知らされる。理由は結果にある。
#[test]
fn an_end_of_its_own_lays_what_was_played_and_tells_the_window() {
    for why in [
        TakeEnd::Moved,
        TakeEnd::TransportStopped,
        TakeEnd::Crowded,
        TakeEnd::OutputLost,
    ] {
        let mut stage = Stage::rolling();
        stage.hear(3.0, Marked::Ended(why));
        let (view, told) = stage.app.tend_performance().expect("told");
        assert_eq!(
            told,
            Request::SongRecordStop {
                turn: Some(1),
                expected: ANY
            }
        );
        assert_eq!(result(view.as_news()).end, why);
        assert_eq!(stage.song(), [(0.0, 3.0)]);
        assert!(matches!(stage.ask(&STOP), Err(Error::NotRecording)));
    }
}

/// 鳴ったクリップを、録っているあいだに消しても、並ぶ。
#[test]
fn a_clip_deleted_while_recording_is_laid_from_its_copy() {
    let mut stage = Stage::new();
    stage.ask(&START).expect("started");
    stage.hear(0.0, Marked::Began);
    stage.launch(0.0, stage.clip(1));
    // アプリの刻みより先に、消す依頼が来る。
    stage.edit(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    stage.at(4.0);
    let result = result(stage.ask(&STOP).expect("stopped"));
    assert_eq!((result.placed, result.from_copies), (1, 1));
    assert_eq!(stage.song(), [(0.0, 4.0)]);
}

/// 録っているあいだにトラックを動かし、複製しても (#369)、鳴ったトラックの曲に並ぶ。
#[test]
fn a_performance_follows_its_track() {
    let mut stage = Stage::new();
    let own = stage.track();
    stage.ask(&START).expect("started");
    stage.hear(0.0, Marked::Began);
    stage.launch(0.0, stage.clip(1));
    stage.edit(Command::TrackDuplicate { track: own.into() });
    let view = stage.ask(&Request::Show).expect("shown");
    let last = view.project.tracks.len();
    stage.edit(Command::TrackMove {
        track: own.into(),
        position: last,
    });
    stage.at(4.0);
    let view = stage.ask(&STOP).expect("stopped");
    let laid = &view.project.tracks;
    let songs = laid.iter().map(|it| (it.id == own, it.song.len()));
    let songs: Vec<_> = songs.filter(|(_, count)| *count > 0).collect();
    assert_eq!(songs, [(true, 1)]);
    assert_eq!(laid[last - 1].id, own);
}

/// やめたら、何も変わらない。始まらないまま終えても、同じ。
#[test]
fn cancelling_or_never_beginning_changes_nothing() {
    let mut stage = Stage::rolling();
    let revision = stage.app.document().session().revision();
    let view = stage.ask(&CANCEL).expect("cancelled");
    assert!(view.song_recording.is_none() && view.song_recorded.is_none());
    stage.ask(&START).expect("started again");
    let result = result(stage.ask(&STOP).expect("stopped"));
    assert_eq!((result.from, result.to), (None, None));
    assert_eq!((result.placed, result.changed), (0, false));
    assert_eq!(stage.app.document().session().revision(), revision);
    assert_eq!(stage.song(), []);
}

/// 録り始めてから並べるまでは、保存していない変更がある。断られた終了は、何も変えない。
#[test]
fn a_performance_counts_as_unsaved_work() {
    let folder = aoto_cases::Folder::new("song-recording");
    let quit = |discard| Request::Quit {
        discard,
        expected: ANY,
    };
    let mut stage = Stage::new();
    let saved = stage.ask(&Request::Save {
        path: Some(folder.join("song.aoto")),
        overwrite: None,
        expected: ANY,
    });
    assert!(!saved.expect("saved").dirty);
    assert!(!stage.ask(&START).expect("started").dirty);
    stage.hear(0.0, Marked::Began);
    stage.launch(0.0, stage.clip(1));
    assert!(matches!(
        stage.ask(&quit(false)),
        Err(Error::UnsavedChanges)
    ));
    let view = stage.ask(&Request::Show).expect("shown");
    assert!(view.dirty && view.song_recording.is_some());

    let view = stage.ask(&quit(true)).expect("quit");
    assert!(view.song_recording.is_none());
    assert_eq!(result(view).end, TakeEnd::Quit);
    assert_eq!(stage.song(), []);
}

/// 別の文書にすると、ほかの変更と一緒に捨てる。尋ねずに終わるときは、並べてから終わる。
#[test]
fn a_performance_never_lands_in_another_document() {
    let mut stage = Stage::rolling();
    let view = stage.ask(&Request::New { expected: ANY }).expect("new");
    assert!(view.song_recording.is_none() && !view.dirty);
    let result = result(view);
    assert_eq!(
        (result.end, result.changed),
        (TakeEnd::DocumentReplaced, false)
    );
    assert!(!stage.device.0.lock().expect("lock").marking);
    assert_eq!(stage.song(), []);

    let mut stage = Stage::rolling();
    stage.at(4.0);
    stage.app.leave();
    assert_eq!(stage.song(), [(0.0, 4.0)]);
}

/// 断られたら、何も始まっていない。2 つは同時に録れない。
#[test]
fn a_refused_start_begins_nothing() {
    let mut stage = Stage::new();
    stage.device.0.lock().expect("lock").refuses = true;
    assert!(matches!(stage.ask(&START), Err(Error::Audio(_))));
    assert!(matches!(stage.ask(&STOP), Err(Error::NotRecording)));
    assert!(matches!(stage.ask(&CANCEL), Err(Error::NotRecording)));
    let mut stage = Stage::rolling();
    let again = stage.ask(&START);
    assert!(matches!(again, Err(Error::AlreadyRecordingTheSong)));
    let take = stage.ask(&Request::RecordStart {
        slot: aoto_ipc::SlotRef {
            track: 1.into(),
            scene: 1.into(),
        },
        quantize: None,
        expected: ANY,
    });
    assert!(matches!(take, Err(Error::AlreadyRecordingTheSong)));
}

/// 録っているあいだは、下の時間を動かせない (1 つでも、まとめてでも)。断っても、録音は続く。
#[test]
fn the_time_stays_while_a_performance_is_recorded() {
    let mut stage = Stage::rolling();
    stage.at(4.0);
    let insert = Command::ArrangeInsertTime {
        at: 0.0.into(),
        length: 4.0,
    };
    let delete = Command::ArrangeDeleteTime {
        start: 0.0.into(),
        end: 4.0.into(),
    };
    for command in [insert.clone(), delete] {
        let one = stage.ask(&Request::Dispatch {
            command: command.clone(),
            expected: ANY,
            gesture: None,
        });
        assert!(matches!(one, Err(Error::TimeUnderPerformance)), "{one:?}");
        let several = stage.ask(&Request::Batch {
            commands: vec![command],
            expected: ANY,
            gesture: None,
        });
        assert!(matches!(several, Err(Error::TimeUnderPerformance)));
    }
    stage.ask(&STOP).expect("the recording went on");
    assert_eq!(stage.song(), [(0.0, 4.0)]);
    let after = Request::Dispatch {
        command: insert,
        expected: ANY,
        gesture: None,
    };
    stage.ask(&after).expect("nothing is recorded any more");
    assert_eq!(stage.song(), [(4.0, 8.0)]);
}

/// 曲の上限に来る手前で終わり、そこまでは並ぶ。印がどう分かれて届いても、同じところで終わる。
#[test]
fn a_full_song_ends_the_recording_with_everything_that_fits() {
    let play = |at_once: usize| {
        let mut stage = Stage::rolling();
        let clips = [stage.clip(1), stage.clip(2)];
        for turn in 1..6_000_u32 {
            stage.launch(f64::from(turn) / 4.0, clips[turn as usize % 2]);
            if (turn as usize).is_multiple_of(at_once) {
                if let Some((view, _)) = stage.app.tend_performance() {
                    let result = result(view.as_news());
                    assert_eq!((result.end, result.problem), (TakeEnd::SongFull, None));
                    assert_eq!(result.placed, stage.song().len());
                    return result.placed;
                }
            }
        }
        panic!("the song never filled up")
    };
    let placed = play(400);
    assert!(
        (4_000..=aoto_core::MAX_PLACEMENTS).contains(&placed),
        "{placed}"
    );
    assert_eq!(play(1_000), placed);
}

/// 曲が空のトラックを止めただけなら、変えるものはない。失敗でもない。
#[test]
fn stopping_an_empty_track_changes_nothing_and_is_no_problem() {
    let mut stage = Stage::new();
    stage.ask(&START).expect("started");
    stage.hear(0.0, Marked::Began);
    let (track, now) = (stage.track(), Played::Stopped);
    stage.hear(0.0, Marked::Source { track, now });
    // ほかの依頼が先に印を読んでも、録り始めたことは、画面に知らされる。
    stage.edit(Command::TempoSet { bpm: 130.0 });
    let (_, told) = stage.app.tend_performance().expect("told");
    assert_eq!(told, START);
    stage.ask(&dispatch(Command::Undo)).expect("undone");
    stage.at(4.0);
    let result = result(stage.ask(&STOP).expect("stopped"));
    assert_eq!((result.placed, result.left_out), (0, 0));
    assert_eq!((result.changed, result.problem), (false, None));
    assert_eq!(stage.song(), []);
}

/// 録っているあいだに中身を大きくして、並べるときに曲の上限を超えたら、何も並べずに、そう言う。
#[test]
fn a_performance_that_no_longer_fits_says_so_and_changes_nothing() {
    let mut stage = Stage::rolling();
    let clips = [stage.clip(1), stage.clip(2)];
    for turn in 1..200_u32 {
        stage.launch(f64::from(turn) / 4.0, clips[turn as usize % 2]);
    }
    assert!(stage.app.tend_performance().is_none());
    for scene in 1..=2_usize {
        let note = |at: u32| NewNote {
            pitch: (at % 128) as u8,
            start: f64::from(at / 128) / 16.0,
            length: 0.0625,
            velocity: 100,
        };
        stage.edit(Command::NotesAdd {
            track: 1.into(),
            scene: scene.into(),
            notes: (0..4_096).map(note).collect(),
        });
    }
    let revision = stage.app.document().session().revision();
    stage.at(50.0);
    let result = result(stage.ask(&STOP).expect("stopped"));
    // 英語の文と、同じ断りのデータ。
    let why = result.why.expect("why").to_string();
    assert_eq!(result.problem.as_ref(), Some(&why));
    assert!(why.contains("400000"), "{why}");
    assert_eq!((result.placed, result.changed), (0, false));
    assert_eq!(stage.app.document().session().revision(), revision);
    assert_eq!(stage.song(), []);
}

/// 見ていた演奏が終わって、別の演奏になっていたら、終えも捨てもしない。
#[test]
fn another_performance_is_neither_ended_nor_thrown_away() {
    let mut stage = Stage::rolling();
    let first = Some(1);
    let stopped = stage.ask(&Request::SongRecordStop {
        turn: first,
        expected: ANY,
    });
    assert_eq!(result(stopped.expect("stopped")).turn, 1);
    let view = stage.ask(&START).expect("a second one");
    assert_eq!(view.song_recording.expect("recording").turn, 2);
    for late in [
        Request::SongRecordStop {
            turn: first,
            expected: ANY,
        },
        Request::SongRecordCancel {
            turn: first,
            expected: ANY,
        },
    ] {
        let refused = stage.ask(&late);
        assert!(matches!(
            refused,
            Err(Error::OtherPerformance { turn: 1, now: 2 })
        ));
    }
    let second = Request::SongRecordCancel {
        turn: Some(2),
        expected: ANY,
    };
    assert!(stage
        .ask(&second)
        .expect("cancelled")
        .song_recording
        .is_none());
}

/// 画面への知らせは、替わったトラックだけを、番号つきで運ぶ。頼まれれば、すべてを送り直す。
#[test]
fn the_window_hears_what_changed_and_can_ask_for_all_of_it() {
    let mut stage = Stage::rolling();
    stage.edit(Command::TrackAdd {
        name: "Other".to_owned(),
    });
    let (first, second) = (
        stage.track(),
        stage.app.document().session().project().tracks[1].id,
    );
    let clip = stage.clip(1);
    let begun = stage.app.performance_change(false).expect("the first");
    assert_eq!((begun.turn, begun.number, begun.whole), (1, 1, true));
    let now = Some(PerformedNow {
        start: 0.0,
        clip: Some(clip),
    });
    assert_eq!(
        begun.tracks,
        [PerformedTrack {
            track: first,
            spans: vec![],
            now: now.clone()
        }]
    );
    assert_eq!(stage.app.performance_change(false), None);

    stage.hear(
        2.0,
        Marked::Source {
            track: second,
            now: Played::Stopped,
        },
    );
    assert!(stage.app.tend_performance().is_none());
    let change = stage.app.performance_change(false).expect("a change");
    assert_eq!((change.number, change.whole), (2, false));
    let stopped = PerformedTrack {
        track: second,
        spans: vec![],
        now: Some(PerformedNow {
            start: 2.0,
            clip: None,
        }),
    };
    assert_eq!(change.tracks, std::slice::from_ref(&stopped));

    stage.launch(4.0, stage.clip(2));
    assert!(stage.app.tend_performance().is_none());
    let all = stage.app.performance_change(true).expect("all");
    assert_eq!((all.number, all.whole, all.tracks.len()), (3, true, 2));
    let span = PerformedSpan {
        start: 0.0,
        end: 4.0,
        clip: Some(clip),
    };
    assert_eq!(all.tracks[0].spans, [span]);

    stage.ask(&STOP).expect("stopped");
    assert_eq!(stage.app.performance_change(true), None);
    // 次の演奏は、また全体から。
    stage.ask(&START).expect("started");
    assert_eq!(
        stage.app.performance_change(false),
        None,
        "まだ始まっていない"
    );
    stage.hear(0.0, Marked::Began);
    assert!(stage.app.tend_performance().is_some());
    let again = stage.app.performance_change(false).expect("the first");
    assert_eq!((again.turn, again.number, again.whole), (2, 1, true));
    assert_eq!(again.tracks, []);
}

/// 途中で 2 度テンポの変わる、ノート 1 つの MIDI ファイル (96 tick)。頭には何も書いていない: 1 拍めから 60 BPM、2 拍めから 240 BPM。
const PACED: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x1a\0\x90\x3c\x64\
    \x60\xff\x51\x03\x0f\x42\x40\x60\xff\x51\x03\x03\xd0\x90\x60\x80\x3c\0\0\xff\x2f\0";

/// 録っているあいだに MIDI ファイルのテンポを置いても、`tempo-change-set` を 1 つずつしたのと同じ: 断らず、録り続ける。
#[test]
fn the_tempos_of_a_file_arrive_during_a_take_like_tempo_changes_by_hand() {
    let folder = aoto_cases::Folder::new("paced");
    let path = folder.join("a.mid");
    std::fs::write(&path, PACED).expect("written");
    let import = Request::MidiImport {
        order: aoto_ipc::MidiOrder {
            path,
            from: 1,
            channel: None,
            track: 1.into(),
            scene: 3.into(),
            tempos_at: Some(aoto_core::SongPosition::START),
        },
        expected: ANY,
    };
    let change = |at: f64, bpm| Command::TempoChangeSet {
        at: aoto_core::SongPosition::Beats(at),
        bpm,
    };
    let mut ends = Vec::new();
    for by_hand in [false, true] {
        let mut stage = Stage::rolling();
        stage.edit(Command::SceneAdd { name: "3".into() });
        if by_hand {
            stage.edit(change(1.0, 60.0));
            stage.edit(change(2.0, 240.0));
        } else {
            let placed = stage.ask(&import).expect("placed").midi_placed;
            assert_eq!(placed.expect("placed").tempos.expect("tempos").placed, 2);
        }
        stage.launch(4.0, stage.clip(2));
        stage.at(8.0);
        let result = result(stage.ask(&STOP).expect("stopped"));
        let tempo = stage.app.document().session().project().song_tempo();
        assert!(!tempo.is_constant());
        ends.push((result.end, result.placed, stage.song(), tempo));
    }
    assert_eq!(ends[0], ends[1]);
}
