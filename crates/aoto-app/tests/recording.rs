//! 録音の一生を、ほかの依頼と織り合わせる。デバイスの側は、テストが 1 ブロックずつ手で進める ([`Desk`])。
//!
//! 見ること: 録った音が消えないこと (クリップになるか、置き場に残って、そう言われるか)、録音がいつも終わること、
//! 頼んでいないものがプロジェクトに入らないこと。

#![cfg(test)]
#![expect(
    clippy::disallowed_types,
    reason = "デバイスの側と書くスレッドの側を、テストが App の外から進める"
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aoto_app::{App, AudioAsk, Document, Error, Scribe, Scribing, Sound, Work, Worker};
use aoto_core::{Beats, Command, RecordEdge, SampleFrame, Session, TakeEnd, TakeTurn};
use aoto_ipc::{
    AudioRefusal, AudioRefusalReason, AudioReport, Expected, RecordState, Request, SlotRef,
    StoredTakeState, TakeFate, View,
};
use aoto_recording::{
    record, Format, Husk, InputSide, Microphone, OutputSide, Pick, Reel, Speaker,
};

const ANY: Expected = Expected::NOTHING;
const RATE: u32 = 48_000;
const BLOCK: usize = 480;
/// 録音するトラック (既定の曲に足したオーディオトラック)。
const SCENE: usize = 1;

/// デバイスの側: 開いている入力と出力。
#[derive(Default)]
struct Device {
    input: Option<InputSide>,
    output: Option<OutputSide>,
    husk: Option<Husk>,
    /// 終えるよう頼まれた回数と、入力を閉じた回数。
    stops: usize,
    closed: usize,
    refuse: Option<AudioRefusalReason>,
    failure: Option<AudioRefusal>,
    published: usize,
}

type Shared<T> = Arc<Mutex<T>>;

struct Fake(Shared<Device>);

impl Sound for Fake {
    fn publish(&mut self, _: &Document) {
        self.0.lock().expect("lock").published += 1;
    }

    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }

    fn start_recording(&mut self, _: &Document) -> Result<Reel, AudioRefusal> {
        let mut device = self.0.lock().expect("lock");
        if let Some(reason) = device.refuse {
            return Err(refusal(reason));
        }
        let (input, output, reel) = record(Format {
            channels: 2,
            pick: Pick { first: 0, count: 1 },
            input_rate: RATE,
            output_rate: RATE,
            offset: 0,
        });
        device.input = Some(input);
        device.output = Some(output);
        Ok(reel)
    }

    fn stop_recording(&mut self) {
        self.0.lock().expect("lock").stops += 1;
    }

    fn end_recording(&mut self, husk: Husk) -> Option<AudioRefusal> {
        let mut device = self.0.lock().expect("lock");
        device.input = None;
        device.output = None;
        device.husk = Some(husk);
        device.closed += 1;
        device.failure.take()
    }
}

fn refusal(reason: AudioRefusalReason) -> AudioRefusal {
    AudioRefusal {
        reason,
        message: "refused by the test".to_owned(),
    }
}

/// 書くスレッドの代わり。`gone` なら、受け取らない。
struct Pen {
    slot: Shared<Option<Scribing>>,
    gone: bool,
}

impl Scribe for Pen {
    fn start(&mut self, scribing: Scribing) -> Result<(), Box<Scribing>> {
        if self.gone {
            return Err(Box::new(scribing));
        }
        *self.slot.lock().expect("lock") = Some(scribing);
        Ok(())
    }
}

struct Queue(Shared<Vec<Work>>);

