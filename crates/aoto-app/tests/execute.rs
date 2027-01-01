//! 実行の入口 ([`App::execute`]、[`execute_on_file`]) の決まり。
//!
//! - 失敗した依頼は何も変えない: プロジェクト、再生の状態、未保存の印、ファイルの場所、世代、revision、ディスクのファイル。
//!   ディスクで増えてよいのは、その依頼が排他した場所の lock ファイル (`.<ファイル名>.lock`) だけ。
//!   書きかけを置く名前にもとからあったファイルも変わらない。
//! - 成功した依頼は、その分類が変えてよいものだけを変える。
//! - 鳴らすものが変わりうる依頼のあとは、音を鳴らす側に、いまの文書がちょうど 1 度渡る。

#![cfg(test)]

#[path = "execute/answer_only.rs"]
mod answer_only;

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};

use aoto_app::{
    execute_on_file, file_document, App, AudioAsk, Document, Error, MidiAsk, Misfit, ProjectFile,
    RenderError, Sound,
};
use aoto_core::{
    AssetSource, Command, CommandClass, CommandError, ParamId, Project, Runtime, Session,
    SongPosition, ValueError,
};
use aoto_file::recovery::{Entry, Journal, Origin};
use aoto_file::{Disk, ExportError, FileError, Identify, Identity};
use aoto_ipc::strategies::{
    aim, any_request, bounced_and_cut, bounced_and_saved, sliced_and_saved, ANOTHER_DOCUMENT,
    AUDIO_DEVICES, JOURNALS, MIDI_PORTS,
};
use aoto_ipc::{
    AssetDepth, AssetStatus, AudioRefusal, AudioRefusalReason, AudioReport, AudioSettings,
    AudioState, AudioStatus, BounceOrder, BounceWhat, BufferChoice, DeviceChoice, DocumentId,
    EditCount, Expected, ExportFormat, ExportOrder, ExportTail, ExportWhat, Failure, FailureKind,
    FileIdentity, MidiInputs, Protection, RateChoice, Recoverable, Refusal, Request, RequestClass,
    Response, SliceBy, SliceOrder, TableCutOrder, TableSource,
};
use proptest::prelude::*;

use answer_only::without_the_answer;

/// ディスクにあるファイルと、その中身。
type Files = BTreeMap<PathBuf, Vec<u8>>;

/// `path` と同じフォルダの、`.<ファイル名><suffix>`。
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let name = path.file_name().expect("file name").to_string_lossy();
    path.with_file_name(format!(".{name}{suffix}"))
}

/// `path` の保存が排他に使うファイル (`docs/architecture.md` の「プロジェクトファイル」)。
fn lock_of(path: &Path) -> PathBuf {
    sibling(path, ".lock")
}

/// `path` の保存が、書きかけを置くのに最初に試す名前
/// (名前が変わったら `aoto-file` の `writing_never_touches_a_file_that_already_has_the_temporary_name` が落ちる)。
fn temporary_of(path: &Path) -> PathBuf {
    sibling(path, &format!(".aoto-tmp-{}-0", std::process::id()))
}

/// 書きかけを置く名前に、もとからあるファイルの中身。
const SOMEONE_ELSES: &str = "someone else's";

/// テスト 1 回ぶんの作業フォルダ。読めないファイル・書けない場所も用意する。
struct Workspace {
    dir: aoto_cases::Folder,
}

impl Workspace {
    fn new(name: &str) -> Self {
        let dir = aoto_cases::Folder::new(&format!("app-{name}"));
        std::fs::create_dir_all(dir.join("folder.aoto")).expect("folder");
        std::fs::create_dir_all(dir.join("read-only")).expect("read-only");
        let workspace = Self { dir };
        std::fs::write(workspace.garbage(), "not json").expect("garbage");
        aoto_file::save(
            &workspace.read_only(),
            &Session::demo(),
            aoto_file::Belief::Unchecked,
        )
        .expect("save");
        workspace.set_read_only(true);
        workspace
    }

    fn set_read_only(&self, read_only: bool) {
        let mode = if read_only { 0o555 } else { 0o755 };
        let _ = std::fs::set_permissions(
            self.dir.join("read-only"),
            std::fs::Permissions::from_mode(mode),
        );
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// プロジェクトではない中身のファイル (開けない。保存はできる)。
    fn garbage(&self) -> PathBuf {
        self.file("garbage.aoto")
    }

    /// フォルダがない (開けない。保存もできない)。
    fn missing(&self) -> PathBuf {
        self.file("no-such-folder/song.aoto")
    }

    /// ファイルではなくフォルダ (開けない。保存もできない)。
    fn folder(&self) -> PathBuf {
        self.file("folder.aoto")
    }

    /// 書き込めないフォルダの中の、読めるプロジェクト (開ける。保存はできない)。
    fn read_only(&self) -> PathBuf {
        self.file("read-only/song.aoto")
    }

    /// [`Workspace::paths`] の数。
    const PATHS: usize = 6;

    /// `occupied` が真の場所 ([`Workspace::paths`] の順) で、書きかけを置く名前に別のファイルがある作業フォルダ。
    fn occupied(name: &str, occupied: &[bool]) -> Self {
        let workspace = Self::new(name);
        for (index, _) in occupied.iter().enumerate().filter(|(_, &is)| is) {
            workspace.occupy(index);
        }
        workspace
    }

    /// 依頼に出てくる場所すべて。
    fn paths(&self) -> Vec<PathBuf> {
        vec![
            self.file("a.aoto"),
            self.file("b.aoto"),
            self.garbage(),
            self.missing(),
            self.folder(),
            self.read_only(),
        ]
    }

    /// `paths()` の `index` 番めの保存が書きかけを置く名前に、別のファイルを置いておく。
    /// フォルダがない場所には置けないので、何もしない。
    fn occupy(&self, index: usize) {
        let temporary = temporary_of(&self.paths()[index]);
        self.set_read_only(false);
        if temporary.parent().is_some_and(Path::is_dir) {
            std::fs::write(temporary, SOMEONE_ELSES).expect("occupy");
        }
        self.set_read_only(true);
    }

    /// 作業フォルダの下にあるファイルすべて (lock ファイルも、書きかけの名前のファイルも) と、その中身。
    fn files(&self) -> Files {
        fn walk(dir: &Path, found: &mut Files) {
            for entry in std::fs::read_dir(dir).expect("list").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else {
                    found.insert(path.clone(), std::fs::read(&path).expect("read"));
                }
            }
        }
        let mut found = BTreeMap::new();
        walk(&self.dir, &mut found);
        found
    }

    /// いまのファイルすべて。ただし、依頼の前 (`before`) にはなかった `locked` の lock ファイルは数えない。
    ///
    /// 排他した場所の lock ファイルは、保存を試みるだけで作られ、消さない決まり
    /// (消すと、待っている別の aoto と別々のファイルを排他してしまう)。
    /// 「失敗した依頼はディスクを変えない」から外れてよいのは、これだけ。
    fn files_but_a_new_lock(&self, before: &Files, locked: Option<&Path>) -> Files {
        let mut now = self.files();
        if let Some(lock) = locked.map(lock_of) {
            if !before.contains_key(&lock) && now.get(&lock).is_some_and(Vec::is_empty) {
                now.remove(&lock);
            }
        }
        now
    }
}

/// `project` に置いた文書 `session` の隣に、増えるはずの音声ファイル: `made` (ほんとうにある音) のうち、文書が指していて、
/// `before` にまだなかったもの。生成器が指紋だけを書いた音は、どこにもないので、運べない。中身は、`now` にあるもの。
/// 名前は中身の指紋なので、中身が指紋と違えば落ちる。1 つでも増えるなら、写すときの排他のファイルも増える。
fn sounds_brought(
    project: &Path,
    session: &Session,
    made: &BTreeSet<Identity>,
    (before, now): (&Files, &Files),
) -> Files {
    let mut folder = project.as_os_str().to_owned();
    folder.push(".assets");
    let folder = PathBuf::from(folder);
    let mut brought = Files::new();
    for content in session.asset_contents().intersection(made) {
        let path = folder.join(format!("{}.wav", content.sha256()));
        if before.contains_key(&path) {
            continue;
        }
        let bytes = now.get(&path).cloned().unwrap_or_default();
        assert_eq!(Identity::of(&bytes), *content, "{}", path.display());
        brought.insert(path, bytes);
        brought.insert(folder.join(".import.lock"), Vec::new());
    }
    brought
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.set_read_only(false);
        let _ = std::fs::remove_dir_all(self.recovery());
    }
}

impl Workspace {
    /// アプリが復旧用の記録を置くフォルダ。作業フォルダの外 (プロジェクトファイルの隣ではない)。
    fn recovery(&self) -> PathBuf {
        self.dir.with_extension("recovery")
    }

    /// 復旧用の記録のフォルダにあるファイルと、その中身。
    fn journals(&self) -> BTreeMap<String, Vec<u8>> {
        let Ok(entries) = std::fs::read_dir(self.recovery()) else {
            return BTreeMap::new();
        };
        entries
            .flatten()
            // テイクの置き場 (フォルダ) は、記録ではない。
            .filter(|entry| entry.path().is_file())
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    std::fs::read(entry.path()).expect("read"),
                )
            })
            .collect()
    }

    /// 文書 `document` の記録のファイル。
    /// 復旧用のフォルダを、アプリが作るとおりに作る (この利用者だけのフォルダ。aoto のものだという印つき)。
    fn make_the_recovery_folder(&self) {
        let app = App::with_recovery(Session::demo(), &self.recovery(), |_| {});
        assert_eq!(app.protection(), Protection::Protected);
    }

    fn journal_of(&self, document: DocumentId) -> PathBuf {
        self.recovery().join(format!("{document}.journal"))
    }

    /// 前の起動が残した記録を、`journal` という名前で置く: デモから始めて、テンポを 2 度変えたところで落ちた。
    /// 返すのは、落ちる直前の状態。
    fn seed(&self, journal: DocumentId, origin: &Origin) -> Session {
        self.make_the_recovery_folder();
        let mut session = Session::demo();
        let mut written =
            Journal::create(&Disk, &self.journal_of(journal), origin, &session).expect("journal");
        for bpm in [101.0, 102.0] {
            let command = Command::TempoSet { bpm };
            session.dispatch(&command).expect("tempo");
            let entry = Entry::Dispatch {
                command,
                gesture: None,
            };
            written.append(&Disk, &entry).expect("append");
        }
        session
    }

    /// まだ保存していなかった文書の記録の、出どころ。
    fn untitled() -> Origin {
        Origin {
            path: None,
            base: None,
            saved: Some(Session::demo().position()),
            also: Vec::new(),
        }
    }

    /// `path` に保存してあったデモから続く作業の記録の、出どころ。
    fn continuing(path: &Path) -> Origin {
        Origin {
            path: Some(path.to_owned()),
            base: Some(Identity::of(saved_form(&Session::demo()).as_bytes())),
            saved: Some(Session::demo().position()),
            also: Vec::new(),
        }
    }
}

/// 前の起動が残した記録の手本: 名前と、出どころ (読めない記録なら `None`)。
type Pending = Vec<(DocumentId, Option<Origin>)>;

/// 手本から、記録を 1 つ取り除く。なければ `None`。
fn take(pending: &mut Pending, journal: DocumentId) -> Option<(DocumentId, Option<Origin>)> {
    let index = pending.iter().position(|(name, _)| *name == journal)?;
    Some(pending.remove(index))
}

/// デモを開いたアプリと、音を鳴らす側に渡った文書を受け取る口。
fn app() -> (App, Receiver<Document>) {
    let (sender, published) = channel();
    let app = App::new(Session::demo(), move |document| {
        // 受け取る側 (テスト) が先に終わっていても、アプリは動き続ける。
        let _ = sender.send(document.clone());
    });
    let first: Vec<Document> = published.try_iter().collect();
    assert_eq!(first, [app.document().clone()], "最初の状態が渡る");
    (app, published)
}

/// 音声デバイスを持つ側の代わり。設定を覚えるだけで、デバイスは開かない。
/// 知っているデバイスは [`AUDIO_DEVICES`] の前の 2 つ、レートは 44.1 / 48 / 96 kHz、バッファは 64〜2048 フレーム、出力は 4 チャンネル。
struct FakeAudio {
    published: std::sync::mpsc::Sender<Document>,
    settings: AudioSettings,
    midi: MidiInputs,
    /// 音声の依頼のたびに、そのあとの設定を送る (断ったときも)。
    settings_seen: std::sync::mpsc::Sender<AudioSettings>,
    /// 流れを開き直したときに受け取った文書 (設定・開き直しが通るたびに 1 つ)。
    reopened: std::sync::mpsc::Sender<Document>,
}

impl Sound for FakeAudio {
    fn publish(&mut self, document: &Document) {
        let _ = self.published.send(document.clone());
    }

    fn audio(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let result = self.answer(ask, document);
        let _ = self.settings_seen.send(self.settings.clone());
        result
    }

    fn play(
        &mut self,
        _: aoto_app::Play,
        _: bool,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        self.audio(AudioAsk::Status, document)
    }
}

impl FakeAudio {
    fn answer(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let refuse = |reason| {
            Err(AudioRefusal {
                reason,
                message: format!("{reason:?}"),
            })
        };
        let settings = &mut self.settings;
        match ask {
            AudioAsk::Status
            | AudioAsk::Devices
            | AudioAsk::Meters
            | AudioAsk::Listen { .. }
            | AudioAsk::Quiet
            | AudioAsk::Hush
            | AudioAsk::MeterReset
            | AudioAsk::Pad { .. }
            | AudioAsk::Preview(_)
            | AudioAsk::Midi(MidiAsk::Status | MidiAsk::Send(_) | MidiAsk::Learn { .. }) => {}
            AudioAsk::Midi(MidiAsk::Set(inputs)) => {
                if let MidiInputs::Only(ids) = inputs {
                    if ids.iter().any(|id| !MIDI_PORTS[..2].contains(&id.as_str())) {
                        return refuse(AudioRefusalReason::UnknownMidiInput);
                    }
                }
                self.midi = inputs.clone();
            }
            AudioAsk::Restart => {
                let _ = self.reopened.send(document.clone());
            }
            AudioAsk::Set(change) => {
                let wanted = change.applied_to(settings);
                if change.is_empty() {
                    return refuse(AudioRefusalReason::EmptyChange);
                }
                match &wanted.device {
                    DeviceChoice::Id(id) if !AUDIO_DEVICES[..2].contains(&id.as_str()) => {
                        return refuse(AudioRefusalReason::UnknownDevice);
                    }
                    DeviceChoice::Default | DeviceChoice::Id(_) => {}
                }
                match wanted.sample_rate {
                    RateChoice::Hz(hz) if ![44_100, 48_000, 96_000].contains(&hz) => {
                        return refuse(AudioRefusalReason::UnsupportedSampleRate);
                    }
                    RateChoice::Default | RateChoice::Hz(_) => {}
                }
                match wanted.buffer {
                    BufferChoice::Frames(frames) if !(64..=2048).contains(&frames) => {
                        return refuse(AudioRefusalReason::UnsupportedBuffer);
                    }
                    BufferChoice::Default | BufferChoice::Frames(_) => {}
                }
                if !wanted.pair.is_on(4) {
                    return refuse(AudioRefusalReason::UnsupportedPair);
                }
                *settings = wanted;
                let _ = self.reopened.send(document.clone());
            }
        }
        Ok(AudioReport {
            outcome: matches!(ask, AudioAsk::Set(_)).then_some(aoto_ipc::AudioOutcome::Applied),
            audible: None,
            status: AudioStatus {
                serial: 0,
                state: AudioState::Stopped,
                settings: settings.clone(),
                stream: None,
                xruns: 0,
                retry: None,
                events: Vec::new(),
                warnings: Vec::new(),
                long_sounds: aoto_ipc::LongSounds::default(),
                monitoring: aoto_ipc::Monitoring::default(),
                preview: aoto_ipc::Preview::default(),
            },
            devices: matches!(ask, AudioAsk::Devices).then(Vec::new),
            inputs: None,
            meters: matches!(ask, AudioAsk::Meters).then(aoto_ipc::Meters::default),
            midi: matches!(ask, AudioAsk::Midi(_)).then(|| aoto_ipc::MidiStatus {
                serial: 1,
                inputs: self.midi.clone(),
                ..aoto_ipc::MidiStatus::default()
            }),
        })
    }
}

/// [`app`] と同じ。音声の依頼も受ける ([`FakeAudio`])。
struct WithAudio {
    app: App,
    published: Receiver<Document>,
    reopened: Receiver<Document>,
    /// 音声の依頼のたびに届く、そのあとの設定。
    settings: Receiver<AudioSettings>,
}

fn app_with_audio() -> WithAudio {
    app_with_audio_on(Err("no recovery folder in this test"))
}

