//! 曲のテンポと拍子。どちらも、**どこの**テンポか、どこの拍子かを言わないと聞けない。
//!
//! 拍子は途中で変わり、テンポも変わるようになる (#306)。位置を言わずに 1 つの値を使うところは、そのとき黙って
//! 間違える: 頭から鳴らしたときと、途中から鳴らしたときで、音が違う。だから、計画は [`SongTime`] だけを持ち、値を直に持たない。
//!
//! 曲の 1 つのテンポを聞く口はない。曲の頭のもの ([`Project::tempo_at_start`]) を使ってよいのは、曲の頭そのものと、曲に置かれていない
//! ものだけ。

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::project::Project;
use crate::song::in_beats;
use crate::time::{
    Beats, Bpm, Elapsed, Grid, SampleFrame, TempoChange, TempoClock, TempoMap, TimeSignature,
    TICKS_PER_BEAT,
};

/// 曲のテンポと拍子。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongTime {
    tempo: Tempo,
    /// 計画の中で分け合う: 音声スレッドは借りるだけで、最後に手放すのは、計画を解放する制御側。
    meter: Arc<Meter>,
}

impl SongTime {
    /// 途中で変わらない曲。
    #[must_use]
    pub fn constant(bpm: Bpm, signature: TimeSignature) -> Self {
        Self {
            tempo: Tempo::constant(bpm),
            meter: Arc::new(Meter::constant(signature)),
        }
    }

    /// `project` の曲。コアの外でプロジェクトのテンポと拍子を読む口は、ここと、
    /// 名前で「曲の頭の」と言うもの ([`Project::tempo_at_start`]、[`Project::signature_at_start`]) だけ。
    #[must_use]
    pub fn of(project: &Project) -> Self {
        Self {
            tempo: project.song_tempo(),
            meter: Arc::new(project.meter()),
        }
    }

    #[must_use]
    pub const fn tempo(&self) -> &Tempo {
        &self.tempo
    }

    #[must_use]
    pub fn meter(&self) -> &Meter {
        &self.meter
    }

    /// テンポだけを替えたもの。プロジェクトには、まだテンポの変化を置けないので、使うのはテストだけ。置けるようになったら消す (#306)。
    #[doc(hidden)]
    #[must_use]
    pub fn with_tempo(self, tempo: Tempo) -> Self {
        Self { tempo, ..self }
    }

    /// 分け合う拍子 (制御側で使う)。
    #[must_use]
    pub fn shared_meter(&self) -> Arc<Meter> {
        Arc::clone(&self.meter)
    }
}

impl Project {
    /// 曲のテンポと拍子。
    #[must_use]
    pub fn time(&self) -> SongTime {
        SongTime::of(self)
    }

    /// 曲のテンポだけ。拍子が要らないなら、[`Self::time`] より安い。
    #[must_use]
    pub fn song_tempo(&self) -> Tempo {
        let first = Bpm::clamped(self.tempo);
        if self.tempos.is_empty() {
            return Tempo::constant(first);
        }
        let map = TempoMap::new(first, self.tempos.clone());
        // 並びはいつも正しい ([`Project::validate`])。
        map.map_or(Tempo::constant(first), Tempo::changing)
    }

    /// 曲の拍子だけ。テンポが要らないなら、[`Self::time`] より安い。
    #[must_use]
    pub fn meter(&self) -> Meter {
        Meter::of(self)
    }

    /// 曲の頭のテンポ。曲のどこかを鳴らすのに使ってはいけない: 位置を言って [`Project::time`] に聞く。
    /// 使ってよいのは、曲の頭そのもの (曲の頭に書くテンポ) と、曲に置かれていないもの (スロットのクリップの長さなど) だけ。
    #[must_use]
    pub const fn tempo_at_start(&self) -> f64 {
        self.tempo
    }

    /// 曲の頭の拍子。使ってよいところは、[`Project::tempo_at_start`] と同じ。
    #[must_use]
    pub const fn signature_at_start(&self) -> TimeSignature {
        self.transport.time_signature
    }
}

