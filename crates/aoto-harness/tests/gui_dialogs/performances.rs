//! 演奏を曲に録る画面の台本。録るのは本物の `App` で、音声スレッドの印は、ここで手で渡す (デバイスは開かない)。

use std::sync::{Arc, Mutex};

use aoto_app::{AudioAsk, Document, Sound};
use aoto_core::{
    Automated, Beats, ClipOrigin, ClipRef, CommandError, Host, ParamId, SampleFrame, SongPosition,
    TakeEnd,
};
use aoto_engine::marks::{Marked, Played, PlayedMark};
use aoto_ipc::{AudioRefusal, AudioReport, KnobLeftOut, KnobLeftOutReason};

use super::exports::dispatch;
use super::{expecting, json, run, whole, App, Command, Place, Request, Session, Value, View, NOW};

/// まだ読まれていない印。
#[derive(Clone, Default)]
struct Marks(Arc<Mutex<Vec<PlayedMark>>>);

impl Marks {
    fn take(&self) -> Vec<PlayedMark> {
        std::mem::take(&mut self.0.lock().expect("lock"))
    }
}

impl Sound for Marks {
    fn publish(&mut self, _: &Document) {}

    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }

    fn start_performance(&mut self, _: &Document) -> Result<(), AudioRefusal> {
        Ok(())
    }

    fn end_performance(&mut self, _: TakeEnd) -> Vec<PlayedMark> {
        self.take()
    }

    fn performed(&mut self) -> Vec<PlayedMark> {
        self.take()
    }
}

struct Studio {
    place: Place,
    app: App,
    marks: Marks,
    launches: u64,
}

impl Studio {
    /// デモに、曲とループのあるプロジェクト。
    fn new(name: &str) -> Self {
        let mut place = Place::new(name);
        let marks = Marks::default();
        let recovery = place.recovery();
        let app =
            App::with_sound_and_recovery(Session::demo(), marks.clone(), Ok(recovery.as_path()));
        place.name_run(&app.view().document.to_string(), NOW);
        let mut own = Self {
            place,
            app,
            marks,
            launches: 0,
        };
        for (track, scene, start, length) in [
            (1, 1, 0.0, 32.0),
            (2, 2, 0.0, 8.0),
            (2, 3, 8.0, 24.0),
            (4, 1, 0.0, 32.0),
            (5, 2, 8.0, 24.0),
        ] {
            own.edit(Command::ArrangeAdd {
                track: track.into(),
                scene: ClipRef::from(scene),
                start: SongPosition::Beats(start),
                length: Some(length),
            });
        }
        own.edit(Command::LoopSet {
            start: 16.0.into(),
            end: 32.0.into(),
        });
        own.edit(Command::LoopSetEnabled { enabled: true });
        own
    }

    fn edit(&mut self, command: Command) {
        dispatch(&mut self.app, command);
    }

    fn mark(&self, at: f64, what: Marked) {
        self.marks.0.lock().expect("lock").push(PlayedMark {
            frame: SampleFrame::ZERO,
            beat: Beats::from_f64(at).expect("beats"),
            what,
        });
    }

    /// `at` 拍で、トラック `track` がシーン `scene` のクリップを鳴らし始める (無ければ、止まる)。
    fn plays(&mut self, at: f64, track: usize, scene: Option<usize>) {
        self.launches += 1;
        let project = self.app.view().project;
        let own = &project.tracks[track - 1];
        let now = scene.map_or(Played::Stopped, |scene| Played::Clip {
            clip: own.clips[scene - 1].as_ref().expect("a clip").id,
            origin: ClipOrigin::at(Beats::from_f64(at).expect("beats")),
            launch: self.launches,
        });
        let track = own.id;
        self.mark(at, Marked::Source { track, now });
        let track = track.into();
        self.edit(scene.map_or(Command::TrackStopNow { track }, |scene| {
            Command::ClipLaunch {
                track,
                scene: scene.into(),
            }
        }));
    }

    fn start(&mut self) -> View {
        let expected = expecting(&self.app.view());
        run(&mut self.app, &Request::SongRecordStart { expected })
    }

    /// 3 小節めから録りはじめ、ループで 1 度折り返して、いま 2 周めの途中。Hats は止めてある。
    fn perform(&mut self) {
        self.start();
        self.edit(Command::TransportStart);
        self.mark(8.0, Marked::Began);
        self.plays(8.0, 1, Some(3));
        self.plays(8.0, 2, Some(2));
        self.plays(16.0, 3, Some(2));
        self.plays(20.0, 5, None);
        let end = Beats::from_f64(32.0).expect("beats");
        self.mark(16.0, Marked::Wrapped { end });
        self.plays(20.0, 2, Some(3));
        self.edit(Command::TransportSeek {
            position: SongPosition::Beats(26.0),
        });
        assert!(self.app.tend_performance().is_some(), "録り始めた");
    }

