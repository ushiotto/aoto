//! アプリが終わるまで続く背景の仕事。**起こすのは、ここだけ** (`clippy.toml` がほかの場所での `thread::spawn` を断る)。
//!
//! 形は 2 つ: 口に来たものを 1 つずつ片づける [`each`] と、繰り返す [`again`]。起動のときの 1 度だけのことは、1 つしか来ない口。足すときは、[`start`] に 1 行書く。
//! 仕事の中身は、それぞれのモジュールにある。
//!
//! 1 回ぶんが panic したら、**そこだけを捨てて、次へ進む** ([`falls`])。標準エラーに、仕事の名前と「went on」を書く (1・2・4… 回めだけ)。
//! 長い準備の中身 (取り込み・録音・書き出しなど) の panic は、`aoto-app` が受け止めて、その仕事の失敗にするので、ここまで来ない。
//! 捨てたものを、いつまでも待つ者はいない:
//!
//! - 記録の頭は、捨てられたら、待っている編集の答えを放す。
//! - 仕事 (取り込み・音のフォルダ・読む・探す・書き出す) は、アプリが手放してから確定する。画面も CLI も `job-status` で尋ね直し、
//!   「その仕事はない」と知る。
//! - サンプラーの音は読めていないまま残り、試し聞きは鳴らないまま残る。どちらも、次の頼みで始め直す。
//! - 録音は、締めくくりで panic しても、`aoto-app` が受け止めて「途中で壊れた録音」として終える。録れたところまでは残る。

mod falls;
#[cfg(test)]
mod tests;

use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Duration;

use aoto_app::{Exporting, Load, Read, Scan, Scribing, Search, Store, Work, Writing};
use tauri::{AppHandle, Manager};

use crate::answers::tell_window;
use crate::long_sounds::{self, LongSounds};
use crate::reopening::Reopening;
use crate::state::AppState;
use crate::{deck, feeds, jobs, previews};
use falls::Falls;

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
    pub saves: Receiver<Store>,
    /// 試し聞きの頼みがあることだけが届く (中身は `Controller` が持つ)。
    pub rung: Receiver<()>,
    /// 前回のプロジェクトを開き直すこと。なければ `None`。
    pub reopening: Option<Reopening>,
}

/// 背景の仕事をすべて起こす。[`AppState`] を `handle` に預けたあとで呼ぶ。
///
/// # Errors
///
/// スレッドを起こせなかったとき。
pub fn start(handle: &AppHandle, inbox: Inbox) -> std::io::Result<()> {
    use Pace::{Itself, StepFirst, WaitFirst};
    falls::hush_the_repeated();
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
    each(on, "saves", inbox.saves, |handle, _, store| {
        jobs::save_apart(handle, store);
    })?;
    each(on, "samples", inbox.loads, jobs::load_and_tell)?;
    let sounds = handle.state::<AppState>().audio().long_sounds();
    read_long_sounds(&sounds)?;
    let watch = WaitFirst(long_sounds::WATCH_INTERVAL);
    again(on, "long sounds watch", watch, move |_, _| {
        // 前のスレッドは、答えないドライブを待ったまま。代わりを起こす。
        if sounds.tend() {
            if let Err(e) = read_long_sounds(&sounds) {
                crate::report(format_args!("could not go on reading long sounds: {e}"));
            }
        }
    })?;
    each(on, "recorder", inbox.scribings, |_, state, scribing| {
        state.record_through(scribing);
    })?;
    // 1 度だけ: 送り手を手放すので、1 つ片づけたら終わる。
    let (reopen, reopenings) = std::sync::mpsc::channel();
    if let Some(reopening) = inbox.reopening {
        let _ = reopen.send(reopening);
    }
    drop(reopen);
    each(on, "reopening", reopenings, |handle, state, reopening| {
        if let Some((view, request)) = state.reopen(reopening) {
            tell_window(handle, view, request);
        }
    })?;
    let remember = WaitFirst(feeds::REMEMBER_INTERVAL);
    again(on, "memory", remember, |_, state| state.remember())?;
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

/// 少しずつ読む音を読むスレッドを、1 つ起こす。
fn read_long_sounds(sounds: &Arc<LongSounds>) -> std::io::Result<()> {
    let sounds = Arc::clone(sounds);
    spawn("long sounds", move || sounds.read())
}

/// `received` に来たものを、来た順に 1 つずつ `step` に渡し続ける。
fn each<T: Send + 'static>(
    handle: &AppHandle,
    name: &str,
    received: Receiver<T>,
    mut step: impl FnMut(&AppHandle, &AppState, T) + Send + 'static,
) -> std::io::Result<()> {
    let handle = handle.clone();
    let mut falls = Falls::of(name);
    spawn(name, move || {
        drain(&mut falls, received, |item| {
            step(&handle, &handle.state::<AppState>(), item);
        });
    })
}

/// 口が閉じるまで、来たものを `step` に渡す。`step` が panic したら、その 1 つを捨てて、次へ進む。
fn drain<T>(falls: &mut Falls, received: Receiver<T>, mut step: impl FnMut(T)) {
    for item in received {
        falls.guard(|| step(item));
    }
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
    let mut falls = Falls::of(name);
    spawn(name, move || {
        let step = || step(&handle, &handle.state::<AppState>());
        repeat(&mut falls, &pace, step, || true);
    })
}

/// 自分で待つ仕事 ([`Pace::Itself`]) が panic したあとの間。待つ前に panic し続けても、空回りしない。
const AFTER_A_FALL: Duration = Duration::from_millis(100);

/// `more` が続けると言うあいだ、`step` を繰り返す。`step` が panic しても、間を置いて、次へ進む。
fn repeat(falls: &mut Falls, pace: &Pace, mut step: impl FnMut(), mut more: impl FnMut() -> bool) {
    while more() {
        if let Pace::WaitFirst(time) = pace {
            std::thread::sleep(*time);
        }
        let done = falls.guard(&mut step);
        match pace {
            Pace::StepFirst(time) => std::thread::sleep(*time),
            Pace::Itself if !done => std::thread::sleep(AFTER_A_FALL),
            Pace::WaitFirst(_) | Pace::Itself => {}
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "背景の仕事を起こす、ただ 1 つの場所"
)]
fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    let thread = std::thread::Builder::new().name(format!("aoto {name}"));
    thread.spawn(run).map(drop)
}
