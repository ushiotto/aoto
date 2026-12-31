//! 画面からの依頼の答えを待つところ ([`answers::apart`])。ディスクが答えない依頼があっても、ほかの依頼は進む。

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aoto_file::{Dir, Files, Which};
use aoto_ipc::{Expected, FailureKind, Request};
use aoto_props::Over;

use super::answers::{apart, give};
use super::tests::state;

/// テストが、来ないものを待っているとみなすまで。
const DEADLINE: Duration = Duration::from_secs(60);

/// 着いたと言う口と、放されるまで待つ口。
type Stop = (Sender<()>, Arc<Mutex<Receiver<()>>>);

/// 頼まれているあいだ、フォルダを開くところで止まるディスク。
#[derive(Clone, Default)]
struct Door(Arc<Mutex<Option<Stop>>>);

impl Door {
    /// これからは、開くところで止まる。返すのは、着いたと聞く口と、落とすと放すもの。
    fn shut(&self) -> (Receiver<()>, Sender<()>) {
        let ((here, arrived), (free, freed)) = (channel(), channel());
        *self.0.lock().expect("lock") = Some((here, Arc::new(Mutex::new(freed))));
        (arrived, free)
    }
}

aoto_props::files!(Door);
impl Over for Door {
    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
        let stop = self.0.lock().expect("lock").clone();
        if let Some((here, freed)) = stop {
            let _ = here.send(());
            let _ = freed.lock().expect("lock").recv_timeout(DEADLINE);
        }
        aoto_file::Disk.open_folder(which)
    }
}

/// コアの数より多い依頼が、どれもディスクで止まっていても、頼んだスレッドも、次の依頼も待たない。放せば、どれも答える。
#[test]
fn requests_that_wait_for_the_disk_hold_up_neither_the_caller_nor_the_next_request() {
    let folder = aoto_cases::Folder::new("answers");
    let door = Door::default();
    let (state, _mock) = state();
    let files = door.clone();
    let state = Arc::new(state.with(|app| app.with_files(files)));
    let run = |request: Request| {
        let state = Arc::clone(&state);
        tauri::async_runtime::spawn(apart(move || give(&state, &request).map(drop)))
    };
    let wait = |request| tauri::async_runtime::block_on(run(request)).expect("joined");
    let sound = folder.join("kick.wav");
    std::fs::write(&sound, aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100])).expect("a sound");
    let save = Request::Save {
        path: Some(folder.join("one.aoto")),
        overwrite: None,
        expected: Expected::NOTHING,
    };
    let import = Request::AssetImport {
        path: sound,
        into: None,
        seen: None,
        expected: Expected::NOTHING,
    };
    for request in [save, import] {
        wait(request).expect("done");
    }

    let (arrived, free) = door.shut();
    let cores = std::thread::available_parallelism().map_or(8, usize::from);
    let stuck: Vec<_> = (0..=cores * 2).map(|_| run(Request::Show)).collect();
    for _ in &stuck {
        arrived
            .recv_timeout(DEADLINE)
            .expect("it looks at the disk");
    }
    // 次の依頼にも、スレッドがある。
    let (told, heard) = channel();
    let next = tauri::async_runtime::spawn(apart(move || {
        told.send(()).expect("told");
        Ok(())
    }));
    heard.recv_timeout(DEADLINE).expect("the next one runs");
    assert!(stuck.iter().all(|own| !own.inner().is_finished()));
    drop(free);
    tauri::async_runtime::block_on(async {
        next.await.expect("joined").expect("done");
        for own in stuck {
            own.await.expect("joined").expect("shown");
        }
    });
}

/// 途中で落ちた依頼は、結果の分からない依頼として答える: 画面は、読み直す。
#[test]
fn a_request_that_breaks_is_answered_as_unknown() {
    let broken = apart(|| -> Result<(), aoto_ipc::Refusal> { panic!("a test") });
    let refusal = tauri::async_runtime::block_on(broken).expect_err("broken");
    assert_eq!(refusal.kind, FailureKind::OutcomeUnknown);
}
