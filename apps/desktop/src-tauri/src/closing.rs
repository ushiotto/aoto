//! 窓を閉じる・アプリを終える道のうち、アプリ本体が受け持つところ。
//!
//! - **画面に尋ねる** ([`ask_to_close`])。閉じてよいかを決めるのは画面 (`apps/desktop/src/logic/close.ts`)。
//!   画面が受け取ったと言わなければ ([`ACKNOWLEDGE_LIMIT`] まで待つ)、画面は固まっている: ネイティブのダイアログで、
//!   もう一度試す・キャンセル・それでも終了を選んでもらう。勝手には終えない。
//! - **終える** ([`end_the_process`])。終える依頼 (`Request::Quit`) が通ったときだけ。通ったあとの変更は `App` が断るので、
//!   この道を始めるのは、通った依頼 1 つにつき 1 度。
//! - **尋ねずに終わる道** ([`leave`])。Dock の「終了」とログアウトは、macOS が `terminate:` をアプリに送る。それを延ばせる
//!   入口 (`applicationShouldTerminate:`) を、tao 0.38 も Tauri 2.13 も出していない (届くのは、もう止められない
//!   `applicationWillTerminate:` = `RunEvent::Exit`)。だから、ここでは尋ねず、**復旧用の記録を消さずに書き出す**:
//!   保存していない作業は、次の起動が「前の起動の作業」として並べる。

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aoto_ipc::Protection;
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

use super::{report, AppState};

/// 窓を閉じる・アプリを終える操作を、画面に知らせるイベントの名前。
pub const CLOSE_REQUESTED: &str = "close_requested";
/// 画面が、[`CLOSE_REQUESTED`] を受け取ったと答えるイベントの名前。
pub const CLOSE_ACKNOWLEDGED: &str = "close_acknowledged";

/// 画面が受け取ったと答えるのを待つ、いちばん長い時間。受け取るだけなので、ふつうは数ミリ秒。
const ACKNOWLEDGE_LIMIT: Duration = Duration::from_secs(3);

/// 終える前に、ほかの接続の応答が片づくのを待つ、いちばん長い時間。
const DRAIN_LIMIT: Duration = Duration::from_secs(1);

/// 終えると頼んでから、プロセスがまだ動いていたら、終えられなかったとみなすまでの時間。
const EXIT_LIMIT: Duration = Duration::from_secs(5);

/// 終わる途中で、文書の錠を待つ、いちばん長い時間。
const LOCK_LIMIT: Duration = Duration::from_secs(2);

/// 終わる前に、やめた仕事が書きかけを片づけるのを待つ、いちばん長い時間。
const JOB_LIMIT: Duration = Duration::from_secs(2);

/// 画面が、閉じる知らせに答えているか。
#[derive(Debug, Default)]
pub struct Watch {
    /// 画面に尋ねた回数。
    asked: u64,
    /// そのうち、片づいたもの (画面が受け取った、ネイティブのダイアログで選んだ)。
    settled: u64,
    /// ネイティブのダイアログが出ているか。
    offering: bool,
}

impl Watch {
    /// 画面に尋ねる。返すのは、[`Watch::overdue`] に渡す番号。ネイティブのダイアログが出ているあいだは `None` (尋ねない)。
    pub fn ask(&mut self) -> Option<u64> {
        if self.offering {
            return None;
        }
        self.asked = self.asked.saturating_add(1);
        Some(self.asked)
    }

    /// 画面が受け取った。動いているので、それまでに尋ねたものは、どれも片づいている。
    pub fn acknowledge(&mut self) {
        self.settled = self.asked;
    }

    /// `asked` の期限が来た。ネイティブのダイアログを出すべきなら `true` (出したものとして扱う)。
    pub fn overdue(&mut self, asked: u64) -> bool {
        if self.offering || asked <= self.settled {
            return false;
        }
        self.offering = true;
        true
    }

    /// ネイティブのダイアログが閉じた。
    pub fn answered(&mut self) {
        self.offering = false;
        self.settled = self.asked;
    }
}

/// [`Watch`] を、Tauri の状態として置く入れ物。
#[derive(Default)]
pub struct Closing(Mutex<Watch>);

impl Closing {
    fn watch(&self) -> MutexGuard<'_, Watch> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 画面が受け取ったという答えを、聞きはじめる。
pub fn listen(handle: &tauri::AppHandle) {
    use tauri::Listener;
    let app = handle.clone();
    handle.listen(CLOSE_ACKNOWLEDGED, move |_| {
        app.state::<Closing>().watch().acknowledge();
    });
}

/// 窓を閉じてよいかを、画面に尋ねる。閉じるかどうかは、画面が終える依頼を送って決める。
/// 画面が受け取らなければ、ネイティブのダイアログで尋ねる。
pub fn ask_to_close(handle: &tauri::AppHandle) {
    let Some(asked) = handle.state::<Closing>().watch().ask() else {
        return;
    };
    if let Err(e) = handle.emit(CLOSE_REQUESTED, ()) {
        report(format_args!("could not ask the window to close: {e}"));
    }
    let app = handle.clone();
    spawn("aoto-close-watch", move || {
        std::thread::sleep(ACKNOWLEDGE_LIMIT);
        if app.state::<Closing>().watch().overdue(asked) {
            offer(&app);
        }
    });
}

pub const RETRY: &str = "もう一度試す";
pub const QUIT_ANYWAY: &str = "それでも終了";
pub const CANCEL: &str = "キャンセル";

/// 固まった画面について、選んだこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Retry,
    QuitAnyway,
    Cancel,
}

