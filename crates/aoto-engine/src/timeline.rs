//! エンジンの時計と、ループするクリップのノートをフレームに置く計算。
//!
//! # 契約
//!
//! - **時計は整数のフレーム。** 拍は、フレームから [`Timeline::beats_at`] で求める (`aoto_core` の `time` の正確な変換)。
//!   浮動小数の拍を足し込まないので、何時間たってもノートは同じフレームに来る。
//! - **テンポの変更は、時計を付け替える。** [`Timeline::retempo`] は、変更のフレームと、そこでの拍 (tick) を新しい起点にする。
//!   そのフレームの拍は変更の前後で同じ値なので、位置は途切れず、変更をまたいでもイベントは増えも減りもしない。
//!   捨てるのは 1 tick 未満の端数だけで、時間がたっても増えない。
//! - **フレームと拍の丸め。** 拍 `b` のイベントは、その拍を含むフレーム ([`Timeline::frame_at`]) で起きる。
//!   フレーム範囲 `[s, e)` が受け持つ拍は `[beats_at(s), beats_at(e))` で、隣の範囲とすき間も重なりもなくつながる。
//!   だから、ブロックをどう切っても、同じイベントが同じフレームで起きる。
//! - **拍から tick への丸め。** クリップの長さ、ノートの位置と長さ (どれも浮動小数の拍) は、いちばん近い tick にする。
//!   ノートは 1 tick 以上鳴り (長さが 0 に丸まっても、発音と消音が 1 つずつ、この順に出る)、ループの終わりを越えない。
//!   位置がループの外に丸まったノートと、値が数でないノートは鳴らない。
//! - **ループ。** ループ `j` 回めは拍 `[origin + j * 長さ, origin + (j + 1) * 長さ)` を受け持つ。ループの終わりちょうどの発音は
//!   次の回の頭であり、両方の回で鳴ることも、どちらでも鳴らないこともない。ループの終わりまで鳴るノートの消音は、
//!   次の回の頭と同じ拍に来る。[`MIN_LOOP`] より短いクリップは [`MIN_LOOP`] の長さで回す。
//! - **イベントの順序 (全順序)。** 拍の小さい順。同じ拍なら消音が先、発音が後。それも同じならノートの並び順
//!   (`Clip::notes` の添字)。フレームは拍について単調なので、これはフレームの小さい順でもある。
//!   同じ拍で「消音が先」なので、前のノートやループの前の回の終わりは、同じ高さの次の発音より先に片づく。
//!   複数のクリップを扱うときは、トラックの並び順に 1 つずつ処理する。同じフレームで切り替わるなら、止まるクリップが先。
//! - **起動・停止・切り替え。** [`Playback`] が「どの拍からどの拍まで鳴らすか」を持つ (ブロックの途中でもよい)。
//!   発音がその範囲に入るノートだけが鳴り (どのノートも、発音 1 つと消音 1 つ)、止めた拍でまだ鳴っているものは、
//!   その拍を含むフレームで消音する。起動より前に発音していたはずのノートは鳴らない。
//! - **あふれたとき。** [`EventBuffer`] の大きさは決まっている。入りきらないときは何も捨てず、範囲の前のほうだけを
//!   埋めて、どこまで埋めたかを返す ([`EventBuffer::fill`])。続きは、そこからもう一度呼ぶ。
//!   クリップのノートは、先頭から `MAX_NOTES_PER_CLIP` 個までを鳴らす (コマンドでは、それより多くは作れない)。
//!
//! 確保するのは [`EventBuffer::new`] だけ。ほかは確保・ロック・I/O をしない。

use aoto_core::{
    Beats, Bpm, Clip, FrameRange, Note, SampleFrame, SampleRate, TempoClock, MAX_BPM,
    MAX_NOTES_PER_CLIP, MIN_SAMPLE_RATE_HZ, TICKS_PER_BEAT,
};

/// ループの長さの下限 (1/480 拍)。これより短いクリップは、この長さで回す。
///
/// どのテンポ・サンプルレートでも 1 フレームぶんの拍より長いので、1 フレームの中でループが 2 回以上始まることがない。
/// 1 フレームに来るイベントの数に上限ができ、[`EventBuffer`] がいつも 1 フレーム以上進める。
pub const MIN_LOOP: Beats = Beats::from_ticks(TICKS_PER_BEAT / 480);

