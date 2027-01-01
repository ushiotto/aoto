//! クリップか曲のノートを、MIDI ファイルに書ける並びにする。
//!
//! 並べ方は、エンジンが鳴らすのと同じ (`aoto_engine::song` と `aoto_engine::timeline` の契約): 配置は、頭が `start - offset` にあって
//! [`Clip::period`] で回るクリップ。ノートは、周の終わりと配置の終わりで切れ、配置の頭でもう伸びているものは、そこから 1 度だけ鳴る。
//! 分けただけの配置は 1 つに戻す: 1 つずつ書くと、またいでいるノートを 2 度打つことになる。
//!
//! 書くのは、置いてあるノートだけ。ノートのデバイス・エンベロープ・ミュートは見ない。

use std::collections::BTreeMap;
use std::path::PathBuf;

use aoto_core::{Beats, Clip, Placement, Project, TimeSignature, Track, TrackRole, TICKS_PER_BEAT};
use aoto_file::ExportError;
use aoto_ipc::MidiWritten;
use aoto_midifile as smf;
use aoto_midifile::{Event, Format, Kind, MidiFile};

mod writing;

pub(crate) use writing::MidiWriting;

/// 四分音符の tick の数。
const PPQ: u16 = 960;
/// ファイルの 1 tick にあたる、時計の tick。
const STEP: u64 = TICKS_PER_BEAT / PPQ as u64;
/// 書くノートの数の上限。短いクリップを長く回すと、いくらでも増える。
const MOST_NOTES: usize = 1_000_000;
/// 出来事と出来事の間の上限 (ファイルの tick)。4 バイトで書ける、いちばん大きい数。
const LONGEST_REST: u64 = (1 << 28) - 1;

/// 書けない理由。書き出し先は、変わっていない ([`ExportError::NotDurable`] のほかは)。
#[derive(Debug, thiserror::Error)]
pub enum MidiExportError {
    #[error("there is no note to write")]
    Nothing,
    #[error("the clip plays a sound, not notes")]
    NoNotes,
    #[error("that is more than {MOST_NOTES} notes. Export the clips one by one")]
    TooMany,
    #[error(
        "a MIDI file cannot hold a rest of more than {} beats. Move the placements closer together, \
         or export the clips one by one",
        LONGEST_REST / u64::from(PPQ)
    )]
    LongRest,
    #[error("the notes cannot be written as MIDI: {0}")]
    Unwritable(#[source] smf::Error),
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(transparent)]
    File(#[from] ExportError),
}

impl MidiExportError {
    /// 書いたものは、もう置いてあるか。
    pub(crate) const fn is_written(&self) -> bool {
        matches!(self, Self::File(ExportError::NotDurable { .. }))
    }
}

/// 鳴る 1 音 (時計の tick)。`on < off`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sounded {
    on: u64,
    off: u64,
    key: u8,
    velocity: u8,
}

/// 続けて鳴るクリップ 1 つ。`origin` は、頭のあるところ (曲の頭より前なら負)。
struct Stretch<'a> {
    clip: &'a Clip,
    origin: i128,
    from: u64,
    until: u64,
}

fn origin(own: &Placement) -> i128 {
    i128::from(own.start.ticks()) - i128::from(own.offset.ticks())
}

/// 2 つのクリップが、同じノートを同じように鳴らすか (分けると、ID は変わる)。
fn is_alike(a: &Clip, b: &Clip) -> bool {
    let notes = a.notes().iter().zip(b.notes());
    a.period() == b.period()
        && a.notes().len() == b.notes().len()
        && notes.into_iter().all(|(a, b)| {
            (a.pitch, a.velocity) == (b.pitch, b.velocity)
                && a.start.to_bits() == b.start.to_bits()
                && a.length.to_bits() == b.length.to_bits()
        })
}

/// `track` の曲。分けただけの配置は、1 つに戻す。
fn stretches(track: &Track) -> Vec<Stretch<'_>> {
    let mut found: Vec<Stretch<'_>> = Vec::new();
    let mut stem = None;
    for own in &track.song {
        let (from, until) = (own.start.ticks(), own.end.ticks());
        let goes_on = found.last_mut().filter(|last| {
            own.stem.is_some()
                && own.stem == stem
                && last.until == from
                && last.origin == origin(own)
                && is_alike(last.clip, &own.clip)
        });
        match goes_on {
            Some(last) => last.until = until,
            None => found.push(Stretch {
                clip: &own.clip,
                origin: origin(own),
                from,
                until,
            }),
        }
        stem = own.stem;
    }
    found
}

