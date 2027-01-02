//! 長い履歴: 数秒の音を覚えておく置き場 ([`Tank`]) と、その読み書き ([`History`])。ディレイ・リバーブ・コーラスが使う。
//!
//! # 置き場は、デバイスに 1 つ
//!
//! 2 秒のステレオは 48 kHz で 0.8 MB、192 kHz で 3 MB。ほかのデバイスの状態のように計画ごとに確保すると、生きている計画
//! (最大 17 個) の数だけ増える。だから、制御側が `DeviceId` ごとに 1 度だけ確保し ([`Tanks`])、続く計画の置き場は、どれも
//! 同じ [`Tank`] を指す ([`Arc`])。計画から計画へ渡るのは、どこまで書いたかと、どこから読んでよいか (数語) だけで、音は写さない。
//! 最後の計画が制御側で解放されたとき、一緒に解放される。同じ `DeviceId` でも、消えて Undo で戻ったものは別の置き場を持つ:
//! 前のものは、5 ms かけて消えるまで、自分の履歴を読んでいる。
//!
//! 生きている置き場の数には上限がある ([`MAX_ALIVE`])。超える計画は、確保する前に断る ([`crate::plan::Planner::plan`])。
//! 前の計画が戻って解放されるのを待ってから、そのときの状態の計画を作り直せばよい。
//!
//! 計画の置き場は複数のスレッドを行き来するので、中身は [`AtomicU32`] (`f32` のビット) で持つ。読み書きするのは音声スレッドだけで、
//! 順序の約束は要らない (`Relaxed`: ふつうの読み書きと同じ命令になる)。**1 つの [`crate::plan::Planner`] の計画は、同時には
//! 1 つのエンジンでだけ鳴らす** (別のエンジンには、計画の写し: 写しは、自分の置き場を持つ)。
//!
//! # 消すのは、長さによらない
//!
//! 消すときは、読んでよい長さ (`valid`) を 0 にするだけで、中身には触らない。それより古いところは、いつも 0 として読む。
//!
//! # 枝分かれ
//!
//! 鳴っているデバイスを並べ替えると、前の並びと新しい並びが、5 ms ほど同時に鳴る ([`super::Layer`])。新しい並びがそのまま
//! [`Tank`] に書き続け、前の並びは枝になる ([`History::fork`]): 分かれる前の音は同じ [`Tank`] から読み、分かれたあとの自分の音だけを、
//! 小さな別の場所 ([`Tank::spill`]) に書く。だから、数 MB を写さない。
//!
//! 動かしたフレームで、デバイスに入る音は、前の並びのものから新しい並びのものへ飛ぶ (音量をまたいで動かせば、大きさが変わる)。
//! 出口の音は 5 ms かけてつなぐが、履歴に覚えた飛びは、あとからやまびこや響きになって出てくる。だから、新しい並びが書く行も、
//! 前の並びが (枝に) 書いた同じフレームの行から、同じ時間をかけてつなぐ ([`History::join`])。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Weak};

use aoto_core::{DeviceId, Generation, SampleRate, MAX_HISTORY_DEVICES};

use super::racks::Home;
use super::{longest_cross, peak, DevicePlan, Frame, MAX_LAYERS};
use crate::route::SWITCH;

/// これより小さな音は 0 として覚える: 帰還を何度も回った音が、非正規化数のまま回り続けない。
const FAINT: f32 = 1e-30;
/// これより大きな音は、ここまでで覚える: 有限でない入力も、履歴を壊さない。
const HUGE: f32 = 1e30;

/// 覚える値。
#[expect(
    clippy::cast_possible_truncation,
    reason = "履歴は f32 で持つ (丸めは -150 dB。大きすぎるものは無限大になり、すぐ下で収める)"
)]
#[inline]
fn kept(x: f64) -> f32 {
    let x = x as f32;
    if x.abs() >= FAINT {
        x.clamp(-HUGE, HUGE)
    } else {
        // 小さすぎるものと、数でないもの (比べると、いつも偽)。
        0.0
    }
}

