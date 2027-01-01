//! 弾いた音をノートに録る依頼の一生。音声スレッドの印は、テストが手で渡す。

#![cfg(test)]
#![expect(
    clippy::disallowed_types,
    reason = "音声スレッドの側を、テストが App の外から進める"
)]

use std::sync::{Arc, Mutex};

use aoto_app::{App, AudioAsk, Document, Error, Sound};
use aoto_core::{
    Beats, ClipId, Command, CommandError, NewNote, Project, QuantizeGrid, SampleFrame, Session,
    TakeEnd, TrackId, MAX_NOTES_PER_CLIP,
};
use aoto_engine::jot::{Jot, Jotted};
use aoto_ipc::{AudioRefusal, AudioReport, Expected, NoteRecorded, Request, SlotRef, View};

const ANY: Expected = Expected::NOTHING;
const STOP: Request = Request::RecordStop {
    take: None,
    expected: ANY,
};

#[derive(Default)]
struct Device {
    jots: Vec<Jot>,
    beat: f64,
    jotting: bool,
    lost: u32,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Device>>);

impl Sound for Fake {
    fn publish(&mut self, _: &Document) {}

    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }

    fn start_performance(&mut self, _: &Document) -> Result<(), AudioRefusal> {
        Ok(())
    }

    fn start_notes(
        &mut self,
        _: &Document,
        _: TrackId,
        _: Option<ClipId>,
    ) -> Result<(), AudioRefusal> {
        self.0.lock().expect("lock").jotting = true;
        Ok(())
    }

    fn stop_notes(&mut self) {}

    fn end_notes(&mut self, why: TakeEnd) -> Vec<Jot> {
        let mut device = self.0.lock().expect("lock");
        let mut left = std::mem::take(&mut device.jots);
        if std::mem::take(&mut device.jotting) {
            left.push(jot(device.beat, Jotted::Ended(why)));
        }
        left
    }

    fn noted(&mut self) -> Vec<Jot> {
        std::mem::take(&mut self.0.lock().expect("lock").jots)
    }

    fn noting_at(&self) -> Option<Beats> {
        let device = self.0.lock().expect("lock");
        device.jotting.then(|| beats(device.beat))
    }

    fn lost_keys(&self) -> u32 {
        self.0.lock().expect("lock").lost
    }
}

fn beats(at: f64) -> Beats {
    Beats::from_f64(at).expect("beats")
}

fn jot(at: f64, what: Jotted) -> Jot {
    Jot {
        frame: SampleFrame::ZERO,
        at: beats(at),
        what,
    }
}

const fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: ANY,
        gesture: None,
    }
}

fn start(scene: usize, quantize: Option<QuantizeGrid>) -> Request {
    Request::RecordStart {
        slot: SlotRef {
            track: 1.into(),
            scene: scene.into(),
        },
        quantize,
        expected: ANY,
    }
}

fn result(view: View) -> NoteRecorded {
    *view.note_recorded.expect("a result")
}

/// 置いたノート: 音程、始まり、長さ。
type Placed = (u8, f64, f64);

struct Stage {
    app: App,
    device: Fake,
}

impl Stage {
    /// アームしたトラックが 1 本、シーンが 2 つ。2 つめのシーンに、4 拍のクリップ (音が 1 つ)。
    fn new() -> Self {
        Self::of(Session::default())
    }

    /// 同じものを、空の `session` に。
    fn of(session: Session) -> Self {
        let device = Fake::default();
        let mut own = Self {
            app: App::with_sound(session, device.clone()),
            device,
        };
        own.edit(Command::TrackAdd {
            name: "Lead".to_owned(),
        });
        for name in ["A", "B"] {
            let name = name.to_owned();
            own.edit(Command::SceneAdd { name });
        }
        own.fill(2);
        own.edit(Command::TrackSetArm {
            track: 1.into(),
            armed: true,
        });
        own
    }

