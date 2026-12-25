//! 既定の出力デバイスへのリアルタイム再生と、そこへ計画 (`RenderPlan`) を渡す口。
//!
//! ```text
//!  制御側 (App::execute の中の publish)            音声デバイスのコールバック
//!
//!  Feed::publish(&Document)
//!    Planner::plan ── 計画を作る (確保はここ)
//!    Sender::send ──────────▶ exchange ──────────▶ Renderer::fill
//!    (戻ってきた古い計画を解放) ◀────────────────────  Receiver::latest ─▶ Engine::render
//!                                                    (古い計画を返す。解放しない)
//!                                                 エラーのコールバック
//!                                                    Faults::refuse (鳴らせなかったノートを数えるだけ)
//!  音声用スレッド (流れを持ち続けるだけ)                Faults::record (種類ごとに数えるだけ)
//!    RECLAIM_INTERVAL ごとに Upkeep::tick                 │
//!      Sender::reclaim (待ちの計画を送り、戻ってきた計画を解放する)
//!      Faults::report ◀──────────────────────────────────┘ (ここで文にして、標準エラーに書く)
//! ```
//!
//! 音声デバイスのスレッドで動くのは [`Renderer::fill`] と [`Faults::record`] だけ。どちらも、待たず、確保せず、解放せず、
//! 書式化も I/O もしない (`tests.rs` が、`assert_no_alloc` の中で呼んで確かめる)。
//!
//! 受け渡しの決まり (速く送ったとき、列がいっぱいのとき、終わるとき) は `aoto_engine::exchange` の先頭のコメント。

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aoto_app::Document;
use aoto_core::SampleRate;
use aoto_engine::exchange::{exchange, Capacity, Receiver, Sender};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::voices::VOICES_PER_TRACK;
use aoto_engine::Engine;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::ErrorKind;

/// 1 回の render に渡す最大フレーム数 (作業用バッファの大きさ)。
pub const MAX_BLOCK_FRAMES: usize = 4096;

/// 音声スレッドの手もとに同時に置ける計画の数。コールバック 1 回のあいだに通る依頼がこれより多いと、
/// あふれたぶんは制御側で待ち、いちばん新しいものだけが次に送られる。
const PLAN_CAPACITY: Capacity = Capacity::of::<16>();

/// デバイスが開くまで (か、開けなかったとき) に仮定するサンプルレート。
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// 待ちの計画を送り、戻ってきた計画を解放し、たまったエラーを書く間隔。次の依頼を待たずに片づけるためのもの。
const RECLAIM_INTERVAL: Duration = Duration::from_millis(50);

/// 計画を送る口。制御側 (`publish`) と、片づけの刻み (音声用スレッド) が分け合う。
type SharedSender = Arc<Mutex<Sender<RenderPlan>>>;

fn lock(sender: &SharedSender) -> MutexGuard<'_, Sender<RenderPlan>> {
    // 持ったまま panic しても、送る口の中身は 1 操作単位で一貫している。
    sender.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 制御側と音声用スレッドが分け合う、サンプルレートの覚え書き。
#[derive(Debug, Default)]
struct Rates {
    /// デバイスのサンプルレート (Hz)。まだ分からなければ 0。
    device: AtomicU32,
    /// 最後に送った計画のサンプルレート (Hz)。まだ 1 つも送っていなければ 0。
    planned: AtomicU32,
}

/// 制御側の口。変更が通るたびに、計画を作って音声スレッドへ送る。
pub struct Feed {
    planner: Planner,
    sender: SharedSender,
    rates: Arc<Rates>,
}

/// 音声スレッドの側に渡すもの。
pub struct Output {
    receiver: Receiver<RenderPlan>,
    sender: SharedSender,
    rates: Arc<Rates>,
}

/// 受け渡しの口を作る。`Feed` は `App` の `publish` に、`Output` は [`start`] に渡す。
pub fn feed() -> (Feed, Output) {
    let (sender, receiver) = exchange(PLAN_CAPACITY);
    let sender = Arc::new(Mutex::new(sender));
    let rates = Arc::new(Rates::default());
    (
        Feed {
            planner: Planner::new(DEFAULT_SAMPLE_RATE),
            sender: Arc::clone(&sender),
            rates: Arc::clone(&rates),
        },
        Output {
            receiver,
            sender,
            rates,
        },
    )
}

