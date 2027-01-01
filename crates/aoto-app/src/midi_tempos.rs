//! MIDI ファイルの途中のテンポの変化を、曲の変化にする (頼まれたときだけ)。
//!
//! ファイルの頭を曲の `at` に合わせ、ファイルの変化をぜんぶ置く。クリップの終わりより先のものも: テンポは曲のもので、クリップのものではない。
//!
//! # 近すぎる変化
//!
//! なめらかに変わるテンポは、ファイルでは細かい段の並びになっている。曲の変化は [`MIN_TEMPO_STRETCH`] より近くに置けないので、詰まったところは
//! この長さごとに区切り、区切りの中は平均のテンポにする。平均は 1 拍あたりの時間で取る (BPM ではなく) ので、どの区切りの終わりの時刻も、ファイルと
//! 同じになる。平均は、中の値のいちばん遅いものと速いもののあいだに収まる。

use aoto_core::{
    Beats, Command, Project, SongPosition, TempoChange, MAX_BPM, MAX_TEMPO_CHANGES, MIN_BPM,
    MIN_TEMPO_STRETCH, TICKS_PER_BEAT,
};
use aoto_ipc::{MidiTempos, MidiTemposPlaced};
use aoto_midifile::{rescale_tick, MidiFile};

use crate::midi_files::MidiFileError;
use crate::Error;

/// 頭に何も書いていないファイルのテンポ (120 BPM。MIDI ファイルの決まり)。四分音符のマイクロ秒。
const UNWRITTEN: u32 = 500_000;

/// 置ける形にした、ファイルのテンポ。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FileTempos {
    /// 頭のテンポと、それがファイルに書いてあったか。
    first: f64,
    written: bool,
    /// 途中の変化。ファイルの頭からの拍と、BPM。
    changes: Vec<(Beats, f64)>,
    /// まとめて減った数。
    merged: usize,
    /// ファイルの終わり (いちばん長いトラックの)。
    end: Beats,
}

/// 1 拍が `micros` マイクロ秒のテンポ。
fn bpm(micros: f64) -> f64 {
    60e6 / micros
}

/// ファイルの tick を、いちばん近い曲の tick に。
fn place(tick: u64, file: &MidiFile) -> Result<Beats, MidiFileError> {
    rescale_tick(tick, file.ppq.into(), TICKS_PER_BEAT)
        .map(Beats::from_ticks)
        .map_err(|_| MidiFileError::LongTempos)
}

/// テンポが変わるところと、そこからの 1 拍のマイクロ秒。はじめのものは、いつも頭。同じテンポの書き直しは、入らない。
pub(crate) fn steps(file: &MidiFile) -> Vec<(u64, u32)> {
    let mut map = file.tempo_map();
    map.entry(0).or_insert(UNWRITTEN);
    let mut steps: Vec<(u64, u32)> = map.into_iter().collect();
    steps.dedup_by_key(|own| own.1);
    steps
}

impl FileTempos {
    /// 途中で変わらないファイルなら `None`。
    ///
    /// # Errors
    ///
    /// 曲に許さないテンポがあるとき、まとめても多すぎるとき。
    pub(crate) fn of(file: &MidiFile) -> Result<Option<Self>, MidiFileError> {
        let steps = steps(file);
        if steps.len() < 2 {
            return Ok(None);
        }
        let outside = |own: &&(u64, u32)| !(MIN_BPM..=MAX_BPM).contains(&bpm(own.1.into()));
        if let Some((tick, micros)) = steps.iter().find(outside) {
            return Err(MidiFileError::TempoOutside {
                beat: place(*tick, file)?.to_f64(),
                bpm: bpm(f64::from(*micros)),
                count: steps.iter().filter(outside).count(),
            });
        }
        let placed = steps
            .iter()
            .map(|(tick, micros)| Ok((place(*tick, file)?, *micros)));
        let placed = placed.collect::<Result<Vec<_>, MidiFileError>>()?;
        let mut spread = spread(&placed).into_iter();
        let first = spread.next().map_or(bpm(UNWRITTEN.into()), |own| own.1);
        let changes: Vec<(Beats, f64)> = spread.collect();
        if changes.len() > MAX_TEMPO_CHANGES {
            return Err(MidiFileError::TooManyTempos {
                found: changes.len(),
                others: 0,
            });
        }
        let last = file.tracks.iter().map(|track| track.end_tick).max();
        Ok(Some(Self {
            first,
            written: file.tempo_map().contains_key(&0),
            merged: (steps.len() - 1).saturating_sub(changes.len()),
            changes,
            end: place(last.unwrap_or(0), file)?,
        }))
    }