impl Worker for Queue {
    fn start(&mut self, work: Work) -> Result<(), String> {
        self.0.lock().expect("lock").push(work);
        Ok(())
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoto-recording-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Desk {
    app: App,
    folder: Arc<Folder>,
    device: Shared<Device>,
    pen: Shared<Option<Scribing>>,
    /// 仕事を手で進めるときの、待っている仕事。
    works: Shared<Vec<Work>>,
    /// 進めたブロックの数 (時計)。
    block: u64,
    track: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Jobs {
    /// 依頼の中で終わる。
    AtOnce,
    ByHand,
}

impl Desk {
    fn new(jobs: Jobs) -> Self {
        Self::in_folder(Arc::new(Folder::new()), jobs, false)
    }

    fn in_folder(folder: Arc<Folder>, jobs: Jobs, gone: bool) -> Self {
        let device = Shared::<Device>::default();
        let pen = Shared::<Option<Scribing>>::default();
        let works = Shared::<Vec<Work>>::default();
        let mut app = App::with_sound_and_recovery(
            Session::default(),
            Fake(Arc::clone(&device)),
            Ok(&folder.0.join("recovery")),
        )
        .with_scribe(Pen {
            slot: Arc::clone(&pen),
            gone,
        });
        if jobs == Jobs::ByHand {
            app = app.with_worker(Queue(Arc::clone(&works)));
        }
        let mut desk = Self {
            app,
            folder,
            device,
            pen,
            works,
            block: 0,
            track: 0,
        };
        desk.prepare();
        desk
    }

    /// 音源のあるトラックと、シーン 2 つ、その次に、録音待ちのオーディオトラックを足す。
    fn prepare(&mut self) {
        self.edit(Command::TrackAdd {
            name: "Lead".to_owned(),
        });
        for name in ["A", "B"] {
            self.edit(Command::SceneAdd {
                name: name.to_owned(),
            });
        }
        let track = self.app.document().session().project().tracks.len() + 1;
        self.edit(Command::AudioTrackAdd {
            name: "Voice".to_owned(),
        });
        self.edit(Command::TrackSetArm {
            track: track.into(),
            armed: true,
        });
        self.track = track;
    }

    fn slot(&self) -> SlotRef {
        SlotRef {
            track: self.track.into(),
            scene: SCENE.into(),
        }
    }

    fn try_run(&mut self, request: &Request) -> Result<View, Error> {
        self.app.execute(request)
    }

    fn run(&mut self, request: &Request) -> View {
        let done = self.app.execute(request);
        done.unwrap_or_else(|error| panic!("{request:?}: {error}"))
    }

    fn edit(&mut self, command: Command) -> View {
        self.run(&Request::Dispatch {
            command,
            expected: ANY,
            gesture: None,
        })
    }

    fn start(&mut self) -> View {
        let slot = self.slot();
        self.run(&Request::RecordStart {
            slot,
            expected: ANY,
        })
    }

    fn stop(&mut self) -> View {
        self.run(&Request::RecordStop { expected: ANY })
    }

    fn show(&mut self) -> View {
        self.run(&Request::Show)
    }

    fn state(&mut self) -> Option<RecordState> {
        self.show().recording.map(|recording| recording.state)
    }

    /// `blocks` ブロックぶん、流れと書く側を進める。`edge` は、最初のブロックの頭の印。
    fn roll(&mut self, blocks: u64, edge: Option<RecordEdge>) {
        let mut edge = edge;
        for _ in 0..blocks {
            let at = 1_000_000_000 + self.block * 10_000_000;
            {
                let mut device = self.device.lock().expect("lock");
                if let Some(output) = &mut device.output {
                    output.clock(
                        self.block * BLOCK as u64,
                        Speaker::leaves_at(at),
                        Beats::ZERO,
                    );
                    if let Some(edge) = edge.take() {
                        output.edge(edge);
                    }
                }
                if let Some(input) = &mut device.input {
                    input.fill(&[0.25; BLOCK * 2], Microphone::reached_at(at));
                }
            }
            let now = Duration::from_millis(self.block * 10);
            let mut pen = self.pen.lock().expect("lock");
            if let Some(scribing) = pen.as_mut() {
                scribing.step(now);
            }
            self.block += 1;
        }
    }

    fn edge(&self, end: Option<TakeEnd>) -> RecordEdge {
        RecordEdge {
            frame: SampleFrame::new(self.block * BLOCK as u64),
            latency: 0,
            closed: end.map(|_| Beats::ZERO),
            complete: false,
            opened: end.is_none().then_some(Beats::ZERO),
            end,
        }
    }

    /// 録り始めて、1 秒録る。
    fn begin(&mut self) {
        self.start();
        self.roll(5, None);
        let edge = self.edge(None);
        self.roll(100, Some(edge));
        assert_eq!(self.state(), Some(RecordState::Recording));
    }

    /// エンジンが `why` で終え、書く側が残りを書き終える。結果は、まだアプリに届いていない。
    fn end(&mut self, why: TakeEnd) {
        let edge = self.edge(Some(why));
        self.roll(250, Some(edge));
    }

    /// 書く側が終わり、結果がアプリに届く。
    fn deliver(&mut self) -> View {
        let now = Duration::from_millis(self.block * 10);
        let mut scribing = self.pen.lock().expect("lock").take().expect("scribing");
        assert!(scribing.step(now), "録音が終わっていません");
        self.app.execute(scribing.finish()).expect("recorded")
    }

    /// 待っている仕事を 1 つ進める。
    fn work(&mut self) -> Result<View, Error> {
        let work = self.works.lock().expect("lock").remove(0);
        self.app.execute(work.run())
    }

    fn waiting(&self) -> usize {
        self.works.lock().expect("lock").len()
    }

    /// 録音するスロットに、クリップがあるか。
    fn filled(&self) -> bool {
        let tracks = &self.app.document().session().project().tracks;
        tracks
            .get(self.track - 1)
            .is_some_and(|track| track.clips[SCENE - 1].is_some())
    }

    fn takes(&mut self) -> Vec<(String, StoredTakeState, u64)> {
        let view = self.run(&Request::TakeList);
        let takes = view.takes.expect("takes").takes.into_iter();
        takes
            .map(|take| (take.take, take.state, take.frames))
            .collect()
    }

    /// ただ 1 つのテイクの名前と状態。
    fn take(&mut self) -> (String, StoredTakeState) {
        let takes = self.takes();
        assert_eq!(takes.len(), 1, "{takes:?}");
        (takes[0].0.clone(), takes[0].1)
    }

    fn recover(&self, take: &str, scene: usize) -> Request {
        Request::TakeRecover {
            take: take.to_owned(),
            slot: SlotRef {
                track: self.track.into(),
                scene: scene.into(),
            },
            expected: ANY,
        }
    }
}

fn fate(view: &View) -> &TakeFate {
    &view.take.as_ref().expect("a result").fate
}

fn why(view: &View) -> &str {
    match fate(view) {
        TakeFate::Kept { why } => why,
        other => panic!("{other:?}"),
    }
}

fn discard(take: &str) -> Request {
    Request::TakeDiscard {
        take: take.to_owned(),
        expected: ANY,
    }
}

#[test]
fn a_recording_becomes_a_clip_in_one_edit_and_undo_keeps_the_sound() {
    let mut desk = Desk::new(Jobs::AtOnce);
    let before = desk.show();
    let view = desk.start();
    assert_eq!(
        view.recording.expect("recording").state,
        RecordState::Opening
    );
    assert_eq!(view.revision, before.revision, "始めるのは、編集ではない");
    desk.roll(5, None);
    assert_eq!(desk.state(), Some(RecordState::Waiting));
    assert!(desk.takes().is_empty(), "始まるまで、テイクは作らない");
    let edge = desk.edge(None);
    desk.roll(250, Some(edge));
    let recording = desk.show().recording.expect("recording");
    assert_eq!(recording.state, RecordState::Recording);
    assert!(recording.frames > 0);
    assert_eq!(desk.take().1, StoredTakeState::Recording);
    desk.stop();
    assert_eq!(desk.device.lock().expect("lock").stops, 1);
    let edge = desk.edge(Some(TakeEnd::Asked));
    desk.roll(20, Some(edge));
    assert_eq!(desk.state(), Some(RecordState::Finishing));
    desk.roll(230, None);
    let published = desk.device.lock().expect("lock").published;
    let view = desk.deliver();
    assert!(view.recording.is_none());
    let result = view.take.clone().expect("a result");
    assert!(matches!(result.fate, TakeFate::Placed { .. }), "{result:?}");
    assert_eq!(result.frames, 120_000);
    assert_eq!(result.summary.expect("summary").end, TakeEnd::Asked);
    assert_eq!(view.project.assets.len(), 1);
    assert_eq!(view.project.assets[0].source.name, "Voice.wav");
    assert_eq!(view.project.assets[0].source.frames, 120_000);
    assert_eq!(view.revision, desk.show().revision);
    let device = |desk: &Desk| {
        let device = desk.device.lock().expect("lock");
        (device.closed, device.published - published)
    };
    assert_eq!(device(&desk), (1, 1), "入力を閉じ、鳴らす側へ 1 度渡す");
    assert_eq!(desk.take().1, StoredTakeState::Published);

    let undone = desk.edit(Command::Undo);
    assert!(!desk.filled());
    assert!(undone.project.assets.is_empty(), "1 度の Undo で両方戻る");
    let (take, state) = desk.take();
    assert_eq!(state, StoredTakeState::Published, "音は残る");
    desk.edit(Command::Redo);
    assert!(desk.filled());
    desk.edit(Command::Undo);
    // 取り消したテイクも、もう 1 度入れられる。
    let request = desk.recover(&take, 2);
    let again = desk.run(&request);
    assert_eq!(again.project.assets.len(), 1);
}

#[test]
fn a_slot_that_was_filled_meanwhile_is_left_alone_and_the_take_is_kept() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    desk.roll(150, None);
    let (take, _) = desk.take();
    // 録っている途中のテイクは、捨てることも、入れることもできない。
    assert!(matches!(
        desk.try_run(&discard(&take)),
        Err(Error::TakeInUse { .. })
    ));
    let request = desk.recover(&take, 2);
    assert!(matches!(
        desk.try_run(&request),
        Err(Error::TakeInUse { .. })
    ));
    desk.end(TakeEnd::Asked);
    // 録っているあいだに、同じスロットに別の音を置く。
    let wav = desk.folder.0.join("kick.wav");
    std::fs::write(&wav, kick()).expect("wav");
    let slot = desk.slot();
    let filled = desk.run(&Request::AssetImport {
        path: wav,
        slot: Some(slot),
        expected: ANY,
    });
    let view = desk.deliver();
    assert!(why(&view).contains("take-recover"), "{}", why(&view));
    assert_eq!(view.project, filled.project, "置いたクリップは、そのまま");
    assert_eq!(desk.take(), (take.clone(), StoredTakeState::Finished));
    let request = desk.recover(&take, 2);
    let view = desk.run(&request);
    assert!(matches!(fate(&view), TakeFate::Placed { .. }));
    // 入れたあとで捨てても、クリップの音は残る。
    let view = desk.run(&discard(&take));
    assert!(view.take.is_none());
    assert_eq!(view.project.assets.len(), 2);
    let ok = |it: &aoto_ipc::AssetState| it.state == aoto_ipc::AssetStatus::Ok;
    assert!(view.assets.iter().all(ok));
    assert_eq!(desk.takes().len(), 0);
}

/// 16 bit モノラル 48 kHz の、短い WAV。
fn kick() -> Vec<u8> {
    let mut out = b"RIFF\x88\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x64\0\0\0".to_vec();
    out.resize(out.len() + 100, 1);
    out
}

#[test]
fn a_track_that_was_deleted_while_recording_leaves_the_take_and_the_recording_still_ends() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    let track = desk.track;
    desk.edit(Command::TrackRemove {
        track: track.into(),
    });
    assert_eq!(desk.state(), Some(RecordState::Recording));
    desk.end(TakeEnd::Asked);
    let view = desk.deliver();
    assert!(view.recording.is_none() && view.project.assets.is_empty());
    assert_ne!(why(&view), "");
    assert_eq!(desk.take().1, StoredTakeState::Finished);
    // 同じ場所に別のトラックがあっても、そこには入らない。
    desk.edit(Command::Undo);
    assert!(!desk.filled());
}

#[test]
fn another_document_never_receives_the_take_even_when_it_has_the_same_slot() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    desk.run(&Request::New { expected: ANY });
    desk.prepare();
    // エンジンが、文書の替わったフレームで終える。ここから切り離すことはない。
    assert_eq!(desk.state(), Some(RecordState::Recording));
    desk.end(TakeEnd::DocumentReplaced);
    let view = desk.deliver();
    assert!(why(&view).contains("another project"), "{}", why(&view));
    assert!(view.project.assets.is_empty() && !desk.filled());
    let end = view.take.expect("take").summary.expect("summary").end;
    assert_eq!(end, TakeEnd::DocumentReplaced);
    let (take, _) = desk.take();
    let request = desk.recover(&take, SCENE);
    desk.run(&request);
    assert!(desk.filled(), "頼めば、別の文書にも入れられる");
}

