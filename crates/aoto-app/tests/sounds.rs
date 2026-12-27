//! 音のフォルダの依頼。文書を変えず、頼まれないかぎり何も調べない。
//! 答えないフォルダで仕事が止まったときのことは、`aoto-harness/tests/hung_scan.rs`。

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};

use aoto_app::{App, Error, ProjectFile, Scan, Scanner, SoundHome, Stopped};
use aoto_core::Session;
use aoto_file::sounds::SoundError;
use aoto_file::{AssetError, FileError};
use aoto_ipc::{
    Expected, FailureKind, Request, SoundFolderState, SoundIndex, SoundQuery, SoundReport,
    SoundSkip, View,
};

const ANY: Expected = Expected::NOTHING;

struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("aoto-sounds-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(dir.join("Samples")).expect("dir");
        let dir = std::fs::canonicalize(dir).expect("real");
        let workspace = Self { dir };
        workspace.sound("Kick.wav", 50);
        workspace.sound("Snare.wav", 60);
        workspace
    }

    fn samples(&self) -> PathBuf {
        self.dir.join("Samples")
    }

    /// 音 `name` を、`frames` フレームで置く。
    fn sound(&self, name: &str, frames: u8) -> PathBuf {
        let mut out = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\0\0\0".to_vec();
        out[4] += frames * 2;
        out[40] = frames * 2;
        out.resize(out.len() + usize::from(frames) * 2, 7);
        let path = self.samples().join(name);
        std::fs::write(&path, out).expect("wav");
        path
    }

    fn home(&self) -> SoundHome {
        SoundHome::at(&self.dir.join("app"))
    }

    fn app(&self) -> App {
        App::with_recovery(Session::demo(), &self.dir.join("recovery"), |_| {})
            .with_sounds(Ok(self.home()))
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 索引のいちばん前の音の、波形の絵の依頼。
fn outline(app: &mut App) -> Request {
    let found = run(app, &search(""));
    let page = report(&found).page.as_ref().expect("a page");
    let first = page.sounds.first().expect("a sound");
    Request::SoundOutline {
        path: first.path.clone().into(),
        seen: first.seen.clone(),
    }
}

/// 波形の絵は、利用者のフォルダに触るので、調べるのと同じ列で進む: 取り込みや保存を止めず、調べているあいだは断る。
/// 取り込む前の絵は、取り込んで鳴らす音の絵と同じで、文書は何も変わらない。
#[test]
fn an_outline_goes_beside_the_other_jobs_and_changes_nothing() {
    let workspace = Workspace::new("outline");
    let (sender, scans) = channel();
    let mut app = workspace.app();
    run(&mut app, &add(&workspace.samples()));
    run(&mut app, &SCAN);
    let request = outline(&mut app);
    let mut app = app.with_scanner(Scans(sender));
    let document = app.document().clone();

    let begun = run(&mut app, &SCAN);
    let refused = app.execute(&request).expect_err("a scan goes on");
    assert!(matches!(refused, Error::ScanRunning { job } if Some(job) == begun.started));
    let scanned = scans.try_recv().expect("the scan").run();
    app.execute(scanned).expect("scanned");

    let begun = run(&mut app, &request);
    let job = begun.started.expect("a job");
    assert_eq!(begun.scan.map(|it| it.id), Some(job));
    // ほかの仕事は、そのあいだも始まって終わる。
    run(&mut app, &search("kick"));
    let drawn = scans.try_recv().expect("the outline").run();
    let view = app.execute(drawn).expect("drawn");
    let outline = report(&view).outline.as_ref().expect("an outline");
    assert_eq!(outline.shape.frames, 50);
    assert_eq!(outline.points.len(), 50);
    // 0x0707 は 1799。
    assert_eq!(outline.points[0], [54, 55]);
    assert_eq!(outline.not_kept, None);
    assert_eq!(report(&view).index, SoundIndex::Ready { sounds: 2 });
    assert_eq!(app.document(), &document);

    // やめたものは、やめたと答える。
    let job = run(&mut app, &request).started;
    run(&mut app, &Request::JobCancel { job });
    let drawn = scans.try_recv().expect("the outline").run();
    let error = app.execute(drawn).expect_err("cancelled");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Cancelled);

    let Request::SoundOutline { path, .. } = &request else {
        panic!("{request:?}");
    };
    std::fs::remove_file(path).expect("remove");
    run(&mut app, &request);
    let drawn = scans.try_recv().expect("the outline").run();
    let Err(Error::Job(error)) = app.execute(drawn) else {
        panic!("the sound is gone");
    };
    assert!(
        matches!(
            &*error,
            Error::File(FileError::Asset(AssetError::SoundGone { .. }))
        ),
        "{error}"
    );
}

struct Scans(Sender<Scan>);