/// [`app_with_audio`] に加えて、保存していない編集を `recovery` (フォルダ) に書き留める。
fn app_with_audio_on(recovery: Result<&Path, &str>) -> WithAudio {
    let (sender, published) = channel();
    let (reopened_sender, reopened) = channel();
    let (settings_seen, settings) = channel();
    let app = App::with_sound_and_recovery(
        Session::demo(),
        FakeAudio {
            published: sender,
            settings: AudioSettings::default(),
            midi: MidiInputs::All,
            settings_seen,
            reopened: reopened_sender,
        },
        recovery,
    );
    let first: Vec<Document> = published.try_iter().collect();
    assert_eq!(first, [app.document().clone()], "最初の状態が渡る");
    WithAudio {
        app,
        published,
        reopened,
        settings,
    }
}

/// `App::execute` が、この依頼のために排他する場所。保存 (保存先) と、使われていない音声ファイルの片付け (いまのファイル)。
fn locked_by(request: &Request, before: &Document) -> Option<PathBuf> {
    match request {
        Request::AssetPurge { .. } => before.path().map(Path::to_owned),
        Request::Save { path, .. } => path.as_deref().or(before.path()).map(Path::to_owned),
        Request::Show
        | Request::JobStatus { .. }
        | Request::JobCancel { .. }
        | Request::AssetVerify
        | Request::AssetUnused
        | Request::SampleOutline { .. }
        | Request::TableOutline { .. }
        | Request::ClipDetail { .. }
        | Request::ClipTempo { .. }
        | Request::LineDetail { .. }
        | Request::AssetsImport { .. }
        | Request::AssetImport { .. }
        | Request::Bounce { .. }
        | Request::ClipSlice { .. }
        | Request::TableCut { .. }
        | Request::MidiImport { .. }
        | Request::AssetLocate { .. }
        | Request::AssetRestore { .. }
        | Request::AssetCollect { .. }
        | Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::Touch { .. }
        | Request::New { .. }
        | Request::Open { .. }
        | Request::Recover { .. }
        | Request::RecoveryDiscard { .. }
        | Request::Quit { .. }
        | Request::AudioStatus
        | Request::AudioDevices
        | Request::Meters
        | Request::AudioSet { .. }
        | Request::AudioRestart { .. }
        | Request::MidiStatus
        | Request::MidiSet { .. }
        | Request::MidiSend { .. }
        | Request::MidiLearn { .. }
        | Request::PadPlay { .. }
        | Request::ClipHear { .. }
        | Request::MonitorListen { .. }
        | Request::SoundPlay { .. }
        | Request::SoundStop
        | Request::MeterReset
        | Request::SoundPlaySet { .. }
        | Request::RecordStart { .. }
        | Request::RecordStop { .. }
        | Request::SongRecordStart { .. }
        | Request::SongRecordStop { .. }
        | Request::SongRecordCancel { .. }
        | Request::TakeStatus { .. }
        | Request::TakeList
        | Request::MidiRead { .. }
        | Request::MidiExport { .. }
        | Request::TakeRecover { .. }
        | Request::TakeDiscard { .. }
        | Request::PresetSave { .. }
        | Request::PresetList
        | Request::SoundFolders
        | Request::SoundSearch { .. }
        | Request::SoundOutline { .. }
        | Request::SoundTempo { .. }
        | Request::Export { .. }
        | Request::PresetLoad { .. }
        | Request::PresetRename { .. }
        | Request::PresetDelete { .. }
        | Request::LibrarySet { .. }
        | Request::Keys
        | Request::KeysSet { .. }
        | Request::KeysReset { .. }
        | Request::SoundFolderAdd { .. }
        | Request::SoundFolderRemove { .. }
        | Request::SoundScan { .. } => None,
    }
}

fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: None,
    }
}

fn save_to(path: &Path) -> Request {
    Request::Save {
        path: Some(path.to_owned()),
        overwrite: None,
        expected: Expected::NOTHING,
    }
}

fn open(path: &Path) -> Request {
    Request::Open {
        path: path.to_owned(),
        expected: Expected::NOTHING,
    }
}

const NEW: Request = Request::New {
    expected: Expected::NOTHING,
};

const SAVE: Request = Request::Save {
    path: None,
    overwrite: None,
    expected: Expected::NOTHING,
};

/// 断った依頼は、保存してあるプロジェクトの隣に、アセットのフォルダも、排他のファイルも作らない。
/// 鳴らしてみるまで無音と分からないバウンスも ([`BounceWhat::Clip`]: 音のないパッドだけを叩くクリップ)。
#[test]
fn a_refused_request_makes_no_folder_for_sounds() {
    let workspace = Workspace::new("refused-folder");
    let mut app = App::with_recovery(Session::demo(), &workspace.recovery(), |_| {});
    let pad = Command::PadAdd {
        track: 1.into(),
        note: 36,
        asset: None,
        low: None,
        high: None,
        name: None,
    };
    for ready in [dispatch(pad), save_to(&workspace.file("a.aoto"))] {
        app.execute(&ready).expect("ready");
    }
    let bounce = |scene: usize, turns| Request::Bounce {
        order: BounceOrder {
            track: 1.into(),
            what: BounceWhat::Clip {
                scene: scene.into(),
                turns,
                settled: false,
            },
            replace: false,
            sample_rate: Some(8_000),
        },
        expected: Expected::NOTHING,
    };
    let slice = |by| Request::ClipSlice {
        order: SliceOrder {
            track: 1.into(),
            scene: 1.into(),
            by,
            dry_run: false,
        },
        expected: Expected::NOTHING,
    };
    let import = |path: &str| Request::AssetImport {
        path: workspace.file(path),
        into: None,
        seen: None,
        expected: Expected::NOTHING,
    };
    let files = workspace.files();
    for (request, why) in [
        (bounce(1, 1), "it is silent there"),
        (bounce(1, 3), "it is silent there"),
        (bounce(99, 1), "99"),
        (slice(SliceBy::Hits), "plays notes"),
        (import("garbage.aoto"), "not a complete WAV"),
        (import("nowhere.wav"), "nowhere.wav"),
    ] {
        let error = app.execute(&request).expect_err("refused").to_string();
        assert!(error.contains(why), "{request:?}: {error}");
        assert_eq!(workspace.files(), files, "{request:?}");
        assert!(!workspace.file("a.aoto.assets").exists(), "{request:?}");
    }
}

/// 依頼の前提 (`show` と音声の依頼には、ない)。
fn expected_of(request: &Request) -> Expected {
    request.expected().copied().unwrap_or(Expected::NOTHING)
}

/// 同じ依頼に、前提を付ける。
fn expecting(request: &Request, expected: Expected) -> Request {
    let mut request = request.clone();
    *request.expected_mut().expect("前提の付く依頼") = expected;
    request
}

/// 保存されるもの (プロジェクト・履歴・revision・次に配る ID)。再生の状態は入らない。
/// プロジェクトだけの JSON (未保存の印が比べる相手)。
fn project_bytes(session: &Session) -> String {
    let session: serde_json::Value = serde_json::from_str(&saved_form(session)).expect("json");
    session["payload"]["project"].to_string()
}

/// 未保存の印の手本: 最後に保存・読み込みした (まだなら、作った) ときの状態。
struct Saved {
    /// そのときの、Undo で戻れる段の数。その状態にもう戻れないなら `None`。
    depth: Option<usize>,
    /// そのときのプロジェクト。
    project: String,
}

impl Saved {
    fn now(document: &Document) -> Self {
        Self {
            depth: Some(document.session().undo_depth()),
            project: project_bytes(document.session()),
        }
    }

    /// 通った新しい編集 (Undo / Redo ではないもの) のあと。`was` は実行する前。
    fn after_an_edit(&mut self, was: &Session, now: &Session) {
        // 何も変えない編集は、履歴のどこも変えない。
        if now.position() == was.position() {
            assert_eq!(now.project(), was.project());
            assert_eq!(
                (now.undo_depth(), now.redo_depth()),
                (was.undo_depth(), was.redo_depth())
            );
            return;
        }
        // 新しい編集は、いまの位置より先 (Redo の側) を捨てる。ジェスチャーの続きは、いまの位置の状態を書き換える。
        let merged = now.undo_depth() == was.undo_depth();
        if self
            .depth
            .is_some_and(|depth| depth > was.undo_depth() || (merged && depth == was.undo_depth()))
        {
            self.depth = None;
        }
    }
}

fn saved_form(session: &Session) -> String {
    aoto_file::format::encode(session).expect("encode")
}

/// 続いているジェスチャーを終えた、保存される形。
fn settled_form(session: &Session) -> String {
    let mut own = session.clone();
    let ended: Result<(), ()> = own.end_gesture_with(|_| Ok(()));
    ended.expect("ended");
    saved_form(&own)
}

/// 記録 `now` が、前の `before` に、保存の始まりを 1 行足しただけのものなら、その行を除く。
fn without_a_new_saving(now: &mut Vec<u8>, before: Option<&Vec<u8>>) {
    let Some(before) = before else { return };
    let added = now.strip_prefix(before.as_slice()).unwrap_or_default();
    let is_saving = added
        .get(65..)
        .is_some_and(|own| own.starts_with(b"{\"saving\":"));
    if is_saving && added.split_inclusive(|byte| *byte == b'\n').count() == 1 {
        now.truncate(before.len());
    }
}

#[test]
fn a_document_is_a_new_generation_whenever_it_becomes_another_project() {
    let workspace = Workspace::new("generation");
    let path = workspace.file("a.aoto");
    let (mut app, _published) = app();
    let first = app.document().generation();
    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("tempo");
    app.execute(&save_to(&path)).expect("save");
    assert_eq!(
        app.document().generation(),
        first,
        "編集と保存では、同じプロジェクトのまま"
    );
    assert!(app.execute(&open(&workspace.missing())).is_err());
    assert_eq!(
        app.document().generation(),
        first,
        "開けなければ、同じプロジェクトのまま"
    );

    app.execute(&open(&path)).expect("open");
    let opened = app.document().generation();
    assert_ne!(opened, first);
    app.execute(&NEW).expect("new");
    let emptied = app.document().generation();
    assert!(emptied != opened && emptied != first);
}

#[test]
fn a_document_tracks_its_file_and_unsaved_changes() {
    let workspace = Workspace::new("document");
    let (path, other) = (workspace.file("a.aoto"), workspace.file("b.aoto"));
    let (mut app, _published) = app();
    assert!(
        matches!(
            app.execute(&SAVE),
            Err(Error::File(aoto_file::FileError::NoFileYet))
        ),
        "no file yet"
    );
    assert!(!app.document().dirty());

    // 起動は、保存するものを変えない。
    app.execute(&dispatch(Command::SceneLaunch { scene: 3.into() }))
        .expect("launch");
    assert!(!app.document().dirty());
    let view = app
        .execute(&dispatch(Command::tune(1, ParamId::GainDb, -3.0)))
        .expect("gain");
    assert!(view.dirty && app.document().dirty());
    let refused = dispatch(Command::TrackRemove { track: 99.into() });
    assert!(app.execute(&refused).is_err());
    let view = app.execute(&save_to(&path)).expect("save as");
    assert_eq!((view.path.as_deref(), view.dirty), (path.to_str(), false));
    assert_eq!(
        (app.document().path(), app.document().dirty()),
        (Some(path.as_path()), false)
    );
    // 失敗した編集は、保存していない変更にならない。
    assert!(app.execute(&refused).is_err());
    assert!(!app.document().dirty());
    // 編集して Undo で保存したときの状態に戻れば、変更なしに戻る。Redo でまた変更あり。保存より前へ戻っても変更あり。
    let tempo = dispatch(Command::TempoSet { bpm: 99.0 });
    let (undo, redo) = (dispatch(Command::Undo), dispatch(Command::Redo));
    assert!(app.execute(&tempo).expect("tempo").dirty);
    assert!(!app.execute(&undo).expect("undo").dirty);
    assert!(app.execute(&redo).expect("redo").dirty);
    assert!(!app.execute(&undo).expect("undo").dirty);
    assert!(app.execute(&undo).expect("undo past the save").dirty);
    assert!(!app.execute(&redo).expect("redo").dirty);
    // 保存したときの状態から Undo して別の編集をすると、保存したときの状態にはもう戻れない (保存するまで変更あり)。
    assert!(app.execute(&undo).expect("undo").dirty);
    let gain = dispatch(Command::tune(1, ParamId::GainDb, -3.0));
    // 中身は保存したものと同じに戻るが、別の編集でたどり着いた状態は、保存した状態とは数えない。
    assert!(app.execute(&gain).expect("the same gain again").dirty);
    assert!(app.execute(&undo).expect("undo").dirty);
    assert!(app.execute(&redo).expect("redo").dirty);
    assert!(!app.execute(&SAVE).expect("save").dirty);
    assert!(app.execute(&undo).expect("undo").dirty);
    assert!(!app.execute(&redo).expect("redo").dirty);

    // 2 回目からは場所を言わなくても同じファイルに保存される。
    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("tempo");
    app.execute(&SAVE).expect("save");
    app.execute(&save_to(&other)).expect("save a copy");
    assert_eq!(app.document().path(), Some(other.as_path()));

    let (mut opened, _published) = self::app();
    opened.execute(&open(&path)).expect("open");
    let session = opened.document().session();
    assert_eq!(session.project().tempo_at_start(), 99.0);
    assert!(!opened.document().dirty());
    // 保存したときは鳴っていたが、開いた直後は止まっている。Undo 履歴は残る (起動は履歴に入らない)。
    assert_ne!(app.document().session().runtime().playing(), []);
    assert_eq!(session.runtime().playing(), []);
    assert_eq!(session.undo_depth(), 2);
    // 開いたファイルも、Undo して Redo すれば変更なしに戻る。
    assert!(
        opened
            .execute(&dispatch(Command::Undo))
            .expect("undo")
            .dirty
    );
    assert!(
        !opened
            .execute(&dispatch(Command::Redo))
            .expect("redo")
            .dirty
    );
}

#[test]
fn opening_or_resetting_stops_what_the_previous_project_was_playing() {
    let workspace = Workspace::new("stops");
    for request in [open(&workspace.read_only()), NEW] {
        let (mut app, published) = app();
        app.execute(&dispatch(Command::SceneLaunch { scene: 3.into() }))
            .expect("launch");
        assert_ne!(app.document().session().runtime().playing(), []);
        let before = app.document().generation();
        let view = app.execute(&request).expect("replace");
        assert_eq!(view.runtime, Runtime::default());
        assert_eq!(app.document().session().runtime(), &Runtime::default());
        assert_ne!(app.document().generation(), before);
        // 音を鳴らす側にも、止まった状態と新しい世代が届く。
        assert_eq!(published.try_iter().last().as_ref(), Some(app.document()));
    }
}

#[test]
fn every_kind_of_failure_changes_nothing_and_reaches_nobody() {
    let workspace = Workspace::new("failures");
    let (mut app, published) = app();
    app.execute(&save_to(&workspace.file("a.aoto")))
        .expect("save");
    app.execute(&dispatch(Command::SceneLaunch { scene: 3.into() }))
        .expect("launch");
    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("tempo");
    let _ = published.try_iter().count();
    let (before, files) = (app.document().clone(), workspace.files());
    assert!(before.dirty() && before.path().is_some());

    // root で動かしていると、書き込めないフォルダにも書ける。
    let read_only_holds = std::fs::write(workspace.file("read-only/probe"), "").is_err();
    let _ = std::fs::remove_file(workspace.file("read-only/probe"));
    let mut refused = vec![
        (
            "no such track",
            dispatch(Command::TrackRemove { track: 99.into() }),
        ),
        (
            "no such scene",
            dispatch(Command::SceneLaunch { scene: 99.into() }),
        ),
        (
            "stale revision",
            Request::Dispatch {
                command: Command::TempoSet { bpm: 120.0 },
                expected: Expected::revision(0.into()),
                gesture: None,
            },
        ),
        ("nothing to redo", dispatch(Command::Redo)),
        ("open: no such file", open(&workspace.file("b.aoto"))),
        ("open: no such folder", open(&workspace.missing())),
        ("open: not a project", open(&workspace.garbage())),
        ("open: a folder", open(&workspace.folder())),
        ("save: no such folder", save_to(&workspace.missing())),
        ("save: a folder", save_to(&workspace.folder())),
    ];
    if read_only_holds {
        refused.push(("save: read-only folder", save_to(&workspace.read_only())));
    }
    for (what, request) in refused {
        let now = workspace.files();
        let error = app.execute(&request).expect_err(what);
        assert_eq!(app.document(), &before, "{what}: {error}");
        let locked = locked_by(&request, &before);
        assert_eq!(
            workspace.files_but_a_new_lock(&now, locked.as_deref()),
            now,
            "{what}: {error}"
        );
        assert_eq!(published.try_iter().count(), 0, "{what}: {error}");
    }
    // 断られる保存先には、排他のためのファイルも残らない (比べるのは、排他の前)。
    assert_eq!(workspace.files(), files);

    // 開いているファイルに書けなくなったときの保存も、未保存の印を消さない。
    if read_only_holds {
        app.execute(&open(&workspace.read_only())).expect("open");
        app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
            .expect("tempo");
        let (before, files) = (app.document().clone(), workspace.files());
        assert!(app.execute(&SAVE).is_err());
        assert_eq!((app.document(), workspace.files()), (&before, files));
    }
}