#[test]
fn a_document_replaced_before_the_take_begins_leaves_nothing() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.start();
    desk.roll(5, None);
    desk.run(&Request::New { expected: ANY });
    desk.roll(5, None);
    let view = desk.deliver();
    assert_eq!(fate(&view), &TakeFate::Nothing);
    assert!(view.recording.is_none());
    assert_eq!(desk.takes().len(), 0);
}

#[test]
fn a_second_start_is_refused_and_the_first_goes_on() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    let before = desk.show();
    let slot = SlotRef {
        track: desk.track.into(),
        scene: 2.into(),
    };
    let second = desk.try_run(&Request::RecordStart {
        slot,
        expected: ANY,
    });
    assert!(matches!(second, Err(Error::AlreadyRecording { .. })));
    assert_eq!(desk.show().recording, before.recording);
    desk.end(TakeEnd::Asked);
    assert!(matches!(fate(&desk.deliver()), TakeFate::Placed { .. }));
    // 終われば、また始められる。
    desk.edit(Command::Undo);
    desk.start();
}

#[test]
fn stopping_before_the_input_opens_or_before_the_boundary_leaves_nothing() {
    for blocks in [0, 5] {
        let mut desk = Desk::new(Jobs::AtOnce);
        assert!(matches!(
            desk.try_run(&Request::RecordStop { expected: ANY }),
            Err(Error::NotRecording)
        ));
        desk.start();
        desk.roll(blocks, None);
        desk.stop();
        // 2 度めも、同じ。
        desk.stop();
        desk.roll(2, None);
        let view = desk.deliver();
        assert_eq!(fate(&view), &TakeFate::Nothing);
        assert!(view.recording.is_none() && desk.takes().is_empty());
        assert!(matches!(
            desk.try_run(&Request::RecordStop { expected: ANY }),
            Err(Error::NotRecording)
        ));
    }
}

