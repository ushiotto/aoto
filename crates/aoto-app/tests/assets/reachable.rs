//! 何をどの順にしても、使われている音声が失われないこと (性質テスト)。
//!
//! 見るのは、ディスクのプロジェクトファイル・生きているセッション・復旧用の記録のどれかから指されている中身すべて
//! (履歴・やり直しの中のものも)。仕事は、始めてすぐ終わらせるほか、準備の前・あとで止めておき、そのあいだにほかの手を挟む。それが、その文書のフォルダにあるか、そこの隔離にあるかを、1 歩ごとに中身まで読んで確かめる。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver};

use aoto_app::{App, Document, Finished, Work};
use aoto_core::{asset_file_name, Command, Session};
use aoto_file::{Identify, Identity};
use aoto_ipc::Request;
use proptest::prelude::*;

use crate::studio::*;

const SONGS: [&str; 2] = ["one.aoto", "two.aoto"];
const SOURCES: [&str; 3] = ["kick.wav", "hat.wav", "snare.wav"];

#[derive(Debug, Clone)]
enum Step {
    Import(usize),
    /// 文書のフォルダにもうある音を、写さずに指す (`asset-add`)。仕事が置いて、まだ確定していないものも (1 つのセッションのときだけ)。
    Name(usize),
    Edit(u32),
    Undo,
    Redo,
    Save,
    SaveAs(usize),
    Open(usize),
    New,
    /// 次の `n` 回の書き込みのあと、空きがなくなる / 空きが戻る。
    Full(usize),
    Room,
    /// 後始末なしに落ちて、起動し直す。
    Crash,
    Recover,
    Discard,
    /// 終えて、やめる。
    QuitAndResume,
    /// 終えて、起動し直す。
    QuitAndStart,
    Purge,
    Restore,
    Collect(usize),
    /// 日がたつ (1 つのセッションのときだけ)。
    Days(usize),
    /// 次に始まる仕事は、すぐには進めない。
    Later,
    /// 止めてある仕事の、準備を進める / 確定する / やめる。
    Prepare,
    Commit,
    Cancel,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        5 => (0..SOURCES.len()).prop_map(Step::Import),
        3 => (0..SOURCES.len()).prop_map(Step::Name),
        2 => (60_u32..200).prop_map(Step::Edit),
        4 => Just(Step::Undo),
        2 => Just(Step::Redo),
        3 => Just(Step::Save),
        2 => (0..SONGS.len()).prop_map(Step::SaveAs),
        2 => (0..SONGS.len()).prop_map(Step::Open),
        1 => Just(Step::New),
        1 => (0_usize..12).prop_map(Step::Full),
        3 => Just(Step::Room),
        2 => Just(Step::Crash),
        3 => Just(Step::Recover),
        1 => Just(Step::Discard),
        1 => Just(Step::QuitAndResume),
        1 => Just(Step::QuitAndStart),
        4 => Just(Step::Purge),
        1 => Just(Step::Restore),
        1 => (0..SONGS.len()).prop_map(Step::Collect),
        1 => prop_oneof![Just(29_usize), Just(31)].prop_map(Step::Days),
        5 => Just(Step::Later),
        4 => Just(Step::Prepare),
        4 => Just(Step::Commit),
        1 => Just(Step::Cancel),
    ]
}

/// 起動 1 つと、その復旧用のフォルダ・ファイルシステム。
struct Seat {
    app: Option<App>,
    recovery: PathBuf,
    files: Dying,
    works: Receiver<Work>,
    later: bool,
    /// 止めてある仕事: 準備の前か、あと。
    waiting: Option<Work>,
    ready: Option<Finished>,
}

impl Seat {
    fn new(recovery: PathBuf) -> Self {
        let mut seat = Self {
            app: None,
            recovery,
            files: Dying::healthy(),
            works: channel().1,
            later: false,
            waiting: None,
            ready: None,
        };
        seat.start();
        seat
    }

    fn start(&mut self) {
        // 前の起動が、フォルダの排他を手放してから。
        self.app = None;
        self.waiting = None;
        self.ready = None;
        let (works, received) = channel();
        self.works = received;
        let files = self.files.clone();
        let app = App::with_recovery_on(Session::default(), &self.recovery, files, |_| {});
        self.app = Some(app.with_worker(works));
    }