/// 1 つの履歴の置き場。1 フレームが `width` 個の値の 1 行で、行は輪になっている。
#[derive(Debug)]
pub(super) struct Tank {
    cells: Box<[AtomicU32]>,
    rows: usize,
    width: usize,
    /// 枝 ([`History::fork`]) が書く場所。[`MAX_LAYERS`] 本を順に使い、1 本は `branch` 行。
    spill: Box<[AtomicU32]>,
    branch: usize,
    /// 次に使う、枝の書く場所。
    lane: AtomicUsize,
    /// 枝が、分かれてから書いた行数。
    written: [AtomicUsize; MAX_LAYERS],
    /// 次に書く行。はじめて鳴る置き場は、ここから書き始める: まだ鳴っている枝が読む行を、上書きしない。
    head: AtomicUsize,
}

fn silent(cells: usize) -> Box<[AtomicU32]> {
    (0..cells).map(|_| AtomicU32::new(0)).collect()
}

impl Tank {
    fn new(rows: usize, width: usize, rate: SampleRate) -> Self {
        // 前の並びは、チェーンの遅れの合計だけ待ってから、つなぐ。そのあいだにもう 1 度動かせば、待ち直す。
        let late = longest_cross(rate) as usize;
        let branch = 2 * (late + SWITCH.frames(rate) as usize);
        Self {
            cells: silent(rows * width),
            rows,
            width,
            spill: silent(MAX_LAYERS * branch * width),
            branch,
            lane: AtomicUsize::new(0),
            written: [const { AtomicUsize::new(0) }; MAX_LAYERS],
            head: AtomicUsize::new(0),
        }
    }

    fn bytes(&self) -> usize {
        size_of_val(&*self.cells) + size_of_val(&*self.spill)
    }
}

/// 同時に生きていてよい、履歴を持つデバイスの数: いま鳴っている計画のものと、次の計画のもの。どちらも、プロジェクトの上限まで
/// 別のデバイスでも足りる。
pub(crate) const MAX_ALIVE: usize = 2 * MAX_HISTORY_DEVICES;

/// 履歴の持ち主: どの文書の、どのデバイスで、何番めに戻ったか ([`DevicePlan::arrived`])。
type Owner = (u64, DeviceId, u64);

/// 制御側が持つ、いま生きている置き場の一覧 ([`crate::plan::Planner`] に 1 つ)。
#[derive(Debug, Default)]
pub(crate) struct Tanks {
    /// いま計画を作っている文書。別の文書の、同じ番号のデバイスとは、置き場を分けない。
    generation: u64,
    alive: BTreeMap<(Owner, u8), Weak<Tank>>,
    /// 置き場を分け合う計画を鳴らすエンジン。
    home: Home,
}

impl Tanks {
    pub(crate) fn home(&self) -> Home {
        self.home.clone()
    }

    /// `generation` の文書の計画を作り始める。
    pub(crate) fn begin(&mut self, generation: Generation) {
        self.generation = generation.get();
        self.alive.retain(|_, tank| tank.strong_count() > 0);
    }

    /// 生きているものに `devices` (履歴を持つデバイスの ID と、戻った番号) を足しても、[`MAX_ALIVE`] に収まるか。
    pub(crate) fn has_room(&self, devices: impl Iterator<Item = (DeviceId, u64)>) -> bool {
        let alive = self.alive.keys().map(|(owner, _)| *owner);
        let new = devices.map(|(id, arrived)| (self.generation, id, arrived));
        alive.chain(new).collect::<BTreeSet<Owner>>().len() <= MAX_ALIVE
    }

    /// デバイス `plan` の `part` 番めの履歴の置き場。生きていればそれを、なければ確保する。
    fn tank(
        &mut self,
        (plan, part): (&DevicePlan, u8),
        rows: usize,
        width: usize,
        rate: SampleRate,
    ) -> Arc<Tank> {
        let key = ((self.generation, plan.id, plan.arrived), part);
        let alive = self.alive.get(&key).and_then(Weak::upgrade);
        if let Some(tank) = alive.filter(|tank| (tank.rows, tank.width) == (rows, width)) {
            return tank;
        }
        let tank = Arc::new(Tank::new(rows, width, rate));
        self.alive.insert(key, Arc::downgrade(&tank));
        tank
    }