#[test]
fn stopping_a_running_take_waits_for_the_engine_instead_of_cutting_it() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    desk.stop();
    desk.roll(50, None);
    assert_eq!(desk.state(), Some(RecordState::Recording), "境までは録る");
    desk.end(TakeEnd::Asked);
    assert_eq!(desk.deliver().take.expect("take").frames, 150 * 480);
}

#[test]
fn quitting_ends_the_take_where_it_was_and_the_next_run_finds_it() {
    let folder = Arc::new(Folder::new());
    let mut desk = Desk::in_folder(Arc::clone(&folder), Jobs::AtOnce, false);
    desk.begin();
    desk.run(&Request::Quit {
        discard: true,
        expected: ANY,
    });
    assert!(desk.app.is_recording(), "書き終えるまで、終えてはいけない");
    desk.roll(3, None);
    let view = desk.deliver();
    assert!(!desk.app.is_recording());
    assert!(why(&view).contains("quitting"));
    assert_eq!(view.project.assets.len(), 0);
    let end = view.take.expect("take").summary.expect("summary").end;
    assert_eq!(end, TakeEnd::Quit);
    drop(desk);

    let mut desk = Desk::in_folder(folder, Jobs::AtOnce, false);
    let (take, state) = desk.take();
    assert_eq!(state, StoredTakeState::Finished);
    let request = desk.recover(&take, SCENE);
    desk.run(&request);
    assert!(desk.filled());
}