    /// 止めてある仕事を、`Prepare` なら準備まで、`Commit` なら終わりまで進める。
    fn go_on(&mut self, step: &Step) -> bool {
        if let Some(work) = self.waiting.take() {
            self.ready = Some(work.run());
        }
        if matches!(step, Step::Prepare) {
            return self.ready.is_some();
        }
        let app = self.app.as_mut().expect("running");
        let Some(finished) = self.ready.take() else {
            return false;
        };
        let passed = app.execute(finished).is_ok();
        // 片付けは、決めてから、もう 1 度準備する。そのあいだにも、ほかの手が挟まる。
        self.waiting = self.works.try_recv().ok();
        passed
    }

    /// 通っても断られてもよい。通ったかを返す。
    fn run(&mut self, workspace: &Workspace, step: &Step) -> bool {
        let quit = Request::Quit {
            discard: true,
            expected: ANY,
        };
        let app = self.app.as_mut().expect("running");
        let journal = app.view().recovery.first().map(|pending| pending.journal);
        let request = match step {
            Step::Import(source) => import(workspace.at(SOURCES[*source])),
            Step::Name(source) => {
                let bytes = std::fs::read(workspace.at(SOURCES[*source])).expect("read");
                let folder = folder_of(app.document(), &self.recovery);
                if !folder.join(asset_file_name(&Identity::of(&bytes))).exists() {
                    return false;
                }
                dispatch(crate::placed::naming(&workspace.at(SOURCES[*source])))
            }
            Step::Edit(bpm) => dispatch(Command::TempoSet {
                bpm: f64::from(*bpm),
            }),
            Step::Undo => dispatch(Command::Undo),
            Step::Redo => dispatch(Command::Redo),
            Step::Save => save(None),
            Step::SaveAs(song) => save(Some(workspace.at(SONGS[*song]))),
            Step::Open(song) => open(workspace.at(SONGS[*song])),
            Step::New => Request::New { expected: ANY },
            Step::Purge => PURGE,
            Step::Restore => Request::AssetRestore {
                folder: None,
                expected: ANY,
            },
            Step::Collect(song) => Request::AssetCollect {
                folder: workspace.at(&format!("{}.assets", SONGS[*song])),
                expected: ANY,
            },
            Step::Recover | Step::Discard => {
                let Some(journal) = journal else { return false };
                if matches!(step, Step::Discard) {
                    Request::RecoveryDiscard {
                        journal,
                        expected: ANY,
                    }
                } else {
                    Request::Recover {
                        journal,
                        force: true,
                        expected: ANY,
                    }
                }
            }
            Step::Full(left) => {
                self.files.left.store(*left, Ordering::SeqCst);
                return true;
            }
            Step::Room => {
                self.files.left.store(usize::MAX, Ordering::SeqCst);
                return true;
            }
            Step::Days(days) => {
                self.files.days.fetch_add(*days, Ordering::SeqCst);
                return true;
            }
            Step::Later => {
                self.later = true;
                return true;
            }
            Step::Prepare | Step::Commit => return self.go_on(step),
            Step::Cancel => Request::JobCancel { job: None },
            Step::Crash => {
                self.start();
                return true;
            }
            Step::QuitAndResume => {
                let quit = app.execute(&quit).is_ok();
                app.resume();
                return quit;
            }
            Step::QuitAndStart => {
                let quit = app.execute(&quit).is_ok();
                self.start();
                return quit;
            }
        };
        let Ok(view) = app.execute(&request) else {
            return false;
        };
        if view.started.is_some() {
            self.waiting = Some(self.works.try_recv().expect("the work"));
            if !std::mem::take(&mut self.later) {
                let passed = self.go_on(&Step::Commit);
                return passed && (self.waiting.is_none() || self.go_on(&Step::Commit));
            }
        }
        true
    }
}

/// `folder` か、そこの隔離に、中身が `content` のファイルがあるか。
fn is_there(folder: &Path, content: &Identity) -> bool {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let batches = entries
        .map(|entry| entry.path())
        .filter(|path| path.is_dir());
    let mut places = batches.chain([folder.to_owned()]);
    places.any(|place| {
        let bytes = std::fs::read(place.join(asset_file_name(content)));
        bytes.is_ok_and(|bytes| Identity::of(&bytes) == *content)
    })
}

