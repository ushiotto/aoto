//! 前回のプロジェクトを覚え、開き直す。

use std::fs::File;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aoto_file::{Disk, Files};
use aoto_props::Over;
use std::path::{Path, PathBuf};

use aoto_core::{Command, Project, Session};
use aoto_ipc::{Expected, NotReopened, Request, View, WhyNotReopened};

use super::answers::handle;
use super::audio_devices::mock::Mock;
use super::places::memory_from;
use super::preferences::Preferences;
use super::reopening::{Memory, Reopening, Start};
use super::{closing, jobs, AppState, Controller};

/// 覚えるファイルとプロジェクトを置くフォルダ。
struct Desk(aoto_cases::Folder);

impl Desk {
    fn new(name: &str) -> Self {
        Self(aoto_cases::Folder::new(&format!("reopen-{name}")))
    }

    fn memory(&self) -> Memory {
        Memory::at(Some(self.0.join("last-project.json")))
    }

    fn remembered(&self) -> String {
        std::fs::read_to_string(self.0.join("last-project.json")).unwrap_or_default()
    }

    /// テンポが `bpm` のプロジェクトを書く。
    fn project(&self, name: &str, bpm: f64) -> PathBuf {
        let path = self.0.join(name);
        let audio = Controller::new(Mock::default(), Preferences::nowhere(), || 0);
        let state = AppState::starting_from(Session::default(), audio, Err("none in this test"));
        let tempo = Request::dispatch(Command::TempoSet { bpm });
        for request in [tempo, save(&path)] {
            handle(&state, &request, jobs::From::Window).expect("the request");
        }
        path
    }

    /// 起動する。背景の仕事はない: 開き直すのは、テストが頼む。
    fn start(&self) -> (AppState, Option<Reopening>) {
        let start = self.memory().load();
        let audio = Controller::new(Mock::default(), Preferences::nowhere(), || 0);
        let state = AppState::starting_from(start.session(), audio, Err("none in this test"));
        state.with_memory(self.memory(), start)
    }

    /// 起動して、開き直しまで済ませる。
    fn started(&self) -> AppState {
        let (state, reopening) = self.start();
        if let Some(reopening) = reopening {
            let _ = state.reopen(reopening);
        }
        state
    }
}