#[test]
fn a_take_that_a_crash_interrupted_is_listed_and_can_be_put_into_the_project() {
    let folder = Arc::new(Folder::new());
    let mut desk = Desk::in_folder(Arc::clone(&folder), Jobs::AtOnce, false);
    desk.begin();
    desk.roll(150, None);
    // 後始末なしに落ちる。
    drop(desk);
    let mut desk = Desk::in_folder(folder, Jobs::AtOnce, false);
    let takes = desk.takes();
    assert_eq!(takes[0].1, StoredTakeState::Interrupted);
    assert_eq!(takes[0].2 % 480, 0);
    assert!(takes[0].2 >= 48_000, "{takes:?}");
    let request = desk.recover(&takes[0].0, SCENE);
    let view = desk.run(&request);
    assert_eq!(view.project.assets[0].source.frames, takes[0].2);
}

/// クリップになったあと、「入れた」と書き留める前に落ちた。曲もクリップも取り戻せて、テイクも残っている。
#[test]
fn a_crash_right_after_publishing_loses_neither_the_clip_nor_the_take() {
    let folder = Arc::new(Folder::new());
    let mut desk = Desk::in_folder(Arc::clone(&folder), Jobs::ByHand, false);
    desk.begin();
    desk.end(TakeEnd::Asked);
    desk.deliver();
    let (take, _) = desk.take();
    let log = folder.0.join("recovery/takes").join(&take).join("take.log");
    let before = std::fs::read(&log).expect("log");
    desk.work().expect("publish");
    assert!(desk.filled());
    desk.app.flush();
    drop(desk);
    std::fs::write(&log, before).expect("log");

    let mut desk = Desk::in_folder(folder, Jobs::AtOnce, false);
    assert_eq!(desk.take(), (take.clone(), StoredTakeState::Finished));
    let journal = desk.show().recovery[0].journal;
    let view = desk.run(&Request::Recover {
        journal,
        force: false,
        expected: ANY,
    });
    assert!(desk.filled());
    assert_eq!(view.assets[0].state, aoto_ipc::AssetStatus::Ok);
    // もう 1 度入れても、壊れるものはない。
    let request = desk.recover(&take, 2);
    desk.run(&request);
    assert_eq!(desk.take().1, StoredTakeState::Published);
}