impl Scanner for Scans {
    fn start(&mut self, scan: Scan) -> Result<(), String> {
        self.0.send(scan).map_err(|error| error.to_string())
    }
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

fn report(view: &View) -> &SoundReport {
    view.sounds.as_ref().expect("an answer about the sounds")
}

fn add(path: &Path) -> Request {
    Request::SoundFolderAdd {
        path: path.to_owned(),
        expected: ANY,
    }
}

const SCAN: Request = Request::SoundScan { expected: ANY };

fn search(words: &str) -> Request {
    Request::SoundSearch {
        query: SoundQuery {
            words: words.to_owned(),
            ..SoundQuery::default()
        },
        limit: None,
        after: None,
    }
}

/// 起動・ほかの依頼・足すだけでは、フォルダの中を見ない。
#[test]
fn nothing_is_scanned_until_it_is_asked_for() {
    let workspace = Workspace::new("quiet");
    let mut app = workspace.app();
    assert!(!workspace.dir.join("app").exists());
    let listed = run(&mut app, &Request::SoundFolders);
    assert_eq!(report(&listed).index, SoundIndex::Missing);
    assert!(
        !workspace.dir.join("app").exists(),
        "並べただけで、何かを作った"
    );
    let added = run(&mut app, &add(&workspace.samples()));
    let folder = &report(&added).folders[0];
    assert_eq!(folder.state, SoundFolderState::Unscanned);
    assert_eq!(folder.found, None);
    run(&mut app, &Request::New { expected: ANY });
    let mut again = workspace.app();
    let found = run(&mut again, &search(""));
    assert_eq!(report(&found).index, SoundIndex::Missing);
    assert_eq!(report(&found).page.as_ref().expect("a page").matched, 0);
    assert!(!workspace.dir.join("app/sounds.index").exists());
}

/// 音のフォルダの依頼は、文書を変えない。起動中のアプリがなくても、同じ設定と索引で実行できる。
#[test]
fn a_file_answers_the_same_as_the_app_and_is_never_written() {
    let workspace = Workspace::new("file");
    std::fs::write(workspace.samples().join("a.mp3"), "ID3").expect("mp3");
    let path = workspace.dir.join("song.aoto");
    let file = ProjectFile::at(&path).with_sounds(Ok(workspace.home()));
    let mut app = workspace.app();
    let before = app.view().revision;
    for request in [
        Request::SoundFolders,
        add(&workspace.samples()),
        SCAN,
        search("SNARE"),
    ] {
        file.answer(&request).expect("file");
    }
    let on_file = file.answer(&search("SNARE")).expect("file");
    let in_app = run(&mut app, &search("SNARE"));
    assert_eq!(on_file.sounds, in_app.sounds);
    let folder = &report(&in_app).folders[0];
    let found = folder.found.as_ref().expect("scanned");
    assert_eq!(found.sounds, 2);
    let left: Vec<_> = found.left_out.iter().map(|it| (it.why, it.count)).collect();
    assert_eq!(left, [(SoundSkip::OtherAudio, 1)]);
    let remove = Request::SoundFolderRemove {
        path: workspace.samples(),
        expected: ANY,
    };
    assert_eq!(report(&run(&mut app, &remove)).folders, []);
    assert!(!path.exists());
    assert_eq!((app.view().revision, app.view().dirty), (before, false));

    let mut without = App::new(Session::demo(), |_| {});
    for request in [Request::SoundFolders, SCAN, search("")] {
        let error = without.execute(&request).expect_err("no place");
        assert!(matches!(error, Error::NoSounds(_)));
    }
}

#[test]
fn a_sound_that_changed_or_went_away_is_refused_with_its_own_reason_and_changes_nothing() {
    let workspace = Workspace::new("import");
    let mut app = workspace.app();
    run(&mut app, &add(&workspace.samples()));
    run(&mut app, &SCAN);
    let found = run(&mut app, &search("kick"));
    let kick = report(&found).page.as_ref().expect("a page").sounds[0].clone();
    let path = PathBuf::from(&kick.path);
    let import = Request::AssetImport {
        path: path.clone(),
        slot: None,
        seen: Some(kick.seen),
        expected: ANY,
    };
    workspace.sound("Kick.wav", 20);
    let before = app.view();
    let error = app.execute(&import).expect_err("changed");
    assert!(matches!(
        error,
        Error::File(FileError::Asset(AssetError::SoundChanged { .. }))
    ));
    std::fs::remove_file(&path).expect("remove");
    let error = app.execute(&import).expect_err("gone");
    assert!(matches!(
        error,
        Error::File(FileError::Asset(AssetError::SoundGone { .. }))
    ));
    assert_eq!(app.view(), before);
}

#[test]
fn a_page_after_a_change_is_refused_as_stale() {
    let workspace = Workspace::new("stale");
    let mut app = workspace.app();
    run(&mut app, &add(&workspace.samples()));
    run(&mut app, &SCAN);
    let page = |after| Request::SoundSearch {
        query: SoundQuery::default(),
        limit: Some(1),
        after,
    };
    let first = run(&mut app, &page(None));
    let next = report(&first).page.as_ref().expect("a page").next.clone();
    assert!(next.is_some());
    run(&mut app, &page(next.clone()));
    workspace.sound("A.wav", 9);
    run(&mut app, &page(next.clone()));
    run(&mut app, &SCAN);
    let error = app.execute(&page(next)).expect_err("moved");
    assert!(matches!(error, Error::Sounds(SoundError::Moved)));
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Stale);
}

/// 始められない仕事は、進んでいることにならない。
#[test]
fn a_scan_that_cannot_be_started_is_not_running() {
    let workspace = Workspace::new("no-thread");
    let (sender, _) = channel();
    let mut app = workspace.app().with_scanner(Scans(sender));
    for _ in 0..2 {
        let error = app.execute(&SCAN).expect_err("no thread");
        assert!(matches!(error, Error::NoWorker(_)));
    }
    let stopped = Error::Cancelled {
        why: Stopped::Asked,
    };
    assert_eq!(aoto_app::refusal(&stopped).kind, FailureKind::Cancelled);
}