    /// 生きている置き場の、合わせた大きさ (バイト)。
    pub(crate) fn bytes(&self) -> usize {
        let alive = self.alive.values().filter_map(Weak::upgrade);
        alive.map(|tank| tank.bytes()).sum()
    }
}

/// 履歴の区切りの数。いちばん長い読みどころまでを、この数に分けて、区切りごとの大きさを覚える。
const PARTS: usize = 32;

/// 区切り 1 つの、いちばん大きな値と、2 乗の和。
#[derive(Debug, Clone, Copy, Default)]
struct Mark {
    peak: f64,
    energy: f64,
}

/// 履歴の大きさの見積もり。履歴をすべて読まずに、まだ読まれうる音の大きさの上界を言う。
#[derive(Debug, Clone)]
struct Marks {
    parts: [Mark; PARTS + 2],
    /// 区切り 1 つの行数。
    each: usize,
    /// いま書いている区切りと、そこに書いた行数。
    now: usize,
    filled: usize,
}

impl Marks {
    fn new(rows: usize) -> Self {
        Self {
            parts: [Mark::default(); PARTS + 2],
            each: rows.div_ceil(PARTS).max(1),
            now: 0,
            filled: 0,
        }
    }

    fn clear(&mut self) {
        self.parts = [Mark::default(); PARTS + 2];
        self.filled = 0;
    }

    #[inline]
    fn push(&mut self, peak: f64, energy: f64) {
        if self.filled == self.each {
            self.filled = 0;
            self.now = (self.now + 1) % self.parts.len();
            if let Some(mark) = self.parts.get_mut(self.now) {
                *mark = Mark::default();
            }
        }
        self.filled += 1;
        if let Some(mark) = self.parts.get_mut(self.now) {
            mark.peak = mark.peak.max(peak);
            mark.energy += energy;
        }
    }

    /// 新しいほうから `rows` 行を含む区切り。
    fn recent(&self, rows: usize) -> impl Iterator<Item = &Mark> {
        let count = rows.div_ceil(self.each) + 1;
        let (newer, older) = self
            .parts
            .split_at_checked(self.now + 1)
            .unwrap_or_default();
        newer.iter().rev().chain(older.iter().rev()).take(count)
    }
}

/// 枝: 分かれてから書いた行数と、書く場所。
#[derive(Debug, Clone, Copy)]
struct Fork {
    lane: usize,
    count: usize,
}

/// 書く行を、前の並びの枝が書いた行からつなぐ途中。
#[derive(Debug, Clone, Copy)]
struct Joint {
    lane: usize,
    /// 次に読む、枝の行。
    row: usize,
    /// つなぎ始めるまでと、つなぎ終えるまでの、残りのフレーム数。[`super::Layer`] と同じに進み、同じに待たされる
    /// ([`History::hold`])。
    wait: u32,
    left: u32,
    frames: u32,
}

/// 音を覚えるデバイスの入り口。鳴っている途中に挿したものは、その並びが聞こえ始めるところから、[`SWITCH`] かけて覚え始める: 音の途中や、
/// 道の線が溜まるところの飛びから覚えると、やまびこが、それをあとからくり返す。
#[derive(Debug, Clone, Copy)]
pub(super) struct Entrance {
    /// 開き始めるまでと、開ききるまでの、残りのフレーム数。
    wait: u32,
    left: u32,
    frames: u32,
}

impl Entrance {
    /// 開いている入り口。
    pub(super) fn new(rate: SampleRate) -> Self {
        Self {
            wait: 0,
            left: 0,
            frames: SWITCH.frames(rate).max(1),
        }
    }

    pub(super) const fn open(&mut self) {
        (self.wait, self.left) = (0, 0);
    }

