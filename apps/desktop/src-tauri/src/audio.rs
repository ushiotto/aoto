//! 音声デバイスのスレッドで動くもの: データのコールバックの中身 ([`Renderer::fill`]) と、エラーのコールバックの中身
//! ([`Faults::record`])。
//!
//! ```text
//!  制御側 (audio_control::Controller。App の Mutex の中)        音声デバイスのコールバック
//!
//!  Planner::plan ── 計画を作る (確保はここ)
//!  Sender::send ──────────▶ exchange ──────────▶ Renderer::fill
//!  (戻ってきた古い計画を解放) ◀───────────────────  Receiver::latest ─▶ Engine::render
//!                                                 (古い計画を返す。解放しない)
//!  Position (流れを止めたあとで読む) ◀───────────  再生位置を書く (フレームと拍)
//!                                               エラーのコールバック
//!  Faults::take (刻みで読む) ◀──────────────────  Faults::record (種類ごとに数えるだけ)
//! ```
//!
//! どちらも、待たず、確保せず、解放せず、書式化も I/O もしない (`tests.rs` と `audio_control` のテストが、
//! `assert_no_alloc` の中で呼んで確かめる。流れを開き直したあとのものも)。
//!
//! 流れ 1 つにつき、受け渡しの対 (`exchange`)・エンジン・[`Position`]・[`Faults`] を 1 組作る。流れを止めたら、
//! どれも使い回さない (`aoto_engine::exchange` の先頭のコメント「終わるとき」)。

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use aoto_core::{Beats, SampleFrame};
use aoto_engine::exchange::Receiver;
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;

/// 1 回の render に渡す最大フレーム数 (作業用バッファの大きさ)。
pub const MAX_BLOCK_FRAMES: usize = 4096;

/// 時計がまだない (拍が決まっていない) ことを表す、[`Position`] の拍の値。
const NO_CLOCK: u64 = u64::MAX;

/// 再生位置。音声スレッドがコールバックのたびに書き、制御側が、流れを止めたあとで読む
/// (止めたあとは、もう書かれない)。
#[derive(Debug)]
pub struct Position {
    /// 次のブロックの先頭のフレーム。
    frame: AtomicU64,
    /// 次のブロックの先頭の拍 (tick)。エンジンの時計がまだなければ [`NO_CLOCK`]。
    ticks: AtomicU64,
}

/// 読み出した再生位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Located {
    pub frame: SampleFrame,
    /// 拍。エンジンがまだ 1 度も鳴らしていなければ `None` (拍は、鳴らし始めるときのテンポで、頭から数える)。
    pub beats: Option<Beats>,
}

impl Position {
    /// `located` から始まる位置。
    #[must_use]
    pub fn at(located: Located) -> Self {
        Self {
            frame: AtomicU64::new(located.frame.get()),
            ticks: AtomicU64::new(located.beats.map_or(NO_CLOCK, Beats::ticks)),
        }
    }

    /// 音声スレッドが書く。待たず、確保しない。
    fn store(&self, frame: SampleFrame, beats: Option<Beats>) {
        self.frame.store(frame.get(), Ordering::Release);
        self.ticks
            .store(beats.map_or(NO_CLOCK, Beats::ticks), Ordering::Release);
    }

    /// 最後に書かれた位置。流れを止めたあとで読めば、止まった位置。
    #[must_use]
    pub fn read(&self) -> Located {
        let ticks = self.ticks.load(Ordering::Acquire);
        Located {
            frame: SampleFrame::new(self.frame.load(Ordering::Acquire)),
            beats: (ticks != NO_CLOCK).then(|| Beats::from_ticks(ticks)),
        }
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
    position: Arc<Position>,
}

impl Renderer {
    /// `sample_rate` Hz・`channels` チャンネルのデバイスのためのもの。`position` が指す位置から鳴らし始める。
    /// 確保は、ここ (制御側) で済ませる。
    #[must_use]
    pub fn new(
        receiver: Receiver<RenderPlan>,
        sample_rate: u32,
        channels: usize,
        position: Arc<Position>,
    ) -> Self {
        let mut engine = Engine::new(sample_rate);
        engine.locate(position.read().frame);
        Self {
            receiver,
            engine,
            channels: channels.max(1),
            stereo: vec![0.0; MAX_BLOCK_FRAMES * 2],
            position,
        }
    }

