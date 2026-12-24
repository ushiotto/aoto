//! 検査と計測に使う、決まったプロジェクト。音の指紋 (`tests/golden_audio.rs`) と
//! 性能の計測 ([`crate::bench`]) が同じものを使う。

use std::io::{BufReader, Read};

use aoto_core::{
    Command, CommandError, Distortion, Filter, Instrument, InvalidProject, Project, Session,
    MAX_NOTES_PER_CLIP, MAX_TRACKS,
};

/// 決まったプロジェクトを組み立てられなかった。コマンドや値の範囲が変わったときに起きる。
#[derive(Debug, Clone, PartialEq)]
pub enum BuildError {
    Command {
        command: Command,
        source: CommandError,
    },
    Invalid(InvalidProject),
    /// 組み立てた JSON が [`Session`] として読めなかった。プロジェクトの項目が変わったときに起きる。
    Json(String),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Command { command, source } => write!(f, "{command:?}: {source}"),
            Self::Invalid(source) => write!(f, "{source}"),
            Self::Json(message) => write!(f, "the stress project is not a session: {message}"),
        }
    }
}

impl std::error::Error for BuildError {}

fn session(mut session: Session, commands: &[Command]) -> Result<Project, BuildError> {
    for command in commands {
        session
            .dispatch(command)
            .map_err(|source| BuildError::Command {
                command: command.clone(),
                source,
            })?;
    }
    Ok(session.project().clone())
}

/// 1 トラックに 2 拍のノートを 1 つ置いて鳴らす (120 BPM なので 1 秒鳴って 1 秒休む)。
fn solo(instrument: Instrument, pitch: u8, shape: &[Command]) -> Result<Project, BuildError> {
    let mut commands = vec![
        Command::TrackAdd {
            name: "Solo".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "One".to_owned(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch,
            start: 0.0,
            length: 2.0,
            velocity: 127,
        },
        Command::TrackSetInstrument {
            track: 1.into(),
            instrument,
        },
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
    ];
    commands.extend_from_slice(shape);
    session(Session::default(), &commands)
}

/// 音の指紋を取るプロジェクト。音に関わる機能を足したら、それを通るものをここに足す。
///
/// # Errors
///
/// コマンドが断ったとき (コマンドや値の範囲を変えたら、ここも合わせる)。
pub fn golden() -> Result<Vec<(&'static str, Project)>, BuildError> {
    Ok(vec![
        (
            "demo_drop",
            session(Session::demo(), &[Command::SceneLaunch { scene: 3.into() }])?,
        ),
        (
            "demo_shaped",
            session(
                Session::demo(),
                &[
                    Command::SceneLaunch { scene: 3.into() },
                    Command::TrackSetDrive {
                        track: 1.into(),
                        db: 18.0,
                    },
                    Command::TrackSetDistortion {
                        track: 1.into(),
                        distortion: Distortion::Clip,
                    },
                    Command::TrackSetCrushBits {
                        track: 2.into(),
                        bits: 4,
                    },
                    Command::TrackSetCrushRate {
                        track: 2.into(),
                        hz: 6000.0,
                    },
                    Command::TrackSetFilter {
                        track: 3.into(),
                        filter: Filter::Lowpass,
                    },
                    Command::TrackSetCutoff {
                        track: 3.into(),
                        hz: 900.0,
                    },
                    Command::TrackSetResonance {
                        track: 3.into(),
                        amount: 0.9,
                    },
                    Command::TrackSetFilter {
                        track: 5.into(),
                        filter: Filter::Highpass,
                    },
                    Command::TrackSetCrushRate {
                        track: 5.into(),
                        hz: 11025.0,
                    },
                    Command::TrackSetGain {
                        track: 2.into(),
                        db: 12.0,
                    },
                    Command::TempoSet { bpm: 140.0 },
                ],
            )?,
        ),
        ("solo_saw", solo(Instrument::Saw, 45, &[])?),
        ("solo_kick", solo(Instrument::Kick, 33, &[])?),
        ("solo_hat", solo(Instrument::Hat, 60, &[])?),
        (
            "solo_saw_fold_bandpass",
            solo(
                Instrument::Saw,
                33,
                &[
                    Command::TrackSetDrive {
                        track: 1.into(),
                        db: 30.0,
                    },
                    Command::TrackSetFilter {
                        track: 1.into(),
                        filter: Filter::Bandpass,
                    },
                    Command::TrackSetCutoff {
                        track: 1.into(),
                        hz: 1200.0,
                    },
                    Command::TrackSetResonance {
                        track: 1.into(),
                        amount: 1.0,
                    },
                    Command::TrackSetGain {
                        track: 1.into(),
                        db: 18.0,
                    },
                ],
            )?,
        ),
    ])
}

const INSTRUMENTS: [Instrument; 3] = [Instrument::Saw, Instrument::Kick, Instrument::Hat];
const FILTERS: [Filter; 3] = [Filter::Lowpass, Filter::Highpass, Filter::Bandpass];
const DISTORTIONS: [Distortion; 2] = [Distortion::Fold, Distortion::Clip];
/// 計測用のクリップの長さ (拍)。
const STRESS_CLIP_BEATS: f64 = 4.0;

/// 計測用のノート 1 つ (ID は組み立てるときに振る)。
#[derive(Debug, Clone, Copy)]
struct Tone {
    pitch: u8,
    start: f64,
    length: f64,
    velocity: u8,
}

/// 文字列のかたまりを、つなげた 1 本のテキストとして読ませる。
/// 上限いっぱいのプロジェクトの JSON (十数 MB) を、まとめてメモリに置かないためのもの
/// (計測はプロセスの最大メモリも測る)。
struct Chunks<I> {
    rest: I,
    current: Vec<u8>,
    at: usize,
}

impl<I: Iterator<Item = String>> Read for Chunks<I> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let rest = self.current.get(self.at..).unwrap_or_default();
            if !rest.is_empty() {
                let n = rest.len().min(out.len());
                for (to, from) in out.iter_mut().zip(rest) {
                    *to = *from;
                }
                self.at += n;
                return Ok(n);
            }
            match self.rest.next() {
                Some(chunk) => {
                    self.current = chunk.into_bytes();
                    self.at = 0;
                }
                None => return Ok(0),
            }
        }
    }
}