fn run(state: &AppState, request: &Request) -> View {
    let view = handle(state, request, jobs::From::Window).expect("the request");
    // 本物では、決まった間隔で。
    state.remember();
    view.into_view()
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

fn save(path: &Path) -> Request {
    Request::Save {
        path: Some(path.to_owned()),
        overwrite: None,
        expected: Expected::NOTHING,
    }
}

fn why(state: &AppState) -> Option<WhyNotReopened> {
    state.app().view().not_reopened.map(|note| note.why)
}

#[test]
fn the_first_start_is_the_demo_and_after_that_the_project_of_last_time_comes_back() {
    let desk = Desk::new("comes-back");
    let night = desk.project("night.aoto", 91.0);
    let state = desk.started();
    assert_eq!(
        state.app().view().project.tempo_at_start(),
        Project::demo().tempo_at_start()
    );
    state.remember();
    assert_eq!(desk.remembered(), "", "見ただけでは、何も覚えない");
    run(&state, &open(&night));

    let state = desk.started();
    let view = state.app().view();
    assert_eq!((view.project.tempo_at_start(), view.dirty), (91.0, false));
    assert_eq!(view.path.as_deref(), night.to_str());
    // 開いただけ: 鳴らさず、Undo の段にもならない (1 段戻ると、ファイルの中の、いちばん新しい編集が戻る)。
    assert_eq!(view.runtime, aoto_core::Runtime::default());
    let view = run(&state, &Request::dispatch(Command::Undo));
    assert_eq!(view.path.as_deref(), night.to_str());
    assert_eq!(*view.project, Project::default());

    // 別名で保存したら、そちらを。
    let dawn = desk.0.join("dawn.aoto");
    run(&state, &save(&dawn));
    assert_eq!(desk.started().app().view().path.as_deref(), dawn.to_str());

    // ファイルのないプロジェクトで終えたら、空のプロジェクト。前のファイルでも、デモでもない。
    let state = desk.started();
    run(&state, &NEW);
    let view = desk.started().app().view();
    assert_eq!((view.path, view.not_reopened), (None, None));
    assert_eq!(*view.project, Project::default());
}

#[test]
fn a_project_changed_just_before_the_end_is_remembered_on_leaving() {
    let desk = Desk::new("leaving");
    let night = desk.project("night.aoto", 91.0);
    let state = desk.started();
    handle(&state, &open(&night), jobs::From::Cli).expect("open");
    closing::leave(&state);
    assert_eq!(desk.started().app().view().project.tempo_at_start(), 91.0);
}

#[test]
fn a_file_that_does_not_open_is_named_and_stays_remembered() {
    let desk = Desk::new("gone");
    let night = desk.project("night.aoto", 91.0);
    run(&desk.started(), &open(&night));
    let away = desk.0.join("away.aoto");
    std::fs::rename(&night, &away).expect("rename");

    let (state, reopening) = desk.start();
    let (told, request) = state
        .reopen(reopening.expect("to reopen"))
        .expect("a notice");
    let note = NotReopened {
        path: night.to_string_lossy().into_owned(),
        why: WhyNotReopened::Missing,
    };
    assert_eq!(told.not_reopened, Some(note.clone()));
    assert_eq!(request, Request::Show);
    assert_eq!(*state.app().view().project, Project::default());
    // 編集しても、取り消しても、やり直しても、残る。CLI の答えにも出る。
    for command in [
        Command::TempoSet { bpm: 99.0 },
        Command::Undo,
        Command::Redo,
    ] {
        let view = run(&state, &Request::dispatch(command));
        assert_eq!(view.not_reopened, Some(note.clone()));
        let aoto_ipc::Response::Ok(answer) = aoto_app::response(&Ok(view)) else {
            panic!("an answer");
        };
        assert_eq!(answer.not_reopened.as_deref(), Some(&note));
    }
    // 使う人は何も替えていないので、「ファイルがない」とは覚えない。落ちたことにもしない。
    closing::leave(&state);
    assert!(
        !desk.remembered().contains("opening"),
        "{}",
        desk.remembered()
    );
    std::fs::rename(&away, &night).expect("rename back");
    let state = desk.started();
    let view = state.app().view();
    assert_eq!(
        (view.project.tempo_at_start(), view.not_reopened),
        (91.0, None)
    );

    // 読めないものは、そのわけも。触らない。
    std::fs::write(&night, "not a project").expect("write");
    let state = desk.started();
    let Some(WhyNotReopened::Unreadable { detail }) = why(&state) else {
        panic!("{:?}", why(&state));
    };
    assert_ne!(detail, "");
    assert_eq!(std::fs::read(&night).expect("read"), b"not a project");
    // 保存すると、消える (替わったときと同じ)。
    let view = run(&state, &save(&desk.0.join("new.aoto")));
    assert_eq!(view.not_reopened, None);
}

#[test]
fn whatever_replaces_the_document_takes_the_line_away() {
    let desk = Desk::new("replaced");
    let night = desk.project("night.aoto", 91.0);
    let other = desk.project("other.aoto", 80.0);
    for request in [NEW, open(&other)] {
        run(&desk.started(), &open(&night));
        let hidden = desk.0.join("hidden");
        std::fs::rename(&night, &hidden).expect("rename");
        let state = desk.started();
        assert_eq!(why(&state), Some(WhyNotReopened::Missing));
        assert_eq!(run(&state, &request).not_reopened, None);
        std::fs::rename(&hidden, &night).expect("rename back");
    }
}

#[test]
fn a_start_that_ended_while_opening_is_not_repeated_until_somebody_opens_the_file() {
    let desk = Desk::new("interrupted");
    let night = desk.project("night.aoto", 91.0);
    run(&desk.started(), &open(&night));
    // 印は、開く前にディスクに届いている: 開くところで落ちたのと同じ。
    let text = desk.remembered().replace("}\n", ",\"opening\":true}\n");
    std::fs::write(desk.0.join("last-project.json"), text).expect("mark");
    for _ in 0..2 {
        let state = desk.started();
        assert_eq!(why(&state), Some(WhyNotReopened::Interrupted));
        assert_eq!(*state.app().view().project, Project::default());
        closing::leave(&state);
    }
    run(&desk.started(), &open(&night));
    assert_eq!(desk.started().app().view().project.tempo_at_start(), 91.0);
}

/// 答えないディスク: `night` の代わりに、名前つきパイプを置く。開く側は、書く側が来るまで待つ。
struct Stuck<'a> {
    night: &'a Path,
    real: PathBuf,
    door: PathBuf,
}

