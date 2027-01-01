//! 鳴らしながら少しずつ読む音 (#143) の、読む側。スレッドもロックも持たない: 持つのは、音を鳴らす側 (`aoto-desktop`)。
//!
//! ```text
//! 鳴らす側 ── News::Wanted ─▶ Reading::next ─▶ Errand (錠の外で読む) ─▶ Reading::take ── lend ─▶ 鳴らす側
//! ```
//!
//! - **読むあいだ、誰も待たせない。** [`Errand::run`] は、何も借りていない。答えないドライブで返らなくても、止まるのは、それを進めるスレッドだけ。
//! - **急ぐものから。** 鳴っている音が頼んだもの (あと何フレームで要るか) が先で、鳴り始めうるところ ([`starts`]) は、そのあと。
//! - **フォルダは、塊ごとに探す。** 保存し直しやフォルダの移動で場所が替われば、次の塊から、新しいところで読む。
//! - **読めなかった塊は、間を置いて、また読む。** 鳴っている音は、ブロックごとに頼み続ける: すぐ読み直すと、読めないファイルを叩き続ける。
//! - **答えないドライブ。** [`STUCK_AFTER`](crate::STUCK_AFTER) のあいだ 1 つも返らなければ、その読み手を諦める。同じフォルダは、もう頼まない。
//!   ほかのフォルダに替わったら、新しい読み手で読む。諦めた読み手が [`MOST_STUCK`] 人になったら、もう増やさず、そう言う。

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::Duration;

use aoto_core::{AssetSource, Beats, Project, SampleRate};
use aoto_engine::larder::{larder, openings, starts, underfoot, Keeper, Larder, News, Place, Stay};
use aoto_file::{Heard, Progress, Unloaded};
use aoto_ipc::{LongDrive, LongSounds, LongTrouble};
use aoto_pcm::{Piece, Samples, SoundKey, Streamed};

use crate::answering::Answering;
use crate::jobs::{AssetsOf, Disk};
use crate::samples::status_of;

/// 先に貸しておく塊の数の上限。ステレオの塊は 256 KiB なので、64 MiB。
const KEPT: usize = 256;

/// 先に貸しておく塊のうち、スロットのクリップが使ってよい数。残りは、曲のもの。
pub(crate) const KEPT_FOR_SLOTS: usize = 192;

/// スロットのクリップ 1 つが、先に貸しておいてもらう塊の数の上限: 鳴り始めるところと、ループの頭の、それぞれの塊と次の塊。
pub(crate) const KEPT_A_CLIP: usize = 4;

/// 鳴っている音が頼む塊の数の上限。同じく 64 MiB。
const PASSING: usize = 256;

/// 諦めた読み手が、これだけになったら、もう増やさない。
pub const MOST_STUCK: usize = 4;

/// 読めなかった塊を、また読むまでの間。
const AGAIN_AFTER: Duration = Duration::from_secs(1);

/// 少しずつ読む音のファイルの、ある場所。まだディスクを見ていない。
#[derive(Clone)]
pub struct SoundFiles {
    pub(crate) files: Disk,
    pub(crate) place: AssetsOf,
}

/// 読む塊 1 つ。何も借りていない。
#[must_use = "run して、返ったものを Reading::take に渡すまで、次は始まらない"]
pub struct Errand {
    reader: u64,
    place: Place,
    from: SoundFiles,
    source: AssetSource,
    record: Streamed,
    progress: Arc<Progress>,
}

/// 読み終えた塊か、読めなかった理由。
#[must_use = "Reading::take に渡すまで、次は始まらない"]
pub struct Brought {
    reader: u64,
    place: Place,
    piece: Result<Piece, Unloaded>,
}

impl Errand {
    /// 読む。答えないディスクでは、返らないこともある。中で panic しても、読めなかったものとして返る。
    pub fn run(self) -> Brought {
        let files = Heard {
            files: Arc::clone(&self.from.files),
            progress: Arc::clone(&self.progress),
        };
        let read = || {
            let folder = self.from.place.find(&files);
            let folder = folder.map_err(|_| Unloaded::Missing)?;
            let which = (&*self.record, self.place.piece);
            folder.piece(&files, &self.source, which, &self.progress)
        };
        let piece = catch_unwind(AssertUnwindSafe(read)).unwrap_or(Err(Unloaded::Unreadable));
        Brought {
            reader: self.reader,
            place: self.place,
            piece,
        }
    }
}

/// いま読んでいる塊。
struct Running {
    place: Place,
    /// どのフォルダで探しているか。
    from: AssetsOf,
    progress: Arc<Progress>,
    answering: Answering,
}

/// 読む側が要るもの: どの音を、どこから。
struct Known {
    source: AssetSource,
    record: Streamed,
}

