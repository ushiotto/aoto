//! MIDI ファイルのトラックを、クリップのノートにする。
//!
//! 位置と長さは、ファイルの tick を拍に直したもので、格子に寄せない。クリップは、トラックの終わりまでを、曲の小節に切り上げた長さ。
//! 置けないものは落として、理由ごとに数える。ただし、ノートが多すぎるときは断る: はじめの分だけ置いても、頼まれたものにならない。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aoto_core::{
    tidy_name, Beats, ClipRef, Command, NewNote, Project, SceneId, SceneRef, TimeSignature,
    TrackId, MAX_BPM, MAX_CLIP_BEATS, MAX_NOTES_PER_CLIP, MAX_TEMPO_CHANGES, MIN_BPM,
};
use aoto_file::Progress;
use aoto_ipc::{MidiExtra, MidiFit, MidiListing, MidiPlaced, MidiTempos, MidiTrack};
use aoto_midifile::{Kind, MidiFile, Track, MAX_BYTES};

use crate::imports::track_name;
use crate::jobs::Prepared;
use crate::midi_tempos::{steps, FileTempos};
use crate::Error;

/// 答えに載せるトラックの数の上限。ファイルは、ずっと多く書ける。
const MOST_LISTED: usize = 256;

/// MIDI ファイルを断る理由。どれも、何も変えていない。
#[derive(Debug, thiserror::Error)]
pub enum MidiFileError {
    #[error("{}: {source}", path.display())]
    Unreadable {
        path: PathBuf,
        source: aoto_midifile::Error,
    },
    #[error("the file has {found} tracks, so there is no track {asked}")]
    NoSuchTrack { asked: usize, found: usize },
    #[error("track {track} has no note that can be placed{}", on_channel(*.channel))]
    NoNotes { track: usize, channel: Option<u8> },
    #[error(
        "that is {found} notes, and a clip holds at most {MAX_NOTES_PER_CLIP}. \
         Nothing was imported: split the track in the program that wrote it, or take one channel (--channel)"
    )]
    TooManyNotes { found: usize },
    #[error(
        "the file changes to a tempo a song cannot have at {count} places, first to {bpm:.2} BPM at beat {beat} of the file \
         (a song takes {MIN_BPM} to {MAX_BPM} BPM). Nothing was imported: the notes can still be imported without the tempos"
    )]
    TempoOutside { beat: f64, bpm: f64, count: usize },
    #[error(
        "the file has {found} tempo changes to place beside {others} that the song keeps, and a song holds at most \
         {MAX_TEMPO_CHANGES}. Nothing was imported: the notes can still be imported without the tempos"
    )]
    TooManyTempos { found: usize, others: usize },
    #[error("the file is too long to place its tempo changes")]
    LongTempos,
}

fn on_channel(channel: Option<u8>) -> String {
    channel.map_or_else(String::new, |own| format!(" on channel {own}"))
}

/// ファイルから読むもの。
pub(crate) enum MidiWant {
    Listing,
    /// トラックの番号と、チャンネル (どちらも 1 始まり) と、テンポの変化も置くか。
    Clip(usize, Option<u8>, bool),
}

/// 置くと決まったクリップ。
pub(crate) struct MidiClip {
    pub(crate) name: String,
    pub(crate) fitted: Fitted,
    pub(crate) extras: Vec<MidiExtra>,
    /// ファイルの途中でテンポの変わる数。
    pub(crate) tempo_changes: usize,
    /// 曲に置く、途中の変化。頼まれていないか、途中で変わらないなら `None`。
    pub(crate) tempos: Option<FileTempos>,
}

