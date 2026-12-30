//! 復旧用の記録の頭 (文書のまるごと) を書くスレッド。
//!
//! 書くのは `app` の錠の外 ([`Writing::run`])。錠を取るのは、書き終えたものを渡すときだけ ([`aoto_app::App::journalled`])。
//! 待っている編集の答えがあるので、ほかの仕事 ([`crate::jobs`]) の後ろには並ばせない。
//! 書く途中で panic しても、待っている答えは放され (守りが弱まったと出る)、次の編集で、また書き始める。

use std::sync::mpsc::{Receiver, Sender};

use aoto_app::{Journalist, Writing};

use super::AppState;

struct Channel(Sender<Writing>);

impl Journalist for Channel {
    fn start(&mut self, writing: Writing) -> Result<(), String> {
        self.0.send(writing).map_err(|error| error.to_string())
    }
}

impl AppState {
    /// 記録の頭を、このあと [`crate::background`] が書くようにする。
    pub fn with_journalist(self) -> (Self, Receiver<Writing>) {
        let (writings, received) = std::sync::mpsc::channel();
        (
            self.with(|app| app.with_journalist(Channel(writings))),
            received,
        )
    }

    /// 記録の頭を 1 つ書いて、アプリに渡す。`app` の錠は、書き終えてから取る。
    pub fn journal_through(&self, writing: Writing) {
        let written = writing.run();
        self.app().journalled(written);
    }
}