/// 少しずつ読む音 1 つの、うまくいっていないこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Trouble {
    /// 塊が間に合わず、鳴らせなかったフレーム (出力のレートで)。
    pub late: u64,
    /// 最後に読もうとして、読めなかった理由。
    pub why: Option<Unloaded>,
}

/// 読む側。
#[derive(Default)]
pub struct Reading {
    keeper: Option<Keeper>,
    from: Option<SoundFiles>,
    sounds: BTreeMap<SoundKey, Known>,
    /// 先に貸しておく塊。
    kept: BTreeSet<Place>,
    /// 頼まれて、まだ貸していない塊と、あと何フレームで要るか。
    wanted: BTreeMap<Place, u64>,
    failed: BTreeMap<Place, Duration>,
    troubles: BTreeMap<SoundKey, Trouble>,
    running: Option<Running>,
    /// いまの読み手の番号。諦めるたびに増える。
    reader: u64,
    /// 諦めて、まだ戻っていない読み手と、待っているフォルダ。
    stuck: BTreeMap<u64, AssetsOf>,
    /// 代わりの読み手を起こさなかった: 次に戻ってきたものが、いまの読み手になる。
    vacant: bool,
}

impl Reading {
    /// 新しい流れの、塊を借りる口。前の流れに貸していた塊は、流れと一緒に捨てる。
    pub fn stream(&mut self) -> Larder {
        let (keeper, kept) = larder(KEPT + PASSING);
        self.keeper = Some(keeper);
        self.wanted.clear();
        kept
    }

    /// いまの文書に合わせる。`playhead` のまわりを見るので、鳴らしているあいだは、1 秒に 1 度は呼ぶ。
    pub fn follow(
        &mut self,
        from: SoundFiles,
        (project, samples): (&Project, &Samples),
        (rate, playhead): (SampleRate, Beats),
    ) {
        if (self.from.as_ref()).is_none_or(|own| own.place != from.place) {
            self.failed.clear();
        }
        self.from = Some(from);
        let now = project.assets.iter().filter_map(|asset| {
            let record = samples.streamed(&asset.source)?.clone();
            let source = asset.source.clone();
            Some((*record.key(), Known { source, record }))
        });
        let now: BTreeMap<_, _> = now.collect();
        // 文書から消えた音も、鳴っている発音が持っているあいだは、読み続ける。
        self.sounds
            .retain(|key, own| now.contains_key(key) || own.record.is_held_by_others());
        self.sounds.extend(now);
        let sounds = &self.sounds;
        self.troubles.retain(|key, _| sounds.contains_key(key));
        self.failed
            .retain(|place, _| sounds.contains_key(&place.sound));
        // スロットの頭は、いつも入る (入らない音は、少しずつ読む音にしない)。曲のものは、残りに入るだけ。
        let mut next = openings(project, samples, rate);
        let rest = starts(project, samples, rate, playhead);
        let rest: Vec<_> = rest.difference(&next).copied().collect();
        let left = KEPT.saturating_sub(next.len());
        next.extend(rest.into_iter().take(left));
        if let Some(keeper) = &mut self.keeper {
            for place in self.kept.difference(&next) {
                keeper.recall(place);
            }
            // 鳴っている音のために貸してあって、もう返るところのものも、ここからは置いておく。
            for place in &next {
                keeper.keep(place);
            }
        }
        self.kept = next;
        // 跳んだ先か、再生位置に置かれたもの: 鳴らす側が着いて頼むのを待たずに、ほかより先に読む。
        let here = underfoot(project, samples, rate, playhead);
        self.wanted.extend(here.into_iter().map(|place| (place, 0)));
    }

    /// 次に読む塊。読んでいる最中か、読むものがなければ `None`。戻ってきた塊は、ここで解放する。
    pub fn next(&mut self, now: Duration) -> Option<Errand> {
        let keeper = self.keeper.as_mut()?;
        while keeper.reclaim().is_some() {}
        while let Some(news) = keeper.news() {
            match news {
                News::Wanted { place, due } => drop(self.wanted.insert(place, due)),
                News::Late { sound, frames } => {
                    let own = self.troubles.entry(sound).or_default();
                    own.late = own.late.saturating_add(frames);
                }
            }
        }
        let sounds = &self.sounds;
        self.wanted
            .retain(|place, _| !keeper.has_lent(place) && sounds.contains_key(&place.sound));
        // 流れが閉じたか、いっぱいなら、読んでも貸せない。次の流れか、戻ってくるのを待つ。
        if self.running.is_some() || keeper.is_abandoned() || keeper.is_full() {
            return None;
        }
        let from = self.from.clone()?;
        if self.stuck.len() >= MOST_STUCK || self.stuck.values().any(|own| *own == from.place) {
            return None;
        }
        let ready = |place: &Place| {
            let failed = self.failed.get(place);
            failed.is_none_or(|at| now.saturating_sub(*at) >= AGAIN_AFTER)
        };
        let urgent = self.wanted.iter().filter(|(place, _)| ready(place));
        let urgent = urgent.min_by_key(|(_, due)| **due).map(|(place, _)| *place);
        let first = || {
            let mut kept = self.kept.iter();
            kept.find(|place| !keeper.has_lent(place) && ready(place))
                .copied()
        };
        let place = urgent.or_else(first)?;
        self.wanted.remove(&place);
        let Known { source, record } = self.sounds.get(&place.sound)?;
        let progress = Arc::new(Progress::default());
        self.running = Some(Running {
            place,
            from: from.place.clone(),
            progress: Arc::clone(&progress),
            answering: Answering::default(),
        });
        Some(Errand {
            reader: self.reader,
            place,
            from,
            source: source.clone(),
            record: record.clone(),
            progress,
        })
    }