impl<'a> Stuck<'a> {
    fn new(desk: &Desk, night: &'a Path) -> Self {
        let [real, door] = ["real", "door"].map(|name| desk.0.join(name));
        std::fs::rename(night, &real).expect("rename");
        let made = std::process::Command::new("mkfifo").arg(night).status();
        assert!(made.expect("mkfifo").success());
        Self { night, real, door }
    }

    /// もとのファイルを戻して、待っている側に答える。返すものは、待っていた側が終わるまで持つ。
    fn answer(&self) -> std::fs::File {
        std::fs::rename(self.night, &self.door).expect("rename");
        std::fs::rename(&self.real, self.night).expect("rename");
        let mut both = std::fs::OpenOptions::new();
        // 読み書きの両方で開けば、待っている側がいなくても、ここは待たない。
        let writer = both.read(true).write(true).open(&self.door);
        writer.expect("the pipe")
    }
}

/// テストが途中で落ちても、待っている側を残さない (残すと、そのスレッドを待って、テストが終わらない)。
impl Drop for Stuck<'_> {
    fn drop(&mut self) {
        if self.real.exists() {
            let _ = std::os::fd::IntoRawFd::into_raw_fd(self.answer());
        }
    }
}

/// 印がディスクに付くまで待つ。
fn until_marked(desk: &Desk) {
    let began = std::time::Instant::now();
    while !desk.remembered().contains("\"opening\":true") {
        assert!(began.elapsed().as_secs() < 10, "{}", desk.remembered());
        std::thread::yield_now();
    }
}

#[test]
fn an_ordinary_end_while_the_disk_does_not_answer_is_no_crash() {
    let desk = Desk::new("quit");
    let night = desk.project("night.aoto", 91.0);
    run(&desk.started(), &open(&night));
    // 文書の錠が空いていても、だれかが持ったままでも。
    for busy in [false, true] {
        let stuck = Stuck::new(&desk, &night);
        let door = stuck.door.clone();
        let (state, reopening) = desk.start();
        std::thread::scope(|scope| {
            let stuck = stuck;
            let opening = scope.spawn(|| state.reopen(reopening.expect("to reopen")));
            until_marked(&desk);
            let held = busy.then(|| state.app());
            closing::leave(&state);
            drop(held);
            let again = Start::Reopen {
                path: night.clone(),
                interrupted: false,
            };
            assert_eq!(desk.memory().load(), again);
            assert!(!opening.is_finished());
            let _writer = stuck.answer();
            let _ = opening.join().expect("join");
        });
        std::fs::remove_file(door).expect("remove");
    }
    // 終わるところなら、もう印を付けず、開かない。
    let (state, reopening) = desk.start();
    closing::leave(&state);
    assert_eq!(state.reopen(reopening.expect("to reopen")), None);
    assert!(!desk.remembered().contains("opening"));
    assert_eq!(desk.started().app().view().project.tempo_at_start(), 91.0);
}

#[test]
fn while_the_disk_does_not_answer_the_mark_is_written_and_the_app_goes_on() {
    let desk = Desk::new("mark");
    let night = desk.project("night.aoto", 91.0);
    run(&desk.started(), &open(&night));
    let stuck = Stuck::new(&desk, &night);

    let (state, reopening) = desk.start();
    std::thread::scope(|scope| {
        let stuck = stuck;
        let opening = scope.spawn(|| state.reopen(reopening.expect("to reopen")));
        until_marked(&desk);
        // 待っているあいだも、アプリは答える。
        assert_eq!(run(&state, &Request::Show).path, None);
        assert!(!opening.is_finished());
        let _writer = stuck.answer();
        assert!(opening.join().expect("join").is_some());
    });
    assert_eq!(state.app().view().project.tempo_at_start(), 91.0);
    assert!(!desk.remembered().contains("opening"));

    // 印を書けなければ、開かない。
    std::fs::remove_file(desk.0.join("last-project.json")).expect("remove");
    let blocked = Memory::at(Some(night.join("last-project.json")));
    let audio = Controller::new(Mock::default(), Preferences::nowhere(), || 0);
    let state = AppState::starting_from(Session::default(), audio, Err("none in this test"));
    let start = Start::Reopen {
        path: night,
        interrupted: false,
    };
    let (state, reopening) = state.with_memory(blocked, start);
    let _ = state.reopen(reopening.expect("to reopen"));
    assert!(matches!(why(&state), Some(WhyNotReopened::Unmarked { .. })));
}

