//! 読み込んだ音の置き場。中身の指紋と、長さ・チャンネル・レートと、形 (音か、ウェーブテーブルの表か) の組 ([`SoundKey`]) で引く。
//!
//! 表は、音から作ったもの ([`Cut`])。同じファイルを、音としても表としても使えば、2 つ置く。大きさも、手放し方も、同じ決まり。

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

use aoto_core::{AssetSource, Identity};

use crate::table::{Wavetable, WavetableError};
use crate::{resident_bytes, Pcm, Survey};

/// どの音か。中身の指紋だけでなく、参照の言う長さ・チャンネル・レートも揃って、はじめて同じ音。
///
/// 置き場は、入れた音の実物からこれを作る ([`Shelf::insert`])。だから、形式を偽った参照では、本物が置いてあっても引けず、
/// ここから求める大きさ ([`SoundKey::bytes`]) は、置いてある実物の大きさと違わない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SoundKey {
    content: Identity,
    frames: u64,
    channels: u16,
    rate: u32,
    /// 表にしたものなら、その周期の数。
    cycles: Option<u64>,
    /// 音そのものは置かずに、少しずつ読んで鳴らすものか。
    streamed: bool,
}

impl SoundKey {
    fn of(content: Identity, pcm: &Pcm) -> Self {
        Self {
            content,
            frames: pcm.frames() as u64,
            channels: if pcm.is_stereo() { 2 } else { 1 },
            rate: pcm.rate().hz(),
            cycles: None,
            streamed: false,
        }
    }

    /// `source` を、少しずつ読んで鳴らすもの。
    #[must_use]
    pub fn streamed(source: &AssetSource) -> Self {
        Self {
            streamed: true,
            ..Self::from(source)
        }
    }

    /// 同じ音か。まるごと置くか、少しずつ読むかは、見ない。
    #[must_use]
    pub fn is_same_sound(&self, other: &Self) -> bool {
        let streamed = self.streamed;
        *self == Self { streamed, ..*other }
    }

    #[must_use]
    pub const fn is_streamed(&self) -> bool {
        self.streamed
    }

    /// `source` を表にしたもの。長さが合わなければ `None`。
    #[must_use]
    pub fn table(source: &AssetSource) -> Option<Self> {
        Some(Self {
            cycles: Some(source.cycles().ok()?),
            ..Self::from(source)
        })
    }

    #[must_use]
    pub const fn is_table(&self) -> bool {
        self.cycles.is_some()
    }

    #[must_use]
    pub const fn content(&self) -> &Identity {
        &self.content
    }

    /// 読み込んだときの大きさ (バイト)。少しずつ読むものは、記録の大きさ (打音の数だけは、ありうる上限で数える)。塊は入らない。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        if self.streamed {
            return Survey::bytes_of(self.frames, self.rate);
        }
        let sound = resident_bytes(self.frames, self.channels);
        self.cycles.map_or(sound, Wavetable::bytes_of)
    }

    /// 置き場の上限に数える大きさ。少しずつ読む音の記録は、数えない: 小さく (1 時間のステレオで 2 MB に届かない)、使わなくなれば、次の
    /// [`Shelf::trim`] で必ず手放す。数えると、上限いっぱいの置き場で、記録を読めないことになる。
    fn counted(&self) -> u64 {
        if self.streamed {
            0
        } else {
            self.bytes()
        }
    }

    /// 読み込むために空けてもらう大きさ (バイト)。表は、もとの音も一緒に持つ。少しずつ読む音の記録は、上限に数えないので 0。
    #[must_use]
    pub fn reading_bytes(&self) -> u64 {
        if self.streamed {
            return 0;
        }
        let sound = resident_bytes(self.frames, self.channels);
        let table = self.cycles.map_or(0, Wavetable::bytes_of);
        sound.saturating_add(table)
    }
}

impl From<&AssetSource> for SoundKey {
    fn from(source: &AssetSource) -> Self {
        Self {
            content: source.content,
            frames: source.frames,
            channels: source.channels,
            rate: source.sample_rate,
            cycles: None,
            streamed: false,
        }
    }
}

