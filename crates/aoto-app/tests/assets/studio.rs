//! テストの道具: 作業フォルダ、依頼の書き方、途中で失敗するファイルシステム。

use std::ffi::OsStr;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aoto_app::{App, Work, Worker};
use aoto_core::{Command, Session};
use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Replace};
use aoto_ipc::{
    AssetReport, AssetStatus, Expected, ImportTarget, Request, SeveralOrder, Spread, View,
};

pub const ANY: Expected = Expected::NOTHING;

/// 16 bit モノラル 48 kHz の WAV。`seed` が違えば中身も違い、長さは同じ。
pub fn wav(seed: u8) -> Vec<u8> {
    let mut out = b"RIFF\x88\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x64\0\0\0".to_vec();
    out.resize(out.len() + 100, seed);
    out
}

pub struct Workspace {
    pub dir: PathBuf,
}

impl Workspace {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("aoto-assets-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("songs")).expect("dir");
        for (name, seed) in [("kick.wav", 1), ("hat.wav", 2), ("snare.wav", 3)] {
            std::fs::write(dir.join(name), wav(seed)).expect("wav");
        }
        std::fs::write(dir.join("broken.wav"), "RIFF").expect("broken");
        Self { dir }
    }

    pub fn at(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// 起動したアプリ。落ちるのは、後始末なしに捨てること。
    pub fn app(&self) -> App {
        App::with_recovery(Session::default(), &self.at("recovery"), |_| {})
    }

    pub fn app_on(&self, files: impl Files + Clone + Send + Sync + 'static) -> App {
        App::with_recovery_on(Session::default(), &self.at("recovery"), files, |_| {})
    }

    /// `dir` の中の、音声ファイルの数 (フォルダがなければ 0)。
    pub fn wavs(&self, dir: &str) -> usize {
        let entries = std::fs::read_dir(self.at(dir))
            .into_iter()
            .flatten()
            .flatten();
        entries
            .filter(|entry| entry.path().extension() == Some(OsStr::new("wav")))
            .count()
    }

    /// まだ保存していない文書の、音声ファイルのフォルダ (1 つだけあるとき)。
    pub fn staging(&self) -> PathBuf {
        let entries = std::fs::read_dir(self.at("recovery")).expect("list");
        let folders = entries.flatten().map(|entry| entry.path());
        let mut folders = folders.filter(|path| path.extension() == Some(OsStr::new("assets")));
        folders.next().expect("a staging folder")
    }

    /// 復旧用のフォルダにある、音声ファイルのフォルダの数。
    pub fn staged(&self) -> usize {
        let entries = std::fs::read_dir(self.at("recovery"))
            .into_iter()
            .flatten()
            .flatten();
        entries
            .filter(|entry| entry.path().extension() == Some(OsStr::new("assets")))
            .count()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 仕事を、手で進めるために取っておく。
pub struct Queue(pub Sender<Work>);

impl Worker for Queue {
    fn start(&mut self, work: Work) -> Result<(), String> {
        self.0.send(work).map_err(|error| error.to_string())
    }
}

pub fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

pub fn import(path: PathBuf) -> Request {
    Request::AssetImport {
        path,
        into: None,
        seen: None,
        expected: ANY,
    }
}

/// `files` を、まとめて取り込む。
pub fn import_several(files: Vec<PathBuf>, into: Option<Spread>) -> Request {
    Request::AssetsImport {
        order: SeveralOrder { files, into },
        expected: ANY,
    }
}

/// `path` を取り込んで、`track` の `scene` に置く。
pub fn import_to(path: PathBuf, track: usize, scene: usize) -> Request {
    let (track, scene) = (track.into(), scene.into());
    import_into(path, ImportTarget::Slot { track, scene })
}

pub fn import_into(path: PathBuf, into: ImportTarget) -> Request {
    Request::AssetImport {
        path,
        into: Some(into),
        seen: None,
        expected: ANY,
    }
}

pub fn locate(path: PathBuf, replace: bool) -> Request {
    Request::AssetLocate {
        asset: 1.into(),
        path,
        replace,
        expected: ANY,
    }
}

pub fn save(path: Option<PathBuf>) -> Request {
    Request::Save {
        path,
        overwrite: None,
        expected: ANY,
    }
}

pub fn open(path: PathBuf) -> Request {
    Request::Open {
        path,
        expected: ANY,
    }
}

pub fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: ANY,
        gesture: None,
    }
}

pub const PURGE: Request = Request::AssetPurge { expected: ANY };

/// 片付けの依頼への答え。
pub fn report(view: &View) -> &AssetReport {
    view.asset_report.as_deref().expect("a report")
}

/// 何が使われているかを言い切れないので、片付けを断ったのか。
pub fn is_not_purged(error: &aoto_app::Error) -> bool {
    matches!(
        error,
        aoto_app::Error::File(aoto_file::FileError::Asset(
            aoto_file::AssetError::NotPurged { .. }
        ))
    )
}

pub fn states(view: &View) -> Vec<AssetStatus> {
    view.assets.iter().map(|asset| asset.state).collect()
}

/// `app` の 1 番めの記録を取り戻す依頼。
pub fn recover_first(app: &App) -> Request {
    Request::Recover {
        journal: app.view().recovery[0].journal,
        force: false,
        expected: ANY,
    }
}

/// `at` 番めの操作から先は、何もせずに失敗する (プロセスが落ちた、空きがない)。
#[derive(Clone, Default)]
pub struct Dying {
    pub left: Arc<AtomicUsize>,
    /// 時計を、何日進めて見せるか。
    pub days: Arc<AtomicUsize>,
    /// 失敗するのは 1 度だけで、そのあとは、また通る。
    pub heals: bool,
    /// `heals` のとき、1 度めの失敗のあと、この回数だけ通って、もう 1 度だけ失敗する (0 なら、もう失敗しない)。
    pub again: Arc<AtomicUsize>,
}

impl Dying {
    /// 何も失敗しない。`left` を減らすと、そこから失敗する。
    pub fn healthy() -> Self {
        let files = Self::default();
        files.left.store(usize::MAX, Ordering::SeqCst);
        files
    }

    fn step(&self) -> std::io::Result<()> {
        let taken = |left: usize| left.checked_sub(1);
        let left = self
            .left
            .try_update(Ordering::SeqCst, Ordering::SeqCst, taken);
        if left.is_err() && self.heals {
            let again = self.again.swap(0, Ordering::SeqCst).checked_sub(1);
            self.left
                .store(again.unwrap_or(usize::MAX), Ordering::SeqCst);
        }
        left.map(drop)
            .map_err(|_| std::io::ErrorKind::StorageFull.into())
    }
}

impl Files for Dying {
    fn now(&self) -> SystemTime {
        let days = u64::try_from(self.days.load(Ordering::SeqCst)).expect("days");
        SystemTime::now() + Duration::from_secs(days * 86_400)
    }
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        self.step()?;
        Disk.create(dir, name, mode)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        self.step()?;
        Disk.write(file, bytes)
    }
    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.step()?;
        Disk.sync(file)
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        self.step()?;
        Disk.rename(dir, from, to, replace)
    }
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.step()?;
        Disk.sync_dir(dir)
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        self.step()?;
        Disk.relocate(from, name, to, new)
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.step()?;
        Disk.unlink(dir, name, permit)
    }
}
