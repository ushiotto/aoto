//! アプリが終わるまで続く背景の仕事。**起こすのは、ここだけ** (`clippy.toml` がほかの場所での `thread::spawn` を断る)。
//!
//! 形は 2 つ: 口に来たものを 1 つずつ片づける [`each`] と、繰り返す [`again`]。足すときは、[`start`] に 1 行書く。
//! 仕事の中身は、それぞれのモジュールにある。
//!
//! 1 回ぶんが panic したら、**そのスレッドだけがそこで終わり、ほかは続く**。起こし直しはせず、画面にも出ない (標準エラーに、
//! スレッドの名前つきで panic が出るだけ)。長い準備の中身 (取り込み・録音・書き出しなど) の panic は、`aoto-app` が受け止めて、
//! その仕事の失敗にするので、ここまで来ない。来たときに止まるもの:
//!
//! - 来たものを片づける仕事 ([`each`]) では、口が閉じ、次に頼んだところで、頼んだ側が「始められない」と知る。
//! - 繰り返す仕事 ([`again`]) は、それきり進まない。利用者の作業に関わるのは 2 つ: `journal flush` が止まると、続けて編集しない
//!   あいだの編集は、OS が書くまでディスクに届かず (`aoto_app::SYNC_EVERY` 個ごとの書き出しは続く)、演奏の下書きも書かれない。
//!   `tick` が止まると、録っている演奏の印と、つまみの動きを読む者がいなくなる。

use std::sync::mpsc::Receiver;
use std::time::Duration;

use aoto_app::{Exporting, Load, Read, Scan, Scribing, Search, Work, Writing};
use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::{deck, feeds, jobs, previews};

/// `App` が頼むものの届く口。仕事ごとに 1 つ。
pub struct Inbox {
    pub works: Receiver<Work>,
    pub writings: Receiver<Writing>,
    pub loads: Receiver<Load>,
    pub scribings: Receiver<Scribing>,
    pub scans: Receiver<Scan>,
    pub reads: Receiver<Read>,
    pub searches: Receiver<Search>,
    pub exports: Receiver<Exporting>,
    /// 試し聞きの頼みがあることだけが届く (中身は `Controller` が持つ)。
    pub rung: Receiver<()>,
}

/// 背景の仕事をすべて起こす。[`AppState`] を `handle` に預けたあとで呼ぶ。
///
/// # Errors
///
/// スレッドを起こせなかったとき。
pub fn start(handle: &AppHandle, inbox: Inbox) -> std::io::Result<()> {
    use Pace::{Itself, StepFirst, WaitFirst};
    let on = handle;
    each(on, "previews", inbox.rung, |_, state, ()| {
        previews::read_next(&state.audio);
    })?;
    each(on, "jobs", inbox.works, |handle, state, work| {
        jobs::tell(handle, state.work_through(work));
    })?;
    each(on, "journal head", inbox.writings, |_, state, writing| {
        state.journal_through(writing);
    })?;
    each(on, "sound scan", inbox.scans, |handle, state, scan| {
        jobs::tell(handle, state.scan_through(scan));
    })?;
    each(on, "sound read", inbox.reads, |handle, state, read| {
        jobs::tell(handle, state.read_through(read));
    })?;
    each(on, "search", inbox.searches, |handle, state, search| {
        jobs::tell(handle, state.search_through(search));
    })?;
    each(on, "export", inbox.exports, |handle, _, export| {
        jobs::export_behind(handle, export);
    })?;
    each(on, "samples", inbox.loads, jobs::load_and_tell)?;
    each(on, "recorder", inbox.scribings, |_, state, scribing| {
        state.record_through(scribing);
    })?;
    let flush = StepFirst(feeds::JOURNAL_FLUSH_INTERVAL);
    again(on, "journal flush", flush, feeds::flushing())?;
    let meter = WaitFirst(feeds::METER_INTERVAL);
    again(on, "meters", meter, feeds::metering())?;
    let midi = WaitFirst(feeds::MIDI_INTERVAL);
    again(on, "midi", midi, feeds::listening())?;
    again(on, "deck", Itself, deck::playing())?;
    let tick = WaitFirst(feeds::TICK_INTERVAL);
    again(on, "tick", tick, feeds::ticking())
}

/// `received` に来たものを、来た順に 1 つずつ `step` に渡し続ける。
fn each<T: Send + 'static>(
    handle: &AppHandle,
    name: &str,
    received: Receiver<T>,
    mut step: impl FnMut(&AppHandle, &AppState, T) + Send + 'static,
) -> std::io::Result<()> {
    let handle = handle.clone();
    spawn(name, move || {
        for item in received {
            step(&handle, &handle.state::<AppState>(), item);
        }
    })
}

/// 次の 1 回までの間の置き方。
enum Pace {
    /// 起きてすぐ 1 度。そのあと、終わるたびにこの時間を置く。
    StepFirst(Duration),
    /// この時間を置いてから 1 度。
    WaitFirst(Duration),
    /// 間は置かない: 仕事が、自分で待つ。
    Itself,
}

/// `step` を繰り返し続ける。
fn again(
    handle: &AppHandle,
    name: &str,
    pace: Pace,
    mut step: impl FnMut(&AppHandle, &AppState) + Send + 'static,
) -> std::io::Result<()> {
    let handle = handle.clone();
    let (before, after) = match pace {
        Pace::StepFirst(time) => (None, Some(time)),
        Pace::WaitFirst(time) => (Some(time), None),
        Pace::Itself => (None, None),
    };
    let wait = |time: Option<Duration>| {
        if let Some(time) = time {
            std::thread::sleep(time);
        }
    };
    spawn(name, move || loop {
        wait(before);
        step(&handle, &handle.state::<AppState>());
        wait(after);
    })
}

#[expect(
    clippy::disallowed_methods,
    reason = "背景の仕事を起こす、ただ 1 つの場所"
)]
fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    let thread = std::thread::Builder::new().name(format!("aoto {name}"));
    thread.spawn(run).map(drop)
}