    /// 始まりが `view` で、録っている演奏の中身を添えた台本。
    fn script(&mut self, view: &View) -> Value {
        let mut script = json!({ "start": self.place.settle(&whole(view)), "steps": [] });
        if let Some(change) = self.app.performance_change(true) {
            script["performed"] = self.place.settle(&change);
        }
        script
    }
}

fn waiting() -> Value {
    let mut own = Studio::new("perform-waiting");
    let view = own.start();
    own.script(&view)
}

/// 5 小節めから 8 小節めまでのパンチ。曲は 3 小節めにいて、起動したクリップが、もう鳴っている。
fn punched() -> Value {
    let mut own = Studio::new("perform-punch");
    own.edit(Command::PunchSet {
        start: 16.0.into(),
        end: 32.0.into(),
    });
    own.edit(Command::PunchSetEnabled { enabled: true });
    own.start();
    own.mark(8.0, Marked::Began);
    own.plays(8.0, 1, Some(3));
    own.edit(Command::TransportSeek {
        position: SongPosition::Beats(10.0),
    });
    assert!(own.app.tend_performance().is_some(), "録り始めた");
    let view = own.app.view();
    own.script(&view)
}

fn live() -> Value {
    let mut own = Studio::new("perform-live");
    own.perform();
    let mut view = own.app.view();
    // つまみの動きは、再生位置の報告がないと録れない (`knob_writing` のテストは、本物のエンジンで録る)。ここでは、数だけを入れる。
    view.song_recording.as_mut().expect("live").knobs = 3;
    own.script(&view)
}

/// 曲を止めたので終わった。鳴らしたクリップの 1 つは、録っているあいだにスロットから消えた。
fn laid() -> Studio {
    let mut own = Studio::new("perform-laid");
    own.perform();
    own.edit(Command::ClipClear {
        track: 2.into(),
        scene: 2.into(),
    });
    own.mark(28.0, Marked::Ended(TakeEnd::TransportStopped));
    assert!(own.app.tend_performance().is_some(), "終わった");
    own
}

fn ended() -> Value {
    let mut own = laid();
    let view = own.app.view();
    let result = view.song_recorded.as_ref().expect("a result");
    assert!(result.changed && result.from_copies > 0, "{result:?}");
    own.script(&view)
}

/// つまみの動きも書いた。クリップが自分の線を持つ値と、時間で動かせない値は、書けなかった (数と名前だけを、ここで入れる)。
fn knobs() -> Value {
    let mut own = laid();
    let mut view = own.app.view();
    let left_out = |track: usize, param, reason| {
        let track = &view.project.tracks[track - 1];
        let device = track
            .devices
            .iter()
            .find(|own| own.settings.get(param).is_some());
        let device = device.expect("a device").id;
        KnobLeftOut {
            track: Host::Track(track.id),
            target: Automated::DeviceParam { device, param }.into(),
            reason,
            message: String::new(),
        }
    };
    let names = vec![
        left_out(2, ParamId::CutoffHz, KnobLeftOutReason::ClipLine),
        left_out(3, ParamId::CutoffHz, KnobLeftOutReason::ClipLine),
    ];
    let result = view.song_recorded.as_mut().expect("a result");
    (result.knobs, result.knobs_left_out) = (3, names);
    own.script(&view)
}

/// 曲に並べられなかった。本物で起こすには 40 万のノートが要るので、理由だけを、本物の断りの文に替える。
fn failed() -> Value {
    let mut own = Studio::new("perform-failed");
    let mut view = own.app.view();
    let mut result = laid().app.view().song_recorded.expect("a result");
    result.document = view.document;
    result.revision = view.revision;
    result.changed = false;
    (result.placed, result.from_copies) = (0, 0);
    result.problem = Some(CommandError::TooManyParts { found: 412_096 }.to_string());
    view.song_recorded = Some(result);
    own.script(&view)
}

pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    vec![
        ("perform_waiting", waiting()),
        ("perform_punch", punched()),
        ("perform_live", live()),
        ("perform_laid", ended()),
        ("perform_knobs", knobs()),
        ("perform_failed", failed()),
    ]
}
