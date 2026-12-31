//! 弾いた音をノートに録る画面の台本。録るのは本物の `App` で、音声スレッドの印は、ここで手で渡す (デバイスは開かない)。

use std::sync::{Arc, Mutex};

use aoto_app::{AudioAsk, Document, Sound};
use aoto_core::{Beats, ClipId, ClipRef, NewNote, SampleFrame, TakeEnd, TrackId};
use aoto_engine::jot::{Jot, Jotted};
use aoto_ipc::{AudioRefusal, AudioReport, SlotRef};

use super::exports::dispatch;
use super::{expecting, json, run, whole, App, Command, Place, Request, Session, Value, View, NOW};

/// まだ読まれていない印と、音にならなかった鍵の動きの数。
#[derive(Clone, Default)]
struct Keys(Arc<Mutex<(Vec<Jot>, u32)>>);

impl Keys {
    fn take(&self) -> Vec<Jot> {
        std::mem::take(&mut self.0.lock().expect("lock").0)
    }
}

impl Sound for Keys {
    fn publish(&mut self, _: &Document) {}

    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }

    fn start_notes(
        &mut self,
        _: &Document,
        _: TrackId,
        _: Option<ClipId>,
    ) -> Result<(), AudioRefusal> {
        Ok(())
    }

    fn end_notes(&mut self, _: TakeEnd) -> Vec<Jot> {
        self.take()
    }

    fn noted(&mut self) -> Vec<Jot> {
        self.take()
    }

    fn lost_keys(&self) -> u32 {
        self.0.lock().expect("lock").1
    }
}

struct Studio {
    place: Place,
    app: App,
    keys: Keys,
    /// 録るトラックとシーンの番号 (どちらも、足したもの)。
    track: usize,
    scene: usize,
}

impl Studio {
    /// デモに、録音の対象にした音源のトラック `track` と、空のシーン `scene` を足した曲。トラックのシーン 1 には、クリップがある。
    fn new(name: &str, track: &str, scene: &str) -> Self {
        let mut place = Place::new(name);
        let keys = Keys::default();
        let recovery = place.recovery();
        let app =
            App::with_sound_and_recovery(Session::demo(), keys.clone(), Ok(recovery.as_path()));
        place.name_run(&app.view().document.to_string(), NOW);
        let project = app.view().project;
        let (at, last) = (project.tracks.len() + 1, project.scenes.len() + 1);
        let mut own = Self {
            place,
            app,
            keys,
            track: at,
            scene: last,
        };
        own.edit(Command::TrackAdd {
            name: track.to_owned(),
        });
        own.edit(Command::SceneAdd {
            name: scene.to_owned(),
        });
        own.fill(1);
        own.edit(Command::TrackSetArm {
            track: at.into(),
            armed: true,
        });
        own
    }

    fn edit(&mut self, command: Command) {
        dispatch(&mut self.app, command);
    }

    /// `scene` に、音が 1 つの、4 拍のクリップを置く。
    fn fill(&mut self, scene: usize) {
        let track = self.track.into();
        self.edit(Command::ClipSet {
            track,
            scene: scene.into(),
            name: "Pulse".to_owned(),
        });
        self.edit(Command::NotesAdd {
            track,
            scene: ClipRef::from(scene),
            notes: vec![NewNote {
                pitch: 48,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            }],
        });
    }

    fn hear(&self, at: f64, what: Jotted) {
        self.keys.0.lock().expect("lock").0.push(Jot {
            frame: SampleFrame::ZERO,
            at: Beats::from_f64(at).expect("beats"),
            what,
        });
    }

    fn start(&mut self, scene: usize) -> View {
        let request = Request::RecordStart {
            slot: SlotRef {
                track: self.track.into(),
                scene: scene.into(),
            },
            quantize: None,
            expected: expecting(&self.app.view()),
        };
        run(&mut self.app, &request)
    }

    /// `scene` に録り始めて、`from` 拍から、半拍ごとに 6 音を弾いた。
    fn play(&mut self, scene: usize, from: f64) {
        self.start(scene);
        self.edit(Command::TransportStart);
        let lap = (scene != self.scene).then(|| Beats::from_f64(4.0).expect("beats"));
        self.hear(from, Jotted::Opened { lap });
        for (key, pitch) in (1_u32..).zip([48, 51, 55, 58, 55, 51]) {
            let at = from + f64::from(key) / 2.0;
            let velocity = 96;
            let key = key.into();
            self.hear(
                at,
                Jotted::Struck {
                    key,
                    pitch,
                    velocity,
                },
            );
            self.hear(at + 0.25, Jotted::Let { key });
        }
        assert!(self.app.tend_notes().is_some(), "録り始めた");
    }

    fn end(&mut self, at: f64) {
        self.hear(at, Jotted::Closed { whole: true });
        self.hear(at, Jotted::Ended(TakeEnd::Asked));
        assert!(self.app.tend_notes().is_some(), "置いた");
    }

    fn script(&mut self) -> Value {
        let view = self.app.view();
        json!({ "start": self.place.settle(&whole(&view)), "steps": [] })
    }
}

/// 頼んだスロットが録っているあいだに埋まり、鍵の動きが多すぎて、ベンドも使った。
fn troubled() -> Value {
    let mut own = Studio::new("notes-troubled", "Keys", "Verse");
    let scene = own.scene;
    own.play(scene, 8.0);
    own.hear(11.5, Jotted::Bent);
    own.keys.0.lock().expect("lock").1 = 4;
    own.fill(scene);
    own.end(12.0);
    let result = own.app.view().note_recorded.expect("a result");
    assert!(!result.as_asked && result.bent && result.lost == 4);
    own.script()
}

/// 名前が `map_` で始まるものは、機能地図用。
pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    let new = |name| Studio::new(name, "Keys", "Verse");
    let map = || Studio::new("notes-map", "<track>", "<scene>");
    let mut waiting = new("notes-waiting");
    waiting.start(1);
    let mut live = new("notes-live");
    live.play(live.scene, 8.0);
    let mut over = new("notes-over");
    over.play(1, 0.0);
    let mut laid = new("notes-laid");
    laid.play(laid.scene, 8.0);
    laid.end(12.0);
    let mut map_live = map();
    map_live.play(map_live.scene, 8.0);
    let mut map_laid = map();
    map_laid.play(map_laid.scene, 8.0);
    map_laid.end(12.0);
    vec![
        ("notes_ready", new("notes-ready").script()),
        ("notes_waiting", waiting.script()),
        ("notes_live", live.script()),
        ("notes_over", over.script()),
        ("notes_laid", laid.script()),
        ("notes_troubled", troubled()),
        ("map_notes_ready", map().script()),
        ("map_notes_live", map_live.script()),
        ("map_notes_laid", map_laid.script()),
    ]
}