    /// 閉じて、`wait` フレームあとに開き始める。
    pub(super) const fn close_for(&mut self, wait: u32) {
        (self.wait, self.left) = (wait, self.frames);
    }

    /// まだ開き始めていなければ、少なくともこの `frames` フレームは待つ。
    pub(super) fn hold(&mut self, frames: u32) {
        if self.wait > 0 {
            self.wait = self.wait.max(frames);
        }
    }

    /// 無音が `frames` フレーム通った。待ち終えていれば、いちどに開く: 次の音の頭は、途中からではない。
    pub(super) fn rest(&mut self, frames: usize) {
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        if frames > self.wait {
            self.open();
        } else {
            self.wait -= frames;
        }
    }

    /// 通った `frame` のうち、覚えるもの。
    #[inline]
    pub(super) fn admit(&mut self, frame: Frame) -> Frame {
        if self.left == 0 {
            return frame;
        }
        if peak(&frame) <= 0.0 {
            self.rest(1);
            return frame;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return [0.0; 2];
        }
        self.left -= 1;
        let share = 1.0 - f64::from(self.left) / f64::from(self.frames);
        frame.map(|x| x * share)
    }
}

/// 1 フレームが `W` 個の値の、長い履歴。
#[derive(Debug)]
pub(super) struct History<const W: usize> {
    tank: Arc<Tank>,
    /// 使わなくなった、自分の置き場。音声スレッドで解放しないよう、計画と一緒に制御側へ戻るまで持っておく。
    spare: Option<Arc<Tank>>,
    /// 次に書く行。
    at: usize,
    /// 書いてある行数。これより古いところは 0。
    valid: usize,
    fork: Option<Fork>,
    joint: Option<Joint>,
    /// 最後に続いた、0 だけの行の数。
    quiet: usize,
    marks: Marks,
}

impl<const W: usize> History<W> {
    /// `longest` フレーム前まで読める、空の履歴。制御側で呼ぶ。
    pub(super) fn new(
        tanks: &mut Tanks,
        key: (&DevicePlan, u8),
        longest: usize,
        rate: SampleRate,
    ) -> Self {
        let rows = longest + 1;
        let tank = tanks.tank(key, rows, W, rate);
        Self {
            at: 0,
            tank,
            spare: None,
            valid: 0,
            fork: None,
            joint: None,
            quiet: 0,
            marks: Marks::new(rows),
        }
    }

    /// 空にする。
    pub(super) fn clear(&mut self) {
        self.forget();
        self.joint = None;
    }

    /// もう読まれない行だけになったので、空に戻す。並べ替えの途中なら、枝との突き合わせは続ける。
    pub(super) fn forget(&mut self) {
        self.valid = 0;
        self.quiet = 0;
        self.marks.clear();
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.valid == 0
    }

    /// 0 だけの行が、最後に `rows` 行続いているか。
    pub(super) const fn is_quiet_for(&self, rows: usize) -> bool {
        self.quiet >= rows
    }

    /// `old` の続きになる。`old` は、このあと枝になる ([`Self::fork`]) か、もう書かない。確保も解放もしない。
    pub(super) fn continue_from(&mut self, old: &Self) {
        if !Arc::ptr_eq(&self.tank, &old.tank) {
            self.spare = Some(std::mem::replace(&mut self.tank, Arc::clone(&old.tank)));
        }
        self.at = old.at;
        self.valid = old.valid;
        self.fork = old.fork;
        self.joint = old.joint;
        self.quiet = old.quiet;
        self.marks.clone_from(&old.marks);
    }

    /// ここから先に書くものを、別の場所に書く: 同じ置き場は、続きになったほうが使う。
    pub(super) fn fork(&mut self) {
        if self.fork.is_none() {
            let lane = self.tank.lane.fetch_add(1, Relaxed) % MAX_LAYERS;
            self.fork = Some(Fork { lane, count: 0 });
            if let Some(written) = self.tank.written.get(lane) {
                written.store(0, Relaxed);
            }
        }
    }

