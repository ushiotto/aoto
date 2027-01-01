//! 録っている演奏と、重ねて録っているノートを、画面に知らせる ([`App::performance_change`](aoto_app::App::performance_change)、
//! [`App::overdub_change`](aoto_app::App::overdub_change))。

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use aoto_ipc::{Numbered, OverdubChange, PerformanceChange, Request};

use super::AppState;

/// 演奏が替わったという知らせ。
pub const PERFORMANCE_CHANGED: &str = "performance_changed";
/// 重ねて録っているクリップに、弾き終えたノートが増えたという知らせ。
pub const OVERDUB_CHANGED: &str = "overdub_changed";
/// 画面が、全体を頼む知らせ: 開いたとき・開き直したとき・番号が飛んでいたとき。答えは、次の [`PERFORMANCE_CHANGED`] と
/// [`OVERDUB_CHANGED`]。
pub const PERFORMANCE_WANTED: &str = "performance_wanted";

/// 画面が、全体を頼んだか。
#[derive(Default)]
pub struct Wanted(AtomicBool);

/// 1 度の刻みで知らせるもの。この順に送る: 帯が届いてから、始まった・終わったことが届く。
#[derive(Default)]
pub struct Told {
    pub change: Option<PerformanceChange>,
    pub overdub: Option<OverdubChange>,
    pub views: Vec<(Numbered, Request)>,
}

impl AppState {
    pub fn want_the_performance(&self) {
        self.wanted.0.store(true, Ordering::Release);
    }

    /// 演奏の印を読む ([`aoto_app::App::tend_performance`])。
    pub fn tend_performance(&self) -> Told {
        let mut app = self.app();
        let told = app.tend_performance();
        // 録っていないあいだに頼まれたものは、答えるものがない (録り始めれば、はじめの知らせは全体)。
        let whole = self.wanted.0.swap(false, Ordering::AcqRel);
        let change = app.performance_change(whole);
        let noted = app.tend_notes();
        let overdub = app.overdub_change(whole);
        let views = app.number(told.into_iter().chain(noted).collect());
        drop(app);
        Told {
            change,
            overdub,
            views: (views.into_iter())
                .map(|(view, request)| (self.seeing.finish(view), request))
                .collect(),
        }
    }

    /// 録っている演奏の下書きを、復旧用の記録に書く時なら、書く ([`aoto_app::App::draft`])。作るあいだは、錠を放す。
    /// `now` は、アプリの時計。
    pub fn draft_the_performance(&self, now: Duration) {
        self.app().draft_notes(now);
        let drafting = self.app().draft(now);
        if let Some(drafting) = drafting {
            let drafted = drafting.build();
            self.app().keep_draft(drafted, now);
        }
    }
}

/// 画面が全体を頼むのを、聞きはじめる。
pub fn listen(handle: &tauri::AppHandle) {
    use tauri::{Listener, Manager};
    let app = handle.clone();
    handle.listen(PERFORMANCE_WANTED, move |_| {
        app.state::<AppState>().want_the_performance();
    });
}