/// 置き場の音 1 つの手がかり。写しても、捨てても、音のメモリは動かない (このモジュールの親の「音声スレッドでは解放しない」)。
///
/// 作れるのは [`Shelf::insert`] だけ。
#[derive(Debug, Clone)]
pub struct Sample(Arc<(SoundKey, Pcm)>);

impl Sample {
    /// どの音か。
    #[must_use]
    pub fn key(&self) -> &SoundKey {
        &self.0 .0
    }
}

impl Deref for Sample {
    type Target = Pcm;

    fn deref(&self) -> &Pcm {
        &self.0 .1
    }
}

/// 同じ音か (中身を 1 サンプルずつは比べない)。
impl PartialEq for Sample {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// 音から作った表 ([`Wavetable::cut`])。置き場に入れる形 ([`Shelf::insert_table`])。
#[derive(Debug)]
pub struct Cut {
    key: SoundKey,
    table: Wavetable,
    broken: u64,
}

impl Cut {
    /// 中身が `content` の音 `sound` を切る。長くかかる (いちばん大きい表で 0.2 秒ほど)。
    ///
    /// # Errors
    ///
    /// 表にならない長さのとき、メモリを確保できないとき。
    pub fn of(content: Identity, sound: &Pcm) -> Result<Self, WavetableError> {
        let table = Wavetable::cut(sound)?;
        Ok(Self {
            key: SoundKey {
                cycles: Some(table.frames() as u64),
                ..SoundKey::of(content, sound)
            },
            table,
            broken: sound.broken_samples(),
        })
    }
}

/// 置き場の表 1 つの手がかり。[`Sample`] と同じく、写しても、捨てても、メモリは動かない。
#[derive(Debug, Clone)]
pub struct Table(Arc<Cut>);

impl Table {
    /// もとの音で 0 に置き換えた、数でない値の数。
    #[must_use]
    pub fn broken_samples(&self) -> u64 {
        self.0.broken
    }
}

impl Deref for Table {
    type Target = Wavetable;

    #[inline]
    fn deref(&self) -> &Wavetable {
        &self.0.table
    }
}

/// 同じ表か (中身は比べない)。
impl PartialEq for Table {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// 少しずつ読んで鳴らす音 1 つの手がかり: 記録 ([`Survey`]) と、どの音か。音そのものは持たない。[`Sample`] と同じく、写しても、捨てても、
/// メモリは動かない。
#[derive(Debug, Clone)]
pub struct Streamed(Arc<(SoundKey, Survey)>);

impl Streamed {
    /// この手がかりと置き場のほかに、計画か発音が持っているか。
    #[must_use]
    pub fn is_held_by_others(&self) -> bool {
        Arc::strong_count(&self.0) > 2
    }

    /// どの音か。塊を引く名前になる: 同じファイルなら、どのクリップでも同じ。
    #[must_use]
    pub fn key(&self) -> &SoundKey {
        &self.0 .0
    }
}

impl Deref for Streamed {
    type Target = Survey;

    fn deref(&self) -> &Survey {
        &self.0 .1
    }
}

/// 同じ音か (記録は比べない)。
impl PartialEq for Streamed {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// 置いてあるもの 1 つ。
#[derive(Debug, Clone, PartialEq)]
enum Stored {
    Sound(Sample),
    Table(Table),
    Streamed(Streamed),
}

impl Stored {
    /// 手がかりの数。
    fn holders(&self) -> usize {
        match self {
            Self::Sound(own) => Arc::strong_count(&own.0),
            Self::Table(own) => Arc::strong_count(&own.0),
            Self::Streamed(own) => Arc::strong_count(&own.0),
        }
    }

    const fn sound(&self) -> Option<&Sample> {
        match self {
            Self::Sound(own) => Some(own),
            Self::Table(_) | Self::Streamed(_) => None,
        }
    }

    const fn table(&self) -> Option<&Table> {
        match self {
            Self::Sound(_) | Self::Streamed(_) => None,
            Self::Table(own) => Some(own),
        }
    }

    const fn streamed(&self) -> Option<&Streamed> {
        match self {
            Self::Sound(_) | Self::Table(_) => None,
            Self::Streamed(own) => Some(own),
        }
    }
}

/// 置き場から借りた音の組。計画を作る側に渡す。持っているあいだ、置き場は、その音を手放さない。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Samples(BTreeMap<SoundKey, Stored>);

impl Samples {
    /// 1 つも借りていない組。
    pub const NONE: Self = Self(BTreeMap::new());