    /// 前の並びの、同じデバイスの枝 `twin` が書く行から、`wait` フレーム待って、`frames` フレームかけて、自分の行へつなぐ。
    /// 枝は、いつも先に進んでいること。
    pub(super) fn join(&mut self, twin: &Self, wait: u32, frames: u32) {
        let fork = twin.fork.filter(|_| Arc::ptr_eq(&self.tank, &twin.tank));
        self.joint = fork.map(|fork| Joint {
            lane: fork.lane,
            row: fork.count,
            wait,
            left: frames,
            frames,
        });
    }

    /// つなぎ始めるのを、少なくともこの `frames` フレームのあいだは待つ。
    pub(super) fn hold(&mut self, frames: u32) {
        if let Some(joint) = &mut self.joint {
            joint.wait = joint.wait.max(frames);
        }
    }

    /// 並べ替えの前と後の並びが、同じフレームの行を突き合わせている: 無音でも、1 フレームに 1 行書く。
    pub(super) const fn is_paired(&self) -> bool {
        self.fork.is_some() || self.joint.is_some()
    }

    /// つなぐ途中なら、`row` を、枝の同じフレームの行とつなぐ。枝がもう書いていなければ (バイパスしきった)、つなぐものはない。
    #[inline]
    fn blend(&mut self, row: &mut [f64; W]) {
        let Some(mut joint) = self.joint.take() else {
            return;
        };
        let written = self.tank.written.get(joint.lane);
        if written.is_none_or(|written| written.load(Relaxed) <= joint.row) {
            return;
        }
        if joint.wait > 0 {
            joint.wait -= 1;
        } else {
            joint.left = joint.left.saturating_sub(1);
        }
        if joint.left == 0 {
            return;
        }
        let share = 1.0 - f64::from(joint.left) / f64::from(joint.frames);
        let fork = Fork {
            lane: joint.lane,
            count: joint.row,
        };
        let at = self.branch(fork, joint.row);
        let old = self.tank.spill.get(at..at + W).unwrap_or_default();
        for (x, old) in row.iter_mut().zip(old) {
            let old = f64::from(f32::from_bits(old.load(Relaxed)));
            *x = old * (1.0 - share) + *x * share;
        }
        joint.row += 1;
        self.joint = Some(joint);
    }

    /// 枝の書く場所の中の、分かれてから `row` 行めの位置。
    #[inline]
    fn branch(&self, fork: Fork, row: usize) -> usize {
        (fork.lane * self.tank.branch + row % self.tank.branch) * W
    }

    /// `age` フレーム前に書いた行の、`column` 番め。1 が、最後に書いた行。
    #[inline]
    pub(super) fn read(&self, age: usize, column: usize) -> f64 {
        if age > self.valid {
            return 0.0;
        }
        let own = self
            .fork
            .filter(|fork| age <= fork.count.min(self.tank.branch));
        let cell = if let Some(fork) = own {
            let at = self.branch(fork, fork.count - age);
            self.tank.spill.get(at + column)
        } else {
            let row = self.at.checked_sub(age);
            let row = row.unwrap_or_else(|| (self.at + self.tank.rows).saturating_sub(age));
            self.tank.cells.get(row * W + column)
        };
        cell.map_or(0.0, |cell| f64::from(f32::from_bits(cell.load(Relaxed))))
    }