    /// `scene` のスロットに、4 拍のクリップを置く。
    fn fill(&mut self, scene: usize) {
        self.edit(Command::ClipSet {
            track: 1.into(),
            scene: scene.into(),
            name: "Loop".to_owned(),
        });
        self.edit(Command::NotesAdd {
            track: 1.into(),
            scene: aoto_core::ClipRef::Scene(scene.into()),
            notes: vec![NewNote {
                pitch: 36,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            }],
        });
    }

    fn ask(&mut self, request: &Request) -> Result<View, Error> {
        self.app.execute(request)
    }

    fn edit(&mut self, command: Command) -> View {
        self.ask(&dispatch(command)).expect("an edit")
    }

    fn project(&self) -> Project {
        self.app.document().session().project().clone()
    }

    fn hear(&self, at: f64, what: Jotted) {
        let mut device = self.device.0.lock().expect("lock");
        device.beat = at;
        device.jots.push(jot(at, what));
    }

    fn play(&self, key: u64, pitch: u8, from: f64, to: f64) {
        let velocity = 90;
        self.hear(
            from,
            Jotted::Struck {
                key,
                pitch,
                velocity,
            },
        );
        self.hear(to, Jotted::Let { key });
    }

    /// `scene` に録り始めて、曲の `at` 拍から録っている。
    fn rolling(scene: usize, at: f64) -> Self {
        Self::new().begun(scene, at)
    }

    fn begun(self, scene: usize, at: f64) -> Self {
        let mut own = self;
        let view = own.ask(&start(scene, None)).expect("started");
        assert!(!view.note_recording.expect("recording").begun);
        let lap = (scene == 2).then(|| beats(4.0));
        own.hear(at, Jotted::Opened { lap });
        let (view, told) = own.app.tend_notes().expect("told");
        assert!(matches!(told, Request::RecordStart { .. }));
        assert!(view.as_news().note_recording.expect("recording").begun);
        assert!(own.app.tend_notes().is_none());
        own
    }

    /// 頼んで、`at` で終わる。
    fn stop(&mut self, at: f64) -> NoteRecorded {
        let view = self.ask(&STOP).expect("stopping");
        assert!(view.note_recording.expect("recording").stopping);
        self.finish(at, TakeEnd::Asked)
    }

    /// 音声の側で、`at` で終わった。
    fn finish(&mut self, at: f64, why: TakeEnd) -> NoteRecorded {
        self.hear(at, Jotted::Closed { whole: true });
        self.hear(at, Jotted::Ended(why));
        let (view, told) = self.app.tend_notes().expect("told");
        assert!(matches!(told, Request::RecordStop { .. }));
        let view = view.as_news();
        assert!(view.note_recording.is_none());
        result(view)
    }

    /// クリップの長さと、(音程, 始まり, 長さ)。
    fn clip(&self, scene: usize) -> Option<(f64, Vec<Placed>)> {
        let project = self.project();
        let clip = project.tracks.first()?.clips.get(scene - 1)?.as_ref()?;
        let notes = clip.notes().iter();
        let notes = notes.map(|own| (own.pitch, own.start, own.length));
        Some((clip.length_beats, notes.collect()))
    }
}

/// 新しいクリップの長さは、録り始めたところの小節で切り上げる。途中で拍子が変わっても、その小節のまま。
#[test]
fn a_new_clip_is_as_long_as_the_bars_where_the_recording_began() {
    let mut song = Session::default();
    song.dispatch(&Command::SignatureChangeSet {
        at: 4.0.into(),
        numerator: 3,
        denominator: 4,
    })
    .expect("a change");
    for (from, to, length) in [(4.0, 9.5, 6.0), (0.0, 5.5, 8.0), (3.0, 6.5, 4.0)] {
        let mut stage = Stage::of(song.clone()).begun(1, from);
        stage.play(1, 60, from, from + 1.0);
        stage.stop(to);
        let told = stage.clip(1).expect("a clip");
        assert_eq!(told, (length, vec![(60, 0.0, 1.0)]), "from {from}");
    }
}

