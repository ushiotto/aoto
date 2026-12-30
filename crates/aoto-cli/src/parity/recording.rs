//! 録音・テイク・演奏・キットを、コマンドラインから。

use super::*;

/// 出力と入力の流れの代わり。録音が始まると、スレッドが両方のコールバックを、本当の時間の 10 倍の速さで呼ぶ。
#[derive(Default)]
pub(crate) struct Studio {
    pub(crate) stopping: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) closed: Arc<std::sync::atomic::AtomicBool>,
    /// 呼ばれた録音の回数 (前提で断られた依頼が、入力を開いていないこと)。
    pub(crate) opened: Arc<std::sync::atomic::AtomicUsize>,
    /// 始まる境が、いつまでも来ない。
    pub(crate) held: bool,
    /// まだ読まれていない、演奏の印。
    pub(crate) marks: Vec<aoto_engine::marks::PlayedMark>,
}

/// `beat` 拍で起きたことの印。
pub(crate) fn played(
    beat: u32,
    what: aoto_engine::marks::Marked,
) -> aoto_engine::marks::PlayedMark {
    aoto_engine::marks::PlayedMark {
        frame: aoto_core::SampleFrame::ZERO,
        beat: aoto_core::Beats::from_f64(f64::from(beat)).expect("beats"),
        what,
    }
}

impl aoto_app::Sound for Studio {
    fn publish(&mut self, _: &aoto_app::Document) {}

    fn audio(
        &mut self,
        _: aoto_app::AudioAsk<'_>,
        _: &aoto_app::Document,
    ) -> Result<aoto_ipc::AudioReport, aoto_ipc::AudioRefusal> {
        Err(aoto_ipc::AudioRefusal::needs_app())
    }