#[test]
fn publishing_waits_for_another_job_and_then_goes_on_by_itself() {
    let mut desk = Desk::new(Jobs::ByHand);
    desk.begin();
    let wav = desk.folder.0.join("kick.wav");
    std::fs::write(&wav, kick()).expect("wav");
    desk.run(&Request::AssetImport {
        path: wav,
        slot: None,
        expected: ANY,
    });
    desk.end(TakeEnd::Asked);
    let view = desk.deliver();
    assert_eq!(
        view.recording.expect("recording").state,
        RecordState::Publishing
    );
    assert_eq!(desk.waiting(), 1, "取り込みだけ");
    let slot = desk.slot();
    assert!(matches!(
        desk.try_run(&Request::RecordStart {
            slot,
            expected: ANY
        }),
        Err(Error::AlreadyRecording { .. })
    ));
    desk.work().expect("import");
    assert_eq!(
        desk.waiting(),
        1,
        "取り込みが終わって、入れる仕事が始まった"
    );
    let (id, request) = desk.app.job_request().expect("a job");
    assert!(matches!(request, Request::TakeRecover { .. }));
    assert_eq!(desk.app.job().expect("job").id, id);
    let view = desk.work().expect("take");
    assert!(matches!(fate(&view), TakeFate::Placed { .. }));
    assert!(view.recording.is_none() && desk.filled());
}

#[test]
fn while_the_take_is_put_in_every_way_to_lose_the_slot_keeps_the_take() {
    type Act = fn(&mut Desk);
    let cancel: Act = |desk| {
        desk.run(&Request::JobCancel { job: None });
    };
    let remove: Act = |desk| {
        let track = desk.track.into();
        desk.edit(Command::TrackRemove { track });
    };
    let replace: Act = |desk| {
        desk.run(&Request::New { expected: ANY });
    };
    let quit: Act = |desk| {
        desk.run(&Request::Quit {
            discard: true,
            expected: ANY,
        });
    };
    for (name, act) in [
        ("cancel", cancel),
        ("remove", remove),
        ("replace", replace),
        ("quit", quit),
    ] {
        let mut desk = Desk::new(Jobs::ByHand);
        desk.begin();
        desk.end(TakeEnd::Asked);
        desk.deliver();
        let (take, _) = desk.take();
        assert!(matches!(
            desk.try_run(&discard(&take)),
            Err(Error::TakeInUse { .. })
        ));
        act(&mut desk);
        assert!(desk.work().is_err(), "{name}");
        let view = desk.show();
        assert!(why(&view).contains(&take), "{name}");
        assert!(view.recording.is_none(), "{name}");
        assert!(view.project.assets.is_empty(), "{name}");
        assert_eq!(desk.take().1, StoredTakeState::Finished, "{name}");
    }
}