// 独立レビュー (#79): 120 BPM で保存し、145 にしてから、フォルダへの別名保存に失敗すると、
// 書きかけを置く名前が保存済みの曲へのハードリンクだったとき、曲が 145 に書き換わっていた。
#[test]
fn a_failed_save_as_never_writes_through_a_file_that_has_the_temporary_name() {
    let workspace = Workspace::new("hard-link");
    let (song, folder) = (workspace.file("song.aoto"), workspace.folder());
    let (mut app, _published) = app();
    app.execute(&dispatch(Command::TempoSet { bpm: 120.0 }))
        .expect("tempo");
    app.execute(&save_to(&song)).expect("save");
    app.execute(&dispatch(Command::TempoSet { bpm: 145.0 }))
        .expect("tempo");
    std::fs::hard_link(&song, temporary_of(&folder)).expect("hard link");
    let (before, files) = (app.document().clone(), workspace.files());

    let error = app.execute(&save_to(&folder)).expect_err("a folder");
    assert!(matches!(error, Error::File(_)), "{error}");
    assert_eq!(
        aoto_file::load(&song)
            .expect("load")
            .project()
            .tempo_at_start(),
        120.0
    );
    assert_eq!(app.document(), &before);
    assert_eq!(workspace.files_but_a_new_lock(&files, Some(&folder)), files);
}

#[test]
fn a_file_that_has_the_temporary_name_keeps_its_bytes() {
    let workspace = Workspace::new("temporary-name");
    let (path, folder) = (workspace.file("a.aoto"), workspace.folder());
    let taken = [temporary_of(&path), temporary_of(&folder)];
    for temporary in &taken {
        std::fs::write(temporary, SOMEONE_ELSES).expect("occupy");
    }
    let kept = || {
        taken
            .iter()
            .all(|temporary| std::fs::read(temporary).expect("read") == SOMEONE_ELSES.as_bytes())
    };
    let (mut app, _published) = app();
    let tempo = dispatch(Command::TempoSet { bpm: 99.0 });

    // 成功する保存 (別名、上書き)、失敗する保存、ファイルに対する編集。
    app.execute(&save_to(&path)).expect("save as");
    app.execute(&tempo).expect("tempo");
    app.execute(&SAVE).expect("save");
    assert!(kept());
    assert!(app.execute(&save_to(&folder)).is_err());
    assert!(kept());
    execute_on_file(&path, &tempo).expect("edit");
    assert!(kept());

    // 残るのは、保存したファイル、排他のためのファイル、もとからあったファイルだけ (書きかけは残らない)。
    let names: Vec<PathBuf> = workspace.files().into_keys().collect();
    let mut expected = vec![
        path.clone(),
        lock_of(&path),
        temporary_of(&path),
        temporary_of(&folder),
        workspace.garbage(),
        workspace.read_only(),
        lock_of(&workspace.read_only()),
    ];
    expected.sort();
    assert_eq!(names, expected);
    assert_eq!(
        aoto_file::load(&path)
            .expect("load")
            .project()
            .tempo_at_start(),
        99.0
    );
}

#[test]
fn on_a_file_an_edit_that_cannot_be_saved_changes_nothing() {
    let workspace = Workspace::new("on-file-save-fails");
    let path = workspace.read_only();
    // 書きかけを置く名前に別のファイルがあっても同じ。
    workspace.occupy(Workspace::PATHS - 1);
    assert_eq!(workspace.paths().last(), Some(&path));
    let files = workspace.files();
    // root で動かしていると、書き込めないフォルダにも書ける。
    let read_only_holds = std::fs::write(workspace.file("read-only/probe"), "").is_err();
    let _ = std::fs::remove_file(workspace.file("read-only/probe"));
    let tempo = dispatch(Command::TempoSet { bpm: 99.0 });
    // 読めて、コマンドも通る。失敗するのは保存だけ。
    execute_on_file(&path, &Request::Show).expect("show");
    let result = execute_on_file(&path, &tempo);
    if read_only_holds {
        assert!(
            matches!(result, Err(Error::File(aoto_file::FileError::Io { .. }))),
            "{result:?}"
        );
        // lock ファイルは前からあるので、ディスクは 1 バイトも変わらない。
        assert_eq!(workspace.files(), files);
    }
}

// 音を鳴らす側に渡るのは、鳴らすものが変わりうる依頼が通ったときに、ちょうど 1 度。
#[test]
fn the_sound_hears_every_successful_change_exactly_once_and_nothing_else() {
    let workspace = Workspace::new("publish");
    let (mut app, published) = app();
    let heard = |app: &App| -> Vec<Document> {
        let heard: Vec<Document> = published.try_iter().collect();
        // 渡るのは、いつも変わったあとの文書。
        assert!(heard.iter().all(|document| document == app.document()));
        heard
    };
    let tempo = dispatch(Command::TempoSet { bpm: 99.0 });
    let changes = [
        ("edit", tempo.clone()),
        ("undo", dispatch(Command::Undo)),
        ("redo", dispatch(Command::Redo)),
        (
            "runtime",
            dispatch(Command::SceneLaunch { scene: 3.into() }),
        ),
        ("new", NEW),
        ("open", open(&workspace.read_only())),
    ];
    for (what, request) in changes {
        app.execute(&request).expect(what);
        assert_eq!(heard(&app).len(), 1, "{what}");
    }

    app.execute(&tempo).expect("tempo");
    assert_eq!(heard(&app).len(), 1);
    let silent = [
        ("show", Request::Show),
        ("save as", save_to(&workspace.file("a.aoto"))),
        ("save", SAVE),
    ];
    for (what, request) in silent {
        app.execute(&request).expect(what);
        assert_eq!(heard(&app).len(), 0, "{what}");
    }
    let refused = [
        ("edit", dispatch(Command::TrackRemove { track: 99.into() })),
        ("redo", dispatch(Command::Redo)),
        (
            "runtime",
            dispatch(Command::SceneLaunch { scene: 99.into() }),
        ),
        ("open", open(&workspace.missing())),
        ("save as", save_to(&workspace.folder())),
    ];
    for (what, request) in refused {
        assert!(app.execute(&request).is_err(), "{what}");
        assert_eq!(heard(&app).len(), 0, "{what}");
    }
}