    /// 1 行書く。
    #[inline]
    pub(super) fn push(&mut self, mut row: [f64; W]) {
        if self.valid == 0 && self.fork.is_none() {
            self.at = self.tank.head.load(Relaxed);
        }
        self.blend(&mut row);
        let row = row.map(kept);
        let place = match &mut self.fork {
            Some(fork) => {
                let now = *fork;
                fork.count += 1;
                let at = self.branch(now, now.count);
                self.tank.spill.get(at..at + W)
            }
            None => self.tank.cells.get(self.at * W..(self.at + 1) * W),
        };
        for (cell, x) in place.unwrap_or_default().iter().zip(row) {
            cell.store(x.to_bits(), Relaxed);
        }
        self.at += 1;
        if self.at == self.tank.rows {
            self.at = 0;
        }
        if let Some(fork) = self.fork {
            if let Some(written) = self.tank.written.get(fork.lane) {
                written.store(fork.count, Relaxed);
            }
        } else {
            self.tank.head.store(self.at, Relaxed);
        }
        self.valid = (self.valid + 1).min(self.tank.rows);
        let row = row.map(f64::from);
        let peak = row.iter().fold(0.0f64, |peak, x| peak.max(x.abs()));
        self.quiet = if peak == 0.0 { self.quiet + 1 } else { 0 };
        self.marks.push(peak, row.iter().map(|x| x * x).sum());
    }

    /// 新しいほうから `rows` 行の、いちばん大きな値の上界。
    pub(super) fn peak(&self, rows: usize) -> f64 {
        let marks = self.marks.recent(rows);
        marks.fold(0.0, |peak, mark| peak.max(mark.peak))
    }

    /// 新しいほうから `rows` 行の、2 乗の和の上界。
    pub(super) fn energy(&self, rows: usize) -> f64 {
        self.marks.recent(rows).map(|mark| mark.energy).sum()
    }

    /// 新しいほうから `rows` 行の、区切りごとの長さ (2 乗の和の平方根) を足したものの上界。
    pub(super) fn lengths(&self, rows: usize) -> f64 {
        let marks = self.marks.recent(rows);
        marks.map(|mark| mark.energy.sqrt()).sum()
    }
}

/// `N` 本の読みどころ (何フレーム前を読むか)。動かすと、前のところと新しいところの両方を読んで、まっすぐつなぐ。
///
/// 読みどころをずらしていく (テープの速さを変える) のではないので、途中で音の高さは変わらない。つないでいる途中でまた動かしたら、
/// つなぎ終えてから、そのとき最後に言われたところへ向かう: 聞こえるのは、いつも 2 か所まで。
#[derive(Debug, Clone)]
pub(super) struct Glide<const N: usize> {
    pub(super) from: [usize; N],
    pub(super) to: [usize; N],
    pub(super) want: [usize; N],
    frames: u32,
    left: u32,
}

impl<const N: usize> Glide<N> {
    pub(super) const fn new() -> Self {
        Self {
            from: [1; N],
            to: [1; N],
            want: [1; N],
            frames: 0,
            left: 0,
        }
    }

    /// `want` へ、`frames` フレームかけて向かう。
    pub(super) const fn aim(&mut self, want: [usize; N], frames: u32) {
        self.want = want;
        self.frames = frames;
    }

    /// いますぐ、目標のところにする。
    pub(super) const fn arrive(&mut self) {
        (self.from, self.to, self.left) = (self.want, self.want, 0);
    }

    pub(super) fn gliding(&self) -> bool {
        self.left > 0 || self.want != self.to
    }

    /// 1 フレーム進める。返すのは、新しいところ (`to`) の割合と、`from`・`to` が替わったか。
    #[inline]
    pub(super) fn advance(&mut self) -> (f64, bool) {
        if !self.gliding() {
            return (0.0, false);
        }
        let begins = self.left == 0;
        if begins {
            (self.from, self.to) = (self.to, self.want);
            self.left = self.frames.max(1);
        }
        self.left -= 1;
        let share = 1.0 - f64::from(self.left) / f64::from(self.frames.max(1));
        (share, begins)
    }

    /// つなぎ終えたか ([`Self::advance`] で最後のフレームを通したあと)。そうなら、前のところを忘れて真を返す。
    #[inline]
    pub(super) fn landed(&mut self) -> bool {
        let landed = self.left == 0 && self.from != self.to;
        if landed {
            self.from = self.to;
        }
        landed
    }

    /// いちばん古い読みどころ。
    pub(super) fn longest(&self) -> usize {
        let all = self.from.iter().chain(&self.to).chain(&self.want);
        all.copied().max().unwrap_or(0)
    }
}
