//! 復旧用の記録の頭 (文書のまるごと) を書くスレッド。
//!
//! 書くのは `app` の錠の外 ([`Writing::run`])。錠を取るのは、書き終えたものを渡すときだけ ([`aoto_app::App::journalled`])。
//! 待っている編集の答えがあるので、ほかの仕事 ([`crate::jobs`]) の後ろには並ばせない。
//! このスレッドが落ちても、待っている答えは放され (守りが弱まったと出る)、次の記録は編集の中で書かれる。

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Mutex, PoisonError};

use aoto_app::{Journalist, Writing};
use tauri::Manager;

use super::{AppState, Held};

struct Channel(Sender<Writing>);

impl Journalist for Channel {
    fn start(&mut self, writing: Writing) -> Result<(), String> {
        self.0.send(writing).map_err(|error| error.to_string())
    }
}

impl AppState {
    /// 記録の頭を、このあと [`keep_journalling`] が書くようにする。
    pub fn with_journalist(self) -> (Self, Receiver<Writing>) {
        let (writings, received) = std::sync::mpsc::channel();
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = app.with_journalist(Channel(writings));
        let app = Mutex::new(Held { app, numbers });
        (Self { app, ..self }, received)
    }

    /// 記録の頭を 1 つ書いて、アプリに渡す。`app` の錠は、書き終えてから取る。
    pub fn journal_through(&self, writing: Writing) {
        let written = writing.run();
        self.app().journalled(written);
    }
}

/// 記録の頭を書くスレッドを起こす。アプリが終わるまで、来たものを 1 つずつ書く。
pub fn keep_journalling(handle: tauri::AppHandle, writings: Receiver<Writing>) {
    std::thread::spawn(move || {
        for writing in writings {
            handle.state::<AppState>().journal_through(writing);
        }
    });
}
