//! 音声ファイルのフォルダを開くことが、OS の呼び出しの中でほんとうに止まっているとき、だれが待たされるか。
//!
//! 依頼 1 つが錠の中で開く回数は `aoto-app/tests/assets/opens.rs`。

#![cfg(test)]

use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aoto_app::{App, Error, Order};
use aoto_core::{Command, Session};
use aoto_file::{Dir, Disk, Files, Which};
use aoto_ipc::{Expected, MidiExportOrder, MidiWhat, Request};
use aoto_props::Over;

const ANY: Expected = Expected::NOTHING;
/// テストが、来ないものを待っているとみなすまで。
const DEADLINE: Duration = Duration::from_secs(60);

/// 着いたと言う口と、放されるまで待つ口。
type Stop = (Sender<()>, Receiver<()>);

/// 頼まれたら、次にフォルダを開くところで止まるディスク。
#[derive(Clone, Default)]
struct Door(Arc<Mutex<Option<Stop>>>);

impl Door {
    /// 次に開くところを止める。返すのは、着いたと聞く口と、落とすと放すもの。
    fn shut(&self) -> (Receiver<()>, Sender<()>) {
        let ((here, arrived), (free, freed)) = (channel(), channel());
        *self.0.lock().expect("lock") = Some((here, freed));
        (arrived, free)
    }
}

aoto_props::files!(Door);
impl Over for Door {
    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
        // 復旧用のフォルダは、この Mac のディスクにある。
        let ours =
            matches!(which, Which::At(path) | Which::Exactly(path) if path.ends_with("recovery"));
        let stop = self.0.lock().expect("lock").take_if(|_| !ours);
        if let Some((here, freed)) = stop {
            let _ = here.send(());
            // 錠の中で開くように戻っても、いつまでも止まらず、落ちる。
            let _ = freed.recv_timeout(DEADLINE);
        }
        Disk.open_folder(which)
    }
}

/// 音を 1 つ使う、`dir` に保存したプロジェクト。
fn song(dir: &Path, door: &Door) -> App {
    let recovery = dir.join("recovery");
    let mut app = App::with_recovery_on(Session::default(), &recovery, door.clone(), |_| {});
    let sound = dir.join("kick.wav");
    std::fs::write(&sound, aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100])).expect("a sound");
    let save = Request::Save {
        path: Some(dir.join("one.aoto")),
        overwrite: None,
        expected: ANY,
    };
    let import = Request::AssetImport {
        path: sound,
        into: None,
        seen: None,
        expected: ANY,
    };
    for request in [save, import] {
        app.execute(&request).expect("done");
    }
    app
}

/// 開くところで止まるディスクでも、ふだんの依頼 (編集・停止・見るだけ) は、待たずに返る。待つのは、答えを取り出す者だけで、そのあいだも
/// アプリはほかの依頼を受ける。別のプロジェクトにも移れる。
#[test]
fn an_open_that_does_not_return_holds_up_only_its_own_answer() {
    let folder = aoto_cases::Folder::new("hung-open");
    let door = Door::default();
    let mut app = song(&folder, &door);
    let everyday = [
        Request::dispatch(Command::TempoSet { bpm: 99.0 }),
        Request::dispatch(Command::TransportStop),
        Request::Show,
    ];
    for request in &everyday {
        let (arrived, free) = door.shut();
        let answer = app.execute_apart(request);
        assert!(arrived.try_recv().is_err(), "under the lock: {request:?}");
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| answer.wait().expect("done").assets.len());
            arrived.recv_timeout(DEADLINE).expect("the look opens");
            for request in &everyday {
                drop(app.execute_apart(request));
            }
            assert!(!waiting.is_finished(), "{request:?}");
            drop(free);
            assert_eq!(waiting.join().expect("joined"), 1);
        });
    }
    let (arrived, free) = door.shut();
    let answer = app.execute_apart(&Request::Show);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| answer.wait().expect("shown").assets.len());
        arrived.recv_timeout(DEADLINE).expect("the look opens");
        let new = app.execute_apart(&Request::New { expected: ANY });
        assert_eq!(new.wait().expect("a new project").assets, []);
        drop(free);
        assert_eq!(waiting.join().expect("joined"), 1);
    });
}

/// 音のフォルダを使う仕事を始めても、そのドライブが答えなければ、待つのは仕事だけ。答えれば、仕事は終わる。
#[test]
fn a_job_on_a_drive_that_does_not_answer_holds_up_only_itself() {
    let folder = aoto_cases::Folder::new("hung-job");
    let another = folder.join("snare.wav");
    let sound = aoto_cases::wav(aoto_cases::Shape::MONO, &[2; 100]);
    std::fs::write(&another, sound).expect("a sound");
    let import = Request::AssetImport {
        path: another,
        into: None,
        seen: None,
        expected: ANY,
    };
    let door = Door::default();
    let (works, received) = channel();
    let mut app = song(&folder, &door).with_worker(works);
    let verify = Request::AssetVerify;
    let purge = Request::AssetPurge { expected: ANY };
    for (job, tempo) in [(import, 99.0), (verify, 98.0), (purge, 97.0)] {
        let (arrived, free) = door.shut();
        drop(app.execute_apart(&job));
        assert!(arrived.try_recv().is_err(), "under the lock: {job:?}");
        let work = received.try_recv().expect("the work");
        std::thread::scope(|scope| {
            let working = scope.spawn(|| work.run());
            arrived.recv_timeout(DEADLINE).expect("the job opens");
            for command in [Command::TempoSet { bpm: tempo }, Command::TransportStop] {
                drop(app.execute_apart(&Request::dispatch(command)));
            }
            assert!(!working.is_finished(), "{job:?}");
            drop(free);
            let finished = working.join().expect("joined");
            let view = app.execute(finished).expect("done");
            assert!((view.project.tempo_at_start() - tempo).abs() < f64::EPSILON);
        });
    }
}