    /// 参照 `source` が言うとおりの音。
    #[must_use]
    pub fn get(&self, source: &AssetSource) -> Option<&Sample> {
        self.0.get(&SoundKey::from(source))?.sound()
    }

    /// 参照 `source` が言うとおりの音から作った表。
    #[must_use]
    pub fn table(&self, source: &AssetSource) -> Option<&Table> {
        self.0.get(&SoundKey::table(source)?)?.table()
    }

    /// 参照 `source` が言うとおりの、少しずつ読む音。
    #[must_use]
    pub fn streamed(&self, source: &AssetSource) -> Option<&Streamed> {
        self.0.get(&SoundKey::streamed(source))?.streamed()
    }
}

/// 上限に入らないので、置かなかった。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    /// 置くのに要るバイト数 (いま使っている音と、読み込んでいる音を含む)。
    pub needed: u64,
    pub limit: u64,
}

/// 置き場に空けてもらった、これから読む音 1 つのための場所。
///
/// 音のメモリは、読み始めるときに確保する。だから、場所も読む前に取る ([`Shelf::reserve`])。入れる ([`Shelf::insert`]) か、
/// 返す ([`Shelf::give_back`]) まで、置き場の大きさに数える。
#[derive(Debug)]
#[must_use = "insert か give_back に渡すまで、置き場の大きさに数え続ける"]
pub struct Room(u64);

#[derive(Debug)]
struct Entry {
    stored: Stored,
    /// 最後に使うと言われた順番 (大きいほど新しい)。
    used: u64,
}

/// 読み込んだ音の置き場 (制御側に 1 つ)。大きさの上限を持つ。
#[derive(Debug)]
pub struct Shelf {
    entries: BTreeMap<SoundKey, Entry>,
    /// 読み込んでいる音のために空けてある大きさ。
    reserved: u64,
    limit: u64,
    clock: u64,
}

impl Shelf {
    /// 上限が `limit` バイトの、空の置き場。
    #[must_use]
    pub const fn new(limit: u64) -> Self {
        Self {
            entries: BTreeMap::new(),
            reserved: 0,
            limit,
            clock: 0,
        }
    }

    #[must_use]
    pub const fn limit(&self) -> u64 {
        self.limit
    }

    /// 置いてある音と、読み込んでいる音の大きさの合計 (バイト)。まだ誰かが鳴らしている、前の音も入る。少しずつ読む音の記録は入らない。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.reserved + self.entries.keys().map(SoundKey::counted).sum::<u64>()
    }

    #[must_use]
    pub fn get(&self, key: &SoundKey) -> Option<&Sample> {
        self.entries.get(key)?.stored.sound()
    }

    /// 音か表が、置いてあるか。
    #[must_use]
    pub fn holds(&self, key: &SoundKey) -> bool {
        self.entries.contains_key(key)
    }

    /// `keys` のうち、置いてあるものを借りる。
    #[must_use]
    pub fn lend(&self, keys: impl IntoIterator<Item = SoundKey>) -> Samples {
        let found = |key: SoundKey| Some((key, self.entries.get(&key)?.stored.clone()));
        Samples(keys.into_iter().filter_map(found).collect())
    }

    /// これから読む `bytes` バイトの音のために、場所を空けておく ([`Shelf::make_room`])。
    ///
    /// # Errors
    ///
    /// 誰も使っていない音を手放しても、上限に入らないとき。
    pub fn reserve(&mut self, bytes: u64) -> Result<Room, Refused> {
        self.make_room(bytes)?;
        self.reserved += bytes;
        Ok(Room(bytes))
    }

    /// 使わなかった場所を返す。
    pub fn give_back(&mut self, Room(bytes): Room) {
        self.reserved = self.reserved.saturating_sub(bytes);
    }

