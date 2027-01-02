//! 決まった間隔で進めるもの: 片づけの刻み・メーター・MIDI の入力・復旧用の記録の書き出し。どれも [`crate::background`] が起こす。

use std::time::{Duration, Instant};

use aoto_app::{MovingFeed, ProtectionWatch};
use aoto_ipc::{JobChange, Meters, Protection, Recording, RecordingChange, TakeResult};
use tauri::{AppHandle, Emitter, Listener, Manager};

use crate::answers::notify_window;
use crate::state::AppState;
use crate::{jobs, performing, report};

#[cfg(doc)]
use aoto_ipc::Request;

/// 待ちの計画を送り、戻ってきた計画を解放し、音声の流れの知らせを読む間隔。次の依頼を待たずに片づけ、
/// デバイスがいなくなったことなどに、依頼がなくても気づくためのもの。
pub const TICK_INTERVAL: Duration = Duration::from_millis(50);

/// 復旧用の記録に足した編集を、ディスクへ書き出す間隔。編集が続かないあいだに電源が切れても、
/// 失われるのは、この時間ぶんまで (編集が続くあいだは、`aoto_app::SYNC_EVERY` 個ごとにも書き出す)。
pub const JOURNAL_FLUSH_INTERVAL: Duration = Duration::from_secs(2);

/// 文書が替わったかを見て、前回のプロジェクトとして覚える間隔 ([`AppState::remember`])。終わるときにも覚える。
pub const REMEMBER_INTERVAL: Duration = Duration::from_millis(500);

/// 復旧用の記録を、1 度ディスクへ書き出す。守りの状態が変わったら、そのたびに 1 度だけ、画面と標準エラーに
/// 知らせる (依頼への答えには、いつも状態が出ている: `View.protection`。これは、依頼なしで変わったときのためのもの)。
pub fn flushing() -> impl FnMut(&AppHandle, &AppState) + Send {
    let mut watch = ProtectionWatch::START;
    let began = Instant::now();
    move |handle, state| {
        // 書いた下書きも、すぐあとの書き出しで、ディスクに届く。
        state.draft_the_performance(began.elapsed());
        let changed = watch.flush(&mut state.app());
        if let Some(change) = changed {
            match &change.protection {
                Protection::Protected => {
                    report(format_args!("unsaved work is journalled again"));
                }
                Protection::Degraded { reason } | Protection::Off { reason } => report(
                    format_args!("unsaved work is not being journalled: {reason}"),
                ),
            }
            if let Err(e) = handle.emit("protection_changed", change) {
                report(format_args!("could not notify the window: {e}"));
            }
        }
    }
}

/// 録音が変わっていれば、知らせる。ほかの編集で通し番号だけが進んでも、知らせない。
pub fn tell_recording<E>(
    feed: &mut jobs::Feed<(Option<Recording>, Option<Box<TakeResult>>)>,
    now: RecordingChange,
    send: impl FnOnce(RecordingChange) -> Result<(), E>,
) -> Result<(), E> {
    let RecordingChange {
        document,
        sequence,
        recording,
        take,
    } = now;
    let running = recording.is_some();
    feed.tell((recording, take), running, |(recording, take)| {
        send(RecordingChange {
            document,
            sequence,
            recording,
            take,
        })
    })
}

/// 刻み 1 回ぶん: 仕事と録音の進み、書いている線、位置を画面に知らせ、音声の片づけ ([`AppState::tick_audio`]) を進める。
pub fn ticking() -> impl FnMut(&AppHandle, &AppState) + Send {
    let mut feed = jobs::Feed::default();
    let mut recordings = jobs::Feed::default();
    let began = Instant::now();
    move |handle, state| {
        let now = {
            let app = state.app();
            JobChange {
                job: app.job(),
                scan: app.scan(),
                read: app.read(),
                export: app.export(),
                saving: app.saving(),
            }
        };
        let running = [&now.job, &now.scan, &now.read, &now.export]
            .into_iter()
            .any(Option::is_some)
            || now.saving.is_some();
        if let Err(e) = feed.tell(now, running, |now| handle.emit(jobs::JOB_CHANGED, now)) {
            report(format_args!("could not notify the window: {e}"));
        }
        let now = state.app().recording();
        if let Err(e) = tell_recording(&mut recordings, now, |change| {
            handle.emit(jobs::RECORDING_CHANGED, change)
        }) {
            report(format_args!("could not notify the window: {e}"));
        }
        for told in state.tend_lanes(began.elapsed()) {
            jobs::tell(handle, told);
        }
        let told = state.tend_performance();
        if let Some(Err(e)) =
            (told.change).map(|now| handle.emit(performing::PERFORMANCE_CHANGED, now))
        {
            report(format_args!("could not notify the window: {e}"));
        }
        if let Some(Err(e)) =
            (told.overdub).map(|now| handle.emit(performing::OVERDUB_CHANGED, now))
        {
            report(format_args!("could not notify the window: {e}"));
        }
        for (view, request) in told.views {
            notify_window(handle, view, request);
        }
        let (written, refused) = state.tend_writing();
        for (view, request) in written {
            notify_window(handle, view, request);
        }
        let moved = state.tick_audio();
        for change in refused.into_iter().chain(moved) {
            if let Err(e) = handle.emit("playhead_moved", change) {
                report(format_args!("could not notify the window: {e}"));
            }
        }
    }
}