/// 曲の途中の、拍子の変化。`at` から先が `signature` になる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct SignatureChange {
    /// 曲の頭からの拍。
    #[serde(with = "in_beats")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub at: Beats,
    pub signature: TimeSignature,
}

/// 曲のテンポ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tempo {
    /// 曲の頭のテンポ。
    bpm: Bpm,
    /// 途中で変わる曲だけが持つ。拍子と同じく、音声スレッドは借りるだけで、最後に手放すのは制御側。
    map: Option<Arc<(TempoMap, Elapsed)>>,
}

impl Tempo {
    /// 途中で変わらないテンポ。確保しない。
    #[must_use]
    pub const fn constant(bpm: Bpm) -> Self {
        Self { bpm, map: None }
    }

    /// `map` のとおりに変わるテンポ。
    #[must_use]
    pub fn changing(map: TempoMap) -> Self {
        let bpm = map.initial();
        let map = (!map.changes().is_empty()).then(|| {
            let elapsed = Elapsed::new(bpm, map.changes());
            Arc::new((map, elapsed))
        });
        Self { bpm, map }
    }

    /// 曲のどこでも同じか。
    #[must_use]
    pub const fn is_constant(&self) -> bool {
        self.map.is_none()
    }

    /// 拍 `position` から先のテンポ。
    #[must_use]
    pub fn at(&self, position: Beats) -> Bpm {
        let map = self.map.as_ref();
        map.map_or(self.bpm, |own| own.0.bpm_at(position))
    }

    /// 拍 `position` より後ろの変化。始まる順。
    #[must_use]
    pub fn after(&self, position: Beats) -> &[TempoChange] {
        let changes = self.map.as_ref().map_or(&[][..], |own| own.0.changes());
        let passed = changes.partition_point(|change| change.at <= position);
        changes.get(passed..).unwrap_or_default()
    }

    /// 途中で変わる曲で、tick `since` (曲の頭より前なら負) のイベントから、時計 `clock` のフレーム `now` の頭までに進んだフレーム数。
    /// 手間は、変化の数によらない。途中で変わらない曲なら `None`: そのテンポの時計が、ちょうどの答えを持っている
    /// ([`TempoClock::frames_since_tick`](crate::TempoClock::frames_since_tick))。
    #[must_use]
    pub fn frames_between(&self, since: i64, clock: &TempoClock, now: SampleFrame) -> Option<u64> {
        let (map, elapsed) = &**self.map.as_ref()?;
        Some(elapsed.frames((self.bpm, map.changes()), since, (clock, now)))
    }

    /// 途中で変わる曲で、時計 `clock` のフレーム `now` の頭から、止まらずに `frames` フレーム進んだところの拍。手間は、変化の数によらない。
    /// 途中で変わらない曲なら `None`: 時計が、ちょうどの答えを持っている。
    #[must_use]
    pub fn beats_ahead(&self, clock: &TempoClock, now: SampleFrame, frames: u64) -> Option<Beats> {
        let (map, elapsed) = &**self.map.as_ref()?;
        Some(elapsed.ahead((self.bpm, map.changes()), (clock, now), frames))
    }

    /// 途中で変わる曲で、tick `from` (曲の頭より前なら負) から `seconds` 秒のあいだに進む (負なら、さかのぼる) 拍。途中で変わらない曲なら `None`。
    #[must_use]
    pub fn beats_in(&self, from: i64, seconds: f64) -> Option<f64> {
        let (map, elapsed) = &**self.map.as_ref()?;
        let until = elapsed.after((self.bpm, map.changes()), from, seconds);
        Some((until - i128::from(from)) as f64 / TICKS_PER_BEAT as f64)
    }

    /// 途中で変わる曲で、tick `from` (曲の頭より前なら負) から `ticks` 進むのにかかる秒。途中で変わらない曲なら `None`。
    #[must_use]
    pub fn seconds_in(&self, from: i64, ticks: i64) -> Option<f64> {
        let (map, elapsed) = &**self.map.as_ref()?;
        Some(elapsed.seconds((self.bpm, map.changes()), from, ticks))
    }