/// クリップを移すのは、録っているあいだも、入れているあいだもできる。録る先のスロットに来たら、そのクリップが残り、テイクも残る。
/// 隣から出ていっただけなら、録音には関わらない。
#[test]
fn a_clip_moved_around_a_recording_is_never_replaced_and_never_costs_the_take() {
    for into_the_slot in [true, false] {
        for while_publishing in [true, false] {
            let name = format!("{into_the_slot} {while_publishing}");
            let mut desk = Desk::new(Jobs::ByHand);
            let track = desk.track;
            let other = desk.edit(Command::AudioTrackAdd {
                name: "Other".to_owned(),
            });
            let other = other.project.tracks.len();
            let wav = desk.folder.0.join("kick.wav");
            std::fs::write(&wav, kick()).expect("wav");
            desk.run(&Request::AssetImport {
                path: wav,
                slot: Some(SlotRef {
                    track: track.into(),
                    scene: 2.into(),
                }),
                expected: ANY,
            });
            desk.work().expect("the neighbour");
            let mover = Command::ClipMove {
                track: track.into(),
                scene: 2.into(),
                to_track: if into_the_slot { track } else { other }.into(),
                to_scene: 1.into(),
            };
            desk.begin();
            if !while_publishing {
                desk.edit(mover.clone());
            }
            desk.end(TakeEnd::Asked);
            desk.deliver();
            let (take, _) = desk.take();
            if while_publishing {
                desk.edit(mover);
            }
            if desk.waiting() > 0 {
                assert_eq!(desk.work().is_ok(), !into_the_slot, "{name}");
            }
            let view = desk.show();
            assert!(view.recording.is_none(), "{name}");
            let clips = |view: &View| {
                let clips = view.project.tracks.iter().flat_map(|it| &it.clips);
                clips.flatten().count()
            };
            if into_the_slot {
                assert!(why(&view).contains(&take), "{name}");
                assert_eq!((clips(&view), view.project.assets.len()), (1, 1), "{name}");
                assert_eq!(desk.take().1, StoredTakeState::Finished, "{name}");
                let recover = desk.recover(&take, 2);
                desk.run(&recover);
                desk.work().expect("the slot it left is free");
            } else {
                assert!(matches!(fate(&view), TakeFate::Placed { .. }), "{name}");
            }
            let view = desk.show();
            assert_eq!((clips(&view), view.project.assets.len()), (2, 2), "{name}");
        }
    }
}

#[test]
fn saving_elsewhere_while_the_take_is_put_in_only_starts_it_again() {
    let mut desk = Desk::new(Jobs::ByHand);
    desk.begin();
    desk.end(TakeEnd::Asked);
    desk.deliver();
    let path = desk.folder.0.join("song.aoto");
    // 音声ファイルのない文書を、何もない場所に保存するのは、仕事にならない。
    desk.run(&Request::Save {
        path: Some(path.clone()),
        overwrite: None,
        expected: ANY,
    });
    assert!(desk.work().is_err());
    assert_eq!(desk.waiting(), 1, "新しい場所に向けて、やり直す");
    let view = desk.work().expect("take");
    assert!(matches!(fate(&view), TakeFate::Placed { .. }));
    let folder = view.asset_folder.expect("folder");
    assert!(folder.contains("song"), "{folder}");
}