/// 何回渡ったかだけを数えるアプリ (渡った文書の写しを持たない。履歴が大きくなるテストのため)。
fn counting_app(session: Session) -> (App, std::sync::Arc<AtomicUsize>) {
    let count = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = std::sync::Arc::clone(&count);
    let app = App::new(session, move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(count.swap(0, Ordering::Relaxed), 1, "最初の状態が渡る");
    (app, count)
}

fn batch(commands: Vec<Command>, gesture: Option<&str>) -> Request {
    Request::Batch {
        commands,
        expected: Expected::NOTHING,
        gesture: gesture.map(str::to_owned),
    }
}

// レビュー (#82): 未保存の印を、履歴の段の数で作った手本とだけ突き合わせていた。ディスクにあるバイトと比べる。
// 保存 → Undo / Redo → 枝分かれ → 保存 → 上限で古い段が捨てられる → 端まで Undo → 端まで Redo → 枝分かれ → 保存。
// どの時点でも「変更なし」は、いまのプロジェクトが、ディスクのファイルのプロジェクトと 1 バイトも違わないことと同じ。
#[test]
fn the_unsaved_mark_agrees_with_the_bytes_on_disk_through_eviction_undo_redo_and_branches() {
    let workspace = Workspace::new("dirty-bytes");
    let path = workspace.file("a.aoto");
    let (mut app, _) = counting_app(Session::default());
    // プロジェクトだけの JSON。履歴 (上限まで育つ) は書かない。
    let bytes = |session: &Session| serde_json::to_string(session.project()).expect("json");
    let on_disk = || bytes(&aoto_file::load(&path).expect("load"));
    let check = |app: &App, what: &str| {
        let same = bytes(app.document().session()) == on_disk();
        assert_eq!(!app.document().dirty(), same, "{what}");
        same
    };
    let run = |app: &mut App, request: Request| app.execute(&request).expect("request");
    let gain = |db: f32| dispatch(Command::tune(1, ParamId::GainDb, db));
    let (track, scene) = (1.into(), 1.into());
    let prepare = vec![
        Command::SceneAdd {
            name: "S".to_owned(),
        },
        Command::TrackAdd {
            name: "T".to_owned(),
        },
        Command::ClipSet {
            track,
            scene: 1.into(),
            name: "C".to_owned(),
        },
    ];
    run(&mut app, batch(prepare, None));
    run(&mut app, gain(-0.5));
    run(&mut app, save_to(&path));
    assert!(check(&app, "保存した直後"));

    // 保存した位置から進み、戻り、また進む。
    run(&mut app, gain(-1.0));
    assert!(!check(&app, "編集"));
    run(&mut app, gain(-2.0));
    run(&mut app, dispatch(Command::Undo));
    assert!(!check(&app, "保存より 1 つ先"));
    run(&mut app, dispatch(Command::Undo));
    assert!(check(&app, "保存した位置に戻った"));
    run(&mut app, dispatch(Command::Undo));
    assert!(!check(&app, "保存より前"));
    run(&mut app, dispatch(Command::Redo));
    assert!(check(&app, "保存した位置に進んだ"));
    // 保存より前から枝分かれすると、保存した位置にはもう戻れない。
    run(&mut app, dispatch(Command::Undo));
    run(&mut app, dispatch(Command::TempoSet { bpm: 90.0 }));
    assert!(!check(&app, "枝分かれ"));
    while app.execute(&dispatch(Command::Undo)).is_ok() {
        assert!(!check(&app, "枝分かれのあとの Undo"));
    }
    while app.execute(&dispatch(Command::Redo)).is_ok() {
        assert!(!check(&app, "枝分かれのあとの Redo"));
    }
    run(&mut app, SAVE);
    assert!(check(&app, "枝の先で保存"));
    // ここから先の状態は、どれも Gain が違うので、保存したものと同じバイトにはならない。
    run(&mut app, gain(-3.0));

    // 上限 (16 MiB) を超えるまで、大きな編集を重ねる: 4096 ノートを足して、すべて消す。保存した位置は、捨てられる側。
    let fill: Vec<Command> = (0..aoto_core::MAX_NOTES_PER_CLIP)
        .map(|_| Command::NoteAdd {
            track,
            scene,
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        })
        .collect();
    let mut evicted = false;
    for cycle in 0.. {
        assert!(cycle < 400, "履歴が上限に達しません");
        let depth = app.document().session().undo_depth();
        run(&mut app, batch(fill.clone(), None));
        run(&mut app, dispatch(Command::NotesClear { track, scene }));
        assert!(!check(&app, "大きな編集"));
        let now = app.document().session();
        assert!(now.history_bytes() <= aoto_core::HISTORY_BYTE_BUDGET);
        if evicted {
            break;
        }
        evicted = now.undo_depth() < depth + 2;
    }
    // 端まで戻る。保存した位置は捨てられているので、どこも「変更あり」。
    let depth = app.document().session().undo_depth();
    for _ in 0..depth {
        run(&mut app, dispatch(Command::Undo));
        assert!(!check(&app, "上限のあとの Undo"));
    }
    assert!(app.execute(&dispatch(Command::Undo)).is_err(), "端");
    // 端まで進み、少し戻って枝分かれし、保存する。そこからは、またバイトと一致する。
    for _ in 0..depth {
        run(&mut app, dispatch(Command::Redo));
        assert!(!check(&app, "上限のあとの Redo"));
    }
    run(&mut app, dispatch(Command::Undo));
    run(&mut app, dispatch(Command::Undo));
    run(&mut app, gain(-9.0));
    assert_eq!(app.document().session().redo_depth(), 0);
    assert!(!check(&app, "上限のあとの枝分かれ"));
    run(&mut app, SAVE);
    assert!(check(&app, "上限のあとの保存"));
    run(&mut app, dispatch(Command::Undo));
    assert!(!check(&app, "保存より前"));
    run(&mut app, dispatch(Command::Redo));
    assert!(check(&app, "保存した位置"));
}

// レビュー (#82): 通らなかったバッチの前後で、続いているジェスチャーと、音を鳴らす側に渡った回数が変わらないこと。
#[test]
fn a_failing_batch_leaves_the_open_gesture_and_the_sound_alone() {
    let (mut app, published) = counting_app(Session::demo());
    let tempo = |bpm: f64| Command::TempoSet { bpm };
    let with_key = |command: Command, key: &str| Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: Some(key.to_owned()),
    };
    app.execute(&with_key(tempo(100.0), "k")).expect("tempo");
    assert_eq!(published.swap(0, Ordering::Relaxed), 1);
    let before = app.document().clone();
    let saved = saved_form(before.session());
    assert!(saved.contains(r#""gesture":"k""#), "{saved}");
    let failing = |key: Option<&str>| {
        batch(
            vec![tempo(101.0), Command::TrackRemove { track: 99.into() }],
            key,
        )
    };
    for key in [Some("k"), Some("another"), None] {
        let error = app.execute(&failing(key)).expect_err("the batch fails");
        assert!(
            error.to_string().contains("command 2 of the batch"),
            "{error}"
        );
        assert_eq!(app.document(), &before, "{key:?}");
        assert_eq!(saved_form(app.document().session()), saved, "{key:?}");
        assert_eq!(published.load(Ordering::Relaxed), 0, "{key:?}");
    }
    // ジェスチャー "k" は続いている: 次の同じ合言葉の編集は、同じ段にまとまる。
    app.execute(&with_key(tempo(102.0), "k")).expect("tempo");
    assert_eq!(
        app.document().session().undo_depth(),
        before.session().undo_depth()
    );
    assert_eq!(published.load(Ordering::Relaxed), 1);
    app.execute(&dispatch(Command::Undo)).expect("undo");
    assert_eq!(app.document().session().project(), &Project::demo());
}

// レビュー (#86): 保存はジェスチャーを切らなかったので、保存の直後に同じ合言葉で続けた編集が、保存の前の段にまとまり、
// 保存した状態が Undo で通れなくなっていた (121、保存、122: Undo 1 回で動かす前に戻り、121 には止まらない)。
// 保存が通ったら、アプリがジェスチャーを切る (画面の保存でも、CLI の `aoto --live save` でも同じ)。
#[test]
fn a_successful_save_ends_the_gesture_so_the_saved_state_stays_reachable_by_undo() {
    let scratch = Workspace::new("save-ends-gesture");
    let path = scratch.file("song.aoto");
    let (mut app, _published) = app();
    let tempo = |bpm: f64| Request::Dispatch {
        command: Command::TempoSet { bpm },
        expected: Expected::NOTHING,
        gesture: Some("tempo:0".to_owned()),
    };
    let bpm = |app: &App| app.document().session().project().tempo_at_start();
    app.execute(&tempo(121.0)).expect("121");

    // 始まる前に断られた保存は、何も変えない: ジェスチャーは続いている (次の同じ合言葉の編集は、同じ段にまとまる)。
    let before = app.document().clone();
    let nowhere = Request::Save {
        path: None,
        overwrite: None,
        expected: Expected::NOTHING,
    };
    app.execute(&nowhere).expect_err("no file yet");
    assert_eq!(app.document(), &before);
    app.execute(&tempo(121.25)).expect("121.25");
    let depth = before.session().undo_depth();
    assert_eq!(app.document().session().undo_depth(), depth);
    // 書き始めてから断られた保存は、ジェスチャーだけを終わらせる (#523): 次の編集は、新しい段になる。
    let before = app.document().clone();
    app.execute(&save_to(&scratch.folder()))
        .expect_err("a folder is not a file");
    assert_eq!(
        saved_form(app.document().session()),
        settled_form(before.session())
    );
    app.execute(&tempo(121.5)).expect("121.5");
    assert_eq!(app.document().session().undo_depth(), depth + 1);

    app.execute(&save_to(&path)).expect("save");
    assert!(!app.view().dirty);
    // ファイルにも、続いているジェスチャーは残らない (開き直しても、保存した状態の上にまとまらない)。
    let on_disk = std::fs::read_to_string(&path).expect("read");
    assert!(
        !on_disk.contains(r#""gesture""#),
        "保存したファイルに、続いているジェスチャーが残っています"
    );
    assert_eq!(on_disk, saved_form(app.document().session()));
    let saved_depth = app.document().session().undo_depth();

    // 保存のあと、同じ合言葉で続ける。新しい段になる。
    app.execute(&tempo(122.0)).expect("122");
    assert_eq!(app.document().session().undo_depth(), saved_depth + 1);
    assert!(app.view().dirty);
    // Undo 1 回で、保存した状態 (121.5) に戻る。
    app.execute(&dispatch(Command::Undo)).expect("undo");
    assert!((bpm(&app) - 121.5).abs() < f64::EPSILON, "{}", bpm(&app));
    assert!(!app.view().dirty);
    app.execute(&dispatch(Command::Undo)).expect("undo");
    app.execute(&dispatch(Command::Undo)).expect("undo");
    assert_eq!(app.document().session().project(), &Project::demo());
}

// レビュー (#82): バッチの途中で、鳴っているクリップが消える。そのあとのコマンドが通らなければ、再生の状態も元のまま
// (止まらない)。再生の状態を合わせ直すのは、確定したときの 1 度だけ。
#[test]
fn a_batch_that_removes_the_playing_clip_and_then_fails_leaves_the_runtime_alone() {
    let (mut app, published) = counting_app(Session::demo());
    app.execute(&dispatch(Command::SceneLaunch { scene: 3.into() }))
        .expect("launch");
    assert_eq!(published.swap(0, Ordering::Relaxed), 1);
    let before = app.document().clone();
    let playing: Runtime = before.session().runtime().clone();
    let first = before.session().project().tracks[0].id;
    assert!(playing.clip_of(first).is_some(), "トラック 1 が鳴っている");
    let removals = [
        Command::ClipClear {
            track: 1.into(),
            scene: 3.into(),
        },
        Command::TrackRemove { track: 2.into() },
    ];
    let mut failing = removals.to_vec();
    failing.push(Command::TrackRemove { track: 99.into() });
    let error = app
        .execute(&batch(failing, None))
        .expect_err("the batch fails");
    assert!(
        error.to_string().contains("command 3 of the batch"),
        "{error}"
    );
    assert_eq!(app.document().session().runtime(), &playing);
    assert_eq!(app.document(), &before);
    assert_eq!(published.load(Ordering::Relaxed), 0);
    // 同じ編集が通れば、消えたクリップとトラックだけが止まり、音を鳴らす側には 1 度だけ渡る。
    app.execute(&batch(removals.to_vec(), None)).expect("batch");
    let now = app.document().session().runtime();
    assert_eq!(now.playing().len(), playing.playing().len() - 2);
    assert_eq!(now.clip_of(first), None);
    assert_eq!(
        now.revision(),
        playing.revision(),
        "再生の revision は進まない"
    );
    assert_eq!(published.load(Ordering::Relaxed), 1);
}

#[test]
fn a_new_document_forgets_the_file() {
    let workspace = Workspace::new("reset");
    let (mut app, _published) = app();
    app.execute(&save_to(&workspace.file("a.aoto")))
        .expect("save");
    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("tempo");
    let view = app.execute(&NEW).expect("new");
    assert_eq!(
        (&*view.project, &view.path, view.dirty),
        (&Project::default(), &None, false)
    );
    let document = app.document();
    assert_eq!(
        (document.session(), document.path(), document.dirty()),
        (&Session::default(), None, false)
    );
}

#[test]
fn on_a_file_an_edit_is_read_executed_and_saved_and_everything_else_leaves_the_file_alone() {
    let workspace = Workspace::new("on-file");
    let path = workspace.file("a.aoto");
    let add = dispatch(Command::TrackAdd {
        name: "Bass".to_owned(),
    });

    // 読むだけなら、ファイルを作らない。
    let shown = execute_on_file(&path, &Request::Show).expect("show");
    assert_eq!(shown, Session::default().view());
    assert!(!path.exists());
    // 再生と文書の操作は、実行せずに断る。
    let launch = dispatch(Command::SceneLaunch { scene: 1.into() });
    assert!(matches!(
        execute_on_file(&path, &launch),
        Err(Error::PlaybackNeedsApp)
    ));
    for request in [NEW, open(&path), save_to(&path)] {
        assert!(matches!(
            execute_on_file(&path, &request),
            Err(Error::DocumentNeedsApp)
        ));
    }
    assert!(!path.exists());

    // 編集は、アプリで実行したのと同じ結果になり、保存される。
    let view = execute_on_file(&path, &add).expect("add");
    let mut expected = Session::default();
    expected
        .dispatch(&Command::TrackAdd {
            name: "Bass".to_owned(),
        })
        .expect("add");
    assert_eq!(view, expected.view());
    assert_eq!(aoto_file::load(&path).expect("load"), expected);
    assert_eq!(execute_on_file(&path, &Request::Show).expect("show"), view);

    // 通らない依頼は、ファイルを変えない。
    let saved = workspace.files();
    for request in [
        dispatch(Command::TrackRemove { track: 9.into() }),
        Request::Dispatch {
            command: Command::Undo,
            expected: Expected::revision(0.into()),
            gesture: None,
        },
        launch,
        NEW,
    ] {
        assert!(execute_on_file(&path, &request).is_err(), "{request:?}");
        assert_eq!(workspace.files(), saved, "{request:?}");
    }
    assert!(execute_on_file(&workspace.garbage(), &add).is_err());
    assert!(execute_on_file(&workspace.garbage(), &Request::Show).is_err());
    // 読めなかった編集が残すのは、排他のためのファイルだけ。
    assert_eq!(
        workspace.files_but_a_new_lock(&saved, Some(&workspace.garbage())),
        saved
    );
}

/// 検証の答えは、そのとき中身まで見た報告。アプリの状態ではないので、次の表示には残らない:
/// 次の表示は、あるかと長さだけを見て、そう言う。
#[test]
fn the_answer_to_a_verification_carries_what_it_read_and_no_view_ever_does() {
    let mut app = App::new(Session::demo(), |_| {});
    let source = AssetSource {
        name: "gone.wav".to_owned(),
        content: Identity::of(b"a file that is not on the disk"),
        channels: 1,
        sample_rate: 48_000,
        frames: 1,
    };
    let add = Request::Batch {
        commands: vec![Command::AssetAdd {
            source: Box::new(source),
        }],
        expected: Expected::NOTHING,
        gesture: None,
    };
    let added = app.execute(&add).expect("add");
    let checked = |view: &aoto_ipc::View| {
        let assets = view.assets.iter();
        assets
            .map(|asset| (asset.state, asset.checked))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        checked(&added),
        [(AssetStatus::Missing, AssetDepth::Length)]
    );
    let verified = app.execute(&Request::AssetVerify).expect("verify");
    let read = verified.asset_report.as_ref();
    let read = read.and_then(|report| report.verified.as_ref());
    let read = read.expect("what it read").iter();
    let read: Vec<_> = read.map(|asset| (asset.state, asset.checked)).collect();
    assert_eq!(read, [(AssetStatus::Missing, AssetDepth::Content)]);
    // 違うのは、確かめた結果が付いていることだけ。検証は、アプリの状態を何も変えていない。
    assert_eq!(app.view(), added);
    let asset_report = None;
    assert_eq!(
        aoto_ipc::View {
            asset_report,
            ..verified
        },
        added
    );
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn a_failed_request_changes_nothing_and_a_successful_one_only_what_its_class_may(
        // 場所は仮の名前で作り、作業フォルダを作ってから本物の場所に読み替える。
        requests in prop::collection::vec(prop_oneof![
            15 => any_request(Workspace::placeholders()).prop_map(|request| vec![request]),
            1 => bounced_and_saved(Workspace::placeholders()),
            1 => bounced_and_cut(Workspace::placeholders()),
            1 => sliced_and_saved(Workspace::placeholders()),
        ], 0..40).prop_map(|steps| steps.concat()),
        // 書きかけを置く名前に、もとから別のファイルがある場所。
        occupied in prop::collection::vec(any::<bool>(), Workspace::PATHS),
        // その依頼の前に、ほかの aoto (ファイルモードの CLI) が、アプリの開いているファイルを書き換えるか。
        intrusions in prop::collection::vec(any::<bool>(), 120),
    ) {
        let workspace = Workspace::occupied("property", &occupied);
        // 前の起動が残した記録: まだ保存していなかった文書のもの、a.aoto (デモを保存してあった) から続くもの、壊れたもの。
        let [untitled, continuing, damaged] = JOURNALS;
        let on_file = Workspace::continuing(&workspace.paths()[0]);
        let recovered = workspace.seed(untitled, &Workspace::untitled());
        prop_assert_eq!(&workspace.seed(continuing, &on_file), &recovered);
        std::fs::write(workspace.journal_of(damaged), "not a journal").expect("damaged");
        // 名前の順に並ぶ (アプリが並べる順)。読めない記録は、出どころが `None`。
        let mut pending: Pending = vec![
            (untitled, Some(Workspace::untitled())),
            (continuing, Some(on_file)),
            (damaged, None),
        ];
        let WithAudio { mut app, published, reopened, settings } =
            app_with_audio_on(Ok(&workspace.recovery()));
        prop_assert_eq!(app.protection(), Protection::Protected);
        // アプリが、開いているファイルにあると信じている中身。
        let mut believed: Option<Identity> = None;
        // いまの文書に、保存していない編集の記録があるか。
        let mut journalled = false;
        // 未保存の印の手本。履歴を「いまの位置までの段の数」だけで数え、最後に保存・読み込みしたときの数と、
        // そのときのプロジェクトを覚えておく (その位置がもう履歴にないなら `None`)。
        let mut saved = Saved::now(app.document());
        let mut audio_now = AudioSettings::default();
        // バウンスで作った音。
        let mut made = BTreeSet::new();
        let requests = requests.iter().map(|request| workspace.resolve(request));
        for (request, intrusion) in requests.zip(intrusions) {
            if let Some(open) = app.document().path().filter(|_| intrusion) {
                // 通らなくてもよい (書けない場所など)。通れば、ディスクの中身は、アプリが信じているものと違う。
                let _ = execute_on_file(open, &dispatch(Command::TempoSet { bpm: 61.5 }));
            }
            // 「いまの文書」を前提にした依頼は、このアプリの、いまの文書の名前で。
            let request = aim(&request, app.document().id());
            let (before, files) = (app.document().clone(), workspace.files());
            let journals = workspace.journals();
            let shown = app.view();
            let locked = locked_by(&request, &before);
            let stale = {
                let expected = expected_of(&request);
                expected.document.is_some_and(|expected| expected != before.id())
                    || expected.revision.is_some_and(|expected| expected != before.session().revision())
            };
            // 保存が競合になるはずか: 保存先にいまあるものが、信じている中身 (確かめたうえで置き換えると言った版。
            // 言っていなければ、開いているファイルなら読んだ・前に保存したときの中身、別の場所なら「何もない」) とも、
            // これから書く中身とも違う。
            let conflict = match &request {
                Request::Save { path, overwrite, .. } if !stale => {
                    path.as_deref().or(before.path()).is_some_and(|target| {
                        let found = aoto_file::identity_at(target).ok().flatten();
                        let acknowledged = overwrite.as_ref().map(|identity| {
                            Identity::from_parts(identity.bytes, &identity.sha256).expect("an identity")
                        });
                        let held = acknowledged.or(believed.filter(|_| before.path() == Some(target)));
                        let writing = Identity::of(saved_form(before.session()).as_bytes());
                        // 保存先のフォルダがない、保存先がフォルダ: 競合より先に、そのことで断られる。
                        let reachable = target.parent().is_some_and(Path::is_dir) && !target.is_dir();
                        reachable && found != Some(writing) && found != held
                    })
                }
                _ => false,
            };
            // 取り戻そうとしている記録が、いまのファイルの中身から続くものか (記録がなければ `None`)。
            let continues = |journal: &DocumentId| {
                let origin = pending.iter().find(|(name, _)| name == journal)?.1.as_ref()?;
                Some(origin.path.as_deref().is_none_or(|path| {
                    aoto_file::identity_at(path).ok().flatten() == origin.base
                }))
            };
            let mismatch = match &request {
                Request::Recover { journal, force, .. } if !stale && !force => {
                    continues(journal) == Some(false)
                }
                _ => false,
            };
            let matches = match &request {
                Request::Recover { journal, .. } => continues(journal),
                _ => None,
            };
            let audio_before = audio_now.clone();
            let result = app.execute(&request);
            let document = app.document().clone();
            let now: Vec<Document> = published.try_iter().collect();
            let reopened: Vec<Document> = reopened.try_iter().collect();
            audio_now = settings.try_iter().last().unwrap_or(audio_now);
            // 前提がいまと違う依頼は、必ず断られる。文書が先、revision があと。
            let expected = expected_of(&request);
            if expected.document.is_some_and(|expected| expected != before.id()) {
                prop_assert!(
                    matches!(result, Err(Error::StaleDocument { expected: e, actual })
                        if Some(e) == expected.document && actual == before.id()),
                    "{:?}", request
                );
            } else if expected.revision.is_some_and(|expected| expected != before.session().revision()) {
                prop_assert!(
                    matches!(result, Err(Error::Command(CommandError::StaleRevision { .. }))),
                    "{:?}", request
                );
            }
            if let Err(error) = &result {
                let response = aoto_app::response(&result);
                let stale = matches!(response, Response::Error(Failure::Stale { .. }));
                prop_assert_eq!(error.is_stale(), stale);
                // 競合は、起こるはずのときに、ちょうどそのときだけ、競合として断られる。
                let refused = matches!(response, Response::Error(Failure::Conflict { .. }));
                prop_assert_eq!(error.is_conflict(), refused);
                prop_assert_eq!(refused, conflict || mismatch, "{:?}: {}", request, error);
                prop_assert_eq!(
                    matches!(error, Error::File(FileError::Conflict { .. })), conflict, "{:?}", request
                );
                prop_assert_eq!(
                    matches!(error, Error::JournalMismatch { .. }), mismatch, "{:?}", request
                );
                // 画面への断りは、CLI への応答と同じ種類・同じ文。
                let refusal = aoto_app::refusal(error);
                let kind = match error {
                    Error::Audio(_) => FailureKind::Audio,
                    // 捨てると書かずに終えようとして断られるのは、保存していない変更があるときだけ。
                    Error::UnsavedChanges => {
                        prop_assert!(
                            matches!(request, Request::Quit { discard: false, .. }) && before.dirty(),
                            "{:?}", request
                        );
                        FailureKind::Unsaved
                    }
                    Error::NoSuchJob => FailureKind::NoSuchJob,
                    // 見つけた音が、調べたときのままでない。
                    Error::File(aoto_file::FileError::Asset(asset)) => match asset {
                        aoto_file::AssetError::SoundGone { .. } => FailureKind::SoundGone,
                        aoto_file::AssetError::SoundChanged { .. } => FailureKind::SoundChanged,
                        aoto_file::AssetError::SoundNotDownloaded { .. } => FailureKind::SoundNotDownloaded,
                        _ => FailureKind::Rejected,
                    },
                    Error::NotArmed { .. } => FailureKind::NotArmed,
                    Error::NotRecording | Error::OtherRecording { .. } | Error::OtherPerformance { .. } => FailureKind::NotRecording,
                    Error::UnknownTake { .. }
                    | Error::Take(aoto_file::takes::TakeError::NoSuchTake { .. }) => {
                        FailureKind::NoSuchTake
                    }
                    _ if stale => FailureKind::Stale,
                    _ if refused => FailureKind::Conflict,
                    _ => FailureKind::Rejected,
                };
                // 保存の競合には、そのときディスクにあった版の指紋が付く (確かめたうえで置き換えるときに、依頼に書くもの)。
                let found = match (&request, conflict) {
                    (Request::Save { path, .. }, true) => path
                        .as_deref()
                        .or(before.path())
                        .and_then(|target| aoto_file::identity_at(target).ok().flatten())
                        .map(|found| FileIdentity { bytes: found.bytes(), sha256: found.sha256() }),
                    _ => None,
                };
                // コマンドが通らなかった理由は、データでも届く。プリセットや書き出しの断りに包まれていても。
                let why = match &error {
                    Error::Command(why)
                    | Error::Render(RenderError::Position(why))
                    | Error::PresetMisfit { why: Misfit::Refused(why), .. }
                        if kind == FailureKind::Rejected => Some(Box::new(why.clone())),
                    _ => None,
                };
                // アプリ自身の理由は、自分の種類を持たない断りと、理由を運ぶ種類にだけ付く。コマンドの理由とは、重ならない。
                let app = refusal.app.clone();
                prop_assert!(
                    app.is_none() || why.is_none() && matches!(kind, FailureKind::Rejected | FailureKind::Audio),
                    "{:?}: {:?}", error, app
                );
                prop_assert_eq!(refusal, Refusal { kind, message: error.to_string(), found, why, app });
                // 音声の依頼を断った理由は、CLI への応答に種類つきで入る。
                if let Error::Audio(refusal) = error {
                    prop_assert_eq!(
                        aoto_app::response(&result),
                        Response::Error(Failure::Audio {
                            reason: refusal.reason,
                            message: refusal.message.clone(),
                        })
                    );
                }
            } else {
                prop_assert!(!conflict && !mismatch, "競合なのに通りました: {:?}", request);
            }
            // 前の起動が残した記録は、取り戻すか捨てるまで、どの表示にも並ぶ。
            let shown_now = app.view().recovery;
            let listed = |pending: &Pending, open: Option<&Path>| {
                pending
                    .iter()
                    .map(|(journal, origin)| Recoverable {
                        journal: *journal,
                        path: origin.as_ref().and_then(|origin| {
                            Some(origin.path.as_deref()?.to_string_lossy().into_owned())
                        }),
                        current: origin.as_ref().is_some_and(|origin| origin.path.as_deref() == open),
                        bytes: std::fs::metadata(workspace.journal_of(*journal)).expect("the journal").len(),
                        modified_ms: shown_now
                            .iter()
                            .find(|listed| listed.journal == *journal)
                            .and_then(|listed| listed.modified_ms),
                        // 先頭の 2 行のうしろの行と、記録を始めた編集 1 つ。
                        edits: origin.as_ref().map(|_| {
                            let content = std::fs::read(workspace.journal_of(*journal)).expect("the journal");
                            EditCount::AtLeast {
                                count: content.split(|byte| *byte == b'\n').count() as u64 - 2,
                            }
                        }),
                        problem: shown_now.iter().find_map(|listed| {
                            listed.problem.clone().filter(|_| origin.is_none())
                        }),
                    })
                    .collect::<Vec<_>>()
            };
            let Ok(view) = result else {
                // 表示は、通し番号まで同じ。
                prop_assert_eq!(&app.view(), &shown, "{:?}", request);
                // 始まってから断られた保存は、続いているジェスチャーだけを終わらせ、始まったことだけを記録に書く。
                let saving = matches!(request, Request::Save { .. });
                if saving && document != before {
                    let of = |own: &Document| (own.id(), own.path().map(Path::to_owned), own.dirty());
                    prop_assert_eq!(of(&document), of(&before), "{:?}", request);
                    let settled = settled_form(before.session());
                    prop_assert_eq!(saved_form(document.session()), settled, "{:?}", request);
                } else {
                    prop_assert_eq!(&document, &before, "{:?}", request);
                }
                prop_assert_eq!(
                    workspace.files_but_a_new_lock(&files, locked.as_deref()), files, "{:?}", request
                );
                // 復旧用の記録も、1 バイトも変わらない。
                let mut kept = workspace.journals();
                if saving {
                    for (name, now) in &mut kept {
 without_a_new_saving(now, journals.get(name));
}
                }
                prop_assert_eq!(kept, journals, "{:?}", request);
                prop_assert_eq!(&shown.recovery, &listed(&pending, before.path()));
                prop_assert_eq!(now, [], "{:?}", request);
                // 音声の設定も変わらず、流れも開き直さない。
                prop_assert_eq!(&audio_now, &audio_before, "{:?}", request);
                prop_assert_eq!(&reopened, &[], "{:?}", request);
                continue;
            };
            // 音声の依頼への答えは、その依頼の答えにだけ付く (表示には入らない)。
            let audio = view.audio.clone();
            let report = view.asset_report.clone();
            // 開いたクリップの中身も、頼んだ答えにだけ付く。
            let detail = view.clip_detail.clone();
            let line = view.line_detail.clone();
            let exported = view.exported.clone();
            let bounced = view.bounced.clone();
            let sliced = view.sliced.clone();
            let table_cut = view.table_cut.clone();
            let view = without_the_answer(view);
            let next = app.view();
            // 中身まで見たと言うのは、検証の答えだけ。次の表示は、もう 1 度、あるかと長さだけを見る
            // (生成器のアセットは、どれもファイルがないので、状態は同じ)。
            prop_assert!(next.assets.iter().all(|asset| asset.checked == AssetDepth::Length));
            // 中身まで読んだ結果は、報告の中だけ。
            if let Some(verified) = report.as_ref().and_then(|report| report.verified.as_ref()) {
                prop_assert!(matches!(request, Request::AssetVerify));
                prop_assert!(verified.iter().all(|asset| asset.checked == AssetDepth::Content));
            }
            prop_assert_eq!(&view, &next);
            prop_assert_eq!(&without_the_answer(next.clone()), &next);
            // 通し番号は、読むだけでない依頼が通るたびに 1 増える。読むだけなら、表示は何も変わらない。
            if matches!(request.class(), RequestClass::Read | RequestClass::Check) {
                prop_assert_eq!(&next, &shown);
            } else {
                prop_assert_eq!(view.sequence, shown.sequence + 1, "{:?}", request);
            }
            // 文書の名前は、世代と一緒に変わる (別のプロジェクトに替わったときだけ、次の名前になる)。
            prop_assert_eq!(view.document, document.id());
            if document.generation() == before.generation() {
                prop_assert_eq!(document.id(), before.id(), "{:?}", request);
            } else {
                prop_assert_eq!(document.id(), before.id().next(), "{:?}", request);
            }
            let (session, was) = (document.session(), before.session());
            prop_assert_eq!(
                (&*view.project, view.revision, &view.runtime, view.dirty),
                (session.project(), session.revision(), session.runtime(), document.dirty())
            );
            // 音を鳴らす側には、変わったあとの文書がちょうど 1 度渡る。読むだけ・保存では渡らない。
            // バッチは、コマンドがいくつ入っていても 1 度。
            let reaches_the_sound = match &request {
                Request::ClipSlice { order, .. } => !order.dry_run,
                Request::TableCut { order, .. } => !order.dry_run,
                Request::Show
                | Request::JobStatus { .. }
                | Request::JobCancel { .. }
                | Request::AssetVerify
                | Request::AssetUnused
                | Request::SampleOutline { .. }
                | Request::TableOutline { .. }
                | Request::ClipDetail { .. } | Request::ClipTempo { .. }
                | Request::LineDetail { .. }
                | Request::AssetPurge { .. }
                | Request::AssetRestore { .. }
                | Request::AssetCollect { .. }
                | Request::Save { .. }
                | Request::RecoveryDiscard { .. }
                | Request::Quit { .. }
                | Request::AudioStatus
                | Request::AudioDevices
                | Request::Meters
                | Request::AudioSet { .. }
                | Request::AudioRestart { .. } | Request::MidiExport { .. } | Request::MidiStatus | Request::MidiSet { .. } | Request::MidiSend { .. } | Request::MidiLearn { .. } | Request::PadPlay { .. }
 | Request::ClipHear { .. }
                | Request::RecordStart { .. } | Request::RecordStop { .. } | Request::SongRecordStart { .. } | Request::SongRecordStop { .. } | Request::SongRecordCancel { .. } | Request::TakeStatus { .. } | Request::MidiRead { .. } | Request::TakeList | Request::TakeDiscard { .. }
                | Request::MonitorListen { .. } | Request::SoundPlay { .. } | Request::SoundStop | Request::MeterReset | Request::SoundPlaySet { .. } | Request::PresetList | Request::PresetSave { .. } | Request::PresetRename { .. } | Request::PresetDelete { .. } | Request::LibrarySet { .. } | Request::Keys | Request::KeysSet { .. } | Request::KeysReset { .. }
                | Request::SoundFolders | Request::SoundFolderAdd { .. } | Request::SoundFolderRemove { .. } | Request::SoundScan { .. } | Request::SoundSearch { .. } | Request::SoundOutline { .. } | Request::SoundTempo { .. } | Request::Export { .. } => false,
                Request::Dispatch { .. }
                | Request::Batch { .. } | Request::Touch { .. }
                | Request::AssetsImport { .. }
                | Request::AssetImport { .. }
                | Request::MidiImport { .. }
                | Request::Bounce { .. }
                | Request::AssetLocate { .. }
                | Request::TakeRecover { .. }
                | Request::PresetLoad { .. }
                | Request::New { .. }
                | Request::Open { .. }
                | Request::Recover { .. } => true,
            };
            if reaches_the_sound {
                prop_assert_eq!(&now, std::slice::from_ref(&document), "{:?}", request);
            } else {
                prop_assert_eq!(&now, &[], "{:?}", request);
            }
            let is_audio = matches!(
                request,
                Request::AudioStatus
                    | Request::AudioDevices
                    | Request::Meters
                    | Request::AudioSet { .. }
                    | Request::AudioRestart { .. } | Request::MidiStatus | Request::MidiSet { .. } | Request::MidiSend { .. } | Request::MidiLearn { .. } | Request::PadPlay { .. } | Request::ClipHear { .. } | Request::MonitorListen { .. }
                    | Request::SoundPlay { .. } | Request::SoundStop | Request::MeterReset | Request::SoundPlaySet { .. }
            );
            prop_assert_eq!(audio.is_some(), is_audio, "{:?}", request);
            if !is_audio {
                prop_assert_eq!(&audio_now, &audio_before, "{:?}", request);
                prop_assert_eq!(&reopened, &[], "{:?}", request);
            }
            prop_assert_eq!(
                report.is_some(),
                matches!(
                    request,
                    Request::AssetVerify
                        | Request::AssetUnused
                        | Request::AssetPurge { .. }
                        | Request::AssetRestore { .. }
                )
            );
            match &request {
                // このアプリは、音を読み込まない。
                Request::SampleOutline { .. } | Request::TableOutline { .. } | Request::ClipTempo { .. } => {
                    prop_assert!(false, "読み込んでいない音の絵が返りました: {:?}", request);
                }
                Request::ClipDetail { track, scene } => {
                    let (_, clip) = session.project().clip(*track, *scene).expect("a clip");
                    prop_assert_eq!(detail.as_deref(), Some(clip));
                }
                Request::LineDetail { track, target } => {
                    let (own, found) = session.project().song_line(*track, *target).expect("a line");
                    let line = line.expect("a line");
                    prop_assert_eq!((line.track, &line.line), (own, found));
                }
                // このアプリは、仕事を進める先を持たない。
                Request::JobStatus { .. } | Request::JobCancel { .. } => {
                    prop_assert!(false, "始めていない仕事があります: {:?}", request);
                }
                // このアプリは、ライブラリを持たない (あるときのことは `tests/presets.rs`)。
                Request::PresetList
                | Request::PresetSave { .. }
                | Request::PresetLoad { .. }
                | Request::PresetRename { .. }
                | Request::PresetDelete { .. }
                | Request::LibrarySet { .. } | Request::Keys | Request::KeysSet { .. } | Request::KeysReset { .. }
                | Request::SoundFolderAdd { .. }
                | Request::SoundFolderRemove { .. }
                | Request::SoundScan { .. } => {
                    prop_assert!(false, "ライブラリのないアプリで通りました: {:?}", request);
                }
                // このアプリは、音のフォルダを持たない (あるときのことは `tests/sounds.rs`)。
                Request::SoundFolders
                | Request::SoundSearch { .. }
                | Request::SoundOutline { .. } | Request::SoundTempo { .. } => {
                    prop_assert!(false, "音のフォルダのないアプリで通りました: {:?}", request);
                }
                // 書き出しは、文書もほかのファイルも変えない。
                Request::Export { order } => {
                    prop_assert_eq!(&document, &before);
                    prop_assert!(exported.is_some());
                    take_away(order);
                    prop_assert_eq!(workspace.files(), files);
                }
                // このアプリは入力を持たないので、テイクもない (録音は `tests/recording.rs`)。
                Request::RecordStart { .. }
                | Request::RecordStop { .. }
                | Request::SongRecordStart { .. }
                | Request::SongRecordStop { .. }
                | Request::SongRecordCancel { .. }
                | Request::TakeStatus { .. }
                | Request::TakeRecover { .. }
                | Request::TakeDiscard { .. } => {
                    prop_assert!(false, "録音できないアプリで通りました: {:?}", request);
                }
                Request::Show | Request::AssetVerify | Request::AssetUnused | Request::TakeList => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(workspace.files(), files);
                }
                // 使われていない音声ファイルは、ここにはない (あるときのことは `tests/assets.rs`)。
                Request::AssetPurge { .. }
                | Request::AssetRestore { .. }
                | Request::AssetCollect { .. } => {
                    prop_assert_eq!(&document, &before);
                    let now = workspace.files_but_a_new_lock(&files, document.path());
                    prop_assert_eq!(now, files);
                }
                // 生成器の場所にあるのは、音声ファイルではないものだけ。
                Request::MidiRead { .. } | Request::MidiExport { .. } | Request::MidiImport { .. } => {
                    prop_assert!(false, "ないところを読み書きしました: {:?}", request);
                }
                Request::AssetImport { .. } | Request::AssetsImport { .. } | Request::AssetLocate { .. } => {
                    prop_assert!(false, "音声でないファイルを取り込みました: {:?}", request);
                }
                // ファイルのある音は、バウンスしたものと、それを切ったものだけ。尋ねただけなら、何も変わらない。切ったなら、編集が 1 つで、
                // 頼んだトラックの音源が替わり (トラックは増えない)、切った音が置かれる (波形の中身は `tests/assets/cuts.rs`)。
                Request::TableCut { order, .. } => {
                    let TableSource::Asset { asset } = &order.source else {
                        panic!("音声でないファイルを切りました: {request:?}");
                    };
                    let cut = was.project().asset(*asset).expect("the sound").source.content;
                    prop_assert!(made.contains(&cut), "ない音を切りました: {:?}", request);
                    let own = was.project().track(order.track).map(|own| own.id).ok();
                    let told = table_cut.map(|own| own.track);
                    let now = workspace.files();
                    let mut expected = files;
                    if order.dry_run {
                        prop_assert_eq!(&document, &before);
                        prop_assert_eq!(told, Some(None));
                    } else {
                        prop_assert_eq!(document.generation(), before.generation());
                        prop_assert_eq!(session.revision().get(), was.revision().get() + 1);
                        prop_assert_eq!(session.undo_depth(), was.undo_depth() + 1);
                        prop_assert_eq!(session.project().tracks.len(), was.project().tracks.len());
                        prop_assert!(own.is_some());
                        prop_assert_eq!(told, Some(own));
                        made.extend(session.asset_contents().difference(&was.asset_contents()));
                        if let Some(path) = document.path() {
                            expected.extend(sounds_brought(path, session, &made, (&expected, &now)));
                        }
                        saved.after_an_edit(was, session);
                        journalled = true;
                    }
                    prop_assert_eq!(now, expected);
                }
                // 編集が 1 つ。足すトラックは 1 本で、もとは残るか、消える。
                Request::Bounce { order, .. } => {
                    prop_assert_eq!(document.generation(), before.generation());
                    prop_assert_eq!(session.revision().get(), was.revision().get() + 1);
                    prop_assert_eq!(session.undo_depth(), was.undo_depth() + 1);
                    let tracks = |own: &Session| own.project().tracks.len();
                    prop_assert_eq!(tracks(session), tracks(was) + usize::from(!order.replace));
                    let own = session.project().tracks.last().map(|own| own.id);
                    prop_assert_eq!(bounced.map(|own| own.track), own);
                    let sounds = session.project().assets.iter();
                    made.extend(sounds.map(|own| own.source.content).filter(|own| !was.asset_contents().contains(own)));
                    // 音は、保存してある文書なら、その隣に置かれる。まだなら、復旧用のフォルダに。
                    let now = workspace.files();
                    let mut expected = files;
                    if let Some(path) = document.path() {
                        expected.extend(sounds_brought(path, session, &made, (&expected, &now)));
                    }
                    prop_assert_eq!(now, expected);
                    saved.after_an_edit(was, session);
                    journalled = true;
                }
                // 尋ねただけなら、何も変わらない。切ったなら、編集が 1 つで、トラックが 1 本増える。
                Request::ClipSlice { order, .. } if order.dry_run => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(sliced.map(|own| own.track), Some(None));
                    prop_assert_eq!(workspace.files(), files);
                }
                Request::ClipSlice { .. } => {
                    prop_assert_eq!(document.generation(), before.generation());
                    prop_assert_eq!(session.revision().get(), was.revision().get() + 1);
                    prop_assert_eq!(session.undo_depth(), was.undo_depth() + 1);
                    prop_assert_eq!(session.project().tracks.len(), was.project().tracks.len() + 1);
                    let own = session.project().tracks.last().map(|own| own.id);
                    prop_assert_eq!(sliced.map(|own| own.track), Some(own));
                    // 音声ファイルは作らない。
                    prop_assert_eq!(workspace.files(), files);
                    saved.after_an_edit(was, session);
                    journalled = true;
                }
                // 音声の依頼は、文書 (プロジェクト・履歴・revision・未保存の印・再生) もディスクも変えない。
                // 設定を変えるのは `audio_set` だけで、流れを開き直した依頼には、いまの文書が渡る。
                Request::AudioStatus | Request::AudioDevices | Request::Meters => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(workspace.files(), files);
                    prop_assert_eq!(&audio_now, &audio_before);
                    prop_assert_eq!(&reopened, &[]);
                    let listed = audio.as_ref().is_some_and(|report| report.devices.is_some());
                    prop_assert_eq!(listed, request == Request::AudioDevices);
                    let metered = audio.as_ref().is_some_and(|report| report.meters.is_some());
                    prop_assert_eq!(metered, request == Request::Meters);
                }
                Request::AudioSet { change, .. } => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(saved_form(session), saved_form(was));
                    prop_assert_eq!(workspace.files(), files);
                    prop_assert_eq!(&audio_now, &change.applied_to(&audio_before));
                    prop_assert_eq!(&reopened, std::slice::from_ref(&document));
                    prop_assert_eq!(
                        audio.map(|report| report.status.settings), Some(audio_now.clone())
                    );
                }
                // MIDI の依頼も同じ。選んだ入力は、答えにだけ出る。弾いた音は、再生の状態にも入らない。
                Request::MidiStatus | Request::MidiSet { .. } | Request::MidiSend { .. } | Request::MidiLearn { .. } => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(workspace.files(), files);
                    prop_assert_eq!(&audio_now, &audio_before);
                    prop_assert_eq!(&reopened, &[]);
                    let midi = audio.and_then(|report| report.midi);
                    prop_assert!(midi.is_some());
                    if let Request::MidiSet { inputs, .. } = &request {
                        prop_assert_eq!(midi.map(|midi| midi.inputs), Some(inputs.clone()));
                    }
                }
                // 聞くと頼んでも、文書にも、設定にも、ファイルにも残らない。
                // 試し聞きも、文書にもファイルにも残らない (設定は、答えの状態にだけ出る)。
                Request::PadPlay { .. } | Request::ClipHear { .. } | Request::MonitorListen { .. } | Request::SoundPlay { .. } | Request::SoundStop | Request::MeterReset | Request::SoundPlaySet { .. } => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(workspace.files(), files);
                    prop_assert_eq!(&audio_now, &audio_before);
                    prop_assert_eq!(&reopened, &[]);
                }
                Request::AudioRestart { .. } => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(workspace.files(), files);
                    prop_assert_eq!(&audio_now, &audio_before);
                    prop_assert_eq!(&reopened, std::slice::from_ref(&document));
                }
                Request::Dispatch { command, .. } => {
                    prop_assert_eq!(document.generation(), before.generation());
                    prop_assert_eq!(document.path(), before.path());
                    prop_assert_eq!(workspace.files(), files, "{:?}", command);
                    match command.class() {
                        CommandClass::Edit => {
                            prop_assert_eq!(
                                session.revision().get(), was.revision().get() + 1, "{:?}", command
                            );
                            // Undo / Redo は、履歴の中を動くだけ。
                            if !matches!(command, Command::Undo | Command::Redo) {
                                saved.after_an_edit(was, session);
                            }
                            // 何も変えない編集は、保存したままの文書の記録を始めない。
                            journalled |= document.dirty() || session.position() != was.position();
                        }
                        CommandClass::Runtime => {
                            prop_assert_eq!(document.dirty(), before.dirty(), "{:?}", command);
                            prop_assert_eq!(saved_form(session), saved_form(was), "{:?}", command);
                        }
                    }
                }
                // 放しただけ。何も鳴っていないので、書くものもない。
                Request::Touch { commands, .. } if commands.is_empty() => {
                    prop_assert_eq!(session, was);
                    prop_assert_eq!(workspace.files(), files);
                }
                Request::Batch { commands, .. } | Request::Touch { commands, .. } => {
                    prop_assert_eq!(document.generation(), before.generation());
                    prop_assert_eq!(document.path(), before.path());
                    prop_assert_eq!(workspace.files(), files);
                    // いくつ入っていても、revision は 1 つ、履歴は 1 段 (ジェスチャーの続きなら 0 段)。再生は変えない。
                    prop_assert!(!commands.is_empty());
                    prop_assert_eq!(session.revision().get(), was.revision().get() + 1);
                    prop_assert!(session.undo_depth() <= was.undo_depth() + 1);
                    let changed = session.project() != was.project();
                    prop_assert_eq!(session.redo_depth(), if changed { 0 } else { was.redo_depth() });
                    // 同じコマンドを 1 つずつ実行したのと同じプロジェクトになる。
                    let mut one_by_one = was.clone();
                    for command in commands {
                        one_by_one.dispatch(command).expect("通ったバッチの中のコマンド");
                    }
                    prop_assert_eq!(session.project(), one_by_one.project());
                    saved.after_an_edit(was, session);
                    journalled |= document.dirty() || changed;
                }
                Request::New { .. } => {
                    prop_assert_eq!(session, &Session::default());
                    prop_assert_eq!((document.path(), document.dirty()), (None, false));
                    prop_assert_ne!(document.generation(), before.generation());
                    prop_assert_eq!(workspace.files(), files);
                    saved = Saved::now(&document);
                    (believed, journalled) = (None, false);
                }
                Request::Open { path, .. } => {
                    prop_assert_eq!(session, &aoto_file::load(path).expect("load"));
                    prop_assert_eq!(session.runtime(), &Runtime::default());
                    prop_assert_eq!(
                        (document.path(), document.dirty()), (Some(path.as_path()), false)
                    );
                    prop_assert_ne!(document.generation(), before.generation());
                    prop_assert_eq!(workspace.files(), files);
                    saved = Saved::now(&document);
                    believed = aoto_file::identity_at(path).expect("read");
                    journalled = false;
                }
                Request::Save { path, .. } => {
                    let target = path.as_deref().or(before.path()).expect("saved somewhere");
                    // 保存しても、同じ文書のまま鳴り続ける。変わるのは、続いていたジェスチャーが終わることだけ。
                    let mut sealed = was.clone();
                    sealed.end_gesture_with(|_| Ok::<(), ()>(())).expect("nothing fails");
                    prop_assert_eq!(session, &sealed);
                    prop_assert_eq!(
                        (session.project(), session.revision(), session.position()),
                        (was.project(), was.revision(), was.position())
                    );
                    prop_assert_eq!(document.generation(), before.generation());
                    prop_assert_eq!(
                        (document.path(), document.dirty()), (Some(target), false)
                    );
                    // 書いたのは保存先 (と、その排他のためのファイル、まだ隣になかった音) だけで、中身は開き直せば同じプロジェクトと履歴。
                    prop_assert!(lock_of(target).is_file());
                    let now = workspace.files_but_a_new_lock(&files, Some(target));
                    let mut expected = files;
                    expected.extend(sounds_brought(target, session, &made, (&expected, &now)));
                    expected.insert(target.to_owned(), saved_form(session).into_bytes());
                    prop_assert_eq!(now, expected);
                    prop_assert_eq!(
                        saved_form(&aoto_file::load(target).expect("load")), saved_form(session)
                    );
                    saved = Saved::now(&document);
                    believed = Some(Identity::of(saved_form(session).as_bytes()));
                    journalled = false;
                }
                Request::Recover { journal, .. } => {
                    // 記録の状態が、いまの文書になる: 落ちる直前の状態そのもの (履歴も)。再生は止まり、世代が進む。
                    let origin = take(&mut pending, *journal).and_then(|taken| taken.1).expect("読める記録");
                    prop_assert_eq!(saved_form(session), saved_form(&recovered));
                    prop_assert_eq!(session.runtime(), &Runtime::default());
                    prop_assert_eq!(
                        (document.path(), document.dirty()), (origin.path.as_deref(), true)
                    );
                    prop_assert_ne!(document.generation(), before.generation());
                    prop_assert_eq!(workspace.files(), files);
                    // ファイルと同じ状態は、記録が始まったところ。いまのファイルのものでない記録なら、どこにもない。
                    saved = Saved {
                        depth: matches.filter(|matches| *matches).map(|_| Session::demo().undo_depth()),
                        project: project_bytes(&Session::demo()),
                    };
                    (believed, journalled) = (origin.base, true);
                }
                Request::RecoveryDiscard { journal, .. } => {
                    prop_assert!(take(&mut pending, *journal).is_some(), "ない記録を捨てました");
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(workspace.files(), files);
                }
                // 終える依頼は、通っても、文書もディスクも変えない (プロセスを終えるのは、窓を持つ側)。
                // 通るのは、保存していない変更がないときか、捨てると書いたときだけ。通ったら、作業は終わり:
                // 記録は残らない (次の起動に、捨てた作業を並べない)。
                Request::Quit { discard, .. } => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(workspace.files(), files);
                    prop_assert!(*discard || !before.dirty(), "{:?}", request);
                    prop_assert!(!workspace.journal_of(document.id()).exists(), "{:?}", request);
                    // 通ったあとは、どの変更も、もう 1 度の終了も断る。何も変わらない。
                    let ending = app.view();
                    for late in [NEW, dispatch(Command::TempoSet { bpm: 62.5 }), quit(true)] {
                        prop_assert!(matches!(app.execute(&late), Err(Error::Quitting)), "{:?}", late);
                    }
                    prop_assert_eq!(&app.view(), &ending);
                    prop_assert_eq!(published.try_iter().count(), 0);
                    // プロセスを終えられなければ、続きから使える。変更があれば、また書き留めている。
                    app.resume();
                    journalled = before.dirty();
                }
            }
            // 復旧用の記録のフォルダにあるのは、前の起動が残したものと、いまの文書のもの (保存していない編集があれば) だけ。
            // いまの文書の記録から作り直した状態は、いまの状態と 1 バイトも違わない。
            prop_assert_eq!(app.protection(), Protection::Protected);
            let own = workspace.journal_of(document.id());
            let mut names: Vec<String> =
                pending.iter().map(|(journal, _)| format!("{journal}.journal")).collect();
            names.push(".lock".to_owned());
            if journalled {
                names.push(format!("{}.journal", document.id()));
                let read = aoto_file::recovery::read(&own).expect("read");
                prop_assert_eq!(saved_form(&read.session), saved_form(session), "{:?}", request);
                prop_assert_eq!((read.origin.path.as_deref(), read.torn), (document.path(), false));
            }
            names.sort();
            prop_assert_eq!(workspace.journals().into_keys().collect::<Vec<_>>(), names, "{:?}", request);
            prop_assert_eq!(&view.recovery, &listed(&pending, document.path()), "{:?}", request);
            // 未保存の印は、手本と同じ。印がなければ、プロジェクトは最後に保存・読み込みしたものと 1 バイトも違わない。
            prop_assert_eq!(document.dirty(), saved.depth != Some(session.undo_depth()), "{:?}", request);
            if !document.dirty() {
                prop_assert!(project_bytes(session) == saved.project, "{:?}", request);
            }
            prop_assert_eq!(view.dirty, document.dirty());
            let reads = matches!(
                request,
                Request::Show
                    | Request::JobStatus { .. }
                    | Request::JobCancel { .. }
                    | Request::AssetVerify
                    | Request::AssetUnused
                    | Request::SampleOutline { .. }
                    | Request::TableOutline { .. }
                    | Request::ClipDetail { .. } | Request::ClipTempo { .. }
                    | Request::LineDetail { .. }
                    | Request::AudioStatus
                    | Request::AudioDevices
                    | Request::Meters
                    | Request::MidiStatus
                    | Request::TakeStatus { .. }
                    | Request::TakeList
                    | Request::MidiRead { .. }
                    | Request::MidiExport { .. }
                    | Request::PresetList
                    | Request::SoundFolders
                    | Request::SoundSearch { .. }
                    | Request::SoundOutline { .. } | Request::SoundTempo { .. }
                    | Request::Export { .. }
                    | Request::ClipSlice { order: SliceOrder { dry_run: true, .. }, .. }
                    | Request::TableCut { order: TableCutOrder { dry_run: true, .. }, .. }
            );
            prop_assert_eq!(
                matches!(request.class(), RequestClass::Read | RequestClass::Check),
                reads
            );
        }
    }

    #[test]
    fn on_a_file_a_failed_request_changes_nothing_and_an_edit_writes_only_that_file(
        steps in prop::collection::vec((0..Workspace::PATHS, on_file_request()), 0..24),
        occupied in prop::collection::vec(any::<bool>(), Workspace::PATHS),
    ) {
        let workspace = Workspace::occupied("on-file-property", &occupied);
        for (index, request) in steps {
            let path = workspace.paths()[index].clone();
            let request = workspace.resolve(&request);
            let files = workspace.files();
            let on_file = match request.class() {
                RequestClass::Read
                | RequestClass::Check
                | RequestClass::Library
                | RequestClass::Command(CommandClass::Edit) => true,
                RequestClass::Command(CommandClass::Runtime)
                | RequestClass::Document
                | RequestClass::Settings => false,
            };
            // 実行する前の中身に、同じ依頼を `App` で実行したもの (読めない・通らないなら `None`)。
            // ファイルに対して実行できない依頼 (ディスクに触るものがある) は、手本でも実行しない。
            let session = aoto_file::load_or_default(&path).ok().filter(|_| on_file);
            let readable = session.is_some();
            let expected = session.and_then(|session| {
                // 足りない音声ファイルを写すのは、フォルダのある文書だけ。通っても、プロジェクトは変わらない。
                if matches!(request, Request::AssetCollect { .. }) {
                    return Some(session);
                }
                let mut app = App::new(session, |_| {});
                let request = aim(&request, app.document().id());
                app.execute(&request).ok()?;
                if let Request::Export { order } = &request {
                    // 残すと、次の本番が、置き換えるか (ファイル)、断る (フォルダ)。
                    take_away(order);
                }
                Some(app.document().session().clone())
            });
            // ファイルの文書の名前は、場所で決まる。何度きいても同じで、依頼の前後でも変わらない。
            let document = file_document(&path);
            let request = aim(&request, document);
            let stale = expected_of(&request).document.is_some_and(|expected| expected != document);
            // 排他するのは、編集のときの、そのファイルだけ。
            let locked = (request.class() == RequestClass::Command(CommandClass::Edit))
                .then_some(path.as_path());
            let result = execute_on_file(&path, &request);
            prop_assert_eq!(file_document(&path), document);
            if stale && readable {
                // 断られる。ファイルを排他できない場所 (フォルダがないなど) では、前提を確かめる前に。
                prop_assert!(
                    matches!(result, Err(Error::StaleDocument { .. } | Error::File(_))),
                    "{:?}", request
                );
            }
            // 書き出した音は、ここで見て消す: あとは、ほかの読むだけの依頼と同じ。
            if let Request::Export { order } = &request {
                prop_assert_eq!(result.is_ok(), expected.is_some(), "{:?}: {:?}", request, result);
                if result.is_ok() {
                    take_away(order);
                }
            }
            let now = workspace.files_but_a_new_lock(&files, locked);
            let Ok(view) = result else {
                // 読めない・通らないときも、保存の段階で失敗したとき (書けないフォルダ) も、何も変わらない。
                prop_assert_eq!(now, files, "{}: {:?}", path.display(), request);
                continue;
            };
            let expected = expected.expect("App::execute でも通る依頼");
            prop_assert_eq!(&view, &expected.view());
            match request.class() {
                RequestClass::Read | RequestClass::Check | RequestClass::Library => {
                    prop_assert_eq!(workspace.files(), files);
                },
                RequestClass::Command(CommandClass::Edit) => {
                    prop_assert!(lock_of(&path).is_file());
                    let mut written = files;
                    written.insert(path.clone(), saved_form(&expected).into_bytes());
                    prop_assert_eq!(now, written, "{}: {:?}", path.display(), request);
                }
                RequestClass::Command(CommandClass::Runtime)
                | RequestClass::Document
                | RequestClass::Settings => {
                    prop_assert!(false, "ファイルに対して実行できてしまいました: {:?}", request);
                }
            }
        }
    }
}