    /// テンポの並びの印。並びが同じなら同じ、違えば違う。並びを読まずに、前の計画と比べるために使う。
    #[must_use]
    pub fn mark(&self) -> u64 {
        let own = self.map.as_ref();
        own.map_or(u64::from(self.bpm.micro()), |own| own.1.mark)
    }

    /// いちばん速いところのテンポ。変化をすべて読むので、制御側で呼ぶ。
    #[must_use]
    pub fn fastest(&self) -> Bpm {
        let changes = self.map.as_ref().map_or(&[][..], |own| own.0.changes());
        changes
            .iter()
            .map(|change| change.bpm)
            .fold(self.bpm, Bpm::max)
    }
}

/// メトロノームが鳴らす拍 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pulse {
    pub at: Beats,
    /// 小節の頭か。
    pub accent: bool,
}

/// 曲の拍子。変わるところは、いつも小節の頭: 前の小節は、途中でも、そこで終わる。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meter {
    first: Stretch,
    /// 2 つめからの区間。始まる順。
    later: Vec<Stretch>,
}

/// 拍子の変わらない、ひと続き。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stretch {
    start: u64,
    /// 始まりの小節の番号 (0 から)。
    bar: u64,
    signature: TimeSignature,
}

impl Stretch {
    const fn length(&self) -> u64 {
        self.signature.bar().ticks()
    }
}

impl Meter {
    /// 途中で変わらない拍子。確保しない。
    #[must_use]
    pub const fn constant(signature: TimeSignature) -> Self {
        Self {
            first: Stretch {
                start: 0,
                bar: 0,
                signature,
            },
            later: Vec::new(),
        }
    }

    /// `signature` で始まり、`changes` のそれぞれの拍で変わる拍子。拍が 0 か、前の変化より後でなければ `None`。
    #[must_use]
    pub fn changing(
        signature: TimeSignature,
        changes: impl IntoIterator<Item = (Beats, TimeSignature)>,
    ) -> Option<Self> {
        let mut own = Self::constant(signature);
        let mut last = own.first;
        for (at, signature) in changes {
            let long = at
                .ticks()
                .checked_sub(last.start)
                .filter(|long| *long > 0)?;
            last = Stretch {
                start: at.ticks(),
                bar: last.bar + long.div_ceil(last.length()),
                signature,
            };
            own.later.push(last);
        }
        Some(own)
    }

    /// `project` の拍子。
    fn of(project: &Project) -> Self {
        let first = project.transport.time_signature;
        let changes = project.signatures.iter();
        let own = Self::changing(first, changes.map(|own| (own.at, own.signature)));
        // 並びはいつも正しい ([`Project::validate`])。
        own.unwrap_or_else(|| Self::constant(first))
    }