const _: () = assert!(
    MIN_LOOP.ticks() as f64 * 60.0 * MIN_SAMPLE_RATE_HZ as f64 >= TICKS_PER_BEAT as f64 * MAX_BPM,
    "MIN_LOOP が 1 フレームぶんの拍より短くなり、1 フレームにループが何回も入ります。\
     MIN_LOOP を、最高のテンポ・最低のサンプルレートでの 1 フレームぶんの tick 数以上にしてください"
);

/// [`EventBuffer`] に入るイベントの数。ループ 2 回ぶん (1 回につき、ノートごとに発音と消音) が必ず入る大きさ。
const EVENT_CAPACITY: usize = MAX_NOTES_PER_CLIP * 4;

/// エンジンの時計。フレーム (再生を始めてからの整数の位置) と拍を、正確に行き来する。
///
/// いまはテンポを 1 つだけ持ち、変わったら [`retempo`](Self::retempo) で付け替える。付け替えた点より前のテンポは持たない。
/// 拍で並んだ変更の列 (`aoto_core::TempoMap`) を持つようにしても、呼ぶ側が使う変換は同じ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    /// 起点から数える、テンポが 1 つの時計。
    clock: TempoClock,
    bpm: Bpm,
    anchor_frame: SampleFrame,
    anchor_beats: Beats,
}

impl Timeline {
    /// フレーム 0 が拍 0 の時計。
    #[must_use]
    pub fn new(sample_rate: SampleRate, bpm: Bpm) -> Self {
        Self {
            clock: TempoClock::constant(bpm, sample_rate),
            bpm,
            anchor_frame: SampleFrame::ZERO,
            anchor_beats: Beats::ZERO,
        }
    }

    #[must_use]
    pub const fn bpm(&self) -> Bpm {
        self.bpm
    }

    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.clock.sample_rate()
    }

    /// `at` から先のテンポを `bpm` にする。`at` での拍は変わらない (そこを新しい起点にする)。
    ///
    /// `at` は、前の変更と同じか、それより後のフレーム (前なら、前の変更のフレームで起きたことにする)。
    pub fn retempo(&mut self, at: SampleFrame, bpm: Bpm) {
        let at = at.max(self.anchor_frame);
        self.anchor_beats = self.beats_at(at);
        self.anchor_frame = at;
        self.clock = TempoClock::constant(bpm, self.clock.sample_rate());
        self.bpm = bpm;
    }

    /// フレームの頭での拍 (tick 未満は切り捨て)。起点より前のフレームは、起点の拍になる。
    #[must_use]
    pub fn beats_at(&self, frame: SampleFrame) -> Beats {
        let frames = frame.frames_since(self.anchor_frame).unwrap_or(0);
        self.anchor_beats
            .saturating_add(self.clock.beats_at(SampleFrame::new(frames)))
    }

    /// その拍を含むフレーム。拍 `beats` のイベントはこのフレームで起きる。起点より前の拍は、起点のフレームになる。
    #[must_use]
    pub fn frame_at(&self, beats: Beats) -> SampleFrame {
        let since = beats.checked_sub(self.anchor_beats).unwrap_or(Beats::ZERO);
        self.anchor_frame
            .saturating_add(self.clock.frame_at(since).get())
    }

    /// 拍 `since` のイベントから `now` までに進んだフレーム数。
    ///
    /// `since` が起点より前 (発音のあとでテンポが変わった) なら、いまのテンポがずっと続いていたものとして数える。
    fn frames_since(&self, since: Beats, now: SampleFrame) -> u64 {
        match self.anchor_beats.checked_sub(since) {
            Some(before) if before > Beats::ZERO => now
                .frames_since(self.anchor_frame)
                .unwrap_or(0)
                .saturating_add(self.clock.frame_at(before).get()),
            _ => now.frames_since(self.frame_at(since)).unwrap_or(0),
        }
    }

    /// `frame` より前のイベントをすべて済ませた時点で鳴っているノート (ノートの並び順)。
    ///
    /// `frame` ちょうどで消音するノートは含む (その消音は `frame` のイベント)。`frame` ちょうどで発音するノートは含まない。
    /// 範囲の先頭の状態を作るのに使う: ここから [`EventBuffer::fill`] のイベントを順に当てると、
    /// 範囲の終わりの `sounding` と同じ集合になる。
    #[must_use]
    pub fn sounding<'a>(&'a self, playback: &Playback<'a>, frame: SampleFrame) -> Sounding<'a> {
        let position = self.beats_at(frame).ticks();
        Sounding {
            timeline: self,
            notes: playback.notes.iter().enumerate(),
            base: playback.first_base(position),
            playback: *playback,
            position,
            frame,
        }
    }
}