/// MIDI の入力に届いたものを、画面に知らせる間隔と、つなぎ・抜きを調べる間隔 (その何回に 1 回か)。
pub const MIDI_INTERVAL: Duration = Duration::from_millis(100);
pub const MIDI_REFRESH_EVERY: u32 = 10;

/// MIDI の入力のつなぎ・抜きに応じ、状態が変わるたびに、画面に知らせる。弾いた音は、ここを通らない。
pub fn listening() -> impl FnMut(&AppHandle, &AppState) + Send {
    let mut turns = (0..MIDI_REFRESH_EVERY).cycle();
    move |handle, state| {
        let changed = {
            let mut midi = state.midi();
            if turns.next() == Some(0) {
                midi.refresh();
            }
            midi.changed()
        };
        if let Some(Err(e)) = changed.map(|status| handle.emit("midi_changed", status)) {
            report(format_args!("could not notify the window: {e}"));
        }
    }
}

/// 画面のメーターに、音の大きさを送る間隔 (1 秒に 20 回)。エンジンは少なくとも直近 0.4 秒のピークを出し続けるので、
/// この間隔で、1 サンプルのピークも見落とさない。
pub const METER_INTERVAL: Duration = Duration::from_millis(50);

/// 画面に最後に送ったメーター。変わったときにだけ送るためのもの (止まっているあいだは、何も流れない)。
#[derive(Default)]
pub struct MeterFeed {
    sent: Option<Meters>,
}

impl MeterFeed {
    /// いま送る値。窓が見えていなければ読まず、見えるようになったら、変わっていなくても 1 度送る。
    /// 読めなかったら (`None`) 何も送らない: 画面は、前の値のまま。
    pub fn next(&mut self, visible: bool, read: impl FnOnce() -> Option<Meters>) -> Option<Meters> {
        if !visible {
            self.sent = None;
            return None;
        }
        let now = read()?;
        if self.sent.as_ref() == Some(&now) {
            return None;
        }
        self.sent = Some(now.clone());
        Some(now)
    }
}

/// 線が動かしている値の知らせ ([`aoto_ipc::MovingChange`])。
pub const MOVING: &str = "moving";
/// 画面が、線が動かしている先の並びを頼む知らせ: 開いたとき・開き直したとき。答えは、次の [`MOVING`]。
pub const MOVING_WANTED: &str = "moving_wanted";

/// 画面が並びを頼むのを、聞きはじめる。
pub fn listen(handle: &AppHandle) {
    let app = handle.clone();
    handle.listen(MOVING_WANTED, move |_| {
        app.state::<AppState>().want_moving();
    });
}

/// 窓が見えているあいだ、メーターの値と、線が動かしている値を画面に送る。どちらも、刻みは同じ。メーターの値は CLI の `aoto --live meters` ([`Request::Meters`]) と同じ。
/// 読むだけで、文書も通し番号も音も変えない。プロジェクトは運ばない (1 秒に 20 回、曲ぜんぶを JSON にしない)。
pub fn metering() -> impl FnMut(&AppHandle, &AppState) + Send {
    let mut feed = MeterFeed::default();
    let mut moving = MovingFeed::default();
    move |handle, state| {
        let visible = handle.get_webview_window("main").is_some_and(|window| {
            window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false)
        });
        let now = feed.next(visible, || state.meters());
        if let Some(Err(e)) = now.map(|meters| handle.emit("meters", meters)) {
            report(format_args!("could not notify the window: {e}"));
        }
        let now = state.moving(&mut moving, visible);
        if let Some(Err(e)) = now.map(|change| handle.emit(MOVING, change)) {
            report(format_args!("could not notify the window: {e}"));
        }
    }
}