/// ダイアログの答え。終えるのは、そのボタンを押したときだけ。
pub fn choice_of(pressed: &MessageDialogResult) -> Choice {
    match pressed {
        MessageDialogResult::Custom(label) if label == RETRY => Choice::Retry,
        MessageDialogResult::Custom(label) if label == QUIT_ANYWAY => Choice::QuitAnyway,
        _ => Choice::Cancel,
    }
}

/// 固まった画面について尋ねる文。`state` は、保存していない変更があるかと、書き留められているか
/// (依頼が終わらず、読めなければ `None`)。
pub fn question(state: Option<&(bool, Protection)>) -> String {
    let work = match state {
        Some((false, _)) => String::new(),
        Some((true, Protection::Protected)) => {
            "\n\n保存していない変更は、復旧用の記録に残り、次の起動で取り戻せます。".to_owned()
        }
        Some((true, Protection::Degraded { reason } | Protection::Off { reason })) => {
            format!("\n\n保存していない変更は書き留められていないので、終了すると失われます ({reason})。")
        }
        None => "\n\n保存していない変更があるかは、分かりません。".to_owned(),
    };
    format!(
        "画面が応答しません。画面にまだ送っていない操作が残っているかは、ここからは分かりません \
         (残っていれば、終了すると失われます)。{work}"
    )
}

/// ネイティブのダイアログで、どうするかを選んでもらう。
fn offer(handle: &tauri::AppHandle) {
    let known = handle
        .state::<AppState>()
        .app_within(LOCK_LIMIT)
        .map(|app| (app.dirty(), app.protection()));
    let app = handle.clone();
    handle
        .dialog()
        .message(question(known.as_ref()))
        .title("aoto")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::YesNoCancelCustom(
            RETRY.to_owned(),
            QUIT_ANYWAY.to_owned(),
            CANCEL.to_owned(),
        ))
        .show_with_result(move |pressed| {
            app.state::<Closing>().watch().answered();
            match choice_of(&pressed) {
                Choice::Retry => ask_to_close(&app),
                // 終える依頼は送らない: 復旧用の記録は消えず、終わるときに書き出す ([`leave`])。
                Choice::QuitAnyway => end_the_process(&app),
                Choice::Cancel => {}
            }
        });
}

/// プロセスを終える。ほかの接続の応答が片づくのを [`DRAIN_LIMIT`] まで待ってから。
/// 待つのは別のスレッド: ここ (依頼を実行したスレッド・画面のスレッド) を止めない。
pub fn end_the_process(handle: &tauri::AppHandle) {
    let app = handle.clone();
    let started = spawn("aoto-exit", move || {
        // 終える依頼を通らずに来ることもある (「それでも終了」)。このあとは、録音も仕事も始まらない。
        for told in app.state::<AppState>().leave_lanes(LOCK_LIMIT) {
            super::jobs::tell(&app, told);
        }
        if let Some(Some(server)) = app
            .try_state::<Option<aoto_ipc::Server>>()
            .as_deref()
            .map(Option::as_ref)
        {
            let _ = server.drain(DRAIN_LIMIT);
        }
        // 終える依頼が通ったとき、進んでいる仕事はやめることになっている。書きかけを消し終えるのを待つ。
        // 間に合わなくても、次にそのフォルダへ書くときに片づく。
        // 録音も同じ: 届いたところまでを書き終えるのを待つ。間に合わなくても、テイクは残り、次の起動で取り戻せる。
        app.state::<AppState>().jobs_settle(JOB_LIMIT);
        exit_or_resume(&app.state::<AppState>(), || app.exit(0), EXIT_LIMIT);
    });
    if !started {
        // 終えられないので、終えると決めていたのを取り消す。
        handle.state::<AppState>().app().resume();
    }
}

/// `exit` でプロセスを終える。`limit` たってもここが動いていたら、終えられなかった: また依頼を受ける状態に戻す
/// (保存していない変更があれば、記録も始め直す。`App::resume`)。
pub fn exit_or_resume(state: &AppState, exit: impl FnOnce(), limit: Duration) {
    exit();
    std::thread::sleep(limit);
    state.app().resume();
    report(format_args!(
        "the app could not exit, so it takes requests again"
    ));
}

/// プロセスが終わる直前 (`RunEvent::Exit`)。どの道から終わるときも通る: 復旧用の記録を、消さずにディスクへ書き出す。
/// 前回のプロジェクトも、ここで覚え終える。終える依頼が通っていれば、記録はもうない。文書の錠を取れなければ、あきらめる (足した行は、もう OS に渡っている)。
pub fn leave(state: &AppState) {
    if let Some(mut app) = state.app_within(LOCK_LIMIT) {
        app.leave();
        drop(app);
        state.remember();
    }
    state.leave_reopening();
    state.jobs_settle(JOB_LIMIT);
}

/// スレッドを起こす。起こせたら `true`。
#[expect(
    clippy::disallowed_methods,
    reason = "閉じるときにだけ起き、ひとりで終わる"
)]
fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> bool {
    let started = std::thread::Builder::new().name(name.to_owned()).spawn(run);
    if let Err(e) = &started {
        report(format_args!("could not start {name}: {e}"));
    }
    started.is_ok()
}