/// 終わるまで文書は変わらず、終わると 1 つの編集で置く。Undo 1 回で戻る。
#[test]
fn a_recording_becomes_a_new_clip_in_one_edit() {
    let mut stage = Stage::rolling(1, 4.0);
    let before = stage.project();
    let revision = stage.app.document().session().revision();
    stage.play(1, 60, 4.5, 5.0);
    stage.play(2, 64, 6.0, 9.5);
    assert!(stage.app.tend_notes().is_none());
    let view = stage.ask(&Request::Show).expect("shown");
    assert_eq!(view.note_recording.expect("recording").notes, 2);
    assert_eq!((view.revision, view.dirty), (revision, true));
    assert_eq!(*view.project, before);

    let result = stage.stop(10.0);
    assert_eq!((result.scene, result.notes), (Some(1), 2));
    assert_eq!((result.end, result.as_asked), (TakeEnd::Asked, true));
    assert_eq!((result.left_out, result.problem), (0, None));
    assert_eq!(result.revision, stage.app.document().session().revision());
    // 6 拍は、2 小節に切り上げる。
    let notes = vec![(60, 0.5, 0.5), (64, 2.0, 3.5)];
    assert_eq!(stage.clip(1), Some((8.0, notes)));
    stage.edit(Command::Undo);
    assert_eq!(stage.project(), before);
}

/// 何も弾かなければ、何も置かず、保存していない変更にもならない。
#[test]
fn nothing_played_changes_nothing() {
    let folder = aoto_cases::Folder::new("note-recording");
    let mut stage = Stage::new();
    let save = Request::Save {
        path: Some(folder.join("song.aoto")),
        overwrite: None,
        expected: ANY,
    };
    stage.ask(&save).expect("saved");
    stage.ask(&start(1, None)).expect("started");
    stage.hear(0.0, Jotted::Opened { lap: None });
    let revision = stage.app.document().session().revision();
    assert!(!stage.ask(&Request::Show).expect("shown").dirty);
    let _ = stage.app.tend_notes();
    let result = stage.stop(4.0);
    assert_eq!((result.scene, result.notes), (None, 0));
    assert_eq!((result.problem, result.left_out), (None, 0));
    assert_eq!(stage.app.document().session().revision(), revision);
    assert!(!stage.ask(&Request::Show).expect("shown").dirty);
    assert_eq!(stage.clip(1), None);

    // 1 つでも弾いたら、終了は断られる。
    stage.ask(&start(1, None)).expect("started");
    stage.hear(4.0, Jotted::Opened { lap: None });
    stage.play(1, 60, 4.0, 5.0);
    let quit = Request::Quit {
        discard: false,
        expected: ANY,
    };
    assert!(matches!(stage.ask(&quit), Err(Error::UnsavedChanges)));
    assert!(stage.ask(&Request::Show).expect("shown").dirty);
}

/// 重ねると、もうあるノートと長さには触らずに、足すだけ。格子に寄せるのは、足したものだけ。
#[test]
fn an_overdub_only_adds_to_the_clip() {
    let mut stage = Stage::new();
    let grid = Some(QuantizeGrid::Quarter);
    stage.ask(&start(2, grid)).expect("started");
    let lap = Some(beats(4.0));
    stage.hear(0.0, Jotted::Opened { lap });
    stage.play(1, 60, 1.1, 1.6);
    // 次の周で弾いて、継ぎ目を越えて押さえる。
    stage.play(2, 64, 7.0, 9.0);
    let _ = stage.app.tend_notes();
    let result = stage.stop(9.5);
    assert_eq!((result.scene, result.notes), (Some(2), 3));
    let notes = vec![
        (36, 0.0, 1.0),
        (60, 1.0, 0.5),
        (64, 3.0, 1.0),
        (64, 0.0, 1.0),
    ];
    let (length, mut found) = stage.clip(2).expect("a clip");
    found.sort_by(|a, b| (a.0, b.1).partial_cmp(&(b.0, a.1)).expect("an order"));
    assert_eq!((length, found), (4.0, notes));
}