impl MidiWant {
    /// `path` を読む。長くかかりうる。
    pub(crate) fn read(
        self,
        path: &Path,
        meter: TimeSignature,
        progress: &Progress,
    ) -> Result<Prepared, Error> {
        let most = u64::try_from(MAX_BYTES).unwrap_or(u64::MAX);
        let content = aoto_file::read_whole(path, most, progress)?;
        let file = aoto_midifile::read(content.as_slice()).map_err(|source| {
            let path = path.to_owned();
            MidiFileError::Unreadable { path, source }
        })?;
        Ok(match self {
            Self::Listing => Prepared::MidiListing(Box::new(listing(&file, meter))),
            Self::Clip(number, channel, tempos) => {
                let fitted = clip_of(&file, number, channel, meter)?;
                let own = track(&file, number)?;
                let tempos = tempos.then(|| FileTempos::of(&file)).transpose()?;
                let named = Some(name(own)).filter(|name| !name.is_empty());
                let name = named.or_else(|| track_name(path));
                Prepared::MidiClip(Box::new(MidiClip {
                    name: name.unwrap_or_else(|| "MIDI".to_owned()),
                    extras: extras(own, channel),
                    tempo_changes: later_tempos(&file),
                    tempos: tempos.flatten(),
                    fitted,
                }))
            }
        })
    }
}

impl MidiClip {
    /// 置く編集 (1 つのまとまりとして実行する) と、その答え。`at` は、ファイルの頭を合わせる曲の位置。
    pub(crate) fn place(
        self,
        project: &Project,
        slot: (TrackId, SceneId),
        at: Option<Beats>,
    ) -> Result<(Vec<Command>, MidiPlaced), Error> {
        let mut commands = self.commands(slot);
        let tempos = self.tempos.as_ref().zip(at);
        let tempos = tempos.map(|(own, at)| own.commands(project, at));
        let tempos = tempos.transpose()?.map(|(own, told)| {
            commands.extend(own);
            told
        });
        let (track, scene) = slot;
        let placed = MidiPlaced {
            track,
            scene,
            fit: self.fitted.fit,
            extras: self.extras,
            tempo_changes: self.tempo_changes,
            tempos,
        };
        Ok((commands, placed))
    }

    /// クリップを置く編集。
    fn commands(&self, (track, scene): (TrackId, SceneId)) -> Vec<Command> {
        let (track, clip) = (track.into(), ClipRef::from(SceneRef::from(scene)));
        vec![
            Command::ClipSet {
                track,
                scene: scene.into(),
                name: self.name.clone(),
            },
            Command::ClipSetLength {
                track,
                scene: clip,
                beats: self.fitted.beats,
            },
            Command::NotesAdd {
                track,
                scene: clip,
                notes: self.fitted.notes.clone(),
            },
        ]
    }
}

/// 置くと決まったノートと、クリップの長さ。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fitted {
    pub(crate) notes: Vec<NewNote>,
    pub(crate) beats: f64,
    pub(crate) fit: MidiFit,
}

/// 四分音符 `ppq` tick のファイルの `tick` を、拍に直す。
#[expect(
    clippy::cast_precision_loss,
    reason = "読める大きさのファイルの tick は 2^53 より小さい"
)]
fn beats(tick: u64, ppq: u16) -> f64 {
    tick as f64 / f64::from(ppq)
}

/// 1 小節の拍 (四分音符) の数。
fn bar(meter: TimeSignature) -> f64 {
    f64::from(meter.numerator()) * 4.0 / f64::from(meter.denominator())
}

/// `track` のノート (`channel` があれば、そのチャンネルだけ。1 始まり) を、拍子 `meter` の曲のクリップに合わせる。
fn fitted(track: &Track, ppq: u16, channel: Option<u8>, meter: TimeSignature) -> Fitted {
    let bar = bar(meter);
    let bars = (beats(track.end_tick, ppq) / bar).ceil().max(1.0);
    let length = (bars * bar).min(MAX_CLIP_BEATS);
    let mut fit = MidiFit::default();
    let mut notes = Vec::new();
    for note in track.notes() {
        if channel.is_some_and(|own| own != note.channel + 1) {
            continue;
        }
        let start = beats(note.start_tick, ppq);
        if note.length_ticks == 0 {
            fit.empty += 1;
            continue;
        }
        if start >= length {
            fit.late += 1;
            continue;
        }
        // はみ出すかは、終わりどうしで比べる。クリップの長さは 2 のべきで割った数なので、拍でも tick でも丸められない。
        // 残り (`length - start`) は丸められるので、小節線ちょうどで終わるノートを、はみ出すと言うことがある。
        let cut = beats(note.start_tick.saturating_add(note.length_ticks), ppq) > length;
        fit.cut += usize::from(cut);
        notes.push(NewNote {
            pitch: note.key,
            start,
            length: if cut {
                length - start
            } else {
                beats(note.length_ticks, ppq)
            },
            velocity: note.velocity,
        });
    }
    fit.notes = notes.len();
    Fitted {
        notes,
        beats: length,
        fit,
    }
}