/// 項目の値を JSON にする (列挙の書き方を `aoto-core` の serde に任せる)。
fn json(value: &impl serde::Serialize) -> Result<String, BuildError> {
    serde_json::to_string(value).map_err(|e| BuildError::Json(e.to_string()))
}

/// 上限 ([`MAX_TRACKS`]) の数のトラックが、歪み・ビットクラッシャー・フィルターをすべて使い、
/// 1 シーンのクリップを鳴らしているセッション。クリップの中身は `tones` (トラック番号を受け取る) が決める。
///
/// コマンドを 1 つずつ通すと、上限のノート数では履歴の複製だけで数分かかる。ID は数から作れないので、
/// プロジェクトファイルと同じ入口 (JSON) から読み込み、コマンドと同じ範囲の検査
/// ([`Project::validate`]、[`Session::validate_counters`]、[`Session::validate_ids_of`]) を通す。
/// ID は 1 から順に振る (シーン、続けてトラックごとにトラック・クリップ・ノート)。
/// ファイルの検査 (`aoto_file::validation::validate`) をすべて通ることは、下のテストで確かめる。
fn every_track_playing(tones: impl Fn(usize) -> Vec<Tone>) -> Result<Session, BuildError> {
    const SCENE_ID: u64 = 1;
    let mut next_id = SCENE_ID + 1;
    let mut tracks = Vec::with_capacity(MAX_TRACKS);
    let shapes = (0..MAX_TRACKS)
        .zip(INSTRUMENTS.iter().cycle())
        .zip(FILTERS.iter().cycle())
        .zip(DISTORTIONS.iter().cycle());
    for (((index, instrument), filter), distortion) in shapes {
        let tones = tones(index);
        let (track_id, clip_id, first_note_id) = (next_id, next_id + 1, next_id + 2);
        next_id = first_note_id + tones.len() as u64;
        // gain は、足し合わせても桁があふれない大きさにする (処理の重さは変わらない)。
        let head = format!(
            r#"{{"id":{track_id},"name":"T{number}","gain_db":-48.0,"drive_db":12.0,"instrument":{instrument},"distortion":{distortion},"crush_bits":8,"crush_rate_hz":12000.0,"filter":{filter},"cutoff_hz":1200.0,"resonance":0.5,"playing":1,"clips":[{{"id":{clip_id},"name":"Stress","length_beats":{STRESS_CLIP_BEATS:?},"notes":["#,
            number = index + 1,
            instrument = json(instrument)?,
            distortion = json(distortion)?,
            filter = json(filter)?,
        );
        tracks.push((index, head, first_note_id, tones));
    }

    let before = format!(
        r#"{{"revision":0,"undo":[],"redo":[],"next_id":{next_id},"project":{{"tempo":174.0,"scenes":[{{"id":{SCENE_ID},"name":"A"}}],"tracks":["#
    );
    let chunks = std::iter::once(before)
        .chain(
            tracks
                .into_iter()
                .flat_map(|(index, head, first_note_id, tones)| {
                    let separator = if index == 0 { "" } else { "," };
                    let notes = tones.into_iter().zip(first_note_id..).map(move |(tone, id)| {
                        let Tone {
                            pitch,
                            start,
                            length,
                            velocity,
                        } = tone;
                        let separator = if id == first_note_id { "" } else { "," };
                        format!(
                            r#"{separator}{{"id":{id},"pitch":{pitch},"start":{start:?},"length":{length:?},"velocity":{velocity}}}"#
                        )
                    });
                    std::iter::once(format!("{separator}{head}"))
                        .chain(notes)
                        .chain(std::iter::once("]}]}".to_owned()))
                }),
        )
        .chain(std::iter::once("]}}".to_owned()));
    let reader = BufReader::new(Chunks {
        rest: chunks,
        current: Vec::new(),
        at: 0,
    });
    let session: Session =
        serde_json::from_reader(reader).map_err(|e| BuildError::Json(e.to_string()))?;
    session
        .project()
        .validate()
        .and_then(|()| session.validate_counters())
        .and_then(|()| session.validate_ids_of(session.project()))
        .map_err(BuildError::Invalid)?;
    Ok(session)
}