    /// 中身が `content` の音を、空けてあった場所 `room` に置く。もうあれば、あるものを使う (`pcm` は捨てる)。
    ///
    /// # Errors
    ///
    /// `room` より大きくて、誰も使っていない音を手放しても、上限に入らないとき。
    pub fn insert(&mut self, room: Room, content: Identity, pcm: Pcm) -> Result<Sample, Refused> {
        self.give_back(room);
        let key = SoundKey::of(content, &pcm);
        if let Some(sample) = self.get(&key).cloned() {
            return Ok(sample);
        }
        let sample = Sample(Arc::new((key, pcm)));
        self.place(key, Stored::Sound(sample.clone()))?;
        Ok(sample)
    }

    /// 音から作った表を、空けてあった場所 `room` に置く。もうあれば、あるものを使う (`cut` は捨てる)。
    ///
    /// # Errors
    ///
    /// [`Shelf::insert`] と同じ。
    pub fn insert_table(&mut self, room: Room, cut: Cut) -> Result<(), Refused> {
        self.give_back(room);
        let key = cut.key;
        if self.holds(&key) {
            return Ok(());
        }
        self.place(key, Stored::Table(Table(Arc::new(cut))))
    }

    /// 中身が `content` の音を聞いた記録を、空けてあった場所 `room` に置く。もうあれば、あるものを使う (`survey` は捨てる)。
    ///
    /// # Errors
    ///
    /// [`Shelf::insert`] と同じ。
    pub fn insert_survey(
        &mut self,
        room: Room,
        content: Identity,
        survey: Survey,
    ) -> Result<(), Refused> {
        self.give_back(room);
        let key = SoundKey {
            content,
            frames: survey.frames() as u64,
            channels: if survey.is_stereo() { 2 } else { 1 },
            rate: survey.rate().hz(),
            cycles: None,
            streamed: true,
        };
        if self.holds(&key) {
            return Ok(());
        }
        self.place(key, Stored::Streamed(Streamed(Arc::new((key, survey)))))
    }

    fn place(&mut self, key: SoundKey, stored: Stored) -> Result<(), Refused> {
        self.make_room(key.counted())?;
        self.clock += 1;
        let used = self.clock;
        self.entries.insert(key, Entry { stored, used });
        Ok(())
    }

    /// `keys` を、いま使っているものとして覚える (手放す順で、いちばん後になる)。
    pub fn touch(&mut self, keys: impl IntoIterator<Item = SoundKey>) {
        self.clock += 1;
        for key in keys {
            if let Some(entry) = self.entries.get_mut(&key) {
                entry.used = self.clock;
            }
        }
    }

    /// あと `bytes` バイト置けるように、**誰も持っていない音**を、長く使っていないものから手放す。
    /// 計画か発音が 1 つでも持っている音は、手放さない。
    ///
    /// # Errors
    ///
    /// それでも上限に入らないとき。そのときは、1 つも手放さない。
    pub fn make_room(&mut self, bytes: u64) -> Result<(), Refused> {
        for key in self.room_for(bytes)? {
            self.entries.remove(&key);
        }
        Ok(())
    }

    /// あと `bytes` バイト置けるか ([`Shelf::make_room`] が通るか)。何も手放さない。
    #[must_use]
    pub fn has_room(&self, bytes: u64) -> bool {
        self.room_for(bytes).is_ok()
    }

    /// あと `bytes` バイト置くために手放す音。
    fn room_for(&self, bytes: u64) -> Result<Vec<SoundKey>, Refused> {
        let (leaving, left) = self.leaving(self.limit.saturating_sub(bytes));
        let needed = left.saturating_add(bytes);
        if needed > self.limit {
            return Err(Refused {
                needed,
                limit: self.limit,
            });
        }
        Ok(leaving)
    }

    /// 置いてある音の合計が `target` バイトになるまで、誰も持っていない音を、長く使っていないものから手放す。
    /// 持たれている音だけで超えていれば、それは残る。少しずつ読む音の記録は、`target` によらず、最後の [`Shelf::touch`] で使うと言われず、
    /// 誰も持っていなければ、手放す。
    pub fn trim(&mut self, target: u64) {
        let clock = self.clock;
        self.entries.retain(|key, entry| {
            !key.is_streamed() || entry.used >= clock || entry.stored.holders() > 1
        });
        for key in self.leaving(target).0 {
            self.entries.remove(&key);
        }
    }