/// 書き出しが書いたもの (ファイルか、ステムのフォルダ) を消す。書いていなければ、失敗する。
fn take_away(order: &ExportOrder) {
    let removed = if order.stems {
        std::fs::remove_dir_all(&order.out)
    } else {
        std::fs::remove_file(&order.out)
    };
    removed.expect("the audio was written");
}

/// バウンスした音は、保存した先の隣に、足りないものだけが置かれる (#367 の CI が、性質テストの見立ての漏れとして見つけた)。
#[test]
fn a_bounced_sound_goes_beside_every_file_the_document_is_saved_to_and_nothing_else_does() {
    let workspace = Workspace::new("bounce-then-save");
    let mut app = App::with_recovery(Session::demo(), &workspace.recovery(), |_| {});
    let bounce = |turns: u16| Request::Bounce {
        order: BounceOrder {
            track: 1.into(),
            what: BounceWhat::Clip {
                scene: 1.into(),
                turns,
                settled: false,
            },
            replace: false,
            sample_rate: Some(8_000),
        },
        expected: Expected::NOTHING,
    };
    let [first, second] = ["a.aoto", "b.aoto"].map(|name| workspace.file(name));
    let mut run = |request: &Request, brings: usize| {
        let before = workspace.files();
        app.execute(request).expect("it goes through");
        let (now, document) = (workspace.files(), app.document());
        let mut expected = before.clone();
        if let Some(path) = document.path() {
            expected.extend(sounds_brought(
                path,
                document.session(),
                &document.session().asset_contents(),
                (&before, &now),
            ));
            if matches!(request, Request::Save { .. }) {
                let written = saved_form(document.session()).into_bytes();
                expected.insert(path.to_owned(), written);
                expected.insert(lock_of(path), Vec::new());
            }
        }
        let new = |files: &Files| {
            files
                .keys()
                .filter(|path| path.extension() == Some("wav".as_ref()))
                .count()
        };
        assert_eq!(new(&now) - new(&before), brings, "{request:?}");
        assert_eq!(now, expected, "{request:?}");
    };
    // まだ保存していなければ、隣はない。
    run(&bounce(1), 0);
    run(&save_to(&first), 1);
    run(&SAVE, 0);
    // 保存してあれば、バウンスしたときに置かれる。Undo しても、履歴が指しているので、どちらも持っていく。
    run(&bounce(2), 1);
    run(&dispatch(Command::Undo), 0);
    run(&save_to(&second), 2);
    // 前の保存先に戻す。そこには、もう 2 つともある。
    let there = aoto_file::identity_at(&first).expect("read");
    let overwrite = there.map(|found| FileIdentity {
        bytes: found.bytes(),
        sha256: found.sha256(),
    });
    let back = Request::Save {
        path: Some(first),
        overwrite,
        expected: Expected::NOTHING,
    };
    run(&back, 0);
}