/// はじめのテンポのあとの、違うテンポへの変化の数。頭に何も書いていないファイルは、120 BPM で始まる (MIDI ファイルの決まり)。
fn later_tempos(file: &MidiFile) -> usize {
    steps(file).len().saturating_sub(1)
}

/// クリップに入らないもの。
fn extras(track: &Track, channel: Option<u8>) -> Vec<MidiExtra> {
    let found = track.events.iter().filter_map(|event| match event.kind {
        Kind::Channel { status, .. } if channel.is_none_or(|own| own == (status & 15) + 1) => {
            Some(match status & 0xf0 {
                0xb0 => MidiExtra::Controller,
                0xc0 => MidiExtra::Program,
                0xe0 => MidiExtra::PitchBend,
                _ => MidiExtra::Pressure,
            })
        }
        _ => None,
    });
    found.collect::<BTreeSet<_>>().into_iter().collect()
}

/// `number` 番めのトラック。
fn track(file: &MidiFile, number: usize) -> Result<&Track, MidiFileError> {
    let found = number.checked_sub(1).and_then(|at| file.tracks.get(at));
    found.ok_or(MidiFileError::NoSuchTrack {
        asked: number,
        found: file.tracks.len(),
    })
}

/// `number` 番めのトラックを、1 つのクリップにする。
fn clip_of(
    file: &MidiFile,
    number: usize,
    channel: Option<u8>,
    meter: TimeSignature,
) -> Result<Fitted, MidiFileError> {
    let fitted = fitted(track(file, number)?, file.ppq, channel, meter);
    match fitted.notes.len() {
        0 => Err(MidiFileError::NoNotes {
            track: number,
            channel,
        }),
        found if found > MAX_NOTES_PER_CLIP => Err(MidiFileError::TooManyNotes { found }),
        _ => Ok(fitted),
    }
}

/// 書いてあった名前を、名前の決まりに合わせたもの。文字コードは書かれていないので、UTF-8 として読む。
fn name(track: &Track) -> String {
    let named = track.events.iter().find_map(|event| match &event.kind {
        Kind::TrackName(name) => Some(String::from_utf8_lossy(name)),
        _ => None,
    });
    tidy_name(&named.unwrap_or_default(), "")
}

fn listed(track: &Track, number: usize, ppq: u16, meter: TimeSignature) -> Option<MidiTrack> {
    let notes = track.notes();
    let keys = || notes.iter().map(|note| note.key);
    let channels: BTreeSet<u8> = notes.iter().map(|note| note.channel + 1).collect();
    let (low, high) = (keys().min()?, keys().max()?);
    let Fitted { beats, fit, .. } = fitted(track, ppq, None, meter);
    Some(MidiTrack {
        number,
        name: name(track),
        fit,
        beats,
        low,
        high,
        channels: channels.into_iter().collect(),
        extras: extras(track, None),
    })
}

/// 途中で変わるファイルの、曲に置くとどうなるか。
fn told_tempos(file: &MidiFile) -> Option<MidiTempos> {
    match FileTempos::of(file) {
        Ok(own) => own.map(|own| own.told()),
        Err(error) => Some(MidiTempos {
            refused: crate::reasons::midi_file(&error),
            ..MidiTempos::default()
        }),
    }
}

/// 読んだファイルの、ノートのあるトラック。
fn listing(file: &MidiFile, meter: TimeSignature) -> MidiListing {
    let numbered = file.tracks.iter().zip(1..);
    let mut found = numbered.filter_map(|(track, number)| listed(track, number, file.ppq, meter));
    let tracks = found.by_ref().take(MOST_LISTED).collect();
    let more = found.count();
    let (tempos, meters) = (file.tempo_map(), file.time_signature_map());
    MidiListing {
        tracks,
        more,
        tempo: tempos.values().next().map(|own| 60e6 / f64::from(*own)),
        tempos: tempos.len(),
        meter: meters.values().next().and_then(|own| {
            let denominator = 1_u32.checked_shl(own.denominator_power.into())?;
            Some((own.numerator, denominator))
        }),
        meters: meters.len(),
        changes: told_tempos(file),
    }
}