/// 録っているあいだに縮めたクリップには、残った長さに入るものだけ。入らないものは数える。
#[test]
fn an_overdub_into_a_shortened_clip_counts_what_no_longer_fits() {
    let mut stage = Stage::rolling(2, 0.0);
    stage.play(1, 60, 0.5, 1.0);
    stage.play(2, 64, 3.0, 3.5);
    stage.edit(Command::ClipSetLength {
        track: 1.into(),
        scene: aoto_core::ClipRef::Scene(2.into()),
        beats: 2.0,
    });
    let result = stage.finish(3.6, TakeEnd::Asked);
    assert_eq!((result.notes, result.left_out), (1, 1));
}

/// 録っている先を消すと、先に置く。Undo で戻せば、弾いたノートも戻る。
#[test]
fn deleting_the_target_places_the_notes_first() {
    let scene = aoto_core::ClipRef::Scene;
    let cases = [
        (1, Command::TrackRemove { track: 1.into() }),
        (2, Command::TrackRemove { track: 1.into() }),
        (1, Command::SceneRemove { scene: 1.into() }),
        (2, Command::SceneRemove { scene: 2.into() }),
        (
            2,
            Command::ClipClear {
                track: 1.into(),
                scene: scene(2.into()),
            },
        ),
    ];
    for (slot, command) in cases {
        let mut stage = Stage::rolling(slot, 0.0);
        stage.play(1, 60, 0.5, 1.0);
        let view = stage.edit(command.clone());
        assert!(view.note_recording.is_none(), "{command:?}");
        let result = result(view);
        assert_eq!((result.scene, result.notes), (Some(slot), 1), "{command:?}");
        stage.edit(Command::Undo);
        let (_, notes) = stage.clip(slot).expect("a clip");
        assert!(notes.contains(&(60, 0.5, 0.5)), "{command:?}");
    }
}

/// 通らない削除も、ほかのところの削除も、録音を終えない。
#[test]
fn a_deletion_elsewhere_or_refused_leaves_the_recording_running() {
    let mut stage = Stage::rolling(1, 0.0);
    stage.play(1, 60, 0.5, 1.0);
    let gone = dispatch(Command::SceneRemove { scene: 9.into() });
    assert!(stage.ask(&gone).is_err());
    let view = stage.edit(Command::SceneRemove { scene: 2.into() });
    assert_eq!(view.note_recording.expect("recording").notes, 1);
    assert_eq!(stage.stop(4.0).scene, Some(1));
}

/// 頼まれたスロットが埋まっていたら、同じトラックの次の空きに。なければ、シーンを足す。
#[test]
fn a_slot_filled_meanwhile_moves_the_clip_to_the_next_empty_one() {
    let mut stage = Stage::rolling(1, 0.0);
    stage.play(1, 60, 0.5, 1.0);
    stage.fill(1);
    let result = stage.stop(4.0);
    assert_eq!((result.scene, result.as_asked), (Some(3), false));
    assert!(result.new_scene);
    assert_eq!(stage.clip(3), Some((4.0, vec![(60, 0.5, 0.5)])));
    let before = stage.project().scenes.len();
    stage.edit(Command::Undo);
    assert_eq!(stage.project().scenes.len(), before - 1);
}

/// トラックを Undo で消したら、置くところがない。弾いた数を言って、何も変えない。
#[test]
fn a_track_undone_meanwhile_leaves_nothing_to_place_into() {
    let mut stage = Stage::rolling(1, 0.0);
    stage.play(1, 60, 0.5, 1.0);
    while !stage.project().tracks.is_empty() {
        stage.edit(Command::Undo);
    }
    let revision = stage.app.document().session().revision();
    let (view, _) = stage.app.tend_notes().expect("told");
    let result = result(view.as_news());
    assert_eq!((result.scene, result.left_out), (None, 1));
    assert!(matches!(
        result.why.as_deref(),
        Some(CommandError::NoSuchTrack { .. })
    ));
    assert_eq!(result.problem, result.why.map(|why| why.to_string()));
    assert_eq!(stage.app.document().session().revision(), revision);
}