impl Feed {
    /// `document` のいまの状態を鳴らす計画を作って、音声スレッドへ送る。待たない
    /// (`App` の `Mutex` を持ったまま呼ばれる)。古い計画は、音声スレッドが手放したあと、ここで解放する。
    ///
    /// 計画は、デバイスのサンプルレートで作る。まだ分かっていなければ [`DEFAULT_SAMPLE_RATE`] で作り、
    /// 分かったときに違っていれば、音声用スレッドがもう 1 度ここを呼ばせる ([`Upkeep::rate_determined`])。
    pub fn publish(&mut self, document: &Document) {
        let rate = match self.rates.device.load(Ordering::Acquire) {
            0 => DEFAULT_SAMPLE_RATE,
            rate => rate,
        };
        if self.planner.sample_rate() != SampleRate::clamped(rate) {
            self.planner = Planner::new(rate);
        }
        let session = document.session();
        let plan = self
            .planner
            .plan(document.generation(), session.project(), session.runtime());
        lock(&self.sender).send(plan);
        self.rates
            .planned
            .store(self.planner.sample_rate().hz(), Ordering::Release);
    }
}

impl Output {
    /// 音声スレッドが次に使う計画 (テスト用: デバイスを開かずに、届いたものを見る)。
    #[cfg(test)]
    pub fn latest(&mut self) -> Option<&RenderPlan> {
        self.receiver.latest()
    }

    /// 片づけの刻みを 1 度 (テスト用: アプリでは、音声用スレッドが [`RECLAIM_INTERVAL`] ごとに呼ぶ)。
    #[cfg(test)]
    pub fn reclaim(&mut self) {
        lock(&self.sender).reclaim();
    }

    /// `sample_rate` Hz・`channels` チャンネルのデバイスのための、音声スレッドの側 ([`Renderer`]) と、
    /// 音声用スレッドの側 ([`Upkeep`]) に分ける。確保は、ここで済ませる。
    pub fn open(self, sample_rate: u32, channels: usize) -> (Renderer, Upkeep) {
        let faults = Arc::new(Faults::default());
        (
            Renderer {
                receiver: self.receiver,
                engine: Engine::new(sample_rate),
                channels: channels.max(1),
                stereo: vec![0.0; MAX_BLOCK_FRAMES * 2],
                faults: Arc::clone(&faults),
                refused: 0,
            },
            Upkeep {
                sender: self.sender,
                rates: self.rates,
                faults,
            },
        )
    }
}

/// デバイスのデータのコールバックの中身。音声デバイスのスレッドで動く。
pub struct Renderer {
    receiver: Receiver<RenderPlan>,
    engine: Engine,
    /// デバイスのチャンネル数 (1 以上)。
    channels: usize,
    /// エンジンが書くステレオの作業用バッファ ([`MAX_BLOCK_FRAMES`] ぶん)。
    stereo: Vec<f32>,
    /// 鳴らせなかったノートの数を知らせる先。
    faults: Arc<Faults>,
    /// エンジンが数えた「鳴らせなかったノート」のうち、もう知らせたぶん。
    refused: u64,
}