#[cfg(test)]
mod tests {
    use aoto_midifile::{Event, Format};

    use super::*;

    const PPQ: u16 = 480;

    /// チャンネル (0 始まり)・音程・始まり・長さ (tick) のノートのトラック。
    fn track_of(notes: &[(u8, u8, u64, u64)], end_tick: u64) -> Track {
        let mut events = Vec::new();
        for &(channel, key, start, length) in notes {
            let on = Kind::NoteOn {
                channel,
                key,
                velocity: 90,
            };
            let off = Kind::NoteOff {
                channel,
                key,
                velocity: 0,
            };
            events.push(Event {
                tick: start,
                kind: on,
            });
            events.push(Event {
                tick: start + length,
                kind: off,
            });
        }
        events.sort_by_key(|event| event.tick);
        Track { events, end_tick }
    }

    fn file_of(tracks: Vec<Track>) -> MidiFile {
        MidiFile {
            format: Format::Parallel,
            ppq: PPQ,
            tracks,
        }
    }

    fn meter(numerator: u8, denominator: u8) -> TimeSignature {
        TimeSignature::new(numerator, denominator).expect("a meter")
    }

    #[test]
    fn a_clip_is_whole_bars_of_the_song_and_keeps_places_off_the_grid() {
        let file = file_of(vec![track_of(
            &[(0, 60, 7, 100), (0, 64, 1_930, 50)],
            1_980,
        )]);
        for (own, long) in [(meter(4, 4), 8.0), (meter(3, 4), 6.0), (meter(7, 8), 7.0)] {
            let clip = clip_of(&file, 1, None, own).expect("a clip");
            assert!((clip.beats - long).abs() < 1e-12, "{own:?}: {}", clip.beats);
            assert!((clip.notes[0].start - 7.0 / 480.0).abs() < 1e-12);
        }
        let short = file_of(vec![track_of(&[(0, 60, 0, 10)], 10)]);
        let clip = clip_of(&short, 1, None, meter(4, 4)).expect("a clip");
        assert!((clip.beats - 4.0).abs() < 1e-12);
    }

    #[test]
    fn what_does_not_fit_is_counted_by_its_reason() {
        let last = 1_024 * u64::from(PPQ);
        let notes = [
            (0, 60, 0, 0),
            (0, 61, last - 10, 20),
            (0, 62, last, 5),
            (0, 63, 5, 5),
        ];
        let file = file_of(vec![track_of(&notes, last + 5_000)]);
        let clip = clip_of(&file, 1, None, meter(4, 4)).expect("a clip");
        let fit = MidiFit {
            notes: 2,
            late: 1,
            empty: 1,
            cut: 1,
        };
        assert_eq!(clip.fit, fit);
        assert!(clip
            .notes
            .iter()
            .all(|note| note.start + note.length <= clip.beats));
        assert_eq!(listing(&file, meter(4, 4)).tracks[0].fit, fit);
    }

    /// 毎晩のランダムなテストが見つけた値 (#450)。拍の引き算は丸められるので、最後の小節線ちょうどで終わるノートが、はみ出して見えた。
    #[test]
    fn a_note_that_ends_on_the_last_bar_line_is_not_cut() {
        for (ppq, start, length) in [
            (25, 3_745, 655),
            (7, 2_971, 1_425),
            (17, 3_522, 1_034),
            (95, 3_124, 676),
            (291, 3_618, 1_038),
        ] {
            let end = start + length;
            let fitted = |length| {
                let track = track_of(&[(0, 60, start, length)], end);
                fitted(&track, ppq, None, meter(4, 4))
            };
            let whole = fitted(length);
            assert_eq!(beats(end, ppq).to_bits(), whole.beats.to_bits());
            assert_eq!(whole.fit.cut, 0, "{ppq}");
            assert_eq!(
                whole.notes[0].length.to_bits(),
                beats(length, ppq).to_bits()
            );
            // 1 tick でも出れば、切る。
            let longer = fitted(length + 1);
            assert_eq!(
                (longer.beats.to_bits(), longer.fit.cut),
                (whole.beats.to_bits(), 1)
            );
        }
    }