/// 曲にない位置からの書き出しは、コマンドを断るときと同じ理由を、画面にも CLI にも渡す。
#[test]
fn an_export_from_outside_the_song_is_refused_with_the_reason_of_a_command() {
    let workspace = Workspace::new("export-from-outside");
    let mut app = App::new(Session::demo(), |_| {});
    let arrange = Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: 0.0.into(),
        length: None,
    };
    app.execute(&dispatch(arrange)).expect("arrange");
    let order = ExportOrder {
        out: workspace.file("mix.wav"),
        what: ExportWhat::Song {
            from: Some(SongPosition::Beats(-1.0)),
            to: None,
        },
        tail: ExportTail::NONE,
        click: false,
        seed: None,
        sample_rate: 8_000,
        format: ExportFormat::F32,
        stems: false,
        normalize: None,
        lufs: None,
        true_peak: None,
        dither: false,
    };
    let refused = app.execute(&Request::Export { order });
    let error = refused.as_ref().expect_err("outside the song");
    let refusal = aoto_app::refusal(error);
    let reason = Some(Box::new(CommandError::InvalidValue(ValueError::Position)));
    assert_eq!(refusal.why, reason);
    let Response::Error(Failure::Rejected { why, message, .. }) = aoto_app::response(&refused)
    else {
        panic!("{error}");
    };
    assert_eq!((why, message), (reason, refusal.message));
    assert!(!workspace.file("mix.wav").exists());
}

