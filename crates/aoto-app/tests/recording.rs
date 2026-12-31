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
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aoto_app::{App, AudioAsk, Document, Error, InputEnd, Scribe, Scribing, Sound, Work, Worker};
use aoto_core::{Beats, Command, RecordEdge, SampleFrame, Session, TakeEnd, TakeTurn};
use aoto_ipc::{
    AudioRefusal, AudioRefusalReason, AudioReport, Expected, ImportTarget, KeptReason, RecordState,
    Request, SlotRef, StoredTakeState, TakeFate, View,
};
use aoto_recording::{
    record, Format, Husk, InputSide, Microphone, OutputSide, Pick, Reel, Speaker,
};

use aoto_props::{Told, Touched};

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
    xruns: u32,
    published: usize,
    /// 入力を閉じるところで壊れる。
    breaks: bool,
}

type Shared<T> = Arc<Mutex<T>>;

struct Fake(Shared<Device>);

impl Sound for Fake {
    fn publish(&mut self, _: &Document) {
        self.0.lock().expect("lock").published += 1;
    }

    fn start_notes(
        &mut self,
        _: &Document,
        _: aoto_core::TrackId,
        _: Option<aoto_core::ClipId>,
    ) -> Result<(), AudioRefusal> {
        Ok(())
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

    fn end_recording(&mut self, husk: Husk) -> InputEnd {
        let mut device = self.0.lock().expect("lock");
        if std::mem::take(&mut device.breaks) {
            drop(device);
            panic!("broken on purpose");
        }
        device.input = None;
        device.output = None;
        device.husk = Some(husk);
        device.closed += 1;
        InputEnd {
            refusal: device.failure.take(),
            xruns: std::mem::take(&mut device.xruns),
        }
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

struct Folder(aoto_cases::Folder);

impl Folder {
    fn new() -> Self {
        let dir = aoto_cases::Folder::new("recording");
        Self(dir)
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
            quantize: None,
            expected: ANY,
        })
    }

    fn stop(&mut self) -> View {
        self.run(&Request::RecordStop {
            take: None,
            expected: ANY,
        })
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
        let mut view = self.run(&Request::TakeList);
        if view.started.is_some() {
            assert_eq!(self.waiting(), 1);
            view = self.work().expect("list");
        }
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

    /// ただ 1 つのテイクの名前。仕事が進んでいるあいだは、一覧を頼めないので、フォルダを見る。
    fn name(&self) -> String {
        let takes = std::fs::read_dir(self.folder.0.join("recovery/takes")).expect("takes");
        let mut names = takes.map(|take| take.expect("take").file_name().into_string());
        let name = names.next().expect("a take").expect("name");
        assert!(names.next().is_none());
        name
    }

    fn status(&mut self, take: &str) -> Result<View, Error> {
        self.try_run(&Request::TakeStatus {
            take: take.to_owned(),
        })
    }

    fn recover(&self, take: &str, scene: usize) -> Request {
        Request::TakeRecover {
            take: take.to_owned(),
            slot: SlotRef {
                track: self.track.into(),
                scene: scene.into(),
            },
            lap: None,
            expected: ANY,
        }
    }
}

fn fate(view: &View) -> &TakeFate {
    &view.take.as_ref().expect("a result").fate
}

fn why(view: &View) -> &str {
    match fate(view) {
        TakeFate::Kept { why, .. } => why,
        other => panic!("{other:?}"),
    }
}

/// 残した種類と、入れるはずだったトラックとシーンの名前。
fn kept(view: &View) -> (KeptReason, &str, &str) {
    match fate(view) {
        TakeFate::Kept {
            reason,
            track,
            scene,
            next,
            ..
        } => {
            let take = &view.take.as_ref().expect("a result").take;
            assert!(next.contains(&format!("take-recover {take} ")), "{next}");
            (*reason, track, scene)
        }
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

/// 保存した曲で録り終えて、結果が届くところまで。返すのは、触ったところを聞く口。
fn recorded_in_a_saved_song(desk: &mut Desk) -> Touched {
    let songs = desk.folder.0.join("songs");
    std::fs::create_dir(&songs).expect("dir");
    desk.run(&Request::Save {
        path: Some(songs.join("one.aoto")),
        overwrite: None,
        expected: ANY,
    });
    let (files, mut told) = Told::new();
    told.spare(&desk.folder.0.join("recovery"));
    let empty = App::new(Session::default(), |_| {});
    desk.app = std::mem::replace(&mut desk.app, empty).with_files(files);
    desk.begin();
    desk.stop();
    assert_eq!(told.since(), [] as [PathBuf; 0], "録っているあいだ");
    desk.end(TakeEnd::Asked);
    told
}

/// 録り終えたテイクは、だれも頼まなくても、ひとりでに曲へ入る。始まりは、曲のあるドライブに触らない: 答えないドライブでも、止まるのは
/// この仕事だけで、演奏も編集も続く。確定は、ほかの取り込みと同じで、写し終えた音を置くところだけ触る。
#[test]
fn a_take_that_goes_in_by_itself_does_not_touch_the_drive_of_the_song_at_its_start() {
    let mut desk = Desk::new(Jobs::ByHand);
    let told = recorded_in_a_saved_song(&mut desk);
    let mut scribing = desk.pen.lock().expect("lock").take().expect("scribing");
    assert!(scribing.step(Duration::from_millis(desk.block * 10)));
    let answer = desk.app.execute_apart(scribing.finish());
    assert_eq!(told.since(), [] as [PathBuf; 0], "始まり");
    assert_eq!(desk.waiting(), 1);
    drop(answer);
    let work = desk.works.lock().expect("lock").remove(0);
    let finished = told.apart(|| work.run());
    let answer = desk.app.execute_apart(finished);
    assert!(!told.since().is_empty(), "確定は、いまは触る");
    assert!(answer.wait().is_ok());
    assert!(desk.filled());
}

/// 曲のフォルダがなくなっていても、録ったものは置き場に残り、理由は、始めるところで断っていたときと同じ言葉。
#[test]
fn a_take_whose_song_has_lost_its_folder_is_kept_and_says_why() {
    let mut desk = Desk::new(Jobs::ByHand);
    let _told = recorded_in_a_saved_song(&mut desk);
    let songs = desk.folder.0.join("songs");
    std::fs::rename(&songs, desk.folder.0.join("away")).expect("gone");
    let gone = aoto_file::AssetFolder::of_project(&aoto_file::Disk, &songs.join("one.aoto"));
    desk.deliver();
    desk.work().expect_err("no folder");
    let take = desk.name();
    let view = desk.status(&take).expect("known");
    assert_eq!(kept(&view), (KeptReason::Failed, "Voice", "A"));
    assert_eq!(why(&view), gone.expect_err("gone").to_string());
    assert!(!desk.filled());
}

/// 録り終えたクリップは、空のスロットに入るだけ: 曲を鳴らしているトラックを、曲から離さず、配置も変えない。
#[test]
fn a_finished_take_leaves_the_track_in_the_song() {
    let mut desk = Desk::new(Jobs::AtOnce);
    let record = |desk: &mut Desk| {
        desk.begin();
        desk.stop();
        desk.end(TakeEnd::Asked);
        let view = desk.deliver();
        let fate = view.take.expect("a result").fate;
        assert!(matches!(fate, TakeFate::Placed { .. }), "{fate:?}");
        assert!(desk.filled());
    };
    record(&mut desk);
    let (track, scene) = (desk.track.into(), SCENE.into());
    desk.edit(Command::ArrangeAdd {
        track,
        scene,
        start: aoto_core::SongPosition::Beats(0.0),
        length: Some(16.0),
    });
    desk.edit(Command::ClipClear { track, scene });
    let before = desk.show();
    let song = before.project.tracks[desk.track - 1].song.clone();
    assert_eq!(song.len(), 1);
    record(&mut desk);
    let after = desk.show();
    assert_eq!(after.project.tracks[desk.track - 1].song, song);
    assert_eq!(after.runtime.requests(), before.runtime.requests());
    assert_eq!(after.playhead.sources, []);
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
    // 録っているあいだに名前を変えて、同じスロットに別の音を置く。
    let track = desk.track.into();
    desk.edit(Command::TrackRename {
        track,
        name: "Vocal".to_owned(),
    });
    let wav = desk.folder.0.join("kick.wav");
    std::fs::write(&wav, kick()).expect("wav");
    let slot = desk.slot();
    let filled = desk.run(&Request::AssetImport {
        path: wav,
        into: Some(ImportTarget::Slot {
            track: slot.track,
            scene: slot.scene,
        }),
        seen: None,
        expected: ANY,
    });
    let view = desk.deliver();
    assert_eq!(kept(&view), (KeptReason::SlotTaken, "Vocal", "A"));
    assert_eq!(view.project, filled.project, "置いたクリップは、そのまま");
    assert_eq!(desk.take(), (take.clone(), StoredTakeState::Finished));
    let request = desk.recover(&take, 2);
    let view = desk.run(&request);
    assert!(
        matches!(fate(&view), TakeFate::Placed { .. }),
        "{:?}",
        view.take
    );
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
    aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100])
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
    assert_eq!(kept(&view), (KeptReason::TrackGone, "Voice", "A"));
    assert_eq!(desk.take().1, StoredTakeState::Finished);
    // 同じ場所に別のトラックがあっても、そこには入らない。
    desk.edit(Command::Undo);
    assert!(!desk.filled());
}

/// 録っているあいだにシーンを動かしたら、動いた先のスロットに入る。消したら、テイクは残り、同じ番号の別のシーンには入らない。
#[test]
fn a_take_follows_its_scene_and_stays_out_of_the_others_when_it_is_removed() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    desk.edit(Command::SceneInsert {
        position: 1,
        name: "Before".to_owned(),
    });
    desk.end(TakeEnd::Asked);
    let view = desk.deliver();
    let slots = &view.project.tracks[desk.track - 1].clips;
    let clip = slots[SCENE].as_ref().expect("the take").id;
    assert_eq!(fate(&view), &TakeFate::Placed { clip });
    assert!(slots[SCENE - 1].is_none());

    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    desk.edit(Command::SceneRemove {
        scene: SCENE.into(),
    });
    assert_eq!(desk.state(), Some(RecordState::Recording));
    desk.end(TakeEnd::Asked);
    let view = desk.deliver();
    assert!(view.recording.is_none() && view.project.assets.is_empty());
    assert_eq!(kept(&view), (KeptReason::SceneGone, "Voice", "A"));
    desk.edit(Command::Undo);
    assert!(!desk.filled());
}

/// 録っているあいだに、そのトラックを動かし、複製しても (#369)、もとのトラックに入る。写しはアームが外れていて、何も入らない。
#[test]
fn a_take_follows_its_track_and_stays_out_of_the_copy() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    let own = desk.show().project.tracks[desk.track - 1].id;
    desk.edit(Command::TrackAdd {
        name: "Other".to_owned(),
    });
    desk.edit(Command::TrackDuplicate { track: own.into() });
    let last = desk.show().project.tracks.len();
    desk.edit(Command::TrackMove {
        track: own.into(),
        position: last,
    });
    assert_eq!(desk.state(), Some(RecordState::Recording));
    desk.end(TakeEnd::Asked);
    let view = desk.deliver();
    let tracks = &view.project.tracks;
    assert_eq!(tracks[last - 1].id, own);
    let clip = tracks[last - 1].clips[SCENE - 1].as_ref();
    let clip = clip.expect("the take").id;
    assert_eq!(fate(&view), &TakeFate::Placed { clip });
    let copies = tracks
        .iter()
        .filter(|it| it.id != own && it.name == "Voice");
    let copies: Vec<_> = copies.collect();
    assert_eq!(copies.len(), 1);
    assert!(!copies[0].strip.armed && copies[0].clips.iter().all(Option::is_none));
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
    assert_eq!(kept(&view), (KeptReason::OtherDocument, "Voice", "A"));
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
        quantize: None,
        expected: ANY,
    });
    assert!(matches!(second, Err(Error::AlreadyRecording { .. })));
    assert_eq!(desk.show().recording, before.recording);
    desk.end(TakeEnd::Asked);
    let settled = desk.deliver();
    assert!(
        matches!(fate(&settled), TakeFate::Placed { .. }),
        "{:?}",
        settled.take
    );
    // 終われば、また始められる。
    desk.edit(Command::Undo);
    desk.start();
}