#[test]
fn what_cannot_be_recorded_is_refused_before_the_input_opens() {
    let mut desk = Desk::new(Jobs::AtOnce);
    let start = |track: usize, scene: usize| Request::RecordStart {
        slot: SlotRef {
            track: track.into(),
            scene: scene.into(),
        },
        expected: ANY,
    };
    let track = desk.track;
    let before = desk.show();
    desk.device.lock().expect("lock").refuse = Some(AudioRefusalReason::NotPlaying);
    assert!(matches!(
        desk.try_run(&start(track, SCENE)),
        Err(Error::Audio(AudioRefusal {
            reason: AudioRefusalReason::NotPlaying,
            ..
        }))
    ));
    desk.device.lock().expect("lock").refuse = None;
    // 音源のあるトラックには、録れない。
    assert!(matches!(
        desk.try_run(&start(1, SCENE)),
        Err(Error::Command(_))
    ));
    assert!(matches!(
        desk.try_run(&start(track, 99)),
        Err(Error::Command(_))
    ));
    assert_eq!(desk.show(), before);
    desk.edit(Command::TrackSetArm {
        track: track.into(),
        armed: false,
    });
    assert!(matches!(
        desk.try_run(&start(track, SCENE)),
        Err(Error::NotArmed { .. })
    ));
    assert!(desk.device.lock().expect("lock").input.is_none());

    // 記録のフォルダのないアプリと、書く側のないアプリ。
    let mut bare = App::new(Session::default(), |_| {});
    let audio = bare.document().session().project().tracks.len() + 1;
    let arm = [
        Command::AudioTrackAdd {
            name: "Voice".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::TrackSetArm {
            track: audio.into(),
            armed: true,
        },
    ];
    for command in arm {
        let edit = Request::Dispatch {
            command,
            expected: ANY,
            gesture: None,
        };
        bare.execute(&edit).expect("edit");
    }
    assert!(matches!(
        bare.execute(&start(audio, SCENE)),
        Err(Error::NoTakes(_))
    ));
}

#[test]
fn a_writer_that_is_gone_closes_the_input_again_and_nothing_is_recorded() {
    let mut desk = Desk::in_folder(Arc::new(Folder::new()), Jobs::AtOnce, true);
    let slot = desk.slot();
    let before = desk.show();
    let refused = desk.try_run(&Request::RecordStart {
        slot,
        expected: ANY,
    });
    assert!(matches!(refused, Err(Error::NoWorker(_))));
    assert_eq!(desk.device.lock().expect("lock").closed, 1);
    assert_eq!(desk.show(), before);
}

#[test]
fn a_denied_microphone_is_told_with_its_reason() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.start();
    {
        let mut device = desk.device.lock().expect("lock");
        device.failure = Some(refusal(AudioRefusalReason::PermissionDenied));
        device.input = None;
    }
    // 入力の側が壊れても、出力の側は動いている。
    desk.roll(1, None);
    desk.stop();
    desk.roll(1, None);
    let view = desk.deliver();
    assert_eq!(fate(&view), &TakeFate::Nothing);
    let refusal = view.take.expect("take").refusal.expect("refusal");
    assert_eq!(refusal.reason, AudioRefusalReason::PermissionDenied);
}

#[test]
fn only_the_chosen_turn_of_a_loop_sounds_and_the_whole_take_is_kept_in_the_file() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    // 1 周め (100 ブロック) が終わりまで録れ、2 周めは途中で終わる。
    let turn = RecordEdge {
        closed: Some(Beats::ZERO),
        complete: true,
        opened: Some(Beats::ZERO),
        ..desk.edge(None)
    };
    desk.roll(30, Some(turn));
    desk.end(TakeEnd::Asked);
    let view = desk.deliver();
    let summary = view.take.clone().expect("take").summary.expect("summary");
    let clip: TakeTurn = summary.clip.expect("a turn");
    assert_eq!((summary.turns, clip.start, clip.frames), (2, 0, 48_000));
    assert_eq!(view.project.assets[0].source.frames, 130 * 480);
    let track = &view.project.tracks[desk.track - 1];
    let clip = track.clips[SCENE - 1].as_ref().expect("clip");
    let audio = match &clip.content {
        aoto_core::ClipContent::Audio(audio) => audio,
        aoto_core::ClipContent::Notes(_) => panic!("ノートのクリップです"),
    };
    assert_eq!((audio.region.start, audio.region.end), (0, 48_000));
    assert!((clip.length_beats - 1.0).abs() < 1e-9);
    // 区間も長さも、同じ 1 つの編集。
    let undone = desk.edit(Command::Undo);
    assert_eq!(undone.project.assets.len(), 0);
}

#[test]
fn an_armed_instrument_track_and_a_drum_track_are_not_places_to_record() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.edit(Command::TrackSetArm {
        track: 1.into(),
        armed: true,
    });
    let refused = desk.try_run(&Request::RecordStart {
        slot: SlotRef {
            track: 1.into(),
            scene: SCENE.into(),
        },
        expected: ANY,
    });
    assert!(matches!(
        refused,
        Err(Error::Command(
            aoto_core::CommandError::NeedsAudioTrack { .. }
        ))
    ));
}