impl Renderer {
    /// `data` (デバイスのチャンネル数で interleaved) を、次のフレームで埋める。
    ///
    /// 届いているうちでいちばん新しい計画を借りて鳴らす。待たず、確保せず、解放しない (古い計画は制御側へ返る)。
    /// まだ計画が 1 つも届いていなければ無音。`data` が [`MAX_BLOCK_FRAMES`] より長ければ、分けて書く
    /// (エンジンの出力は、ブロックの切り方によらない)。
    ///
    /// チャンネルの割り当て: 1 チャンネルなら左右の平均、2 チャンネル以上なら先頭の 2 つが左右で、残りは無音。
    ///
    /// エンジンが鳴らせなかったノート (同時に鳴らせる数を超えた横取りが続いたとき) があれば、数を [`Faults`] に足す
    /// (書くのは、音声用スレッドの刻み)。
    pub fn fill(&mut self, data: &mut [f32]) {
        let channels = self.channels;
        let plan = self.receiver.latest();
        for block in data.chunks_mut(MAX_BLOCK_FRAMES * channels) {
            let frames = block.len() / channels;
            // block は MAX_BLOCK_FRAMES 以下に切ってあるので、必ず取れる。
            let (Some(plan), Some(buf)) = (plan, self.stereo.get_mut(..frames * 2)) else {
                block.fill(0.0);
                continue;
            };
            self.engine.render(plan, buf);
            for (src, dst) in buf
                .as_chunks::<2>()
                .0
                .iter()
                .zip(block.chunks_exact_mut(channels))
            {
                for (c, sample) in dst.iter_mut().enumerate() {
                    *sample = if channels == 1 {
                        f32::midpoint(src[0], src[1])
                    } else {
                        src.get(c).copied().unwrap_or(0.0)
                    };
                }
            }
        }
        let refused = self.engine.census().rejected;
        if refused != self.refused {
            self.faults.refuse(refused.wrapping_sub(self.refused));
            self.refused = refused;
        }
    }

    /// エンジンが数えた、発音の出入り (テスト用)。
    #[cfg(test)]
    pub fn census(&self) -> aoto_engine::voices::Census {
        self.engine.census()
    }
}

/// 音声の流れのエラーの種類。数える枠の並び (最後は、ここにない種類のぶん)。
const FAULT_KINDS: [ErrorKind; 14] = [
    ErrorKind::Xrun,
    ErrorKind::DeviceBusy,
    ErrorKind::DeviceChanged,
    ErrorKind::DeviceNotAvailable,
    ErrorKind::HostUnavailable,
    ErrorKind::InvalidInput,
    ErrorKind::PermissionDenied,
    ErrorKind::RealtimeDenied,
    ErrorKind::ResourceExhausted,
    ErrorKind::StreamInvalidated,
    ErrorKind::UnsupportedConfig,
    ErrorKind::UnsupportedOperation,
    ErrorKind::BackendError,
    ErrorKind::Other,
];

/// 音声の流れのエラーと、エンジンが鳴らせなかったノートを、起きたスレッドでは数えるだけにして、あとで制御側が書くための置き場。
///
/// cpal は、エラーのコールバックを音声デバイスのスレッドから呼ぶことがある (処理が間に合わなかった知らせ
/// `ErrorKind::Xrun`)。そこで文を組み立てたり標準エラーに書いたりすると、標準エラーがふさがっているあいだ、
/// 音声スレッドが止まる。だから、コールバックがするのは種類ごとの数を 1 つ足すことだけ。
#[derive(Debug, Default)]
pub struct Faults {
    /// [`FAULT_KINDS`] と同じ並びの、まだ書いていないエラーの数。
    counts: [AtomicU32; FAULT_KINDS.len()],
    /// まだ書いていない、鳴らせなかったノートの数。
    refused: AtomicU64,
}

