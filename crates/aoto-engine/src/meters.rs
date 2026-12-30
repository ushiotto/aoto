//! メーター: トラックとマスターの、いま出ている音の大きさ。
//!
//! ```text
//! 音声スレッド                                          制御側 (何人でも)
//! Engine::render ─ 測るだけ (音は変えない) ─▶ Window
//! Engine::publish_meters ─▶ Board::write ═(原子的な数)═▶ Board::read
//! ```
//!
//! 測る場所は、トラックならストリップを出たあと (フェーダーのあと)、マスターなら最後の音量を通った和 (メトロノームを足す前: 曲の音だけを測る)。測ったものは音には戻らない。
//!
//! # 読んでも消えない
//!
//! ピークを「読んだら 0 に戻す」と、読む人が 2 人いれば (画面と CLI)、片方がもう片方のピークを取ってしまう。
//! ここでは、直近の [`WINDOW_BUCKETS`] 個の区切り (1 つ [`BUCKETS_PER_SECOND`] 分の 1 秒) の最大と二乗平均を出し続ける。
//! どのサンプルも、少なくとも 0.4 秒は窓に残る: 読む間隔がそれより短ければ、1 サンプルだけのピークも、どの読み手にも必ず見える。
//! 0 dB を超えたサンプルの数 ([`Level::over`]) と、数でない値の数 ([`Level::non_finite`]) は、窓によらず、増えるだけ。
//!
//! 区切りは、エンジンが書いたフレームの数で決まる: ブロックの切り方によらず、同じ値になる。
//!
//! # 受け渡し
//!
//! [`Board`] は、大きさの決まった、原子的な数の並び。書き手は待たない。読み手は、書いている最中に読んだと分かったら読み直す
//! (前とあとの番号 `sequence` が同じ偶数なら、まるごと 1 回ぶん)。読み直しても読めなかったこと ([`Unread::Contended`]) は、
//! まだ書かれていないこと ([`Unread::Unpublished`]) とは別に返る: 無音ではない。[`Follower`] は、そのとき、前に読めた値を返す。
//!書き手は 1 人 (音声の流れ 1 つにつき、エンジン 1 つと [`Board`] 1 つ)。

use std::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering};

use aoto_core::{DeviceId, Generation, TrackId, MAX_TRACKS};

use crate::chain::MAX_EFFECTS;

/// 区切りの数。いま書いている途中の 1 つと、終わった 8 つ (8 / [`BUCKETS_PER_SECOND`] = 0.4 秒):
/// 窓は、いつでも少なくとも直近 0.4 秒を含み、長くても 0.45 秒。
pub(crate) const WINDOW_BUCKETS: usize = 9;
pub(crate) const BUCKETS_PER_SECOND: u32 = 20;

/// 書いたフレームの数と、そこから決まる、いまの区切り。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Clock {
    frame: u64,
    bucket_frames: u64,
}

impl Clock {
    pub(crate) fn new(sample_rate: u32) -> Self {
        Self {
            frame: 0,
            bucket_frames: u64::from(sample_rate.div_ceil(BUCKETS_PER_SECOND).max(1)),
        }
    }

    pub(crate) const fn advance(&mut self, frames: u64) {
        self.frame = self.frame.saturating_add(frames);
    }

    /// 窓に入る、いちばん古い区切り。
    const fn oldest(&self) -> u64 {
        (self.frame / self.bucket_frames).saturating_sub(WINDOW_BUCKETS as u64 - 1)
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    /// 何番めの区切りの値か。違う区切りになったら、0 から測り直す。
    number: u64,
    peak: [f64; 2],
    /// 二乗の和。
    energy: [f64; 2],
}

/// 測っている場所 1 つの、直近の区切り。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Window {
    buckets: [Bucket; WINDOW_BUCKETS],
    over: u64,
    non_finite: u64,
}