    #[test]
    fn more_notes_than_a_clip_holds_are_refused_with_their_number() {
        let notes = |count: u64| (0..count).map(|at| (0, 60, at * 10, 5)).collect::<Vec<_>>();
        let most = u64::try_from(MAX_NOTES_PER_CLIP).expect("a number");
        let clip = |count| {
            let file = file_of(vec![track_of(&notes(count), count * 10)]);
            clip_of(&file, 1, None, meter(4, 4)).map(|clip| clip.notes.len())
        };
        assert_eq!(clip(most).expect("a clip"), MAX_NOTES_PER_CLIP);
        let error = clip(most + 1).expect_err("too many").to_string();
        assert!(error.starts_with("that is 4097 notes"), "{error}");
    }

    #[test]
    fn a_track_and_a_channel_are_chosen_from_one() {
        let two = track_of(&[(0, 60, 0, 10), (9, 36, 0, 10)], 20);
        let file = file_of(vec![track_of(&[], 0), two]);
        let pitches = |number, channel| {
            let clip = clip_of(&file, number, channel, meter(4, 4));
            clip.map(|own| own.notes.iter().map(|note| note.pitch).collect::<Vec<_>>())
                .map_err(|error| error.to_string())
        };
        assert_eq!(pitches(2, None), Ok(vec![60, 36]));
        assert_eq!(pitches(2, Some(10)), Ok(vec![36]));
        for (number, channel, why) in [
            (0, None, "the file has 2 tracks, so there is no track 0"),
            (3, None, "the file has 2 tracks, so there is no track 3"),
            (1, None, "track 1 has no note that can be placed"),
            (
                2,
                Some(2),
                "track 2 has no note that can be placed on channel 2",
            ),
        ] {
            assert_eq!(pitches(number, channel), Err(why.to_owned()));
        }
        let shown = listing(&file, meter(4, 4)).tracks;
        assert_eq!((shown.len(), shown[0].number), (1, 2));
        assert_eq!((shown[0].low, shown[0].high), (36, 60));
        assert_eq!(shown[0].channels, [1, 10]);
    }

    #[test]
    fn what_is_not_a_note_is_named_and_the_tempo_is_only_told() {
        let mut own = track_of(&[(0, 60, 0, 10)], 20);
        for status in [0xe0, 0xb0, 0xb0, 0xa1] {
            let kind = Kind::Channel {
                status,
                first: 1,
                second: Some(2),
            };
            own.events.push(Event { tick: 20, kind });
        }
        for kind in [
            Kind::TrackName(b" Bass\x07line ".to_vec()),
            Kind::Tempo(500_000),
        ] {
            own.events.push(Event { tick: 20, kind });
        }
        assert_eq!(extras(&own, Some(2)), [MidiExtra::Pressure]);
        let shown = listing(&file_of(vec![own]), meter(4, 4));
        let all = [
            MidiExtra::Controller,
            MidiExtra::PitchBend,
            MidiExtra::Pressure,
        ];
        assert_eq!(shown.tracks[0].extras, all);
        assert_eq!(shown.tracks[0].name, "Bass line");
        assert_eq!(
            (shown.tempo, shown.tempos, shown.meter),
            (Some(120.0), 1, None)
        );
    }

    /// 置いたあとに「途中の変化は入れていない」と言う数。はじめのテンポと、同じテンポの書き直しは、数えない。
    #[test]
    fn only_later_and_different_tempos_are_told_as_left_out() {
        for (tempos, wanted) in [
            (&[][..], 0),
            (&[(0, 500_000)][..], 0),
            (&[(0, 500_000), (10, 500_000)][..], 0),
            (&[(10, 500_000)][..], 0),
            (&[(10, 400_000)][..], 1),
            (
                &[(0, 500_000), (10, 400_000), (15, 400_000), (20, 500_000)][..],
                2,
            ),
        ] {
            let mut own = track_of(&[(0, 60, 0, 10)], 20);
            let all = tempos.iter().map(|(tick, tempo)| Event {
                tick: *tick,
                kind: Kind::Tempo(*tempo),
            });
            own.events.extend(all);
            assert_eq!(later_tempos(&file_of(vec![own])), wanted, "{tempos:?}");
        }
    }
}