/// クリップの頭からの、ノートの始まりと終わり。鳴らないノートは `None`。
fn span(note: &aoto_core::Note, period: u64) -> Option<(u64, u64)> {
    let start = Beats::from_f64(note.start).ok()?.ticks();
    let length = Beats::from_f64(note.length).ok()?.ticks().max(1);
    (start < period).then(|| (start, start.saturating_add(length).min(period)))
}

impl Stretch<'_> {
    /// 鳴る音を `into` に足す。
    fn play(&self, into: &mut Vec<Sounded>, most: usize) -> Result<(), MidiExportError> {
        let period = self.clip.period().ticks();
        let (from, until) = (i128::from(self.from), i128::from(self.until));
        for note in self.clip.notes() {
            let Some((start, end)) = span(note, period) else {
                continue;
            };
            let (turn, length) = (i128::from(period), i128::from(end - start));
            // 配置の頭より後で終わる、はじめの周から。
            let first = (from - self.origin - i128::from(end)).div_euclid(turn) + 1;
            let mut on = self.origin + first.max(0) * turn + i128::from(start);
            while on < until {
                let (heard, off) = (on.max(from), (on + length).min(until));
                if into.len() >= most {
                    return Err(MidiExportError::TooMany);
                }
                if let (Ok(on), Ok(off)) = (heard.try_into(), off.try_into()) {
                    into.push(Sounded {
                        on,
                        off,
                        key: note.pitch,
                        velocity: note.velocity,
                    });
                }
                on += turn;
            }
        }
        Ok(())
    }
}

/// ファイルの tick (四捨五入)。
const fn tick(ticks: u64) -> u64 {
    (ticks + STEP / 2) / STEP
}

/// 1 トラックぶんの出来事と、書けない重なりの数。`end` は、トラックの終わり (時計の tick)。
fn track_of(
    name: &str,
    notes: &[Sounded],
    end: u64,
) -> Result<(smf::Track, usize), MidiExportError> {
    let mut placed: Vec<_> = notes
        .iter()
        .map(|own| (tick(own.on), tick(own.off).max(tick(own.on) + 1), own))
        .collect();
    placed.sort_by_key(|(on, off, own)| (*on, *off, own.key));
    let mut latest = BTreeMap::new();
    let mut nested = 0;
    let mut events = vec![(0, 0, Kind::TrackName(name.as_bytes().to_vec()))];
    let mut last = tick(end);
    for (on, off, own) in placed {
        let until = latest.entry(own.key).or_insert(0);
        nested += usize::from(off < *until);
        *until = off.max(*until);
        last = last.max(off);
        let (channel, key) = (0, own.key);
        let velocity = own.velocity;
        // 同じ tick では、終わりが先。
        events.push((
            on,
            2,
            Kind::NoteOn {
                channel,
                key,
                velocity,
            },
        ));
        events.push((
            off,
            1,
            Kind::NoteOff {
                channel,
                key,
                velocity: 0,
            },
        ));
    }
    events.sort_by_key(|(at, order, _)| (*at, *order));
    let at = events.iter().map(|(at, ..)| *at);
    let next = at.clone().skip(1).chain([last]);
    if at.zip(next).any(|(at, next)| next - at > LONGEST_REST) {
        return Err(MidiExportError::LongRest);
    }
    let events = events
        .into_iter()
        .map(|(tick, _, kind)| Event { tick, kind });
    let track = smf::Track {
        events: events.collect(),
        end_tick: last,
    };
    Ok((track, nested))
}

/// 曲の頭のテンポと拍子。
fn conductor(project: &Project) -> [Event; 2] {
    [
        paced(0, project.tempo_at_start()),
        metered(0, project.signature_at_start()),
    ]
}