    /// 合計を `target` バイト以下にするために手放す音と、そのあとの合計。
    fn leaving(&self, target: u64) -> (Vec<SoundKey>, u64) {
        let mut total = self.bytes();
        let mut idle: Vec<(u64, SoundKey, u64)> = (self.entries.iter())
            // 手がかりを写せるのは、手がかりを持っているものだけ。1 つしかなければ、それは置き場のもので、増えようがない。
            .filter(|(_, entry)| entry.stored.holders() == 1)
            .map(|(key, entry)| (entry.used, *key, key.counted()))
            .collect();
        idle.sort_unstable();
        let mut leaving = Vec::new();
        for (_, key, size) in idle {
            if total <= target {
                break;
            }
            total -= size;
            leaving.push(key);
        }
        (leaving, total)
    }
}

impl Drop for Shelf {
    /// まだ借りられている音は、解放せずに置いていく: 借りているのが音声スレッドなら、最後に捨てるのもそこになってしまう。
    fn drop(&mut self) {
        for (_, entry) in std::mem::take(&mut self.entries) {
            if entry.stored.holders() > 1 {
                #[expect(
                    clippy::mem_forget,
                    reason = "置き場より長く鳴る音を、音声スレッドに解放させない。起きるのは、アプリの終わりだけ"
                )]
                std::mem::forget(entry);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::SampleRate;
    use proptest::prelude::*;

    use super::*;
    use crate::{resident_bytes, Loader};

    fn sound(frames: u64) -> Pcm {
        let rate = SampleRate::new(48_000).expect("rate");
        let mut loader = Loader::new(frames, 1, rate).expect("memory");
        loader.push(&vec![0.5; usize::try_from(frames).expect("small")]);
        loader.finish().expect("complete")
    }

    fn name(n: u8) -> Identity {
        Identity::from_digest(100, [n; 32])
    }

    /// `sound(frames)` を `name(n)` として引く鍵。
    fn key(n: u8, frames: u64) -> SoundKey {
        SoundKey {
            content: name(n),
            frames,
            channels: 1,
            rate: 48_000,
            cycles: None,
            streamed: false,
        }
    }

    fn put(shelf: &mut Shelf, n: u8, frames: u64) -> Result<Sample, Refused> {
        let room = shelf.reserve(resident_bytes(frames, 1))?;
        shelf.insert(room, name(n), sound(frames))
    }

    #[test]
    fn a_sound_that_is_being_read_already_takes_its_room() {
        let one = resident_bytes(100, 1);
        let mut shelf = Shelf::new(2 * one);
        put(&mut shelf, 0, 100).expect("room");
        let first = shelf.reserve(one).expect("room");
        assert_eq!(shelf.bytes(), 2 * one);
        // 2 つめの場所は、誰も使っていない音を手放して作る。それでも足りなければ、断る。
        let second = shelf.reserve(one).expect("the idle sound leaves");
        assert!(shelf.get(&key(0, 100)).is_none());
        assert!(!shelf.has_room(1));
        let refused = shelf.reserve(1).expect_err("everything is being read");
        assert_eq!((refused.needed, refused.limit), (2 * one + 1, 2 * one));
        shelf.give_back(second);
        assert_eq!(shelf.bytes(), one);
        shelf.insert(first, name(1), sound(100)).expect("its room");
        assert_eq!(shelf.bytes(), one);
        assert!(shelf.get(&key(1, 100)).is_some());
    }

    #[test]
    fn a_sound_is_found_only_by_what_it_really_is() {
        let mut shelf = Shelf::new(1 << 20);
        let real = put(&mut shelf, 0, 100).expect("room");
        let right = key(0, 100);
        assert_eq!(right.bytes(), real.bytes());
        let lies = [
            SoundKey {
                frames: 99,
                ..right
            },
            SoundKey {
                channels: 2,
                ..right
            },
            SoundKey {
                rate: 44_100,
                ..right
            },
            key(1, 100),
        ];
        assert!(lies.iter().all(|lie| shelf.get(lie).is_none()));
        assert_eq!(shelf.get(&right), Some(&real));
    }

    /// 少しずつ読む音は、まるごとの音とも表とも別に置かれ、記録は上限に数えない: いっぱいの置き場にも入る。使うと言われているか、借りられて
    /// いるあいだだけ、残る。
    #[test]
    fn a_record_of_a_long_sound_is_kept_apart_while_it_is_used_and_takes_no_room() {
        let rate = SampleRate::new(48_000).expect("rate");
        // 打音が、いちばん詰まっている音。
        let clicks = |frame: u32| f64::from(u8::from(frame.is_multiple_of(2_400)));
        let samples: Vec<f64> = (0..480_000).map(clicks).collect();
        let survey = || {
            let mut surveyor = crate::Surveyor::new(480_000, 1, rate).expect("room");
            surveyor.push(&samples, |_| crate::Seal([0; 32]));
            surveyor.finish(|_| crate::Seal([0; 32])).expect("whole")
        };
        assert!(survey().onsets().len() > 150);
        let whole = key(0, 480_000);
        let source = AssetSource {
            name: "long.wav".into(),
            content: name(0),
            channels: 1,
            sample_rate: 48_000,
            frames: 480_000,
        };
        let long = SoundKey::streamed(&source);
        assert!(long.is_streamed() && !whole.is_streamed() && long != whole);
        assert!(long.bytes() >= survey().bytes() && long.bytes() < whole.bytes() / 100);
        let mut shelf = Shelf::new(resident_bytes(100, 1));
        let full = put(&mut shelf, 9, 100).expect("room");
        for _ in 0..2 {
            let room = shelf.reserve(long.reading_bytes()).expect("room");
            shelf.insert_survey(room, name(0), survey()).expect("room");
            assert_eq!(shelf.bytes(), shelf.limit());
        }
        assert!(shelf.holds(&long) && !shelf.holds(&whole) && shelf.get(&long).is_none());
        let lent = shelf.lend([long, whole]);
        assert!(lent.get(&source).is_none() && lent.table(&source).is_none());
        assert_eq!(lent.streamed(&source).map(Streamed::key), Some(&long));
        // もう使わなくても、借りられているあいだは残る: 手放すと、最後に捨てるのが音声スレッドになる。
        shelf.touch([]);
        shelf.trim(0);
        assert!(shelf.holds(&long));
        drop((lent, full));
        shelf.touch([long]);
        shelf.trim(0);
        assert!(shelf.holds(&long) && shelf.bytes() == 0);
        shelf.touch([]);
        shelf.trim(u64::MAX);
        assert!(!shelf.holds(&long));
    }

    #[test]
    fn trimming_drops_the_oldest_idle_sounds_and_keeps_the_lent_ones() {
        let one = resident_bytes(100, 1);
        let mut shelf = Shelf::new(4 * one);
        for n in 0..4 {
            put(&mut shelf, n, 100).expect("room");
        }
        let lent = shelf.lend([key(0, 100), key(9, 100)]);
        assert!(lent.0.contains_key(&key(0, 100)) && !lent.0.contains_key(&key(9, 100)));
        shelf.trim(4 * one);
        assert_eq!(shelf.bytes(), 4 * one);
        shelf.trim(3 * one - 1);
        assert!(shelf.get(&key(0, 100)).is_some() && shelf.get(&key(3, 100)).is_some());
        assert_eq!(shelf.bytes(), 2 * one);
        shelf.trim(0);
        assert_eq!(shelf.bytes(), one, "借りられている音は残る");
        drop(lent);
        shelf.trim(0);
        assert_eq!(shelf.bytes(), 0);
    }

    #[test]
    fn idle_sounds_leave_oldest_first_and_borrowed_sounds_stay() {
        let one = resident_bytes(100, 1);
        let mut shelf = Shelf::new(3 * one);
        for n in 0..3 {
            put(&mut shelf, n, 100).expect("room");
        }
        shelf.touch([key(0, 100)]);
        let borrowed = shelf.get(&key(1, 100)).cloned().expect("there");
        put(&mut shelf, 3, 100).expect("room");
        let there = |shelf: &Shelf| {
            (0..5)
                .map(|n| shelf.get(&key(n, 100)).is_some())
                .collect::<Vec<_>>()
        };
        assert_eq!(there(&shelf), [true, true, false, true, false]);
        // 入らないものは断り、そのとき何も手放さない。
        let refused = put(&mut shelf, 4, 2_000).expect_err("too big");
        assert_eq!(refused.limit, 3 * one);
        assert_eq!(there(&shelf), [true, true, false, true, false]);
        drop(borrowed);
        shelf.make_room(3 * one).expect("everything is idle");
        assert_eq!(shelf.bytes(), 0);
    }

    #[test]
    fn a_sound_outlives_the_shelf_while_someone_reads_it() {
        let mut shelf = Shelf::new(1 << 20);
        let sample = put(&mut shelf, 0, 10).expect("room");
        let watch = Arc::downgrade(&sample.0);
        drop(shelf);
        assert_eq!(sample.frame(3), [0.5; 2]);
        drop(sample);
        assert!(watch.upgrade().is_some(), "借りていた側が、解放してしまう");
    }

    /// 同じ音を、音としても表としても置ける。表も、借りているあいだは残り、返せば手放せる。大きさは、読む前に分かるとおり。
    #[test]
    fn a_sound_and_its_table_are_two_things_under_one_rule() {
        let source = AssetSource {
            name: "a.wav".to_owned(),
            content: name(0),
            channels: 1,
            sample_rate: 48_000,
            frames: 4_096,
        };
        let (as_sound, as_table) = (
            SoundKey::from(&source),
            SoundKey::table(&source).expect("two cycles"),
        );
        assert!(as_table.is_table() && !as_sound.is_table());
        assert_eq!(
            as_table.reading_bytes(),
            as_table.bytes() + as_sound.bytes()
        );
        let mut shelf = Shelf::new(1 << 20);
        put(&mut shelf, 0, 4_096).expect("room");
        assert!(shelf.holds(&as_sound) && !shelf.holds(&as_table));
        let cut = || Cut::of(name(0), &sound(4_096)).expect("a table");
        for _ in 0..2 {
            let room = shelf.reserve(as_table.reading_bytes()).expect("room");
            shelf.insert_table(room, cut()).expect("its room");
            assert_eq!(shelf.bytes(), as_sound.bytes() + as_table.bytes());
        }
        let lent = shelf.lend([as_sound, as_table]);
        assert_eq!(lent.table(&source).expect("a table").frames(), 2);
        assert!(lent.get(&source).is_some());
        let other = AssetSource {
            sample_rate: 44_100,
            ..source.clone()
        };
        assert!(lent.table(&other).is_none());

        let voice = lent.table(&source).cloned();
        drop(lent);
        shelf.trim(0);
        assert!(shelf.holds(&as_table) && !shelf.holds(&as_sound));
        drop(voice);
        shelf.trim(0);
        assert_eq!(shelf.bytes(), 0);
    }

    #[test]
    fn the_same_content_is_kept_once() {
        let mut shelf = Shelf::new(1 << 20);
        let first = put(&mut shelf, 0, 10).expect("room");
        let second = put(&mut shelf, 0, 10).expect("room");
        assert_eq!(first, second);
        assert_eq!(shelf.bytes(), first.bytes());
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// どんな順で置き、借り、返し、手放しても: 借りている音はいつも置き場にあり (だから、返しても解放は起きない)、
        /// 合計は上限を超えない。
        #[test]
        fn a_borrowed_sound_never_leaves(steps in prop::collection::vec((0u8..4, 0u8..6, 1u64..400), 1..60)) {
            let limit = 4_000;
            let mut shelf = Shelf::new(limit);
            let mut borrowed: Vec<(SoundKey, Sample)> = Vec::new();
            for (step, n, frames) in steps {
                match step {
                    0 => {
                        if let Ok(sample) = put(&mut shelf, n, frames) {
                            borrowed.push((key(n, frames), sample));
                        }
                    }
                    1 => borrowed.extend(shelf.entries.iter().nth(usize::from(n)).into_iter().filter_map(|(key, entry)| Some((*key, entry.stored.sound()?.clone())))),
                    2 if !borrowed.is_empty() => {
                        borrowed.swap_remove(usize::from(n) % borrowed.len());
                    }
                    _ => {
                        let _ = shelf.make_room(frames * 4);
                    }
                }
                prop_assert!(shelf.bytes() <= limit);
                for (content, sample) in &borrowed {
                    prop_assert_eq!(shelf.get(content), Some(sample));
                    prop_assert!(Arc::strong_count(&sample.0) >= 2);
                }
            }
        }
    }
}