/// 窓の中の音の大きさ (左、右)。1.0 が 0 dB。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Level {
    pub peak: [f32; 2],
    pub rms: [f32; 2],
    /// 0 dB を超えたサンプルの数 (左右の合計)。測り始めてから、増えるだけ。
    pub over: u64,
    /// 32-bit float の大きさにならない値 (数でない値、無限大) の数 (左右の合計)。増えるだけ。ピーク・RMS・`over` には入れない。
    pub non_finite: u64,
}

impl Window {
    pub(crate) const CLEAR: Self = Self {
        buckets: [Bucket {
            number: 0,
            peak: [0.0; 2],
            energy: [0.0; 2],
        }; WINDOW_BUCKETS],
        over: 0,
        non_finite: 0,
    };

    /// `frames` を測る。`offset` は、`frames` の先頭が、`clock` から何フレームあとか。
    pub(crate) fn add<S: Copy + Into<f64>>(
        &mut self,
        clock: &Clock,
        offset: usize,
        mut frames: &[[S; 2]],
    ) {
        let mut at = clock.frame.saturating_add(offset as u64);
        while !frames.is_empty() {
            let number = at / clock.bucket_frames;
            let left = clock.bucket_frames - at % clock.bucket_frames;
            let count = usize::try_from(left).map_or(frames.len(), |left| left.min(frames.len()));
            let (now, later) = frames.split_at(count);
            frames = later;
            at = at.saturating_add(left);
            let place = usize::try_from(number % WINDOW_BUCKETS as u64).unwrap_or(0);
            let Some(bucket) = self.buckets.get_mut(place) else {
                return;
            };
            if bucket.number != number {
                *bucket = Bucket {
                    number,
                    peak: [0.0; 2],
                    energy: [0.0; 2],
                };
            }
            let (mut peak, mut energy) = (bucket.peak, bucket.energy);
            let (mut over, mut non_finite) = (0u64, 0u64);
            for frame in now {
                for ((sample, peak), energy) in frame.iter().zip(&mut peak).zip(&mut energy) {
                    let size = (*sample).into().abs();
                    // 数でない値は、どの比較も偽: ここで外さないと、二乗の和が、区切りを出るまで数でなくなる。
                    let measurable = size <= f64::from(f32::MAX);
                    non_finite += u64::from(!measurable);
                    let size = if measurable { size } else { 0.0 };
                    *peak = if size > *peak { size } else { *peak };
                    *energy += size * size;
                    over += u64::from(size > 1.0);
                }
            }
            (bucket.peak, bucket.energy) = (peak, energy);
            self.over = self.over.saturating_add(over);
            self.non_finite = self.non_finite.saturating_add(non_finite);
        }
    }

    fn level(&self, clock: &Clock) -> Level {
        let oldest = clock.oldest();
        let covered = clock.frame.saturating_sub(oldest * clock.bucket_frames);
        let (mut peak, mut energy) = ([0.0f64; 2], [0.0f64; 2]);
        for bucket in self.buckets.iter().filter(|b| b.number >= oldest) {
            for side in 0..2 {
                if let (Some(peak), Some(energy), Some(p), Some(e)) = (
                    peak.get_mut(side),
                    energy.get_mut(side),
                    bucket.peak.get(side),
                    bucket.energy.get(side),
                ) {
                    *peak = peak.max(*p);
                    *energy += e;
                }
            }
        }
        Level {
            peak: peak.map(crate::to_sample),
            rms: energy.map(|sum| crate::to_sample((sum / covered.max(1) as f64).sqrt())),
            over: self.over,
            non_finite: self.non_finite,
        }
    }
}

/// エンジンを通らない音 (録音の入力) を、同じ窓で測る。測るのも書くのも、その音のコールバック: 待たず、確保しない。
#[derive(Debug, Clone)]
pub struct Gauge {
    clock: Clock,
    window: Window,
}