impl Faults {
    /// エラーのコールバックの中身。待たず、確保せず、解放せず、書式化も I/O もしない。
    ///
    /// 受け取るのは種類だけ: エラーの文 (あれば) は使わない。音声デバイスのスレッドから来るエラー (`Xrun`) は
    /// 文を持たないので、コールバックがエラーを捨てても解放は起きない。
    pub fn record(&self, kind: ErrorKind) {
        let index = FAULT_KINDS
            .iter()
            .position(|known| *known == kind)
            .unwrap_or(FAULT_KINDS.len() - 1);
        if let Some(count) = self.counts.get(index) {
            count.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// データのコールバックの中から: エンジンが、ノートを `count` 個鳴らせなかった。数えるだけ
    /// (待たず、確保せず、解放せず、書式化も I/O もしない)。
    pub fn refuse(&self, count: u64) {
        self.refused.fetch_add(count, Ordering::Relaxed);
    }

    /// 前に呼んでからたまったエラーを、種類ごとに 1 行ずつ `print` に渡す (制御側で呼ぶ)。
    /// 渡したぶんは消えるので、同じエラーが 2 度書かれることはない。
    pub fn report(&self, mut print: impl FnMut(std::fmt::Arguments<'_>)) {
        match self.refused.swap(0, Ordering::Relaxed) {
            0 => {}
            notes => print(format_args!(
                "audio: {notes} notes were not played (more than {VOICES_PER_TRACK} sounding voices \
                 of one track were replaced within 1 ms)"
            )),
        }
        for (kind, count) in FAULT_KINDS.iter().zip(&self.counts) {
            match count.swap(0, Ordering::Relaxed) {
                0 => {}
                1 => print(format_args!("audio stream error: {kind}")),
                times => print(format_args!("audio stream error: {kind} ({times} times)")),
            }
        }
    }
}

/// 音声用スレッド (流れを持ち続けるスレッド。音声デバイスのスレッドではない) の仕事。
pub struct Upkeep {
    sender: SharedSender,
    rates: Arc<Rates>,
    faults: Arc<Faults>,
}

impl Upkeep {
    /// エラーのコールバックに渡す置き場。
    pub fn faults(&self) -> Arc<Faults> {
        Arc::clone(&self.faults)
    }

    /// デバイスのサンプルレートが `sample_rate` Hz だと分かった。これからの計画は、このレートで作られる。
    ///
    /// 返すのは、いまの文書をもう 1 度送り直してもらう必要があるか: 最後に送った計画が別のレートのもの
    /// (デバイスが開く前に、仮のレートで作ったもの) なら真。エンジンは、レートの合わない計画を鳴らさないので、
    /// 送り直さなければ、次の依頼が来るまで、位置だけが進んで無音のままになる。
    /// まだ 1 つも送っていないときも真 (送っている最中の計画が、仮のレートで作られているかもしれない)。
    #[must_use]
    pub fn rate_determined(&self, sample_rate: u32) -> bool {
        self.rates.device.store(sample_rate, Ordering::Release);
        self.rates.planned.load(Ordering::Acquire) != SampleRate::clamped(sample_rate).hz()
    }

    /// 片づけの刻み: 待ちの計画を送り、戻ってきた計画を解放し、たまったエラーを `print` に渡す。
    pub fn tick(&self, print: impl FnMut(std::fmt::Arguments<'_>)) {
        lock(&self.sender).reclaim();
        self.faults.report(print);
    }
}

/// 音声用スレッドを起こす。待たない。デバイスを開けなくても、アプリは音なしで動き続ける。
///
/// `republish` は、いまの文書をもう 1 度 [`Feed::publish`] に渡すもの (`App::republish`)。デバイスが開いて
/// サンプルレートが分かったとき、それまでに送った計画が別のレートのものだったら、音声用スレッドから 1 度呼ぶ。
pub fn start(output: Output, republish: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        if let Err(e) = run(output, republish) {
            crate::report(format_args!("audio disabled: {e}"));
        }
    });
}

fn run(output: Output, republish: impl FnOnce()) -> Result<(), Box<dyn std::error::Error>> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no output device")?;
    let supported = device.default_output_config()?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        return Err("output device does not take 32-bit float".into());
    }
    let config = supported.config();
    let (mut renderer, upkeep) = output.open(config.sample_rate, usize::from(config.channels));
    let faults = upkeep.faults();

    let stream = device.build_output_stream(
        config,
        move |data: &mut [f32], _: &cpal::OutputCallbackInfo| renderer.fill(data),
        move |error: cpal::Error| faults.record(error.kind()),
        None,
    )?;
    stream.play()?;
    if upkeep.rate_determined(config.sample_rate) {
        republish();
    }
    // Stream は drop すると止まるので、このスレッドで持ち続ける。そのあいだ、計画を片づけ、エラーを書く。
    loop {
        std::thread::sleep(RECLAIM_INTERVAL);
        upkeep.tick(crate::report);
    }
}