/// プロジェクトファイル `song` の音のフォルダ。
fn beside(song: &Path) -> PathBuf {
    let name = song.file_name().expect("name").to_string_lossy();
    song.with_file_name(format!("{name}.assets"))
}

/// 開いている文書の音のフォルダ。
fn folder_of(document: &Document, recovery: &Path) -> PathBuf {
    let staging = || recovery.join(format!("{}.assets", document.id()));
    document.path().map_or_else(staging, beside)
}

/// 指されているものすべて: どこから、どのフォルダの、どの中身を。
fn references(workspace: &Workspace, seats: &[Seat]) -> Vec<(String, PathBuf, BTreeSet<Identity>)> {
    let mut found = Vec::new();
    for song in SONGS {
        let path = workspace.at(song);
        if let Ok(session) = aoto_file::load(&path) {
            found.push((song.to_owned(), beside(&path), session.asset_contents()));
        }
    }
    for (index, seat) in seats.iter().enumerate() {
        let document = seat.app.as_ref().expect("running").document();
        let staging = |id: &str| seat.recovery.join(format!("{id}.assets"));
        let folder = folder_of(document, &seat.recovery);
        let contents = document.session().asset_contents();
        found.push((format!("session {index}"), folder, contents));
        for entry in std::fs::read_dir(&seat.recovery)
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if path
                .extension()
                .is_none_or(|extension| extension != "journal")
            {
                continue;
            }
            let Ok(work) = aoto_file::recovery::read(&path) else {
                continue;
            };
            let id = path
                .file_stem()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            let folder = work
                .origin
                .path
                .as_deref()
                .map_or_else(|| staging(&id), beside);
            found.push((
                format!("journal {id}"),
                folder,
                work.session.asset_contents(),
            ));
        }
    }
    found
}

fn check(workspace: &Workspace, seats: &[Seat], done: &[String]) -> Result<(), TestCaseError> {
    for (who, folder, contents) in references(workspace, seats) {
        for content in contents {
            prop_assert!(
                is_there(&folder, &content),
                "{} が使う {} が、{} にも隔離にもありません\n{}",
                who,
                content,
                folder.display(),
                done.join("\n")
            );
        }
    }
    Ok(())
}

fn play(
    workspace: &Workspace,
    seats: &mut [Seat],
    steps: &[(usize, Step)],
) -> Result<(), TestCaseError> {
    let mut done = Vec::new();
    for (seat, step) in steps {
        let seat = seat % seats.len();
        let passed = seats[seat].run(workspace, step);
        done.push(format!("{seat}: {step:?} -> {passed}"));
        check(workspace, seats, &done)?;
    }
    Ok(())
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// 1 つのセッション。日もたつので、期限の来たものを消すところまで。
    #[test]
    fn one_session_never_loses_audio_that_anything_uses(
        steps in prop::collection::vec((Just(0_usize), step()), 0..40),
    ) {
        let workspace = Workspace::new("reach-one");
        let mut seats = [Seat::new(workspace.at("recovery"))];
        play(&workspace, &mut seats, &steps)?;
    }

    /// 2 つのセッション (復旧用のフォルダは別か、同じ)。日はたたない: 見えない相手の記録は、隔離の 30 日が守る。相手の仕事が
    /// 置いて、まだ確定していない音を、手で指すこともしない: 取り下げる側からは見えない。
    #[test]
    fn two_sessions_never_lose_audio_that_either_uses(
        steps in prop::collection::vec((0_usize..2, step()), 0..40),
        shared in any::<bool>(),
    ) {
        let workspace = Workspace::new("reach-two");
        let second = if shared { "recovery" } else { "recovery-2" };
        let mut seats = [Seat::new(workspace.at("recovery")), Seat::new(workspace.at(second))];
        let steps: Vec<_> = steps
            .into_iter()
            .filter(|(_, step)| !matches!(step, Step::Days(_) | Step::Name(_)))
            .collect();
        play(&workspace, &mut seats, &steps)?;
    }
}