    /// 次のコールバックで鳴らす計画 (テスト用: デバイスを開かずに、届いたものを見る)。
    #[cfg(test)]
    pub fn latest(&mut self) -> Option<&RenderPlan> {
        self.receiver.latest()
    }

    /// `data` (デバイスのチャンネル数で interleaved) を、次のフレームで埋める。
    ///
    /// 届いているうちでいちばん新しい計画を借りて鳴らす。待たず、確保せず、解放しない (古い計画は制御側へ返る)。
    /// まだ計画が 1 つも届いていなければ無音。`data` が [`MAX_BLOCK_FRAMES`] より長ければ、分けて書く
    /// (エンジンの出力は、ブロックの切り方によらない)。終わりに、再生位置を [`Position`] に書く。
    ///
    /// チャンネルの割り当て: 1 チャンネルなら左右の平均、2 チャンネル以上なら先頭の 2 つが左右で、残りは無音。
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
        if plan.is_some() {
            self.position
                .store(self.engine.position(), self.engine.beats());
        }
    }
}

/// 音声の流れから届く知らせの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// 処理が間に合わなかった。
    Xrun,
    /// デバイスがいなくなった。
    DeviceLost,
    /// 流れの設定が無効になった (デバイスのサンプルレートが外から変えられた)。開き直しが要る。
    ConfigChanged,
    /// システムの既定の出力が替わった (既定についていく流れにだけ届く)。
    DefaultChanged,
    /// そのほか。
    Other,
}

/// 数える枠の並び。
const FAULTS: [Fault; 5] = [
    Fault::Xrun,
    Fault::DeviceLost,
    Fault::ConfigChanged,
    Fault::DefaultChanged,
    Fault::Other,
];

/// 前に読んでからたまった知らせ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Signals {
    pub xruns: u32,
    pub lost: bool,
    pub config_changed: bool,
    pub default_changed: bool,
    pub other: u32,
}

/// 音声の流れの知らせを、起きたスレッドでは数えるだけにして、あとで制御側が読むための置き場。
///
/// デバイスの層は、エラーのコールバックを音声デバイスのスレッドから呼ぶことがある (処理が間に合わなかった知らせ)。
/// そこで文を組み立てたり、流れを開き直したりすると、音声スレッドが止まる。だから、コールバックがするのは
/// 種類ごとの数を 1 つ足すことだけ。何をするかは、制御側の刻み (`audio_control::Controller::tick`) が決める。
#[derive(Debug, Default)]
pub struct Faults {
    /// [`FAULTS`] と同じ並びの、まだ読んでいない知らせの数。
    counts: [AtomicU32; FAULTS.len()],
}

impl Faults {
    /// エラーのコールバックの中身。待たず、確保せず、解放せず、書式化も I/O もしない。
    pub fn record(&self, fault: Fault) {
        let index = FAULTS.iter().position(|known| *known == fault);
        if let Some(count) = index.and_then(|index| self.counts.get(index)) {
            count.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// 前に呼んでからたまった知らせ (制御側で呼ぶ)。読んだぶんは消えるので、同じ知らせを 2 度読むことはない。
    #[must_use]
    pub fn take(&self) -> Signals {
        let mut taken = [0u32; FAULTS.len()];
        for (slot, count) in taken.iter_mut().zip(&self.counts) {
            *slot = count.swap(0, Ordering::Relaxed);
        }
        let [xruns, lost, config_changed, default_changed, other] = taken;
        Signals {
            xruns,
            lost: lost != 0,
            config_changed: config_changed != 0,
            default_changed: default_changed != 0,
            other,
        }
    }
}