    /// 読み終えたものを貸す。諦めた読み手のものなら、捨てる: 返ってきたので、そのフォルダは、また読める。
    /// 返すのは、その読み手が、続けて読んでよいか (諦めたあとで、代わりがいるなら、そこで終わる)。
    pub fn take(&mut self, brought: Brought, now: Duration) -> bool {
        let Brought {
            reader,
            place,
            piece,
        } = brought;
        if reader != self.reader {
            self.stuck.remove(&reader);
            return std::mem::take(&mut self.vacant);
        }
        self.running = None;
        match piece {
            Ok(piece) => {
                self.failed.remove(&place);
                if let Some(own) = self.troubles.get_mut(&place.sound) {
                    own.why = None;
                }
                let stay = if self.kept.contains(&place) {
                    Stay::Kept
                } else {
                    Stay::Passing
                };
                if let Some(keeper) = &mut self.keeper {
                    let _ = keeper.lend(place, piece, stay);
                }
            }
            Err(why) => {
                self.failed.insert(place, now);
                if self.sounds.contains_key(&place.sound) {
                    self.troubles.entry(place.sound).or_default().why = Some(why);
                }
            }
        }
        true
    }

    /// 時刻 `now` に見回る。読み手がディスクの答えを待ったままなら、諦める。返すのは、代わりの読み手を起こすか。
    pub fn tend(&mut self, now: Duration) -> bool {
        let Some(running) = &mut self.running else {
            return false;
        };
        running.answering.look(now, running.progress.answers());
        if !running.answering.has_given_up() {
            return false;
        }
        if let Some(Running { from, place, .. }) = self.running.take() {
            self.stuck.insert(self.reader, from);
            // 答えるところに替われば、また読む。
            self.wanted.remove(&place);
        }
        self.reader += 1;
        self.vacant = self.stuck.len() >= MOST_STUCK;
        !self.vacant
    }

    /// いまの文書のフォルダが、答えないか。もう読み手を増やせないときも。
    #[must_use]
    pub fn is_not_answering(&self) -> bool {
        let here = self.from.as_ref().map(|own| &own.place);
        self.stuck.len() >= MOST_STUCK || self.stuck.values().any(|own| Some(own) == here)
    }

    /// 少しずつ読む音が、1 つもないか。
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.sounds.is_empty()
    }

    /// 画面と CLI に見せる形。`rate` は、遅れを数えた流れのレート。
    #[must_use]
    pub fn shown(&self, rate: SampleRate) -> LongSounds {
        let drive = if self.stuck.len() >= MOST_STUCK {
            LongDrive::GaveUp
        } else if self.is_not_answering() {
            LongDrive::NotAnswering
        } else {
            LongDrive::Answers
        };
        let ms = |frames: u64| frames.saturating_mul(1_000).div_ceil(u64::from(rate.hz()));
        let mut troubles: Vec<_> = (self.troubles())
            .filter(|(_, own)| *own != Trouble::default())
            .map(|(source, own)| LongTrouble {
                name: source.name.clone(),
                content: source.content,
                late_ms: ms(own.late),
                unread: own.why.map(status_of),
            })
            .collect();
        troubles.sort_by(|a, b| (&a.name, &a.content).cmp(&(&b.name, &b.content)));
        LongSounds { drive, troubles }
    }

    /// 少しずつ読む音の、うまくいっていないこと。
    pub fn troubles(&self) -> impl Iterator<Item = (&AssetSource, Trouble)> {
        let known = |(key, own): (&SoundKey, &Trouble)| Some((&self.sounds.get(key)?.source, *own));
        self.troubles.iter().filter_map(known)
    }
}

#[cfg(test)]
mod tests;