/// MIDI のノート番号は 0..=127。`index` をその範囲に折りたたむ。
fn pitch_of(index: usize) -> u8 {
    u8::try_from(index % 128).unwrap_or(0)
}

fn busy_session() -> Result<Session, BuildError> {
    every_track_playing(|track| {
        (0..16u8)
            .flat_map(|step| {
                [0usize, 4, 7, 11].into_iter().map(move |interval| Tone {
                    pitch: pitch_of(36 + track % 36 + interval),
                    start: f64::from(step) * 0.25,
                    length: 0.25,
                    velocity: 100,
                })
            })
            .collect()
    })
}

fn worst_session() -> Result<Session, BuildError> {
    every_track_playing(|track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Tone {
                pitch: pitch_of(track + index),
                start: 0.0,
                length: STRESS_CLIP_BEATS,
                velocity: 127,
            })
            .collect()
    })
}

/// 曲として作りうる重い状態: 上限の数のトラックすべてが、16 分音符で 4 音の和音を鳴らし続ける
/// (どの瞬間も 1 トラックあたり 4 音、全体で `MAX_TRACKS * 4` 音)。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_busy() -> Result<Project, BuildError> {
    Ok(busy_session()?.project().clone())
}

/// コマンドが許すいちばん重い状態: 上限の数のトラックすべてで、上限 ([`MAX_NOTES_PER_CLIP`]) の数の
/// ノートが同時に鳴り続ける。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_notes_sounding() -> Result<Project, BuildError> {
    Ok(worst_session()?.project().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worst_case_sits_exactly_at_the_limits_commands_enforce() {
        let mut session = worst_session().expect("build");
        // 手で組み立てたものが、プロジェクトファイルとして受け付けられる (ID が重ならない、など)。
        aoto_file::validation::validate(&session).expect("a valid file");
        aoto_file::validation::validate(&busy_session().expect("build")).expect("a valid file");
        let project = session.project().clone();
        assert_eq!(project.tracks.len(), MAX_TRACKS);
        assert!(project.tracks.iter().all(|track| {
            track.playing == Some(1)
                && track.clips[0]
                    .as_ref()
                    .is_some_and(|clip| clip.notes.len() == MAX_NOTES_PER_CLIP)
        }));

        // 上限ちょうどなので、コマンドではこれ以上足せない。
        assert!(session
            .dispatch(&Command::TrackAdd {
                name: "One more".to_owned()
            })
            .is_err());
        assert!(session
            .dispatch(&Command::NoteAdd {
                track: MAX_TRACKS.into(),
                scene: 1.into(),
                pitch: 60,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            })
            .is_err());
        // 上限の内側の編集は通る (コマンドが扱える状態である)。
        session
            .dispatch(&Command::NoteRemove {
                track: 1.into(),
                scene: 1.into(),
                note: 1.into(),
            })
            .expect("remove a note");
    }

    #[test]
    fn the_busy_project_keeps_four_notes_sounding_on_every_track() {
        let project = all_tracks_busy().expect("build");
        assert_eq!(project.tracks.len(), MAX_TRACKS);
        for track in &project.tracks {
            let clip = track.clips[0].as_ref().expect("clip");
            for step in 0..16 {
                let at = f64::from(step) * 0.25 + 0.1;
                let sounding = clip
                    .notes
                    .iter()
                    .filter(|note| note.start <= at && at < note.start + note.length)
                    .count();
                assert_eq!(sounding, 4);
            }
        }
    }
}
