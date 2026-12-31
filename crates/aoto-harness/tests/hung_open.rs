//! 音声ファイルのフォルダを開くことが、OS の呼び出しの中でほんとうに止まっているとき、だれが待たされるか。
//!
//! 依頼 1 つが錠の中で開く回数は `aoto-app/tests/assets/opens.rs`。

#![cfg(test)]

use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aoto_app::App;
use aoto_core::{Command, Session};
use aoto_file::{Dir, Disk, Files, Which};
use aoto_ipc::{Expected, Request};
use aoto_props::Over;

const ANY: Expected = Expected::NOTHING;
/// テストが、来ないものを待っているとみなすまで。
const DEADLINE: Duration = Duration::from_secs(120);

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
        let stop = self.0.lock().expect("lock").take();
        if let Some((here, freed)) = stop {
            let _ = here.send(());
            let _ = freed.recv();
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

/// 開くところで止まるディスクでは、ふだんの依頼 (編集・停止・見るだけ) も、開けるまで返らない。
///
/// **そうではなくする** (#482)。
#[test]
fn an_open_that_does_not_return_holds_up_every_request() {
    let folder = aoto_cases::Folder::new("hung-open");
    let door = Door::default();
    let mut app = song(&folder, &door);
    for request in [
        Request::dispatch(Command::TempoSet { bpm: 99.0 }),
        Request::dispatch(Command::TransportStop),
        Request::Show,
    ] {
        let (arrived, free) = door.shut();
        std::thread::scope(|scope| {
            let app = &mut app;
            let asking = scope.spawn(|| drop(app.execute_apart(&request)));
            let held = arrived.recv_timeout(DEADLINE);
            assert!(held.is_ok() && !asking.is_finished(), "{request:?}");
            drop(free);
        });
    }
}