impl Gauge {
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self {
            clock: Clock::new(sample_rate),
            window: Window::CLEAR,
        }
    }

    pub fn measure(&mut self, frames: &[[f32; 2]]) {
        self.window.add(&self.clock, 0, frames);
        self.clock.advance(frames.len() as u64);
    }

    /// `board` に、マスターの値として書く。読むのは [`Follower`] に、`generation` を渡して。
    pub fn publish(&self, board: &Board, generation: Generation) {
        board.write(
            generation,
            &self.clock,
            std::iter::empty(),
            &self.window,
            std::iter::empty(),
        );
    }
}

/// [`Level`] 1 つの置き場。
#[derive(Debug, Default)]
struct Cell {
    /// トラックの ID (マスターでは使わない)。
    id: AtomicU64,
    peak: [AtomicU32; 2],
    rms: [AtomicU32; 2],
    over: AtomicU64,
    non_finite: AtomicU64,
}

impl Cell {
    fn store(&self, id: u64, level: Level) {
        self.id.store(id, Ordering::Relaxed);
        let cells = self.peak.iter().chain(&self.rms);
        for (cell, value) in cells.zip(level.peak.iter().chain(&level.rms)) {
            cell.store(value.to_bits(), Ordering::Relaxed);
        }
        self.over.store(level.over, Ordering::Relaxed);
        self.non_finite.store(level.non_finite, Ordering::Relaxed);
    }

    fn load(&self) -> (u64, Level) {
        let pair = |cells: &[AtomicU32; 2]| {
            cells
                .each_ref()
                .map(|cell| f32::from_bits(cell.load(Ordering::Relaxed)))
        };
        let level = Level {
            peak: pair(&self.peak),
            rms: pair(&self.rms),
            over: self.over.load(Ordering::Relaxed),
            non_finite: self.non_finite.load(Ordering::Relaxed),
        };
        (self.id.load(Ordering::Relaxed), level)
    }
}

/// 音声スレッドが書き、制御側が読む、メーターの掲示板。大きさは決まっていて、作るとき (制御側) にだけ確保する。
#[derive(Debug)]
pub struct Board {
    /// 書いている最中は奇数。
    sequence: AtomicU64,
    generation: AtomicU64,
    /// `tracks` の、先頭からいくつが入っているか。
    count: AtomicU64,
    tracks: Vec<Cell>,
    master: Cell,
    /// `reductions` の、先頭からいくつが入っているか。
    reducing: AtomicU64,
    /// 音を下げるデバイスの ID と、下げた量 (dB)。
    reductions: Vec<(AtomicU64, AtomicU32)>,
}

/// 掲示板から読んだ、ある時点の値。
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    generation: u64,
    tracks: Vec<(u64, Level)>,
    master: Level,
    reductions: Vec<(u64, f32)>,
}

/// 掲示板から読めなかった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// まだ 1 度も書かれていない。
    Unpublished,
    /// 書かれているが、読むたびに書き手と重なった。値は分からない (無音ではない)。
    Contended,
}

/// 値は書かれているが、いまは分からない: 読むたびに書き手と重なり、代わりにできる前の値もない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Missing;

/// 掲示板 1 つを読み続ける人。書き手と重なって読めなかったら、前に読めた値を返す: 音が消えたようにも、
/// 増えるだけの数 ([`Level::over`]) が 0 に戻ったようにも見せない。流れ 1 つ ([`Board`] 1 つ) につき 1 つ作る。
#[derive(Debug, Default)]
pub struct Follower {
    last: Option<Reading>,
}

impl Follower {
    /// `board` の、文書 `generation` を鳴らしているときの値。まだ書かれていないか、流れがまだ別の文書を鳴らしていれば
    /// `None` (無音)。
    ///
    /// # Errors
    ///
    /// 書き手と重なって読めず、この文書の値を、まだ 1 度も読めていないとき ([`Missing`])。
    pub fn read(
        &mut self,
        board: &Board,
        generation: Generation,
    ) -> Result<Option<&Reading>, Missing> {
        match board.read() {
            Ok(reading) => self.last = Some(reading),
            Err(Unread::Unpublished) => return Ok(None),
            Err(Unread::Contended) => {
                let last = self.last.as_ref().filter(|last| last.is_of(generation));
                return last.map(Some).ok_or(Missing);
            }
        }
        Ok(self.last.as_ref().filter(|now| now.is_of(generation)))
    }
}

