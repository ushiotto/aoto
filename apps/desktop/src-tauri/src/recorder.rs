//! 録音を書くスレッド。届いた音を、短い間隔でディスクへ書き、終わったら `App::execute` に渡す。
//!
//! 書いているあいだ、`app` の錠は取らない: 取るのは、終わったものを渡すときだけ。録音は 1 度に 1 つ (決めるのは `App`) なので、
//! スレッドは 1 本で足りる。仕事 ([`crate::jobs`]) とは別のスレッドなので、長い取り込みも、録音を待たせない。

use std::sync::mpsc::{Receiver, SendError, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use aoto_app::{Scribe, Scribing};

use super::{AppState, Held};

/// 書く間隔。入力の列は 4 秒ぶんあるので、書き込みが多少止まっても、あふれない。
const STEP: Duration = Duration::from_millis(10);

struct Channel(Sender<Scribing>);

impl Scribe for Channel {
    fn start(&mut self, scribing: Scribing) -> Result<(), Box<Scribing>> {
        self.0
            .send(scribing)
            .map_err(|SendError(scribing)| Box::new(scribing))
    }
}

impl AppState {
    /// 録音を、このあと [`keep_recording`] が書くようにする。
    pub fn with_recorder(self) -> (Self, Receiver<Scribing>) {
        let (scribings, received) = std::sync::mpsc::channel();
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = app.with_scribe(Channel(scribings));
        let app = Mutex::new(Held { app, numbers });
        (Self { app, ..self }, received)
    }

    /// 録音 1 つを、終わりまで書いて渡す。クリップにする仕事があれば、ここから始まる。
    ///
    /// ここで返る失敗はない: 書けなかったことは、録音の結果 (`View.take`) に残る。
    pub fn record_through(&self, mut scribing: Scribing) {
        let started = Instant::now();
        while !scribing.step(started.elapsed()) {
            std::thread::sleep(STEP);
        }
        let recorded = scribing.finish();
        let done = self.app().execute_apart(recorded);
        if let Err(error) = done.wait() {
            super::report(format_args!("could not finish the recording: {error}"));
        }
    }
}

/// 録音を書くスレッドを起こす。アプリが終わるまで、来た録音を 1 つずつ書く。
pub fn keep_recording(handle: tauri::AppHandle, scribings: Receiver<Scribing>) {
    use tauri::Manager;
    std::thread::spawn(move || {
        for scribing in scribings {
            handle.state::<AppState>().record_through(scribing);
        }
    });
}