#[test]
fn work_that_began_before_the_file_opened_is_kept() {
    let desk = Desk::new("overtaken");
    let night = desk.project("night.aoto", 91.0);
    run(&desk.started(), &open(&night));

    // 編集していた: 残して、そう言う。
    let (state, reopening) = desk.start();
    run(&state, &Request::dispatch(Command::TempoSet { bpm: 99.0 }));
    assert!(state.reopen(reopening.expect("to reopen")).is_some());
    assert_eq!(state.app().view().project.tempo_at_start(), 99.0);
    assert_eq!(why(&state), Some(WhyNotReopened::Edited));

    // もう別の文書: 何も言わず、覚えたものも、そちらのまま。
    let (state, reopening) = desk.start();
    run(&state, &NEW);
    assert_eq!(state.reopen(reopening.expect("to reopen")), None);
    assert_eq!(why(&state), None);
    assert!(
        desk.remembered().contains("untitled"),
        "{}",
        desk.remembered()
    );
}

/// 着いたと言う口と、放されるまで待つ口。
type Stop = (Sender<()>, Receiver<()>);

/// 頼まれたら、次にファイルを開くところで止まるディスク。
#[derive(Clone, Default)]
struct Door(Arc<Mutex<Option<Stop>>>);

aoto_props::files!(Door);
impl Over for Door {
    fn open_file(&self, path: &Path) -> std::io::Result<File> {
        let stop = self.0.lock().expect("lock").take();
        if let Some((here, freed)) = stop {
            let _ = here.send(());
            let _ = freed.recv_timeout(DEADLINE);
        }
        Disk.open_file(path)
    }
}

/// テストが、来ないものを待っているとみなすまで。
const DEADLINE: Duration = Duration::from_secs(60);

/// 前回のプロジェクトを読んでいるディスクが答えなくても、アプリはほかの依頼に答える。そのあいだの編集は残り、開き直さなかったと言う。
#[test]
fn work_that_began_while_the_file_was_being_read_is_kept() {
    let desk = Desk::new("hung");
    let night = desk.project("night.aoto", 91.0);
    run(&desk.started(), &open(&night));
    let (state, reopening) = desk.start();
    let door = Door::default();
    let files = door.clone();
    let state = state.with(|app| app.with_files(files));
    let ((here, arrived), (free, freed)) = (channel(), channel());
    *door.0.lock().expect("lock") = Some((here, freed));
    std::thread::scope(|scope| {
        let opening = scope.spawn(|| state.reopen(reopening.expect("to reopen")));
        arrived.recv_timeout(DEADLINE).expect("it reads the file");
        run(&state, &Request::dispatch(Command::TempoSet { bpm: 99.0 }));
        assert!(!opening.is_finished());
        drop(free);
        assert!(opening.join().expect("joined").is_some());
    });
    assert_eq!(state.app().view().project.tempo_at_start(), 99.0);
    assert_eq!(why(&state), Some(WhyNotReopened::Edited));
}

#[test]
fn a_memory_that_cannot_be_read_starts_empty() {
    let desk = Desk::new("unread");
    for text in [
        "",
        "{}",
        "{\"format\":\"aoto-last-project\",\"version\":2,\"project\":\"untitled\"}",
        "{\"format\":\"aoto-preferences\",\"version\":1,\"project\":\"untitled\"}",
    ] {
        std::fs::write(desk.0.join("last-project.json"), text).expect("write");
        assert_eq!(desk.memory().load(), Start::Untitled, "{text}");
    }
    assert_eq!(Memory::default().load(), Start::First);
}

#[test]
fn the_memory_lies_beside_the_preferences_that_are_used() {
    let at = |chosen: Option<&str>, preferences: Option<&str>| {
        memory_from(
            chosen.map(Into::into),
            preferences.map(Into::into),
            Some("/config".into()),
        )
    };
    assert_eq!(at(None, None), Some("/config/last-project.json".into()));
    assert_eq!(
        at(None, Some("/t/p.json")),
        Some("/t/last-project.json".into())
    );
    assert_eq!(
        at(Some("/m.json"), Some("/t/p.json")),
        Some("/m.json".into())
    );
    assert_eq!(memory_from(None, None, None), None);
}