#[test]
fn stopping_before_the_input_opens_or_before_the_boundary_leaves_nothing() {
    for blocks in [0, 5] {
        let mut desk = Desk::new(Jobs::AtOnce);
        assert!(matches!(
            desk.try_run(&Request::RecordStop {
                take: None,
                expected: ANY
            }),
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
            desk.try_run(&Request::RecordStop {
                take: None,
                expected: ANY
            }),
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
    let take = desk.name();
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
        into: None,
        seen: None,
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
            quantize: None,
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
    assert!(
        matches!(fate(&view), TakeFate::Placed { .. }),
        "{:?}",
        view.take
    );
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
    for (name, act, reason) in [
        ("cancel", cancel, KeptReason::Cancelled),
        ("remove", remove, KeptReason::TrackGone),
        ("replace", replace, KeptReason::OtherDocument),
        ("quit", quit, KeptReason::Quitting),
    ] {
        let mut desk = Desk::new(Jobs::ByHand);
        desk.begin();
        desk.end(TakeEnd::Asked);
        desk.deliver();
        let take = desk.name();
        assert!(matches!(
            desk.try_run(&discard(&take)),
            Err(Error::TakeInUse { .. })
        ));
        act(&mut desk);
        let before = desk.show().sequence;
        assert!(desk.work().is_err(), "{name}");
        let view = desk.show();
        // 行き先が決まったことは、番号で分かる: 同じ番号のものは、画面では、録音が進んだだけに見える。
        assert!(view.sequence > before, "{name}");
        assert_eq!(kept(&view).0, reason, "{name}");
        assert!(view.recording.is_none(), "{name}");
        assert!(view.project.assets.is_empty(), "{name}");
        desk.app.resume();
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
                into: Some(ImportTarget::Slot {
                    track: track.into(),
                    scene: 2.into(),
                }),
                seen: None,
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
            let take = desk.name();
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
                assert_eq!(kept(&view).0, KeptReason::SlotTaken, "{name}");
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
    assert!(
        matches!(fate(&view), TakeFate::Placed { .. }),
        "{:?}",
        view.take
    );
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
        quantize: None,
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
    // 音源のあるトラックも、アームしていなければ録れない。
    assert!(matches!(
        desk.try_run(&start(1, SCENE)),
        Err(Error::NotArmed { .. })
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
        quantize: None,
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

/// どの周も、頼めばクリップになる。音は 1 つのまま、変わるのは区間と長さだけ。頼まなければ、終わりまで録れた最後の周。
#[test]
fn any_lap_of_a_take_can_be_the_clip_and_a_lap_that_is_not_there_changes_nothing() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    // 1 周めと 2 周めは終わりまで、3 周めは途中まで。
    for _ in 0..2 {
        let turn = RecordEdge {
            closed: Some(Beats::ZERO),
            complete: true,
            opened: Some(Beats::ZERO),
            ..desk.edge(None)
        };
        desk.roll(60, Some(turn));
    }
    desk.end(TakeEnd::Asked);
    desk.deliver();
    let take = desk.name();
    let listed = desk.run(&Request::TakeList).takes.expect("takes");
    let laps = listed.takes[0].laps.clone();
    let shape: Vec<_> = laps
        .iter()
        .map(|lap| (lap.number, lap.start, lap.frames, lap.complete))
        .collect();
    assert_eq!(
        shape,
        [
            (1, 0, 48_000, true),
            (2, 48_000, 28_800, true),
            (3, 76_800, 28_800, false)
        ]
    );
    for (lap, number) in [(Some(1), 1), (Some(2), 2), (Some(3), 3), (None, 2)] {
        desk.edit(Command::Undo);
        assert!(!desk.filled());
        let mut request = desk.recover(&take, SCENE);
        if let Request::TakeRecover { lap: asked, .. } = &mut request {
            *asked = lap;
        }
        let view = desk.run(&request);
        assert_eq!(view.project.assets.len(), 1);
        assert_eq!(view.project.assets[0].source.frames, 220 * 480);
        let clip = view.project.tracks[desk.track - 1].clips[SCENE - 1].as_ref();
        let aoto_core::ClipContent::Audio(audio) = &clip.expect("clip").content else {
            panic!("ノートのクリップです");
        };
        let own = laps.iter().find(|lap| lap.number == number).expect("lap");
        assert_eq!(
            (audio.region.start, audio.region.end),
            (own.start, own.start + own.frames),
            "{lap:?}"
        );
    }
    desk.edit(Command::Undo);
    let before = desk.run(&Request::Show);
    for lap in [0, 4, u32::MAX] {
        let mut request = desk.recover(&take, SCENE);
        if let Request::TakeRecover { lap: asked, .. } = &mut request {
            *asked = Some(lap);
        }
        let refused = desk.try_run(&request).expect_err("no such lap");
        assert!(
            matches!(&refused, Error::NoSuchLap { laps: 3, .. }),
            "{refused:?}"
        );
        assert!(refused.to_string().contains("numbered 1 to 3"), "{refused}");
        let after = desk.run(&Request::Show);
        assert_eq!(
            (after.revision, after.dirty),
            (before.revision, before.dirty)
        );
        assert!(!desk.filled());
    }
}

/// 音源のトラックなら、弾いた音を録る。入力は開かず、進んでいる入力の録音とは別に、名前で終えられる。
#[test]
fn an_armed_instrument_track_records_notes_beside_the_input() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.edit(Command::TrackSetArm {
        track: 1.into(),
        armed: true,
    });
    let notes = |quantize, track: usize| Request::RecordStart {
        slot: SlotRef {
            track: track.into(),
            scene: SCENE.into(),
        },
        quantize,
        expected: ANY,
    };
    let view = desk.run(&notes(None, 1));
    assert!(view.recording.is_none());
    let played = view.note_recording.expect("notes").take;
    assert!(desk.device.lock().expect("lock").input.is_none());

    let grid = Some(aoto_core::QuantizeGrid::Sixteenth);
    let refused = desk.try_run(&notes(grid, desk.track));
    assert!(matches!(refused, Err(Error::NothingToQuantize)));

    let view = desk.start();
    assert!(view.recording.is_some() && view.note_recording.is_some());
    let stopped = desk.run(&Request::RecordStop {
        take: Some(played.clone()),
        expected: ANY,
    });
    assert!(stopped.note_recording.expect("notes").stopping);
    assert_ne!(
        stopped.recording.expect("the input").state,
        aoto_ipc::RecordState::Finishing
    );
    assert!(desk.status(&played).is_ok());
}

/// 結果は、録音ごとに 1 つ。次の録音が始まっても終わっても、名前で尋ねれば、その録音の結果が返る。
#[test]
fn each_take_keeps_its_own_result_whatever_is_recorded_after_it() {
    let mut desk = Desk::new(Jobs::AtOnce);
    let first = desk.start().recording.expect("recording").take;
    let view = desk.status(&first).expect("it is under way");
    assert!(view.take.is_none());
    assert_eq!(view.recording.expect("recording").take, first);
    desk.roll(5, None);
    let edge = desk.edge(None);
    desk.roll(100, Some(edge));
    desk.end(TakeEnd::Asked);
    desk.deliver();
    let placed = desk.show().take.expect("a result");
    assert!(matches!(placed.fate, TakeFate::Placed { .. }), "{placed:?}");

    let mut slot = desk.slot();
    slot.scene = 2.into();
    let second = desk.run(&Request::RecordStart {
        slot,
        quantize: None,
        expected: ANY,
    });
    let second = second.recording.expect("recording").take;
    assert_eq!(
        desk.status(&first).expect("known").take,
        Some(placed.clone())
    );
    assert!(desk.status(&second).expect("known").take.is_none());
    desk.stop();
    desk.roll(1, None);
    let view = desk.deliver();
    assert_eq!(view.take.as_ref().expect("newest").take, second);
    assert_eq!(desk.status(&first).expect("known").take, Some(placed));
    assert_eq!(
        fate(&desk.status(&second).expect("known")),
        &TakeFate::Nothing
    );

    // 覚えているのは、最近の 16 個。忘れたら、知らないと答える (別の録音の結果は、答えない)。
    for _ in 0..15 {
        desk.run(&Request::RecordStart {
            slot,
            quantize: None,
            expected: ANY,
        });
        desk.stop();
        desk.roll(1, None);
        desk.deliver();
    }
    assert_eq!(
        fate(&desk.status(&second).expect("known")),
        &TakeFate::Nothing
    );
    assert!(matches!(
        desk.status(&first),
        Err(Error::UnknownTake { .. })
    ));
}

#[test]
fn a_take_goes_into_the_scene_that_was_asked_for() {
    let mut desk = Desk::new(Jobs::AtOnce);
    let mut slot = desk.slot();
    slot.scene = 2.into();
    desk.run(&Request::RecordStart {
        slot,
        quantize: None,
        expected: ANY,
    });
    desk.roll(5, None);
    let edge = desk.edge(None);
    desk.roll(100, Some(edge));
    desk.end(TakeEnd::Asked);
    let view = desk.deliver();
    let clips = &view.project.tracks[desk.track - 1].clips;
    assert!(clips[0].is_none() && clips[1].is_some());
    let clip = clips[1].as_ref().expect("clip").id;
    assert_eq!(fate(&view), &TakeFate::Placed { clip });
}

/// 終える道は、`Quit` の依頼だけではない (Dock の「終了」・ログアウト・「それでも終了」)。どれも [`App::leave`] を通り、
/// ほかの仕事が終わるのを待っていたテイクを、そのあとで入れはじめない。編集の記録は残る。
#[test]
fn nothing_is_started_once_the_app_is_leaving() {
    let folder = Arc::new(Folder::new());
    let mut desk = Desk::in_folder(Arc::clone(&folder), Jobs::ByHand, false);
    desk.begin();
    let wav = desk.folder.0.join("kick.wav");
    std::fs::write(&wav, kick()).expect("wav");
    desk.run(&Request::AssetImport {
        path: wav,
        into: None,
        seen: None,
        expected: ANY,
    });
    desk.end(TakeEnd::Asked);
    desk.deliver();
    let take = desk.name();
    desk.app.leave();
    desk.app.leave();
    assert!(!desk.app.is_recording());
    assert!(why(&desk.show()).contains("quitting"));
    assert!(matches!(desk.work(), Err(Error::Job(_))));
    assert_eq!(desk.waiting(), 0, "入れる仕事は、始まらない");
    assert!(desk.show().project.assets.is_empty() && !desk.filled());
    let slot = desk.slot();
    assert!(matches!(
        desk.try_run(&Request::RecordStart {
            slot,
            quantize: None,
            expected: ANY
        }),
        Err(Error::Quitting)
    ));
    // 終えられなかったら、また受ける。
    desk.app.resume();
    let request = desk.recover(&take, SCENE);
    desk.run(&request);
    desk.app.leave();
    assert!(desk.work().is_err());
    drop(desk);

    let mut desk = Desk::in_folder(folder, Jobs::AtOnce, false);
    assert_eq!(desk.take(), (take, StoredTakeState::Finished));
    assert_eq!(desk.show().recovery.len(), 1, "編集の記録は、消さない");
}

#[test]
fn leaving_while_recording_keeps_what_was_recorded() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    desk.app.leave();
    desk.roll(3, None);
    let view = desk.deliver();
    assert!(why(&view).contains("quitting"));
    let end = view.take.expect("take").summary.expect("summary").end;
    assert_eq!(end, TakeEnd::Quit);
    assert!(!desk.filled());
}

/// 捨てる前に見る。捨てると決めたあとの失敗は、断りではない: テイクはもうなく、もう 1 度頼むと片づけ終わる。
#[test]
fn a_discard_either_changes_nothing_or_is_done() {
    use std::os::unix::fs::PermissionsExt;
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    desk.end(TakeEnd::Asked);
    desk.deliver();
    let (take, _) = desk.take();
    let folder = desk.folder.0.join("recovery/takes").join(&take);
    let before = (desk.show(), desk.takes());
    std::fs::write(folder.join(".DS_Store"), "Finder").expect("write");
    let refused = desk.try_run(&discard(&take));
    assert!(refused.is_err_and(|error| !error.is_not_durable()));
    assert_eq!(desk.show(), before.0);
    std::fs::remove_file(folder.join(".DS_Store")).expect("remove");
    assert_eq!(desk.takes(), before.1);

    let mode = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&folder, mode).expect("mode");
    };
    mode(0o500);
    let done = desk.try_run(&discard(&take));
    mode(0o700);
    let error = done.expect_err("clearing up fails");
    assert!(error.is_not_durable(), "{error}");
    assert!(matches!(desk.status(&take), Err(Error::UnknownTake { .. })));
    assert!(desk.show().sequence > before.0.sequence);
    assert_eq!(desk.take().1, StoredTakeState::Abandoned);
    let request = desk.recover(&take, 2);
    assert!(desk.try_run(&request).is_err(), "もう使えない");
    desk.run(&discard(&take));
    assert!(desk.takes().is_empty() && desk.filled());
}

#[test]
fn a_take_being_put_in_by_hand_cannot_be_thrown_away() {
    let mut desk = Desk::new(Jobs::ByHand);
    desk.begin();
    desk.end(TakeEnd::Asked);
    desk.deliver();
    desk.run(&Request::JobCancel { job: None });
    desk.work().expect_err("cancelled");
    let (take, _) = desk.take();
    let request = desk.recover(&take, 2);
    desk.run(&request);
    let refused = desk.try_run(&discard(&take));
    assert!(matches!(refused, Err(Error::TakeInUse { .. })));
    desk.work().expect("take");
    // 残した録音が、あとからクリップになった。その録音の結果も、そう変わる。
    let known = desk.status(&take).expect("known");
    assert!(
        matches!(fate(&known), TakeFate::Placed { .. }),
        "{:?}",
        known.take
    );
    desk.run(&discard(&take));
}

#[test]
fn a_stop_that_expected_another_state_is_refused_and_the_recording_goes_on() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    let view = desk.show();
    desk.edit(Command::SceneAdd {
        name: "C".to_owned(),
    });
    let refused = desk.try_run(&Request::RecordStop {
        take: None,
        expected: Expected {
            document: Some(view.document),
            revision: Some(view.revision),
        },
    });
    assert!(refused.expect_err("stale").is_stale());
    assert_eq!(desk.device.lock().expect("lock").stops, 0);
    assert_eq!(desk.state(), Some(RecordState::Recording));
}

/// 前の録音を終えるつもりの依頼が、遅れて届いた。そのあいだに始まった別の録音は、切らない。
#[test]
fn a_late_stop_for_the_take_before_does_not_cut_the_one_that_runs_now() {
    let mut desk = Desk::new(Jobs::AtOnce);
    let stop = |view: &View| Request::RecordStop {
        take: Some(view.recording.as_ref().expect("a recording").take.clone()),
        expected: Expected {
            document: Some(view.document),
            revision: None,
        },
    };
    desk.begin();
    let first = stop(&desk.show());
    desk.end(TakeEnd::PunchedOut);
    desk.deliver();
    desk.edit(Command::Undo);
    desk.begin();
    let stops = desk.device.lock().expect("lock").stops;
    assert!(matches!(
        desk.try_run(&first),
        Err(Error::OtherRecording { .. })
    ));
    assert_eq!(desk.device.lock().expect("lock").stops, stops);
    assert_eq!(desk.state(), Some(RecordState::Recording));
    // まだ始まっていない録音も、切らない。
    let second = stop(&desk.show());
    desk.run(&second);
    desk.end(TakeEnd::Asked);
    desk.deliver();
    desk.edit(Command::Undo);
    desk.start();
    assert!(desk.try_run(&second).is_err());
    desk.roll(5, None);
    assert_eq!(desk.state(), Some(RecordState::Waiting));
}

/// 「始まらないまま、出力が止まった」と言うのは、何も録れなかったときだけ。取りこぼしの回数は、どちらでも伝える。
#[test]
fn a_reason_for_not_starting_is_told_only_when_nothing_was_recorded() {
    for begins in [false, true] {
        let mut desk = Desk::new(Jobs::AtOnce);
        desk.start();
        desk.roll(5, None);
        if begins {
            let edge = desk.edge(None);
            desk.roll(100, Some(edge));
            desk.end(TakeEnd::Asked);
        } else {
            desk.device.lock().expect("lock").output = None;
            desk.roll(300, None);
        }
        {
            let mut device = desk.device.lock().expect("lock");
            device.failure = Some(refusal(AudioRefusalReason::NotPlaying));
            device.xruns = 3;
        }
        let result = desk.deliver().take.expect("take");
        assert_eq!((result.frames > 0, result.xruns), (begins, 3));
        assert_eq!(result.refusal.is_none(), begins, "{result:?}");
    }
}

/// 音声ファイルを置いたあと、参照を足す前に落ちた。テイクはそのまま残り、入れ直すと、クリップは 1 つだけになる。
#[test]
fn a_crash_between_the_file_and_the_edit_leaves_a_take_that_can_be_put_in_once() {
    let folder = Arc::new(Folder::new());
    let mut desk = Desk::in_folder(Arc::clone(&folder), Jobs::ByHand, false);
    desk.begin();
    desk.end(TakeEnd::Asked);
    desk.deliver();
    let take = desk.name();
    desk.app.flush();
    // 仕事の前の姿に、仕事が置いた音声ファイルだけを足す: 落ちた瞬間のディスク。
    let crashed = Arc::new(Folder::new());
    copy(
        &folder.0.join("recovery"),
        &crashed.0.join("recovery"),
        &|_| true,
    );
    desk.work().expect("take");
    let sound = desk.show().project.assets[0].source.content;
    let placed =
        |path: &std::path::Path| path.is_dir() || path.extension().is_some_and(|it| it == "wav");
    copy(
        &folder.0.join("recovery"),
        &crashed.0.join("recovery"),
        &placed,
    );
    drop(desk);

    let mut desk = Desk::in_folder(crashed, Jobs::AtOnce, false);
    let journal = desk.show().recovery[0].journal;
    let view = desk.run(&Request::Recover {
        journal,
        force: false,
        expected: ANY,
    });
    assert!(view.project.assets.is_empty() && !desk.filled());
    assert_eq!(desk.take(), (take.clone(), StoredTakeState::Finished));
    let request = desk.recover(&take, SCENE);
    let view = desk.run(&request);
    assert_eq!(view.project.assets.len(), 1);
    assert_eq!(view.project.assets[0].source.content, sound, "同じ音");
    assert_eq!(view.assets[0].state, aoto_ipc::AssetStatus::Ok);
    let clips = view.project.tracks.iter().flat_map(|track| &track.clips);
    assert_eq!(clips.flatten().count(), 1);
}

/// `from` の中身を `to` に写す。`wanted` でないものと、もうあるものは写さない。
fn copy(from: &std::path::Path, to: &std::path::Path, wanted: &dyn Fn(&std::path::Path) -> bool) {
    use std::os::unix::fs::DirBuilderExt;
    if !to.exists() {
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(to)
            .expect("dir");
    }
    for entry in std::fs::read_dir(from).expect("dir") {
        let path = entry.expect("entry").path();
        let target = to.join(path.file_name().expect("name"));
        if path.is_dir() {
            copy(&path, &target, wanted);
        } else if wanted(&path) && !target.exists() {
            std::fs::copy(&path, &target).expect("copy");
        }
    }
}

#[test]
fn a_project_without_room_for_the_sound_is_refused_before_the_input_opens() {
    let mut desk = Desk::new(Jobs::AtOnce);
    let source = |n: usize| aoto_core::AssetSource {
        name: format!("{n}.wav"),
        content: format!("sha256:{n:064x}:100").parse().expect("identity"),
        channels: 1,
        sample_rate: RATE,
        frames: 10,
    };
    let all: Vec<Command> = (0..aoto_core::MAX_ASSETS)
        .map(|n| Command::AssetAdd {
            source: Box::new(source(n)),
        })
        .collect();
    for commands in all.chunks(256) {
        desk.run(&Request::Batch {
            commands: commands.to_vec(),
            expected: ANY,
            gesture: None,
        });
    }
    let slot = desk.slot();
    let refused = desk.try_run(&Request::RecordStart {
        slot,
        quantize: None,
        expected: ANY,
    });
    assert!(matches!(refused, Err(Error::Command(_))));
    assert!(desk.device.lock().expect("lock").input.is_none());
    assert_eq!(desk.state(), None);
}

#[test]
fn a_take_that_was_cut_before_any_sound_reached_the_disk_is_not_put_in() {
    let folder = Arc::new(Folder::new());
    let mut desk = Desk::in_folder(Arc::clone(&folder), Jobs::AtOnce, false);
    desk.begin();
    desk.roll(150, None);
    drop(desk);
    let mut desk = Desk::in_folder(folder, Jobs::AtOnce, false);
    let (take, _) = desk.take();
    let audio = desk
        .folder
        .0
        .join("recovery/takes")
        .join(&take)
        .join("audio.pcm");
    std::fs::write(&audio, []).expect("cut");
    assert_eq!(desk.takes()[0].2, 0);
    let request = desk.recover(&take, SCENE);
    let refused = desk.try_run(&request);
    assert!(
        matches!(refused, Err(Error::EmptyTake { .. })),
        "{refused:?}"
    );
    assert!(!desk.filled());
    desk.run(&discard(&take));
}

/// 入力を閉じるところで音の側が壊れても、録音は終わり、録れた音は残り、次の録音を断らない。
#[test]
fn a_recording_ends_even_if_the_audio_side_breaks_while_closing() {
    let mut desk = Desk::new(Jobs::AtOnce);
    desk.begin();
    desk.end(TakeEnd::Asked);
    desk.device.lock().expect("lock").breaks = true;
    let view = desk.deliver();
    assert!(view.recording.is_none(), "it does not record any more");
    let take = view.take.expect("the result");
    assert!(take.trouble.is_some_and(|own| own.contains("a bug")));
    assert!(take.frames >= 90 * BLOCK as u64, "{}", take.frames);
    assert!(
        matches!(take.fate, TakeFate::Placed { .. }),
        "{:?}",
        take.fate
    );

    // 次の録音は、始められて、終えられる。
    desk.edit(Command::Undo);
    desk.begin();
    desk.end(TakeEnd::Asked);
    let take = desk.deliver().take.expect("the result");
    assert_eq!(take.trouble, None);
}