    /// 曲の頭から `bars` 小節 (半端もある) の長さ。拍子が変わらなければ、1 小節の長さの `bars` 倍と、ビットまで同じ。
    #[must_use]
    pub fn beats_of(&self, bars: f64) -> f64 {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "負や数でないものは 0 番めの小節。大きすぎれば、最後の区間の小節"
        )]
        let own = self
            .stretch(self.later.partition_point(|own| own.bar <= bars as u64))
            .0;
        #[expect(
            clippy::cast_precision_loss,
            reason = "曲の小節の番号は、f64 で正確に書ける"
        )]
        let since = bars - own.bar as f64;
        Beats::from_ticks(own.start).to_f64() + since * own.signature.bar().to_f64()
    }

    /// 2 つめからの区間のうち、はじめの `count` 個に入ったところの区間と、その次の区間の始まり。
    fn stretch(&self, count: usize) -> (Stretch, Option<u64>) {
        let own = count.checked_sub(1).and_then(|last| self.later.get(last));
        let next = self.later.get(count).map(|next| next.start);
        (own.copied().unwrap_or(self.first), next)
    }

    fn stretch_at(&self, position: Beats) -> (Stretch, Option<u64>) {
        let begun = |own: &Stretch| own.start <= position.ticks();
        self.stretch(self.later.partition_point(begun))
    }

    /// 拍 `position` を含む小節の拍子。
    #[must_use]
    pub fn at(&self, position: Beats) -> TimeSignature {
        self.stretch_at(position).0.signature
    }

    /// `bar` 番め (0 から) の小節の頭と、その拍子。
    #[must_use]
    pub fn bar(&self, bar: u64) -> (Beats, TimeSignature) {
        let count = self.later.partition_point(|own| own.bar <= bar);
        let (own, _) = self.stretch(count);
        let since = (bar - own.bar).saturating_mul(own.length());
        (
            Beats::from_ticks(own.start.saturating_add(since)),
            own.signature,
        )
    }

    /// `position` を含む小節の番号 (0 から) と、その頭と、拍子。
    #[must_use]
    pub fn bar_of(&self, position: Beats) -> (u64, Beats, TimeSignature) {
        let (own, _) = self.stretch_at(position);
        let bars = (position.ticks() - own.start) / own.length();
        let start = own.start + bars * own.length();
        (own.bar + bars, Beats::from_ticks(start), own.signature)
    }

    /// `position` と同じか、その後で最初の、`grid` の境界。いくつかの小節ごとの境界は、曲の頭からの小節の番号で数える。
    #[must_use]
    pub fn at_or_after(&self, grid: Grid, position: Beats) -> Beats {
        let (bar, start, signature) = self.bar_of(position);
        let Some(every) = bars(grid) else {
            // 小節より細かい格子は、小節の頭ごとに数え直す。拍子が変われば、小節はそこで終わる。
            let within = Beats::from_ticks(position.ticks() - start.ticks());
            let next = start.saturating_add(grid.at_or_after(within, signature));
            let end = self.stretch_at(position).1.map(Beats::from_ticks);
            return end.map_or(next, |end| next.min(end));
        };
        let from = if start == position { bar } else { bar + 1 };
        self.bar(from.div_ceil(every).saturating_mul(every)).0
    }

    /// `position` と同じか、その前で最後の、`grid` の境界。
    #[must_use]
    pub fn at_or_before(&self, grid: Grid, position: Beats) -> Beats {
        let (bar, start, signature) = self.bar_of(position);
        let Some(every) = bars(grid) else {
            let within = Beats::from_ticks(position.ticks() - start.ticks());
            return start.saturating_add(grid.at_or_before(within, signature));
        };
        self.bar(bar - bar % every).0
    }

    /// `position` と同じか、その後で最初の、分母の音符の頭。
    #[must_use]
    pub fn pulse_at_or_after(&self, position: Beats) -> Pulse {
        let (own, next) = self.stretch_at(position);
        let unit = own.signature.beat_unit().ticks();
        let since = (position.ticks() - own.start)
            .div_ceil(unit)
            .saturating_mul(unit);
        let at = own.start.saturating_add(since);
        match next {
            Some(next) if next <= at => Pulse {
                at: Beats::from_ticks(next),
                accent: true,
            },
            _ => Pulse {
                at: Beats::from_ticks(at),
                accent: since.is_multiple_of(own.length()),
            },
        }
    }

    /// `target` から曲を始める前に、`bars` 小節を数える長さ。`target` の拍子で数える。
    #[must_use]
    pub fn count_in(&self, bars: u8, target: Beats) -> Beats {
        let bar = self.at(target).bar().ticks();
        Beats::from_ticks(bar.saturating_mul(u64::from(bars)))
    }
}

/// 何小節ごとの格子か。小節より細かければ `None`。
const fn bars(grid: Grid) -> Option<u64> {
    match grid {
        Grid::Bar | Grid::Bars(0) => Some(1),
        Grid::Bars(count) => Some(count as u64),
        Grid::None | Grid::Half | Grid::Quarter | Grid::Eighth | Grid::Sixteenth => None,
    }
}

// 数えている長さは u8 の小節まで: どの拍子でも、あふれない。
const _: () = assert!(TICKS_PER_BEAT * 4 * 64 < u64::MAX / 256);