impl Default for Board {
    fn default() -> Self {
        Self {
            sequence: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            count: AtomicU64::new(0),
            tracks: (0..MAX_TRACKS).map(|_| Cell::default()).collect(),
            master: Cell::default(),
            reducing: AtomicU64::new(0),
            reductions: (0..(MAX_TRACKS + 1) * MAX_EFFECTS)
                .map(|_| Default::default())
                .collect(),
        }
    }
}

impl Board {
    /// 読み直す回数の上限。書くのは数マイクロ秒なので、ふつうは 1 度で読める。
    const ATTEMPTS: usize = 1_000;

    /// 音声スレッドが書く。待たず、確保しない。
    pub(crate) fn write<'a>(
        &self,
        generation: Generation,
        clock: &Clock,
        tracks: impl Iterator<Item = (TrackId, &'a Window)>,
        master: &Window,
        reductions: impl Iterator<Item = (DeviceId, f64)>,
    ) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.generation.store(generation.get(), Ordering::Relaxed);
        let mut count = 0;
        for (cell, (id, window)) in self.tracks.iter().zip(tracks) {
            cell.store(id.get(), window.level(clock));
            count += 1;
        }
        self.count.store(count, Ordering::Relaxed);
        self.master.store(0, master.level(clock));
        let mut reducing = 0;
        for ((id, down), (device, db)) in self.reductions.iter().zip(reductions) {
            id.store(device.get(), Ordering::Relaxed);
            down.store(crate::to_sample(db).to_bits(), Ordering::Relaxed);
            reducing += 1;
        }
        self.reducing.store(reducing, Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(2), Ordering::Release);
    }

    /// 最後に書かれた値を、まるごと 1 回ぶん読む。書き手は待たせない。
    ///
    /// # Errors
    ///
    /// まだ書かれていないとき、[`Self::ATTEMPTS`] 回とも書き手と重なったとき ([`Unread`])。
    pub fn read(&self) -> Result<Reading, Unread> {
        for _ in 0..Self::ATTEMPTS {
            let before = self.sequence.load(Ordering::Acquire);
            if before == 0 {
                return Err(Unread::Unpublished);
            }
            if before.is_multiple_of(2) {
                let count = self.count.load(Ordering::Relaxed);
                let count = usize::try_from(count).unwrap_or(MAX_TRACKS);
                let reducing = self.reducing.load(Ordering::Relaxed);
                let reducing = usize::try_from(reducing).unwrap_or(usize::MAX);
                let reductions = self.reductions.iter().take(reducing).map(|(id, down)| {
                    let down = f32::from_bits(down.load(Ordering::Relaxed));
                    (id.load(Ordering::Relaxed), down)
                });
                let reading = Reading {
                    reductions: reductions.collect(),
                    generation: self.generation.load(Ordering::Relaxed),
                    tracks: self.tracks.iter().take(count).map(Cell::load).collect(),
                    master: self.master.load().1,
                };
                fence(Ordering::Acquire);
                if self.sequence.load(Ordering::Relaxed) == before {
                    return Ok(reading);
                }
            }
            std::hint::spin_loop();
        }
        Err(Unread::Contended)
    }
}

impl Reading {
    /// 文書 `generation` を鳴らしているときの値か。
    #[must_use]
    pub const fn is_of(&self, generation: Generation) -> bool {
        self.generation == generation.get()
    }

    /// `track` の値。エンジンがまだ知らないトラックは、無音。
    #[must_use]
    pub fn track(&self, track: TrackId) -> Level {
        let mut tracks = self.tracks.iter();
        let found = tracks.find(|(id, _)| *id == track.get());
        found.map_or_else(Level::default, |(_, level)| *level)
    }