/// ファイルに対しても、ステムを書ける。もうあるフォルダには書かず、どちらのときも、ほかには何も変えない。
#[test]
fn stems_of_a_file_are_written_once_and_change_nothing_else() {
    let workspace = Workspace::new("stems-of-a-file");
    let path = workspace.read_only();
    let order = ExportOrder {
        out: workspace.file("stems"),
        what: ExportWhat::Launched {
            scene: Some(1.into()),
            clips: Vec::new(),
            bars: 0.25,
        },
        tail: ExportTail::NONE,
        click: false,
        seed: None,
        sample_rate: 8_000,
        format: ExportFormat::F32,
        stems: true,
        normalize: None,
        lufs: None,
        true_peak: None,
        dither: false,
    };
    let request = Request::Export {
        order: order.clone(),
    };
    let files = workspace.files();
    let view = execute_on_file(&path, &request).expect("the stems");
    let written = workspace.files();
    // ミックスと、トラックごとに 1 つ。
    assert_eq!(written.len(), files.len() + 1 + view.project.tracks.len());
    let again = execute_on_file(&path, &request);
    let is_refused = matches!(
        again,
        Err(Error::Render(RenderError::File(ExportError::Exists { .. })))
    );
    assert!(is_refused, "{again:?}");
    assert_eq!(workspace.files(), written);
    take_away(&order);
    assert_eq!(workspace.files(), files);
}

/// ファイルに対して実行する依頼。保存の段階まで進むものが多く出るよう、必ず通る編集を混ぜる。
fn on_file_request() -> impl Strategy<Value = Request> {
    prop_oneof![
        3 => any_request(Workspace::placeholders()),
        2 => (60u32..200).prop_map(|bpm| dispatch(Command::TempoSet { bpm: f64::from(bpm) })),
    ]
}

impl Workspace {
    /// 生成器に渡す、作業フォルダを決める前の名前。[`Workspace::resolve`] で本物の場所に読み替える。
    fn placeholders() -> Vec<PathBuf> {
        (0..Self::PATHS)
            .map(|index| PathBuf::from(index.to_string()))
            .collect()
    }

    /// 依頼の中の仮の名前を、この作業フォルダの場所にする。
    fn resolve(&self, request: &Request) -> Request {
        let real = |placeholder: &Path| {
            let index: usize = placeholder
                .to_str()
                .and_then(|name| name.parse().ok())
                .expect("placeholder");
            self.paths()[index].clone()
        };
        match request {
            Request::Open { path, expected } => Request::Open {
                path: real(path),
                expected: *expected,
            },
            Request::Save {
                path,
                overwrite,
                expected,
            } => Request::Save {
                path: path.as_deref().map(real),
                // 生成器の指紋は、どのファイルのものでもない。長さが偶数のものは、保存先にいまある版の本物の指紋に
                // 付け替える (確かめたうえでの上書きが、通る場合も出るように)。
                overwrite: overwrite.as_ref().map(|identity| {
                    let target = path.as_deref().map(real);
                    target
                        .filter(|_| identity.bytes % 2 == 0)
                        .and_then(|target| aoto_file::identity_at(&target).ok().flatten())
                        .map_or_else(
                            || identity.clone(),
                            |found| FileIdentity {
                                bytes: found.bytes(),
                                sha256: found.sha256(),
                            },
                        )
                }),
                expected: *expected,
            },
            Request::AssetImport {
                path,
                into,
                seen,
                expected,
            } => Request::AssetImport {
                path: real(path),
                into: into.clone(),
                seen: seen.clone(),
                expected: *expected,
            },
            Request::AssetLocate {
                asset,
                path,
                replace,
                expected,
            } => Request::AssetLocate {
                asset: *asset,
                path: real(path),
                replace: *replace,
                expected: *expected,
            },
            Request::Export { order } => Request::Export {
                order: ExportOrder {
                    out: self.dir.join(&order.out),
                    ..order.clone()
                },
            },
            Request::AssetCollect { folder, expected } => Request::AssetCollect {
                folder: real(folder),
                expected: *expected,
            },
            Request::Show
            | Request::JobStatus { .. }
            | Request::JobCancel { .. }
            | Request::AssetVerify
            | Request::AssetUnused
            | Request::SampleOutline { .. }
            | Request::TableOutline { .. }
            | Request::ClipDetail { .. }
            | Request::ClipTempo { .. }
            | Request::LineDetail { .. }
            | Request::AssetPurge { .. }
            | Request::AssetRestore { .. }
            | Request::Bounce { .. }
            | Request::ClipSlice { .. }
            | Request::TableCut { .. }
            | Request::AssetsImport { .. }
            | Request::MidiImport { .. }
            | Request::Dispatch { .. }
            | Request::Batch { .. }
            | Request::Touch { .. }
            | Request::New { .. }
            | Request::Recover { .. }
            | Request::RecoveryDiscard { .. }
            | Request::Quit { .. }
            | Request::AudioStatus
            | Request::AudioDevices
            | Request::Meters
            | Request::AudioSet { .. }
            | Request::AudioRestart { .. }
            | Request::MidiStatus
            | Request::MidiSet { .. }
            | Request::MidiSend { .. }
            | Request::MidiLearn { .. }
            | Request::PadPlay { .. }
            | Request::ClipHear { .. }
            | Request::MonitorListen { .. }
            | Request::SoundPlay { .. }
            | Request::SoundStop
            | Request::MeterReset
            | Request::SoundPlaySet { .. }
            | Request::RecordStart { .. }
            | Request::RecordStop { .. }
            | Request::SongRecordStart { .. }
            | Request::SongRecordStop { .. }
            | Request::SongRecordCancel { .. }
            | Request::TakeStatus { .. }
            | Request::TakeList
            | Request::MidiRead { .. }
            | Request::MidiExport { .. }
            | Request::TakeRecover { .. }
            | Request::TakeDiscard { .. }
            | Request::PresetSave { .. }
            | Request::PresetList
            | Request::SoundFolders
            | Request::SoundSearch { .. }
            | Request::SoundOutline { .. }
            | Request::SoundTempo { .. }
            | Request::PresetLoad { .. }
            | Request::PresetRename { .. }
            | Request::PresetDelete { .. }
            | Request::LibrarySet { .. }
            | Request::Keys
            | Request::KeysSet { .. }
            | Request::KeysReset { .. }
            | Request::SoundFolderAdd { .. }
            | Request::SoundFolderRemove { .. }
            | Request::SoundScan { .. } => request.clone(),
        }
    }
}

// ---- 文書の名前と、依頼の前提 ----

/// レビュー (#79) で再現したもの: 文書 A の revision 0 を見たあとに「新規」が挟まると、別の文書 B も revision 0。
/// revision だけを前提にした編集は B に当たってしまう。文書も前提にすれば、何も変えずに断られる。
#[test]
fn an_edit_that_expects_a_document_replaced_in_between_changes_nothing() {
    let workspace = Workspace::new("stale-document");
    let (mut app, published) = app();
    let seen = app.execute(&Request::Show).expect("show");
    assert_eq!(seen.revision.get(), 0);
    let edit = dispatch(Command::TempoSet { bpm: 99.0 });
    let on_what_i_saw = expecting(&edit, Expected::seen(seen.document, seen.revision));

    // 誰かが「新規」にした。別の文書だが、revision は同じ 0。
    let replaced = app.execute(&NEW).expect("new");
    assert_eq!(replaced.revision, seen.revision);
    assert_ne!(replaced.document, seen.document);
    let _ = published.try_iter().count();

    let (before, shown, files) = (app.document().clone(), app.view(), workspace.files());
    let error = app.execute(&on_what_i_saw).expect_err("別の文書に当たった");
    assert!(
        matches!(error, Error::StaleDocument { expected, actual }
            if expected == seen.document && actual == replaced.document),
        "{error}"
    );
    let message = error.to_string();
    assert!(
        message.contains(&seen.document.to_string())
            && message.contains(&replaced.document.to_string())
            && message.contains("read the project again"),
        "{message}"
    );
    assert_eq!(
        aoto_app::response(&Err(error)),
        Response::Error(Failure::Stale { message })
    );
    assert_eq!((app.document(), app.view()), (&before, shown.clone()));
    assert_eq!(published.try_iter().count(), 0);

    // バッチも、新規・開く・保存も同じ: 見ていない文書を捨てないし、保存もしない。
    let target = workspace.file("song.aoto");
    for request in [
        batch(vec![Command::TempoSet { bpm: 99.0 }], None),
        NEW,
        open(&workspace.garbage()),
        save_to(&target),
    ] {
        for stale in [
            Expected::seen(seen.document, seen.revision),
            Expected {
                document: Some(seen.document),
                revision: None,
            },
            Expected {
                document: Some(ANOTHER_DOCUMENT),
                revision: None,
            },
            // 文書は合っていても、revision が違えば同じ。
            Expected::seen(replaced.document, 7.into()),
            Expected::revision(7.into()),
        ] {
            let request = expecting(&request, stale);
            let error = app.execute(&request).expect_err("前提が違うのに通った");
            assert!(error.is_stale(), "{request:?}: {error}");
            assert_eq!((app.document(), app.view()), (&before, shown.clone()));
            assert_eq!(workspace.files(), files, "{request:?}");
            assert_eq!(published.try_iter().count(), 0);
        }
    }
    assert!(!target.exists());

    // 文書を前提にしなければ通ってしまう (だから文書も添える)。いまの文書を前提にすれば通る。
    let revision_only = expecting(&edit, Expected::revision(seen.revision));
    assert!(app.execute(&revision_only).is_ok());
    let now = app.view();
    let current = Expected::seen(now.document, now.revision);
    let saved = app
        .execute(&expecting(&save_to(&target), current))
        .expect("save");
    assert_eq!(
        (saved.document, saved.revision),
        (now.document, now.revision)
    );
    let edited = app.execute(&expecting(&edit, current)).expect("edit");
    assert_eq!(edited.document, now.document);
    // 見ていた状態から変わったあとは、捨てさせない。
    let error = app
        .execute(&expecting(&NEW, current))
        .expect_err("見ていない変更を捨てた");
    assert!(matches!(
        error,
        Error::Command(CommandError::StaleRevision { .. })
    ));
    let current = Expected::seen(edited.document, edited.revision);
    let opened = app
        .execute(&expecting(&open(&target), current))
        .expect("open");
    assert_eq!(opened.document, edited.document.next());
    assert!(app.execute(&expecting(&NEW, current)).is_err());
}

/// 文書の名前は、文書が替わるたびに変わり、ほかでは変わらない。起動し直したアプリの文書とも重ならない。
#[test]
fn a_document_id_names_one_document_of_one_run_of_the_app() {
    let workspace = Workspace::new("document-id");
    let file = workspace.file("song.aoto");
    let (mut app, _published) = app();
    let first = app.view().document;
    assert_eq!(first, app.document().id());
    let mut seen = vec![first];
    for (request, replaces) in [
        (dispatch(Command::TempoSet { bpm: 99.0 }), false),
        (dispatch(Command::SceneLaunch { scene: 1.into() }), false),
        (dispatch(Command::Undo), false),
        (save_to(&file), false),
        (SAVE, false),
        (NEW, true),
        (dispatch(Command::TempoSet { bpm: 98.0 }), false),
        // 同じファイルを開き直しても、別の文書 (保存していなかった変更は消えている)。
        (open(&file), true),
        (open(&file), true),
        (NEW, true),
    ] {
        let before = app.view().document;
        let view = app.execute(&request).expect("execute");
        assert_eq!(view.document != before, replaces, "{request:?}");
        assert_eq!(view.document, app.document().id());
        if replaces {
            assert_eq!(view.document, before.next());
            assert!(!seen.contains(&view.document), "同じ名前がもう 1 度出た");
            seen.push(view.document);
        }
        // 失敗した依頼では変わらない。
        assert!(app.execute(&open(&workspace.garbage())).is_err());
        assert_eq!(app.view().document, view.document);
    }
    // 名前は、文字列にして読み直せる。
    for id in &seen {
        assert_eq!(id.to_string().parse::<DocumentId>().as_ref(), Ok(id));
    }
    // 別の起動 (別の `App`) の文書は、世代が同じでも別の名前。
    let (other, _published) = self::app();
    assert_eq!(other.document().generation(), aoto_core::Generation::FIRST);
    assert!(!seen.contains(&other.view().document));
}

/// 通し番号は、何かを変えうる依頼が通るたびに、ちょうど 1 増える。読むだけの依頼と、通らなかった依頼では増えない
/// (番号を使わない)。だから、同じ番号の表示は同じ中身で、番号が大きいほうが新しい。文書が替わっても戻らない。
#[test]
fn the_sequence_number_counts_every_request_that_went_through_and_nothing_else() {
    let workspace = Workspace::new("sequence");
    let file = workspace.file("song.aoto");
    let (mut app, _published) = app();
    assert_eq!(app.view().sequence, 0);
    let mut views = vec![app.view()];
    let steps: Vec<(&str, Request, bool)> = vec![
        ("show", Request::Show, true),
        ("edit", dispatch(Command::TempoSet { bpm: 99.0 }), true),
        (
            "failed edit",
            dispatch(Command::TrackRemove { track: 99.into() }),
            false,
        ),
        (
            "playback",
            dispatch(Command::SceneLaunch { scene: 1.into() }),
            true,
        ),
        (
            "failed playback",
            dispatch(Command::SceneLaunch { scene: 99.into() }),
            false,
        ),
        ("undo", dispatch(Command::Undo), true),
        ("redo", dispatch(Command::Redo), true),
        ("nothing to redo", dispatch(Command::Redo), false),
        (
            "batch",
            batch(vec![Command::TempoSet { bpm: 98.0 }], None),
            true,
        ),
        ("failed batch", batch(Vec::new(), None), false),
        ("save without a file", SAVE, false),
        ("save as", save_to(&file), true),
        // 何も変わっていなくても、通った保存は番号を使う。
        ("save again", SAVE, true),
        (
            "stale edit",
            expecting(&dispatch(Command::Undo), Expected::revision(0.into())),
            false,
        ),
        (
            "stale new",
            expecting(
                &NEW,
                Expected {
                    document: Some(ANOTHER_DOCUMENT),
                    revision: None,
                },
            ),
            false,
        ),
        ("new", NEW, true),
        ("show", Request::Show, true),
        ("open nothing", open(&workspace.garbage()), false),
        ("open", open(&file), true),
        (
            "playback",
            dispatch(Command::SceneLaunch { scene: 1.into() }),
            true,
        ),
        ("new", NEW, true),
    ];
    for (name, request, passes) in steps {
        let before = app.view();
        let result = app.execute(&request);
        assert_eq!(
            result.is_ok(),
            passes,
            "{name}: {:?}",
            result.err().map(|e| e.to_string())
        );
        let after = app.view();
        if let Ok(view) = &result {
            assert_eq!(view, &after, "{name}");
        }
        let counted =
            passes && !matches!(request.class(), RequestClass::Read | RequestClass::Check);
        assert_eq!(
            after.sequence,
            before.sequence + u64::from(counted),
            "{name}"
        );
        if !counted {
            assert_eq!(after, before, "{name}: 番号が同じなら、表示も同じ");
        }
        views.push(after);
    }
    // 新規・開くで revision は巻き戻るが、通し番号は戻らない。
    assert!(views
        .windows(2)
        .all(|pair| pair[0].sequence <= pair[1].sequence));
    assert!(views
        .windows(2)
        .any(|pair| pair[1].revision < pair[0].revision));
    for (a, b) in views.iter().zip(views.iter().skip(1)) {
        assert_eq!(a.sequence == b.sequence, a == b);
    }
    // 応答にも同じ番号と名前が入る。
    let view = app.view();
    let Response::Ok(answer) = aoto_app::response(&Ok(view.clone())) else {
        panic!("expected ok");
    };
    assert_eq!(
        (answer.sequence, answer.document),
        (view.sequence, view.document)
    );
    assert_eq!(view.sequence, 11);
}