/// `tick` から先のテンポ。
fn paced(tick: u64, bpm: f64) -> Event {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "テンポには上下の限りがあり、値は 24 ビットに収まる"
    )]
    let tempo = (60e6 / bpm).round().clamp(1.0, 16_777_215.0) as u32;
    let kind = Kind::Tempo(tempo);
    Event { tick, kind }
}

/// `tick` から先の拍子。
fn metered(tick: u64, signature: TimeSignature) -> Event {
    let power = signature.denominator().trailing_zeros();
    let kind = Kind::TimeSignature(smf::TimeSignature {
        numerator: signature.numerator(),
        denominator_power: u8::try_from(power).unwrap_or(2),
        clocks_per_click: 24,
        thirty_seconds_per_quarter: 8,
    });
    Event { tick, kind }
}

/// 曲のテンポと拍子と、途中の変化。同じ tick に丸まった拍子の変化は、あとのものだけ (テンポの変化どうしは、1 tick より離れている)。
fn conductor_of_the_song(project: &Project) -> Result<smf::Track, MidiExportError> {
    let fields = project.fields();
    let mut events = Vec::from(conductor(project));
    for own in fields.signatures {
        let next = metered(tick(own.at.ticks()), own.signature);
        let last = events.last().map_or(0, |last| last.tick);
        events.pop_if(|_| next.tick == last);
        events.push(next);
    }
    let tempos = fields.tempos.iter();
    events.extend(tempos.map(|own| paced(tick(own.at.ticks()), own.bpm.get())));
    events.sort_by_key(|own| own.tick);
    let mut pairs = events.windows(2);
    if pairs.any(|pair| !pair.is_sorted_by(|a, b| b.tick - a.tick <= LONGEST_REST)) {
        return Err(MidiExportError::LongRest);
    }
    let end_tick = events.last().map_or(0, |last| last.tick);
    Ok(smf::Track { events, end_tick })
}

/// クリップの 1 周を、トラック 1 つのファイルに。
pub(crate) fn clip_file(
    project: &Project,
    clip: &Clip,
) -> Result<(MidiFile, MidiWritten), MidiExportError> {
    if clip.audio().is_some() {
        return Err(MidiExportError::NoNotes);
    }
    let period = clip.period().ticks();
    let once = Stretch {
        clip,
        origin: 0,
        from: 0,
        until: period,
    };
    let mut notes = Vec::new();
    once.play(&mut notes, MOST_NOTES)?;
    if notes.is_empty() {
        return Err(MidiExportError::Nothing);
    }
    let (mut track, nested) = track_of(&clip.name, &notes, period)?;
    track.events.splice(0..0, conductor(project));
    let told = MidiWritten {
        tracks: 1,
        notes: notes.len(),
        nested,
        sounds: 0,
        envelopes: clip.envelopes.len(),
    };
    let file = MidiFile {
        format: Format::Single,
        ppq: PPQ,
        tracks: vec![track],
    };
    Ok((file, told))
}

/// 曲を、テンポのトラックと、ノートのあるトラック 1 本ずつのファイルに。
pub(crate) fn song_file(project: &Project) -> Result<(MidiFile, MidiWritten), MidiExportError> {
    let mut told = MidiWritten::default();
    let mut tracks = vec![conductor_of_the_song(project)?];
    for own in &project.tracks {
        if own.role != TrackRole::Track {
            told.sounds += own.song.len();
            continue;
        }
        let mut notes = Vec::new();
        for stretch in stretches(own) {
            stretch.play(&mut notes, MOST_NOTES - told.notes)?;
        }
        if notes.is_empty() {
            continue;
        }
        let end = own.song.last().map_or(0, |own| own.end.ticks());
        let (track, nested) = track_of(&own.name, &notes, end)?;
        tracks.push(track);
        told.tracks += 1;
        told.notes += notes.len();
        told.nested += nested;
        let lines = own.song.iter().map(|own| own.clip.envelopes.len());
        told.envelopes += lines.sum::<usize>();
    }
    told.envelopes += project.song_lines().count();
    if told.notes == 0 {
        return Err(MidiExportError::Nothing);
    }
    let file = MidiFile {
        format: Format::Parallel,
        ppq: PPQ,
        tracks,
    };
    Ok((file, told))
}

#[cfg(test)]
mod tests;