    /// `device` が、直近 (0.05 秒から 0.1 秒) にいちばん大きく下げた量 (dB。0 以上)。鳴っていないものも、エンジンがまだ知らない
    /// ものも 0。
    #[must_use]
    pub fn reduction_db(&self, device: DeviceId) -> f32 {
        let mut reductions = self.reductions.iter();
        let found = reductions.find(|(id, _)| *id == device.get());
        found.map_or(0.0, |(_, down)| *down)
    }

    #[must_use]
    pub const fn master(&self) -> Level {
        self.master
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUCKET: usize = 48_000 / BUCKETS_PER_SECOND as usize;

    fn heard(sizes: &[usize], sound: &[[f64; 2]]) -> Level {
        let (mut clock, mut window) = (Clock::new(48_000), Window::CLEAR);
        let mut rest = sound;
        for size in sizes {
            let (block, later) = rest.split_at(*size);
            rest = later;
            window.add(&clock, 0, block);
            clock.advance(block.len() as u64);
        }
        assert_eq!(rest, [[0.0; 2]; 0]);
        window.level(&clock)
    }

    #[test]
    fn the_window_reports_peak_and_rms_of_each_side_on_its_own() {
        let level = heard(&[BUCKET * 3], &vec![[0.5, -0.25]; BUCKET * 3]);
        assert_eq!(level.peak, [0.5, 0.25]);
        assert_eq!(level.rms, [0.5, 0.25]);
        assert_eq!(level.over, 0);
        assert_eq!(
            heard(&[1], &[[1.0, 1.0]]).over,
            0,
            "0 dB ちょうどは、超えていない"
        );
        let level = heard(&[2], &[[1.5, 0.0], [-2.0, 1.25]]);
        assert_eq!((level.peak, level.over), ([2.0, 1.25], 3));
    }

    /// 1 サンプルだけのピークは、窓のあいだ、何度・何人が読んでも見える。窓を出たら消えるが、超えた数は残る。
    #[test]
    fn a_single_sample_peak_stays_for_every_reader_until_it_leaves_the_window() {
        let (mut clock, mut window) = (Clock::new(48_000), Window::CLEAR);
        window.add(&clock, 0, &[[0.0, 1.5]]);
        let mut seen = 0;
        for block in 0..200 {
            clock.advance(480);
            let level = window.level(&clock);
            assert_eq!(window.level(&clock), level, "読んでも変わらない");
            assert_eq!(level.over, 1);
            if level.peak == [0.0, 1.5] {
                assert_eq!(seen, block, "途中で消えて、また現れました");
                seen += 1;
            }
        }
        // 区切りの頭のピークは、いちばん長く残る: 9 区切り (0.45 秒) の手前まで。
        assert_eq!(seen, 44);
    }

    /// ピークは、どこで起きても、少なくとも 0.4 秒は見える。いちばん短いのは、区切りの最後のフレームで起きたとき
    /// (読む直前でも同じ)。20 で割り切れないレートでも短くならない。
    #[test]
    fn a_peak_is_held_for_at_least_400_ms_wherever_it_falls() {
        for rate in [11_025u32, 22_050, 44_100, 48_000, 96_000] {
            let hold = u64::from(rate) * 2 / 5;
            let bucket = Clock::new(rate).bucket_frames;
            for at in [0, 1, bucket - 1, bucket, bucket * 9 - 1, bucket * 20 - 1] {
                let (mut clock, mut window) = (Clock::new(rate), Window::CLEAR);
                clock.advance(at);
                window.add(&clock, 0, &[[1.5, 0.0]]);
                clock.advance(1);
                for wait in [0, hold * 7 / 8, hold - 1] {
                    let mut now = clock;
                    now.advance(wait);
                    let level = window.level(&now);
                    assert_eq!(level.peak, [1.5, 0.0], "{rate} Hz、{at} から {wait}");
                    assert!(level.rms[0] > 0.0);
                }
                clock.advance(hold + 2 * bucket);
                assert_eq!(window.level(&clock).peak, [0.0; 2], "いつまでも残らない");
            }
        }
    }

    /// 書いている最中にしか読めなかったのは、「まだ 1 度も書かれていない」とは別のこと。
    #[test]
    fn a_read_that_loses_to_the_writer_is_not_mistaken_for_an_unpublished_board() {
        let (board, clock) = (Board::default(), Clock::new(48_000));
        let unpublished = board.read();
        let mut contended = None;
        // 書き手が並びを書いている途中 (最初のトラックを取り出すところ) で読む。
        let tracks = std::iter::from_fn(|| {
            contended = Some(board.read());
            None
        });
        board.write(
            Generation::FIRST,
            &clock,
            tracks,
            &Window::CLEAR,
            std::iter::empty(),
        );
        assert_ne!(contended, Some(unpublished));
        assert_eq!(contended, Some(Err(Unread::Contended)));
    }

    /// 続けて読む人には、重なって読めなかったとき、同じ文書の前の値が見える。前の値がないか、別の文書のものなら、
    /// 無音ではなく「分からない」。
    #[test]
    fn a_follower_keeps_the_last_reading_of_the_same_document_when_it_loses_to_the_writer() {
        let (board, mut clock) = (Board::default(), Clock::new(48_000));
        let mut window = Window::CLEAR;
        window.add(&clock, 0, &[[1.5, 0.5]; 10]);
        clock.advance(10);
        let first = Generation::FIRST;
        let write = |generation, during: &mut dyn FnMut()| {
            let tracks = std::iter::from_fn(|| {
                during();
                None
            });
            board.write(generation, &clock, tracks, &window, std::iter::empty());
        };
        let mut follower = Follower::default();
        assert_eq!(follower.read(&board, first), Ok(None), "まだ書かれていない");
        write(first, &mut || {
            assert_eq!(follower.read(&board, first), Err(Missing), "前の値がない");
        });
        let over = |read: Result<Option<&Reading>, Missing>| {
            read.map(|now| now.map(|now| (now.master().peak, now.master().over)))
        };
        assert_eq!(
            over(follower.read(&board, first)),
            Ok(Some(([1.5, 0.5], 10)))
        );
        write(first, &mut || {
            assert_eq!(
                over(follower.read(&board, first)),
                Ok(Some(([1.5, 0.5], 10)))
            );
            assert_eq!(
                follower.read(&board, first.next()),
                Err(Missing),
                "別の文書の値"
            );
        });
        assert_eq!(
            follower.read(&board, first.next()),
            Ok(None),
            "まだ前の文書を鳴らしている"
        );
    }

    /// 数でない値と無限大は、窓を汚さない: 前後のサンプルの大きさは、そのまま読める。
    #[test]
    fn values_that_are_not_finite_do_not_poison_the_window() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300] {
            let mut sound = vec![[0.5, 0.25]; BUCKET];
            sound[7][0] = bad;
            let level = heard(&[BUCKET], &sound);
            assert_eq!(level.peak, [0.5, 0.25], "{bad}");
            assert!((level.rms[0] - 0.5).abs() < 1e-3, "{bad}: {:?}", level.rms);
            assert_eq!(level.rms[1], 0.25, "{bad}");
            assert_eq!((level.non_finite, level.over), (1, 0), "{bad}");
        }
    }

    #[test]
    fn the_level_does_not_depend_on_how_the_blocks_are_cut() {
        let sound: Vec<[f64; 2]> = (0..BUCKET * 10)
            .map(|i| [(i as f64 * 0.013).sin(), (i as f64 * 0.007).cos() * 1.2])
            .collect();
        let whole = heard(&[sound.len()], &sound);
        let cut = [1, BUCKET - 1, BUCKET + 7, 333, BUCKET * 3];
        let rest = sound.len() - cut.iter().sum::<usize>();
        let sizes: Vec<usize> = cut.into_iter().chain([rest]).collect();
        assert_eq!(heard(&sizes, &sound), whole);
        assert!(whole.over > 0);
    }
}