/// プロジェクトファイルの文書の名前は、ファイルの場所で決まる。前提は、起動中のアプリと同じように確かめる。
#[test]
fn on_a_file_the_document_is_named_after_the_place_and_expectations_are_checked_before_writing() {
    let workspace = Workspace::new("file-document");
    let (a, b) = (workspace.file("a.aoto"), workspace.file("b.aoto"));
    // まだないファイルにも名前がある。作ったあとも同じ名前。
    let named = file_document(&a);
    assert_ne!(named, file_document(&b));
    let edit = dispatch(Command::TempoSet { bpm: 99.0 });
    execute_on_file(&a, &edit).expect("create");
    execute_on_file(&b, &edit).expect("create");
    assert_eq!(file_document(&a), named);
    // 同じファイルは、どう書いても同じ名前 (相対の書き方、フォルダのシンボリックリンク)。
    let roundabout = workspace.dir.join("sub").join("..").join("a.aoto");
    std::fs::create_dir_all(workspace.dir.join("sub")).expect("dir");
    let link = workspace.dir.with_extension("link");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&workspace.dir, &link).expect("symlink");
    assert_eq!(file_document(&link.join("a.aoto")), named);
    assert_eq!(
        file_document(&link.join("new.aoto")),
        file_document(&workspace.file("new.aoto"))
    );
    std::fs::remove_file(&link).expect("remove");
    assert_eq!(
        file_document(&std::fs::canonicalize(&roundabout).expect("canonical")),
        named
    );

    // 別のファイルで見た名前を前提にした編集は、ファイルを変えない。revision が同じでも。
    let seen = execute_on_file(&b, &Request::Show).expect("show");
    let files = workspace.files();
    for request in [
        edit.clone(),
        batch(vec![Command::TempoSet { bpm: 98.0 }], None),
        dispatch(Command::Undo),
    ] {
        for stale in [
            Expected::seen(file_document(&b), seen.revision),
            Expected {
                document: Some(file_document(&b)),
                revision: None,
            },
            Expected::seen(named, 7.into()),
        ] {
            let error = execute_on_file(&a, &expecting(&request, stale)).expect_err("stale");
            assert!(error.is_stale(), "{error}");
            assert_eq!(
                workspace.files_but_a_new_lock(&files, Some(&a)),
                files,
                "{request:?}"
            );
        }
    }
    // 同じファイルの名前と revision を前提にすれば通り、ファイルが変わる。
    let current = Expected::seen(named, seen.revision);
    let view = execute_on_file(&a, &expecting(&edit, current)).expect("edit");
    assert_eq!(view.revision.get(), seen.revision.get() + 1);
    assert_ne!(workspace.files_but_a_new_lock(&files, Some(&a)), files);
    // 新規・開く・保存は、前提があっても、ファイルに対しては実行できない。
    for request in [NEW, open(&b), save_to(&b)] {
        let error = execute_on_file(&a, &expecting(&request, current)).expect_err("needs the app");
        assert!(matches!(error, Error::DocumentNeedsApp), "{error}");
    }
}

/// レビュー (#84): CLI は、ファイルを読んだあとで、文書の名前のために場所を決め直していた。そのあいだにフォルダのリンクを
/// 付け替えられると、ファイル A の中身に、ファイル B の名前が付いた。場所を決めるのは 1 度だけで、読むのも、書くのも、
/// 名前も、その 1 つの場所から。
#[test]
fn a_project_file_is_read_written_and_named_from_one_place_resolved_once() {
    let workspace = Workspace::new("one-place");
    let (a, b) = (workspace.dir.join("a"), workspace.dir.join("b"));
    for (dir, bpm) in [(&a, 101.0), (&b, 202.0)] {
        std::fs::create_dir_all(dir).expect("dir");
        execute_on_file(&dir.join("p.aoto"), &dispatch(Command::TempoSet { bpm })).expect("create");
    }
    let link = workspace.dir.join("link");
    std::os::unix::fs::symlink(&a, &link).expect("symlink");

    // 場所を決める (リンクは A を指している)。そのあとで、リンクを B に付け替える。
    let file = ProjectFile::at(&link.join("p.aoto"));
    std::fs::remove_file(&link).expect("remove");
    std::os::unix::fs::symlink(&b, &link).expect("symlink");

    // 読むのは A。名前も A のもの (B の名前ではない)。
    let shown = file.execute(&Request::Show).expect("show");
    assert_eq!(shown.project.tempo_at_start(), 101.0);
    assert_eq!(file.document(), file_document(&a.join("p.aoto")));
    assert_ne!(file.document(), file_document(&b.join("p.aoto")));
    assert_eq!(
        file.path(),
        std::fs::canonicalize(a.join("p.aoto")).expect("a")
    );
    // その名前と revision を前提にした編集は、A に当たる。B は変わらない。
    let b_before = std::fs::read(b.join("p.aoto")).expect("b");
    let edit = Request::Dispatch {
        command: Command::TempoSet { bpm: 111.0 },
        expected: Expected::seen(file.document(), shown.revision),
        gesture: None,
    };
    assert_eq!(
        file.execute(&edit).expect("edit").project.tempo_at_start(),
        111.0
    );
    assert_eq!(std::fs::read(b.join("p.aoto")).expect("b"), b_before);
    let a_now = execute_on_file(&a.join("p.aoto"), &Request::Show).expect("show");
    assert_eq!(a_now.project.tempo_at_start(), 111.0);
    // いまのリンクから決め直した場所は B で、名前も B のもの。A で見た名前を前提にした編集は断られる。
    let relinked = ProjectFile::at(&link.join("p.aoto"));
    assert_eq!(relinked.document(), file_document(&b.join("p.aoto")));
    let error = relinked.execute(&edit).expect_err("stale");
    assert!(error.is_stale(), "{error}");
    assert_eq!(std::fs::read(b.join("p.aoto")).expect("b"), b_before);
}

/// 音声の依頼に文書の前提 (`expected_document` / `expected_revision`) が書いてあれば、種類つきで断る。
/// 音声の設定は文書の外にあるので、前提にできない。読み飛ばして実行すると、頼んだ側は「見ていた文書のときだけ」の
/// つもりで、いつでも設定が変わる。前提が、いまの文書と合っていても断る。
#[test]
fn an_audio_request_that_carries_a_document_precondition_is_refused_and_changes_nothing() {
    let WithAudio {
        mut app,
        reopened,
        settings,
        ..
    } = app_with_audio();
    let document = serde_json::to_value(app.document().id()).expect("json");
    let lines = [
        serde_json::json!({ "op": "audio_set", "sample_rate": { "hz": 96_000 }, "expected_revision": 0 }),
        serde_json::json!({ "op": "audio_set", "buffer": { "frames": 256 }, "expected_document": document }),
        serde_json::json!({ "op": "audio_restart", "expected_revision": 0 }),
        serde_json::json!({
            "op": "audio_restart", "expected_document": document, "expected_revision": 0
        }),
        serde_json::json!({ "op": "midi_set", "inputs": "all", "expected_revision": 0 }),
        serde_json::json!({ "op": "midi_send", "bytes": [0x90, 60, 100], "expected_document": document }),
    ];
    for line in lines {
        let request: Request = serde_json::from_value(line.clone()).expect("a request");
        let error = app.execute(&request).expect_err("refused");
        let Error::Audio(refusal) = &error else {
            panic!("{line}: {error:?}");
        };
        assert_eq!(refusal.reason, AudioRefusalReason::Precondition, "{line}");
        // CLI に返る断りにも、種類が付く。
        let Response::Error(failure) = aoto_app::response(&Err(error)) else {
            panic!("{line}");
        };
        assert_eq!(
            serde_json::to_value(&failure).expect("json")["reason"],
            "precondition",
            "{line}"
        );
        // 音を鳴らす側には、届いていない。
        assert_eq!(settings.try_iter().count(), 0, "{line}");
        assert_eq!(reopened.try_iter().count(), 0, "{line}");
    }
    // 前提のない同じ依頼は、通る。
    let request: Request = serde_json::from_value(
        serde_json::json!({ "op": "audio_set", "sample_rate": { "hz": 96_000 } }),
    )
    .expect("a request");
    assert_eq!(
        request,
        Request::audio_set(aoto_ipc::AudioChange {
            sample_rate: Some(RateChoice::Hz(96_000)),
            ..aoto_ipc::AudioChange::default()
        })
    );
    app.execute(&request).expect("set");
    app.execute(&Request::audio_restart()).expect("restart");
}

/// ファイルモードで音声のことを聞かれたら、プロジェクトのファイルを読む前に「起動中のアプリが要る」と答える:
/// ファイルが壊れていても、無くても、答えは同じ (音声は、ファイルの中に無い)。ファイルも作らない。
#[test]
fn an_audio_request_in_file_mode_is_answered_without_reading_the_project_file() {
    let workspace = Workspace::new("audio-file-mode");
    let missing = workspace.dir.join("missing.aoto");
    for path in [workspace.garbage(), missing.clone()] {
        for request in [
            Request::AudioStatus,
            Request::AudioDevices,
            Request::Meters,
            Request::audio_restart(),
            Request::audio_set(aoto_ipc::AudioChange::default()),
            Request::MidiStatus,
            Request::midi_set(MidiInputs::All),
            Request::midi_send(Vec::new()),
        ] {
            let error = ProjectFile::at(&path)
                .execute(&request)
                .expect_err("needs the app");
            let Error::Audio(refusal) = &error else {
                panic!("{request:?}: {error:?}");
            };
            assert_eq!(refusal.reason, AudioRefusalReason::NeedsApp, "{request:?}");
        }
    }
    assert!(!missing.exists());
    assert_eq!(
        std::fs::read_to_string(workspace.garbage()).expect("read"),
        "not json"
    );
}

// ---- アプリを終える ----

fn quit(discard: bool) -> Request {
    Request::Quit {
        discard,
        expected: Expected::NOTHING,
    }
}

/// 保存していない変更を捨てるのは、いつも、そう書いた依頼だけ。窓を閉じるのも `aoto --live quit` も、この依頼を送る。
#[test]
fn quitting_with_unsaved_changes_is_refused_unless_the_request_says_discard() {
    let workspace = Workspace::new("quit");
    let file = workspace.file("song.aoto");
    let (mut app, published) = app();
    published.try_iter().for_each(drop);

    // 変更がなければ、どちらでも通る。通っても、文書は変わらない (終えるのは、窓を持つ側)。
    for discard in [false, true] {
        let before = app.document().clone();
        let view = app.execute(&quit(discard)).expect("clean");
        assert_eq!(app.document(), &before);
        assert!(!view.dirty);
        app.resume();
    }

    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("edit");
    published.try_iter().for_each(drop);
    let dirty = app.document().clone();
    let sequence = app.view().sequence;
    let error = app.execute(&quit(false)).expect_err("dirty");
    assert!(matches!(error, Error::UnsavedChanges), "{error:?}");
    assert!(!error.is_stale());
    assert_eq!(
        aoto_app::refusal(&error).kind,
        aoto_ipc::FailureKind::Unsaved
    );
    assert!(
        error.to_string().contains("--discard") && error.to_string().contains("save"),
        "断りの文は、次にできること (保存する・--discard) を言う: {error}"
    );
    assert_eq!(app.document(), &dirty, "断られた依頼は、何も変えない");
    assert_eq!(app.view().sequence, sequence);

    // 見ていた文書と違えば、捨てると書いてあっても断る (見ていない変更を捨てない)。
    let elsewhere = Expected {
        document: Some(ANOTHER_DOCUMENT),
        revision: None,
    };
    let stale = app
        .execute(&expecting(&quit(true), elsewhere))
        .expect_err("another document");
    assert!(stale.is_stale(), "{stale:?}");
    let old = app
        .execute(&expecting(&quit(true), Expected::revision(0.into())))
        .expect_err("an older revision");
    assert!(old.is_stale(), "{old:?}");
    assert_eq!(app.document(), &dirty);

    // 捨てると書けば通る。保存してあれば、書かなくても通る。
    app.execute(&quit(true)).expect("discard");
    assert_eq!(app.document(), &dirty, "通っても、文書は変わらない");
    app.resume();
    app.execute(&save_to(&file)).expect("save");
    app.execute(&quit(false)).expect("saved");
    assert_eq!(published.try_iter().count(), 0, "音を鳴らす側には渡らない");

    // プロジェクトファイルに対しては、終えるものがない。
    let on_file = aoto_app::execute_on_file(&file, &quit(true)).expect_err("needs the app");
    assert!(matches!(on_file, Error::DocumentNeedsApp), "{on_file:?}");
}

/// デバイスを抜いてマクロが失った先は、その編集の答えに載り、次の編集で消える。自分で外した先は、載らない。
#[test]
fn the_answer_names_the_targets_a_macro_lost() {
    let (mut app, _shown) = app();
    let project = app.document().session().project();
    let devices = &project.tracks[0].devices;
    let kind = ParamId::CutoffHz.descriptor().device;
    let at = devices.iter().position(|own| own.kind() == kind);
    let (at, device) = at.map(|at| (at + 1, devices[at].id)).expect("a filter");
    let own: aoto_core::MacroRef = "1.1".parse().expect("macro");
    let mut edit = |command: Command| app.execute(&dispatch(command)).expect("edit");
    edit(Command::RackGroup {
        track: 1.into(),
        first: at.into(),
        last: (at + 1).into(),
    });
    edit(Command::MacroAdd {
        track: 1.into(),
        rack: 1.into(),
        name: None,
    });
    let map = |param| Command::MacroMap {
        track: 1.into(),
        r#macro: own,
        device: at.into(),
        param,
        from: None,
        to: None,
    };
    edit(map(ParamId::CutoffHz));
    edit(map(ParamId::Resonance));
    let unmapped = edit(Command::MacroUnmap {
        track: 1.into(),
        r#macro: own,
        device: at.into(),
        param: ParamId::Resonance,
    });
    assert_eq!(unmapped.aftermath.dropped_macro_targets, []);
    let removed = edit(Command::DeviceRemove {
        track: 1.into(),
        device: at.into(),
    });
    let told = removed.aftermath.dropped_macro_targets.iter();
    let told: Vec<_> = told.map(|own| (own.device, own.param)).collect();
    assert_eq!(told, [(device, ParamId::CutoffHz)]);
    let undone = edit(Command::Undo);
    assert_eq!(undone.aftermath.dropped_macro_targets, []);
    let project = app.document().session().project();
    let back = &project.tracks[0].racks[0].macros[0].targets;
    assert_eq!(back.len(), 1, "Undo で戻る");
}

/// 先と一緒に消えた MIDI の割り当ては、画面への答えにも CLI への答えにも、名前と一緒に、同じ階層に出る。次の編集で、項目ごと消える。
#[test]
fn a_mapping_that_went_with_its_track_is_in_both_answers() {
    let mut app = App::new(Session::demo(), |_| {});
    let mut edit = |command: Command| app.execute(&dispatch(command)).expect("edit");
    edit(Command::MappingAdd {
        source: "1/cc/7".parse().expect("source"),
        target: "track_mix/1/pan".parse().expect("target"),
    });
    let removed = edit(Command::TrackRemove { track: 1.into() });
    let told = serde_json::json!([{
        "source": { "input": null, "channel": 1, "control": { "cc": 7 } },
        "target": { "type": "track_mix", "track": 7, "param": "pan" },
        "track": "Kick",
        "name": null,
    }]);
    let shown = serde_json::to_value(aoto_app::response(&Ok(removed))).expect("json");
    assert_eq!(shown["ok"]["dropped_mappings"], told);
    let undone = edit(Command::Undo);
    let shown = serde_json::to_value(aoto_app::response(&Ok(undone))).expect("json");
    assert!(shown["ok"].is_object() && shown["ok"].get("dropped_mappings").is_none());
}