/// クリップ 1 つの鳴らし方: どこを頭にしてループし、どこからどこまで鳴らすか。
///
/// 位置はどれも拍で持つ (テンポが変わっても、音楽の上での位置は動かない)。
/// フレーム `f` で起動・停止するなら、[`Timeline::beats_at`]`(f)` を渡す (そのフレームの最初の拍)。
#[derive(Debug, Clone, Copy)]
pub struct Playback<'a> {
    notes: &'a [Note],
    /// ループの長さ (tick)。
    length: u64,
    /// ループ 0 回めの頭 (tick)。
    origin: u64,
    /// 発音がここ以上、`until` 未満のノートが鳴る (tick)。
    from: u64,
    until: u64,
}

impl<'a> Playback<'a> {
    /// 再生の頭 (拍 0) からループし続けているクリップ。
    #[must_use]
    pub fn looping(clip: &'a Clip) -> Self {
        Self {
            notes: clip.notes.get(..MAX_NOTES_PER_CLIP).unwrap_or(&clip.notes),
            length: Beats::from_f64(clip.length_beats)
                .map_or(MIN_LOOP, |length| length.max(MIN_LOOP))
                .ticks(),
            origin: 0,
            from: 0,
            until: u64::MAX,
        }
    }

    /// `at` で起動する。クリップの頭が `at` に来る。
    #[must_use]
    pub const fn launched(self, at: Beats) -> Self {
        Self {
            origin: at.ticks(),
            from: at.ticks(),
            ..self
        }
    }

    /// `at` から鳴らす。ループの頭は動かさない (回り続けているクリップに、途中から入る)。
    /// `at` より前に発音していたはずのノートは、次の回まで鳴らない。
    #[must_use]
    pub const fn entered(self, at: Beats) -> Self {
        Self {
            from: at.ticks(),
            ..self
        }
    }

    /// `at` で止める (別のクリップに切り替えるときも)。`at` でまだ鳴っているノートは、`at` で消音する。
    #[must_use]
    pub const fn stopped(self, at: Beats) -> Self {
        Self {
            until: at.ticks(),
            ..self
        }
    }

    /// 鳴らすノート (クリップの先頭から `MAX_NOTES_PER_CLIP` 個まで)。イベントの `note` はこの添字。
    #[must_use]
    pub const fn notes(&self) -> &'a [Note] {
        self.notes
    }

    /// 実際に回すループの長さ ([`MIN_LOOP`] 以上)。
    #[must_use]
    pub const fn loop_length(&self) -> Beats {
        Beats::from_ticks(self.length)
    }

    /// `position` 以降にイベントがありうる最初のループの頭。
    /// (`position` がループの頭ちょうどなら、その前の回: ループの終わりまで鳴るノートの消音が `position` に来る。)
    fn first_base(&self, position: u64) -> u64 {
        let iteration = position
            .saturating_sub(self.origin)
            .div_ceil(self.length)
            .saturating_sub(1);
        // position - origin を超えないので、あふれない。
        self.origin
            .saturating_add(iteration.saturating_mul(self.length))
    }

    /// `base` から始まるループでの `note`。鳴らないノートは `None`。
    fn instance(&self, base: u64, note: &Note) -> Option<Instance> {
        let start = Beats::from_f64(note.start).ok()?.ticks();
        let length = Beats::from_f64(note.length).ok()?.ticks().max(1);
        if start >= self.length {
            return None;
        }
        let on = base.checked_add(start)?;
        if on < self.from || on >= self.until {
            return None;
        }
        let end = start.saturating_add(length).min(self.length);
        Some(Instance {
            on,
            off: base.saturating_add(end).min(self.until),
        })
    }
}

/// ループ 1 回の中のノート 1 つ。`on < off`。
#[derive(Debug, Clone, Copy)]
struct Instance {
    on: u64,
    off: u64,
}

/// 発音か消音か。同じ拍では消音が先。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
    Off,
    /// `until` は、このノートが消音するフレーム。
    On {
        until: SampleFrame,
    },
}

impl EventKind {
    /// 同じ拍の中での順番 (小さいほうが先)。
    const fn rank(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::On { .. } => 1,
        }
    }
}

/// ノートの発音か消音 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Event {
    /// 頼んだ範囲の先頭から何フレームめか。
    pub offset: usize,
    pub frame: SampleFrame,
    /// イベントの拍。順序はこれで決まる。
    pub beats: Beats,
    pub kind: EventKind,
    /// [`Playback::notes`] の添字。
    pub note: usize,
}