    fn start_recording(
        &mut self,
        _: &aoto_app::Document,
    ) -> Result<aoto_recording::Reel, aoto_ipc::AudioRefusal> {
        use aoto_core::{Beats, RecordEdge, SampleFrame, TakeEnd};
        use aoto_recording::{Format, Microphone, Pick, Speaker};
        let (mut input, mut output, reel) = aoto_recording::record(Format {
            channels: 1,
            pick: Pick { first: 0, count: 1 },
            input_rate: 48_000,
            output_rate: 48_000,
            offset: 0,
        });
        self.opened.fetch_add(1, Ordering::SeqCst);
        self.stopping = Arc::default();
        self.closed = Arc::default();
        let (stopping, closed) = (Arc::clone(&self.stopping), Arc::clone(&self.closed));
        let held = self.held;
        std::thread::spawn(move || {
            let mut ended = false;
            for block in 0.. {
                if closed.load(Ordering::SeqCst) {
                    return;
                }
                let at = 1_000_000_000 + block * 10_000_000;
                output.clock(block * 480, Speaker::leaves_at(at), Beats::ZERO);
                let end = !ended && block > 5 && stopping.load(Ordering::SeqCst);
                if !held && (block == 5 || end) {
                    output.edge(RecordEdge {
                        frame: SampleFrame::new(block * 480),
                        latency: 0,
                        closed: end.then_some(Beats::ZERO),
                        complete: false,
                        opened: (!end).then_some(Beats::ZERO),
                        end: end.then_some(TakeEnd::Asked),
                    });
                    ended = end;
                }
                input.fill(&[0.25; 480], Microphone::reached_at(at));
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        });
        Ok(reel)
    }

    fn stop_recording(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    /// トラック 1 のはじめのクリップを、0 拍から鳴らす。
    fn start_performance(
        &mut self,
        document: &aoto_app::Document,
    ) -> Result<(), aoto_ipc::AudioRefusal> {
        use aoto_engine::marks::{Marked, Played};
        let track = &document.session().project().tracks[0];
        let now = Played::Clip {
            clip: track.clips[0].as_ref().expect("a clip").id,
            origin: aoto_core::ClipOrigin::at(aoto_core::Beats::ZERO),
            launch: 1,
        };
        let track = track.id;
        self.marks = vec![
            played(0, Marked::Began),
            played(0, Marked::Source { track, now }),
        ];
        Ok(())
    }

    fn end_performance(&mut self, why: aoto_core::TakeEnd) -> Vec<aoto_engine::marks::PlayedMark> {
        let mut left = std::mem::take(&mut self.marks);
        left.push(played(4, aoto_engine::marks::Marked::Ended(why)));
        left
    }

    fn performed(&mut self) -> Vec<aoto_engine::marks::PlayedMark> {
        std::mem::take(&mut self.marks)
    }

    fn end_recording(&mut self, husk: aoto_recording::Husk) -> aoto_app::InputEnd {
        self.closed.store(true, Ordering::SeqCst);
        drop(husk);
        aoto_app::InputEnd::default()
    }
}

pub(crate) struct Pen(pub(crate) std::sync::mpsc::Sender<aoto_app::Scribing>);

impl aoto_app::Scribe for Pen {
    fn start(&mut self, scribing: aoto_app::Scribing) -> Result<(), Box<aoto_app::Scribing>> {
        self.0
            .send(scribing)
            .map_err(|std::sync::mpsc::SendError(scribing)| Box::new(scribing))
    }
}

/// `studio` で録音できる、起動中のアプリ。書くスレッドも、本物と同じに回る。
///
/// 一緒に返すものを持っているあいだ、ほかのテストは子プロセスを作らない: 書き終えたテイクを、すぐに押さえ直せる。
pub(crate) fn recording_app(
    workspace: &Workspace,
    studio: Studio,
) -> (LiveApp, std::sync::MutexGuard<'static, ()>) {
    let alone = super::tests::without_children();
    let recovery = workspace.dir.join("recovery");
    let app = App::with_sound_and_recovery(Session::default(), studio, Ok(&recovery));
    let (scribings, received) = std::sync::mpsc::channel::<aoto_app::Scribing>();
    let live = LiveApp::serving(
        workspace.dir.join("app.sock"),
        app.with_scribe(Pen(scribings)),
    );
    std::thread::spawn({
        let app = Arc::downgrade(&live.app);
        move || {
            for mut scribing in received {
                let started = std::time::Instant::now();
                while !scribing.step(started.elapsed()) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                let recorded = scribing.finish();
                let Some(app) = app.upgrade() else { return };
                let _ = app.lock().expect("lock").execute(recorded);
            }
        }
    });
    (live, alone)
}

/// 起動中のアプリに `asked` を送った答え。
pub(crate) fn say(live: &LiveApp, asked: &[&str]) -> Result<serde_json::Value, String> {
    let output = run_with(&cli(&["--live"], &words(asked)), &live.socket);
    let output = output.map_err(|error| error.to_string())?;
    Ok(serde_json::from_str(&output).expect("json"))
}

/// スロット (1, `scene`) に録り始め、音が録れているところまで待って、テイクの名前を返す。
///
/// `record-start` は、始まる境を待っているところで返る。そこで止めれば、何も録れずに終わるのが正しい
/// ([`a_recording_stopped_before_it_begins_leaves_nothing`]) ので、テイクの要るテストは、時間ではなく、いまの段階を見て待つ。
pub(crate) fn start_a_take(live: &LiveApp, scene: &str) -> String {
    let ok = |line: &[&str]| say(live, line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    let mut shown = ok(&["record-start", "1", scene]);
    let take = shown["recording"]["take"].as_str().expect("a take");
    let take = take.to_owned();
    while shown["recording"]["state"] != "recording" {
        assert_eq!(shown["recording"]["take"], take.as_str(), "{shown}");
        std::thread::sleep(std::time::Duration::from_millis(1));
        shown = ok(&["take-status", &take]);
    }
    take
}

/// 始まる境の前に止めた録音は、何も残さずに終わる: 答えは `nothing` で、クリップもテイクも Undo の段も増えない。次の録音は始められる。
#[test]
fn a_recording_stopped_before_it_begins_leaves_nothing() {
    let workspace = Workspace::new();
    let studio = Studio {
        held: true,
        ..Studio::default()
    };
    let (live, _alone) = recording_app(&workspace, studio);
    let ok = |line: &[&str]| say(&live, line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    ok(&["audio-track-add", "Voice"]);
    ok(&["scene-add", "A"]);
    let before = ok(&["track-set-arm", "1", "true"]);
    for _ in 0..2 {
        let started = ok(&["record-start", "1", "1"]);
        assert_eq!(started["recording"]["state"], "waiting");
        let stopped = ok(&["record-stop"]);
        assert_eq!(stopped["take"]["take"], started["recording"]["take"]);
        assert_eq!(stopped["take"]["fate"]["state"], "nothing");
        assert_eq!(stopped["take"]["frames"], 0);
        assert_eq!(stopped["recording"], serde_json::Value::Null);
        for same in ["tracks", "revision", "undo_depth"] {
            assert_eq!(stopped[same], before[same], "{same}");
        }
        let listed = ok(&["take-list"]);
        assert_eq!(listed["takes"]["takes"], serde_json::json!([]));
    }
}

/// CLI だけで: アームして、録って、クリップにし、取り消し、テイクから戻し、捨てる。どの行も、結果が出てから返る。
#[test]
fn a_take_is_recorded_put_back_and_discarded_from_the_command_line() {
    let workspace = Workspace::new();
    let studio = Studio::default();
    let opened = Arc::clone(&studio.opened);
    let (live, _alone) = recording_app(&workspace, studio);
    let run = |line: &[&str]| say(&live, line);
    let ok = |line: &[&str]| run(line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    ok(&["audio-track-add", "Voice"]);
    ok(&["scene-add", "A"]);
    let refused = run(&["record-start", "1", "1"]).expect_err("not armed");
    assert!(refused.contains("track-set-arm 1 true"), "{refused}");
    ok(&["track-set-arm", "1", "true"]);
    let take = start_a_take(&live, "1");
    assert!(run(&["record-start", "1", "1"]).is_err(), "2 度めは断る");
    let stopped = ok(&["record-stop"]);
    assert_eq!(
        stopped["take"]["fate"]["state"], "placed",
        "{}",
        stopped["take"]
    );
    assert_eq!(stopped["recording"], serde_json::Value::Null);
    assert!(!stopped["tracks"][0]["clips"][0].is_null());
    assert_eq!(opened.load(Ordering::SeqCst), 1);

    // 次の録音が始まっても、名前で尋ねれば、前の録音の結果。
    ok(&["scene-add", "B"]);
    let second = start_a_take(&live, "2");
    let known = ok(&["take-status", &take]);
    assert_eq!(known["take"], stopped["take"]);
    // 前の録音の名前では、いまの録音は止まらない。
    let refused = run(&["record-stop", &take]).expect_err("another take");
    assert!(refused.contains("no longer being recorded"), "{refused}");
    let stopped = ok(&["record-stop"]);
    assert_eq!(
        stopped["take"]["fate"]["state"], "placed",
        "{}",
        stopped["take"]
    );
    ok(&["undo"]);
    let listed = ok(&["take-list"]);
    assert_eq!(listed["takes"]["takes"][1]["take"], second.as_str());
    ok(&["take-discard", &second]);

    ok(&["undo"]);
    ok(&["undo"]);
    let listed = ok(&["take-list"]);
    assert_eq!(listed["takes"]["takes"][0]["take"], take.as_str());
    let back = ok(&["take-recover", &take, "1", "1"]);
    assert!(!back["tracks"][0]["clips"][0].is_null());
    ok(&["take-discard", &take]);
    let listed = ok(&["take-list"]);
    assert_eq!(listed["takes"]["takes"], serde_json::json!([]));
}

/// CLI だけで: 演奏を録って、曲に並べ、取り消し、もう 1 度録って、捨てる。
#[test]
fn a_performance_is_laid_in_the_song_from_the_command_line() {
    let workspace = Workspace::new();
    let (live, _alone) = recording_app(&workspace, Studio::default());
    let run = |line: &[&str]| say(&live, line);
    let ok = |line: &[&str]| run(line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    ok(&["track-add", "Lead"]);
    ok(&["scene-add", "A"]);
    ok(&["clip-set", "1", "1", "Loop"]);
    let song =
        |shown: &serde_json::Value| shown["tracks"][0]["song"].as_array().map_or(0, Vec::len);
    let started = ok(&["song-record-start"]);
    assert!(started["song_recording"].is_object(), "{started}");
    let refused = run(&["song-record-start"]).expect_err("a second one");
    assert!(refused.contains("song-record-stop"), "{refused}");
    let refused = run(&["song-record-stop", "7"]).expect_err("another one");
    assert!(refused.contains("performance 7"), "{refused}");
    let stopped = ok(&["song-record-stop", "1"]);
    assert_eq!(stopped["song_recorded"]["placed"], 1);
    assert_eq!(stopped["song_recorded"]["end"], "asked");
    assert_eq!(stopped["song_recording"], serde_json::Value::Null);
    assert_eq!(song(&stopped), 1);
    assert_eq!(song(&ok(&["undo"])), 0);
    ok(&["song-record-start"]);
    let dropped = ok(&["song-record-cancel"]);
    assert_eq!(dropped["song_recording"], serde_json::Value::Null);
    assert_eq!(song(&dropped), 0);
    assert!(run(&["song-record-cancel"]).is_err());
}

/// キットは、起動中のアプリにも、同じ行で保存して当てられる。当てるのは Undo 1 回ぶん。
#[test]
fn a_kit_is_saved_and_loaded_in_the_running_app() {
    let workspace = Workspace::new();
    let side = Side::new(workspace.dir.join("side"));
    let app = recovering_app(&workspace.dir.join("recovery")).with_library(Ok(side.library()));
    let live = LiveApp::serving(workspace.dir.join("app.sock"), app);
    let ok = |line: &[&str]| say(&live, line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    let kit = |shown: &serde_json::Value, track: usize| -> Vec<serde_json::Value> {
        let pads = shown["tracks"][track]["pads"].as_array();
        let pads = pads.into_iter().flatten();
        pads.map(|pad| serde_json::json!([pad["name"], pad["note"], pad["pad_pan"]]))
            .collect()
    };
    ok(&["track-add", "Kit"]);
    ok(&["track-add", "Other"]);
    ok(&["pad-add", "1", "36", "--name", "Kick.wav"]);
    ok(&["pad-add", "1", "38", "--name", "Snare"]);
    ok(&["pad-add", "2", "50", "--name", "Old"]);
    let before = ok(&["show"]);
    ok(&["preset-save", "Kit", "1"]);
    let listed = ok(&["preset-list"]);
    let presets = listed["presets"]["presets"].as_array().expect("a list");
    let own = presets.iter().find(|own| own["name"] == "Kit");
    assert_eq!(own.expect("the kit")["pads"], 2);
    ok(&["preset-load", "Kit", "2"]);
    let loaded = ok(&["show"]);
    assert_eq!(kit(&loaded, 1).len(), 2);
    assert_eq!(kit(&loaded, 1), kit(&before, 0));
    let back = ok(&["undo"]);
    assert_eq!(back["tracks"], before["tracks"]);
}