/// 別の文書にすると、ほかの変更と一緒に捨てる。尋ねずに終わるときは、置いてから終わる。
#[test]
fn notes_never_land_in_another_document() {
    let mut stage = Stage::rolling(1, 0.0);
    stage.play(1, 60, 0.5, 1.0);
    let view = stage.ask(&Request::New { expected: ANY }).expect("new");
    assert!(view.note_recording.is_none() && !view.dirty);
    let found = result(view);
    assert_eq!((found.end, found.scene), (TakeEnd::DocumentReplaced, None));
    assert_eq!(found.left_out, 1);
    assert_eq!(stage.project().tracks, [] as [aoto_core::Track; 0]);

    let mut stage = Stage::rolling(1, 0.0);
    stage.play(1, 60, 0.5, 1.0);
    stage.app.leave();
    assert!(stage.clip(1).is_some());
}

/// 断られたら、何も始まっていない。
#[test]
fn a_refused_start_begins_nothing() {
    let mut stage = Stage::new();
    stage.edit(Command::TrackSetArm {
        track: 1.into(),
        armed: false,
    });
    let refused = stage.ask(&start(1, None));
    assert!(matches!(refused, Err(Error::NotArmed { .. })));
    assert!(matches!(stage.ask(&STOP), Err(Error::NotRecording)));
    assert!(!stage.device.0.lock().expect("lock").jotting);

    let mut stage = Stage::rolling(1, 0.0);
    let song = Request::SongRecordStart { expected: ANY };
    for request in [start(1, None), start(2, None), song.clone()] {
        let refused = stage.ask(&request);
        assert!(matches!(refused, Err(Error::AlreadyRecording { .. })));
    }
    let other = Request::RecordStop {
        take: Some("notes-9".to_owned()),
        expected: ANY,
    };
    assert!(matches!(
        stage.ask(&other),
        Err(Error::OtherRecording { .. })
    ));

    let mut stage = Stage::new();
    stage.ask(&song).expect("started");
    let refused = stage.ask(&start(1, None));
    assert!(matches!(refused, Err(Error::AlreadyRecordingTheSong)));
}

/// 入りきらなくなったところで終わり、そこまでは置く。印がどう分かれて届いても、同じ。
#[test]
fn a_full_clip_ends_the_recording_with_everything_that_fits() {
    let play = |at_once: usize| {
        let mut stage = Stage::rolling(2, 0.0);
        for (key, turn) in (1..=MAX_NOTES_PER_CLIP).zip((0_u8..=255).cycle()) {
            let at = f64::from(turn) / 64.0;
            stage.play(key as u64, 60, at, at + 0.01);
            if key.is_multiple_of(at_once) {
                if let Some((view, _)) = stage.app.tend_notes() {
                    return (result(view.as_news()), stage.clip(2).expect("a clip"));
                }
            }
        }
        panic!("the clip never filled up");
    };
    let (result, clip) = play(1);
    assert_eq!(
        (result.end, result.problem.clone()),
        (TakeEnd::ClipFull, None)
    );
    assert_eq!(clip.1.len(), MAX_NOTES_PER_CLIP);
    assert_eq!((result.notes, result.left_out), (MAX_NOTES_PER_CLIP - 1, 1));
    let (late, same) = play(MAX_NOTES_PER_CLIP);
    assert_eq!((late.end, late.notes), (result.end, result.notes));
    assert_eq!((late.left_out, same), (result.left_out, clip));
}

/// クリップの長さの上限で終わり、置く。鍵を何も動かさなくても終わる。
#[test]
fn a_recording_ends_at_the_longest_clip() {
    let mut stage = Stage::rolling(1, 4.0);
    stage.play(1, 60, 5.0, 6.0);
    assert!(stage.app.tend_notes().is_none());
    stage.device.0.lock().expect("lock").beat = 1_030.0;
    let (view, _) = stage.app.tend_notes().expect("told");
    let result = result(view.as_news());
    assert_eq!((result.end, result.notes), (TakeEnd::TooLong, 1));
    assert_eq!(stage.clip(1), Some((1_024.0, vec![(60, 1.0, 1.0)])));
}