/// 範囲の先頭で、すでに鳴っているノート 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SoundingNote {
    /// [`Playback::notes`] の添字。
    pub note: usize,
    /// 発音してから、尋ねたフレームまでに進んだフレーム数。
    pub age: u64,
    /// 消音するフレーム。
    pub until: SampleFrame,
}

/// [`Timeline::sounding`] が返す反復子。
#[derive(Debug, Clone)]
pub struct Sounding<'a> {
    timeline: &'a Timeline,
    notes: std::iter::Enumerate<std::slice::Iter<'a, Note>>,
    playback: Playback<'a>,
    base: u64,
    position: u64,
    frame: SampleFrame,
}

impl Iterator for Sounding<'_> {
    type Item = SoundingNote;

    fn next(&mut self) -> Option<SoundingNote> {
        loop {
            let (index, note) = self.notes.next()?;
            let Some(instance) = self.playback.instance(self.base, note) else {
                continue;
            };
            if instance.on < self.position && self.position <= instance.off {
                return Some(SoundingNote {
                    note: index,
                    age: self
                        .timeline
                        .frames_since(Beats::from_ticks(instance.on), self.frame),
                    until: self.timeline.frame_at(Beats::from_ticks(instance.off)),
                });
            }
        }
    }
}

/// 範囲の中のイベントを、順に並べて持つ置き場。大きさは決まっていて、作るときにだけ確保する。
#[derive(Debug)]
pub struct EventBuffer {
    events: Vec<Event>,
}

impl Default for EventBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBuffer {
    #[must_use]
    pub fn new() -> Self {
        Self {
            events: Vec::with_capacity(EVENT_CAPACITY),
        }
    }

    /// 最後の [`fill`](Self::fill) が埋めたイベント。順序はモジュール先頭の「イベントの順序」。
    #[must_use]
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// `range` の中で起きる `playback` のイベントを、順に並べて入れる。返すのは、埋めた範囲。
    ///
    /// 返る範囲は `range` と同じところから始まり、`range` が空でなければ 1 フレーム以上ある。
    /// 全部が入りきらなければ `range` より短い。そのときは、返った範囲の終わりから続きを頼む。
    /// 返った範囲の中のイベントは、すべて入っている (捨てない)。
    pub fn fill(
        &mut self,
        timeline: &Timeline,
        playback: &Playback<'_>,
        range: FrameRange,
    ) -> FrameRange {
        self.events.clear();
        let start = timeline.beats_at(range.start()).ticks();
        let end = timeline.beats_at(range.end()).ticks();
        let mut covered = range;
        let mut base = playback.first_base(start);
        while base < end {
            // ループ 1 回ぶんが入らなければ、その回の頭を含むフレームの手前までで切る。
            // 最初の 2 回は必ず入り、2 回めの終わりは range の先頭より 1 フレーム以上先にある (MIN_LOOP)。
            if EVENT_CAPACITY - self.events.len() < playback.notes.len() * 2 {
                let stop = timeline.frame_at(Beats::from_ticks(base)).min(range.end());
                covered = FrameRange::new(range.start(), stop).unwrap_or(range);
                break;
            }
            for (index, note) in playback.notes.iter().enumerate() {
                let Some(instance) = playback.instance(base, note) else {
                    continue;
                };
                if (start..end).contains(&instance.on) {
                    let until = timeline.frame_at(Beats::from_ticks(instance.off));
                    self.push(timeline, range, instance.on, EventKind::On { until }, index);
                }
                if (start..end).contains(&instance.off) {
                    self.push(timeline, range, instance.off, EventKind::Off, index);
                }
            }
            let Some(next) = base.checked_add(playback.length) else {
                break;
            };
            base = next;
        }
        self.events
            .sort_unstable_by_key(|event| (event.beats, event.kind.rank(), event.note));
        let kept = self
            .events
            .partition_point(|event| event.frame < covered.end());
        self.events.truncate(kept);
        covered
    }

    fn push(
        &mut self,
        timeline: &Timeline,
        range: FrameRange,
        ticks: u64,
        kind: EventKind,
        note: usize,
    ) {
        let beats = Beats::from_ticks(ticks);
        let frame = timeline.frame_at(beats);
        let offset = frame.frames_since(range.start()).unwrap_or(0);
        self.events.push(Event {
            offset: usize::try_from(offset).unwrap_or(usize::MAX),
            frame,
            beats,
            kind,
            note,
        });
    }
}