    /// 置く前に見せるもの。
    pub(crate) fn told(&self) -> MidiTempos {
        MidiTempos {
            first: self.first,
            written: self.written,
            changes: self.changes.len(),
            merged: self.merged,
            beats: self.end.to_f64(),
            refused: None,
        }
    }

    /// 曲の `at` から置く編集と、その数。ファイルの終わりまでにある曲の変化は、置き換える。
    ///
    /// # Errors
    ///
    /// 残る変化と合わせて、多すぎるとき。
    pub(crate) fn commands(
        &self,
        project: &Project,
        at: Beats,
    ) -> Result<(Vec<Command>, MidiTemposPlaced), Error> {
        let tempo = project.song_tempo();
        let own = tempo.after(Beats::ZERO);
        let end = at.saturating_add(self.end);
        let (replaced, kept): (Vec<&TempoChange>, Vec<&TempoChange>) =
            own.iter().partition(|own| (at..end).contains(&own.at));
        // ファイルの終わりのあとの、曲の変化。すぐ手前に置くことになるものは、置かない: 前のものが消えるのは、時間を抜くときと同じ。
        let next = kept.iter().map(|own| own.at).find(|own| *own >= end);
        let fits = |place: &Beats| {
            next.is_none_or(|next| {
                next.checked_sub(*place)
                    .is_some_and(|gap| gap >= MIN_TEMPO_STRETCH)
            })
        };
        let head = (Beats::ZERO, self.first);
        let all = (at > Beats::ZERO).then_some(head).into_iter();
        let all = all.chain(self.changes.iter().copied());
        let all: Vec<(Beats, f64)> = all
            .map(|(own, bpm)| (at.saturating_add(own), bpm))
            .collect();
        let wanted = all.len();
        let placed: Vec<(Beats, f64)> = all.into_iter().filter(|own| fits(&own.0)).collect();
        if placed.len() + kept.len() > MAX_TEMPO_CHANGES {
            return Err(MidiFileError::TooManyTempos {
                found: placed.len(),
                others: kept.len(),
            }
            .into());
        }
        let told = MidiTemposPlaced {
            at: at.to_f64(),
            first: self.first,
            placed: placed.len(),
            merged: self.merged + (wanted - placed.len()),
            replaced: replaced.len(),
        };
        let position = |own: Beats| SongPosition::Beats(own.to_f64());
        let gone = replaced.iter().map(|own| Command::TempoChangeRemove {
            at: position(own.at),
        });
        let first = (at == Beats::ZERO).then_some(Command::TempoSet { bpm: self.first });
        let set = placed.iter().map(|(own, bpm)| Command::TempoChangeSet {
            at: position(*own),
            bpm: *bpm,
        });
        Ok((gone.chain(first).chain(set).collect(), told))
    }
}

/// 詰まったところを [`MIN_TEMPO_STRETCH`] ごとの平均にする。はじめのものは、いつも頭。
fn spread(steps: &[(Beats, u32)]) -> Vec<(Beats, f64)> {
    let mut found = Vec::with_capacity(steps.len());
    let mut rest = steps.iter().copied().peekable();
    let Some((mut at, mut micros)) = rest.next() else {
        return found;
    };
    loop {
        let close = at.saturating_add(MIN_TEMPO_STRETCH);
        // 区切りの中の時間。整数で足すので、丸めない。
        let mut spent = 0_u128;
        let mut from = at;
        let mut crowded = false;
        while let Some((next, after)) = rest.next_if(|own| own.0 < close) {
            spent += u128::from(next.ticks() - from.ticks()) * u128::from(micros);
            (from, micros, crowded) = (next, after, true);
        }
        if crowded {
            spent += u128::from(close.ticks() - from.ticks()) * u128::from(micros);
            #[expect(
                clippy::cast_precision_loss,
                reason = "1/16 拍の tick と 24 ビットの数の積は、2^53 より小さい"
            )]
            let mean = spent as f64 / MIN_TEMPO_STRETCH.ticks() as f64;
            found.push((at, bpm(mean)));
            // ちょうど区切りの終わりで変わるなら、次はそこから。
            if let Some((_, after)) = rest.next_if(|own| own.0 == close) {
                micros = after;
            }
            at = close;
            continue;
        }
        found.push((at, bpm(f64::from(micros))));
        match rest.next() {
            Some(next) => (at, micros) = next,
            None => return found,
        }
    }
}