/// 音にならなかった鍵の数と、ベンドを使ったことは、結果に出る。
#[test]
fn lost_keys_and_bends_are_told() {
    let mut stage = Stage::new();
    stage.device.0.lock().expect("lock").lost = 7;
    stage.ask(&start(1, None)).expect("started");
    stage.hear(0.0, Jotted::Opened { lap: None });
    stage.play(1, 60, 0.0, 1.0);
    stage.hear(1.0, Jotted::Bent);
    stage.device.0.lock().expect("lock").lost = 10;
    let _ = stage.app.tend_notes();
    let result = stage.stop(4.0);
    assert_eq!((result.lost, result.bent), (3, true));
}

/// 境界を待っているあいだに、もう 1 度頼むと、その場で置く。押さえたままの鍵は、そこまで。
#[test]
fn a_second_stop_places_the_notes_without_waiting_for_the_boundary() {
    let mut stage = Stage::rolling(1, 0.0);
    stage.play(1, 60, 0.5, 1.0);
    stage.hear(
        2.0,
        Jotted::Struck {
            key: 2,
            pitch: 64,
            velocity: 90,
        },
    );
    stage.device.0.lock().expect("lock").beat = 2.5;
    let waiting = stage.ask(&STOP).expect("stopping");
    assert!(waiting.note_recording.expect("recording").stopping);
    let revision = waiting.revision;
    let view = stage.ask(&STOP).expect("ended");
    assert!(view.note_recording.is_none() && view.revision > revision && view.dirty);
    let found = result(view);
    assert_eq!(
        (found.end, found.scene, found.notes),
        (TakeEnd::Asked, Some(1), 2)
    );
    let placed = vec![(60, 0.5, 0.5), (64, 2.0, 0.5)];
    assert_eq!(stage.clip(1), Some((4.0, placed)));
    assert!(matches!(stage.ask(&STOP), Err(Error::NotRecording)));
}

/// 途中で 2 度テンポの変わる、ノート 1 つの MIDI ファイル (96 tick): 1 拍めから 60 BPM、2 拍めから 240 BPM。
const PACED: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x1a\0\x90\x3c\x64\
    \x60\xff\x51\x03\x0f\x42\x40\x60\xff\x51\x03\x03\xd0\x90\x60\x80\x3c\0\0\xff\x2f\0";

/// 録っているあいだに MIDI ファイルのテンポを置いても、`tempo-change-set` を 1 つずつしたのと同じ: 断らず、録り続ける。
#[test]
fn the_tempos_of_a_file_arrive_during_a_take_like_tempo_changes_by_hand() {
    let folder = aoto_cases::Folder::new("paced-notes");
    let path = folder.join("a.mid");
    std::fs::write(&path, PACED).expect("written");
    let import = Request::MidiImport {
        order: aoto_ipc::MidiOrder {
            path,
            from: 1,
            channel: None,
            track: 1.into(),
            scene: 3.into(),
            tempos_at: Some(0.0.into()),
        },
        expected: ANY,
    };
    let mut ends = Vec::new();
    for by_hand in [false, true] {
        let mut stage = Stage::rolling(1, 0.0);
        stage.play(1, 60, 0.5, 1.5);
        stage.edit(Command::SceneAdd { name: "C".into() });
        if by_hand {
            for (at, bpm) in [(1.0, 60.0), (2.0, 240.0)] {
                let at = at.into();
                stage.edit(Command::TempoChangeSet { at, bpm });
            }
        } else {
            let placed = stage.ask(&import).expect("placed").midi_placed;
            assert_eq!(placed.expect("placed").tempos.expect("tempos").placed, 2);
        }
        stage.play(2, 64, 2.5, 3.5);
        let result = stage.stop(5.0);
        assert_eq!((result.notes, result.problem), (2, None));
        let tempo = stage.project().song_tempo();
        assert!(!tempo.is_constant());
        ends.push((stage.clip(1).expect("a clip"), tempo));
    }
    assert_eq!(ends[0], ends[1]);
}
