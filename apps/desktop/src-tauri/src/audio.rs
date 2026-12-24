//! 既定の出力デバイスへのリアルタイム再生と、そこへ計画 (`RenderPlan`) を渡す口。
//!
//! ```text
//!  制御側 (App::execute の中の publish)            音声デバイスのコールバック
//!
//!  Feed::publish(&Document)
//!    Planner::plan ── 計画を作る (確保はここ)
//!    Sender::send ──────────▶ exchange ──────────▶ Receiver::latest ─▶ Engine::render
//!    (戻ってきた古い計画を解放) ◀──────────────────── (古い計画を返す。解放しない)
//!
//!  音声用スレッド (流れを持ち続けるだけ): RECLAIM_INTERVAL ごとに Sender::reclaim
//!    (待ちの計画を送り、戻ってきた計画を解放する。次の依頼が来なくても、片づく)
//! ```
//!
//! 受け渡しの決まり (速く送ったとき、列がいっぱいのとき、終わるとき) は `aoto_engine::exchange` の先頭のコメント。

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aoto_app::Document;
use aoto_engine::exchange::{exchange, Receiver, Sender};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::Engine;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// 1 回の render に渡す最大フレーム数 (作業用バッファの大きさ)。
const MAX_BLOCK_FRAMES: usize = 4096;

/// 音声スレッドの手もとに同時に置ける計画の数。コールバック 1 回のあいだに通る依頼がこれより多いと、
/// あふれたぶんは制御側で待ち、いちばん新しいものだけが次に送られる。
const PLAN_CAPACITY: usize = 16;

/// デバイスが開くまで (か、開けなかったとき) に仮定するサンプルレート。
const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// 待ちの計画を送り、戻ってきた計画を解放する間隔。次の依頼を待たずに片づけるためのもの。
const RECLAIM_INTERVAL: Duration = Duration::from_millis(50);

/// 起動のとき、デバイスが開いてレートが分かるのを待つ上限。過ぎたら、仮のレートで始める
/// (あとで違うレートで開いたら、次の依頼で作り直すまで、その計画は鳴らない)。
const DEVICE_TIMEOUT: Duration = Duration::from_secs(3);

/// 計画を送る口。制御側 (`publish`) と、片づけの刻み (音声用スレッド) が分け合う。
type SharedSender = Arc<Mutex<Sender<RenderPlan>>>;

fn lock(sender: &SharedSender) -> MutexGuard<'_, Sender<RenderPlan>> {
    // 持ったまま panic しても、送る口の中身は 1 操作単位で一貫している。
    sender.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 制御側の口。変更が通るたびに、計画を作って音声スレッドへ送る。
pub struct Feed {
    planner: Planner,
    sender: SharedSender,
    /// デバイスのサンプルレート (Hz)。まだ分からなければ 0。
    device_rate: Arc<AtomicU32>,
}

/// 音声スレッドの側に渡すもの。
pub struct Output {
    receiver: Receiver<RenderPlan>,
    sender: SharedSender,
    device_rate: Arc<AtomicU32>,
}

/// 受け渡しの口を作る。`Feed` は `App` の `publish` に、`Output` は [`start`] に渡す。
pub fn feed() -> (Feed, Output) {
    let (sender, receiver) = exchange(PLAN_CAPACITY);
    let sender = Arc::new(Mutex::new(sender));
    let device_rate = Arc::new(AtomicU32::new(0));
    (
        Feed {
            planner: Planner::new(DEFAULT_SAMPLE_RATE),
            sender: Arc::clone(&sender),
            device_rate: Arc::clone(&device_rate),
        },
        Output {
            receiver,
            sender,
            device_rate,
        },
    )
}

impl Feed {
    /// `document` のいまの状態を鳴らす計画を作って、音声スレッドへ送る。待たない
    /// (`App` の `Mutex` を持ったまま呼ばれる)。古い計画は、音声スレッドが手放したあと、ここで解放する。
    pub fn publish(&mut self, document: &Document) {
        let rate = match self.device_rate.load(Ordering::Acquire) {
            0 => DEFAULT_SAMPLE_RATE,
            rate => rate,
        };
        if self.planner.sample_rate().hz() != rate {
            self.planner = Planner::new(rate);
        }
        let session = document.session();
        let plan = self
            .planner
            .plan(document.generation(), session.project(), session.runtime());
        lock(&self.sender).send(plan);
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
}

/// 音声用スレッドを起こし、デバイスが開く (か、開けないと分かる) まで待つ。失敗してもアプリは音なしで動き続ける。
///
/// 待つのは、最初の計画をデバイスのレートで作るため。`App` を作る前に呼ぶ。
pub fn start(output: Output) {
    let (ready, opened) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        if let Err(e) = run(output, &ready) {
            crate::report(format_args!("audio disabled: {e}"));
        }
    });
    // 開けなかったとき (送り手が捨てられる) も、時間切れのときも、仮のレートのまま進む。
    let _ = opened.recv_timeout(DEVICE_TIMEOUT);
}

fn run(output: Output, ready: &mpsc::SyncSender<()>) -> Result<(), Box<dyn std::error::Error>> {
    let Output {
        mut receiver,
        sender,
        device_rate,
    } = output;
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no output device")?;
    let supported = device.default_output_config()?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        return Err("output device does not take 32-bit float".into());
    }
    let config = supported.config();
    let channels = usize::from(config.channels);
    let mut engine = Engine::new(config.sample_rate);
    let mut stereo = vec![0.0f32; MAX_BLOCK_FRAMES * 2];

    let stream = device.build_output_stream(
        config,
        move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
            // 届いているうちでいちばん新しい計画を借りる。確保も解放もしない (古い計画は制御側へ返る)。
            let plan = receiver.latest();
            for block in data.chunks_mut(MAX_BLOCK_FRAMES * channels) {
                let frames = block.len() / channels;
                // block は MAX_BLOCK_FRAMES 以下に切ってあるので、必ず取れる。
                let (Some(plan), Some(buf)) = (plan, stereo.get_mut(..frames * 2)) else {
                    block.fill(0.0);
                    continue;
                };
                engine.render(plan, buf);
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
        },
        |e| crate::report(format_args!("audio stream error: {e}")),
        None,
    )?;
    stream.play()?;
    device_rate.store(config.sample_rate, Ordering::Release);
    // 待っている側がもういなくても (時間切れ)、続ける。
    let _ = ready.try_send(());
    // Stream は drop すると止まるので、このスレッドで持ち続ける。そのあいだ、計画を片づける。
    loop {
        std::thread::sleep(RECLAIM_INTERVAL);
        lock(&sender).reclaim();
    }
}