/// 答えないドライブのプロジェクトを開いても、アプリはほかの依頼を受ける。そのあいだに編集したら、あとから読めても、替えない。
/// 鳴らす・止める・見るだけなら、替わる。
#[test]
fn an_open_on_a_drive_that_does_not_answer_holds_up_only_itself_and_loses_no_edit() {
    let folder = aoto_cases::Folder::new("hung-project");
    let door = Door::default();
    let mut app = song(&folder, &door);
    let save = Request::Save {
        path: None,
        overwrite: None,
        expected: ANY,
    };
    app.execute(&save).expect("saved");
    let open = Request::Open {
        path: folder.join("one.aoto"),
        expected: ANY,
    };
    let edit = Request::dispatch(Command::TempoSet { bpm: 99.0 });
    let stop = Request::dispatch(Command::TransportStop);
    for (meanwhile, replaced) in [(edit, false), (stop, true), (Request::Show, true)] {
        app.execute(&Request::New { expected: ANY }).expect("new");
        let before = app.document().id();
        let (arrived, free) = door.shut();
        let ahead = app.ahead(&open).expect("something to read");
        assert!(arrived.try_recv().is_err(), "under the lock");
        let fetched = std::thread::scope(|scope| {
            let reading = scope.spawn(|| ahead.read());
            arrived.recv_timeout(DEADLINE).expect("it reads");
            app.execute(&meanwhile).expect("the app answers");
            assert!(!reading.is_finished());
            drop(free);
            reading.join().expect("joined")
        });
        let answer = app.execute_apart(Order::with(&open, Some(fetched))).wait();
        if replaced {
            assert_eq!(answer.expect("opened").assets.len(), 1);
        } else {
            assert!(matches!(answer, Err(Error::Overtaken)));
            let tempo = app.document().session().project().tempo_at_start();
            assert!((tempo - 99.0).abs() < f64::EPSILON);
        }
        assert_eq!(app.document().id() != before, replaced, "{meanwhile:?}");
    }
}

/// 書き出す先・保存先のドライブが答えなくても、アプリは待たない: 見るのは、錠を取る前。
#[test]
fn a_target_on_a_drive_that_does_not_answer_holds_up_only_its_own_request() {
    let folder = aoto_cases::Folder::new("hung-target");
    let door = Door::default();
    let (works, received) = channel();
    let mut app = song(&folder, &door).with_worker(works);
    for command in [
        Command::TrackAdd { name: "T".into() },
        Command::SceneAdd { name: "S".into() },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "C".into(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        },
    ] {
        app.execute(&Request::dispatch(command)).expect("done");
    }
    let save = Request::Save {
        path: Some(folder.join("two.aoto")),
        overwrite: None,
        expected: ANY,
    };
    let midi = Request::MidiExport {
        order: MidiExportOrder {
            out: folder.join("song.mid"),
            what: MidiWhat::Clip {
                track: 1.into(),
                scene: 1.into(),
            },
        },
    };
    for (request, bpm) in [(midi, 99.0), (save, 98.0)] {
        let (arrived, free) = door.shut();
        let ahead = app.ahead(&request).expect("something to look at");
        assert!(arrived.try_recv().is_err(), "under the lock: {request:?}");
        let fetched = std::thread::scope(|scope| {
            let looking = scope.spawn(|| ahead.read());
            arrived.recv_timeout(DEADLINE).expect("it looks");
            let edit = Request::dispatch(Command::TempoSet { bpm });
            app.execute(&edit).expect("the app answers");
            assert!(!looking.is_finished());
            drop(free);
            looking.join().expect("joined")
        });
        // 始めるだけなら、もう何も開かない。
        let (arrived, free) = door.shut();
        drop(app.execute_apart(Order::with(&request, Some(fetched))));
        assert!(arrived.try_recv().is_err(), "at the start: {request:?}");
        drop(free);
        let finished = received.try_recv().expect("the work").run();
        app.execute(finished).expect("done");
    }
    assert!(folder.join("two.aoto").exists() && folder.join("song.mid").exists());
}

/// 答えないドライブのプロジェクトの作業も、見ずに取り戻すと頼めば、錠の中でドライブに触らずに取り戻せる。待つのは、音の様子を見る、その答えだけ。
#[test]
fn work_on_a_drive_that_does_not_answer_is_recovered_without_looking() {
    let folder = aoto_cases::Folder::new("hung-recover");
    let door = Door::default();
    let mut app = song(&folder, &door);
    app.execute(&Request::dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("an edit");
    drop(app);
    let recovery = folder.join("recovery");
    let mut app = App::with_recovery_on(Session::default(), &recovery, door.clone(), |_| {});
    let recover = Request::Recover {
        journal: app.view().recovery[0].journal,
        force: true,
        expected: ANY,
    };
    let (arrived, free) = door.shut();
    let fetched = app.ahead(&recover).expect("something to read").read();
    let answer = app.execute_apart(Order::with(&recover, Some(fetched)));
    assert!(arrived.try_recv().is_err(), "the drive was touched");
    let tempo = app.document().session().project().tempo_at_start();
    assert!((tempo - 99.0).abs() < f64::EPSILON);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| answer.wait().expect("recovered").assets.len());
        arrived.recv_timeout(DEADLINE).expect("the look opens");
        let edit = Request::dispatch(Command::TempoSet { bpm: 98.0 });
        drop(app.execute_apart(&edit));
        assert!(!waiting.is_finished());
        drop(free);
        assert_eq!(waiting.join().expect("joined"), 1);
    });
}
