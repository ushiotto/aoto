//! 検査と計測に使う、決まったプロジェクト。音の指紋 (`tests/golden_audio.rs`) と
//! 性能の計測 ([`crate::bench`]) が同じものを使う。

use aoto_core::{
    Clip, Command, CommandError, Distortion, Filter, Instrument, InvalidProject, Note, Project,
    Scene, Session, Track, MAX_NOTES_PER_CLIP, MAX_TRACKS,
};

/// 決まったプロジェクトを組み立てられなかった。コマンドや値の範囲が変わったときに起きる。
#[derive(Debug, Clone, PartialEq)]
pub enum BuildError {
    Command {
        command: Command,
        source: CommandError,
    },
    Invalid(InvalidProject),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Command { command, source } => write!(f, "{command:?}: {source}"),
            Self::Invalid(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for BuildError {}

fn session(start: Project, commands: &[Command]) -> Result<Project, BuildError> {
    let mut session = Session::new(start);
    for command in commands {
        session
            .dispatch(command)
            .map_err(|source| BuildError::Command {
                command: command.clone(),
                source,
            })?;
    }
    Ok(session.into_project())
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
            track: 1,
            scene: 1,
            name: "One".to_owned(),
        },
        Command::NoteAdd {
            track: 1,
            scene: 1,
            pitch,
            start: 0.0,
            length: 2.0,
            velocity: 127,
        },
        Command::TrackSetInstrument {
            track: 1,
            instrument,
        },
        Command::ClipLaunch { track: 1, scene: 1 },
    ];
    commands.extend_from_slice(shape);
    session(Project::default(), &commands)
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
            session(Project::demo(), &[Command::SceneLaunch { scene: 3 }])?,
        ),
        (
            "demo_shaped",
            session(
                Project::demo(),
                &[
                    Command::SceneLaunch { scene: 3 },
                    Command::TrackSetDrive { track: 1, db: 18.0 },
                    Command::TrackSetDistortion {
                        track: 1,
                        distortion: Distortion::Clip,
                    },
                    Command::TrackSetCrushBits { track: 2, bits: 4 },
                    Command::TrackSetCrushRate {
                        track: 2,
                        hz: 6000.0,
                    },
                    Command::TrackSetFilter {
                        track: 3,
                        filter: Filter::Lowpass,
                    },
                    Command::TrackSetCutoff {
                        track: 3,
                        hz: 900.0,
                    },
                    Command::TrackSetResonance {
                        track: 3,
                        amount: 0.9,
                    },
                    Command::TrackSetFilter {
                        track: 5,
                        filter: Filter::Highpass,
                    },
                    Command::TrackSetCrushRate {
                        track: 5,
                        hz: 11025.0,
                    },
                    Command::TrackSetGain { track: 2, db: 12.0 },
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
                    Command::TrackSetDrive { track: 1, db: 30.0 },
                    Command::TrackSetFilter {
                        track: 1,
                        filter: Filter::Bandpass,
                    },
                    Command::TrackSetCutoff {
                        track: 1,
                        hz: 1200.0,
                    },
                    Command::TrackSetResonance {
                        track: 1,
                        amount: 1.0,
                    },
                    Command::TrackSetGain { track: 1, db: 18.0 },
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

/// 上限 ([`MAX_TRACKS`]) の数のトラックが、歪み・ビットクラッシャー・フィルターをすべて使い、
/// 1 シーンのクリップを鳴らしているプロジェクト。クリップの中身は `notes` (トラック番号を受け取る) が決める。
///
/// コマンドを 1 つずつ通すと、上限のノート数では履歴の複製だけで数分かかるので、直接組み立ててから
/// [`Project::validate`] (コマンドと同じ範囲の検査) を通す。
fn every_track_playing(notes: impl Fn(usize) -> Vec<Note>) -> Result<Project, BuildError> {
    let tracks = (0..MAX_TRACKS)
        .zip(INSTRUMENTS.iter().cycle())
        .zip(FILTERS.iter().cycle())
        .zip(DISTORTIONS.iter().cycle())
        .map(|(((index, instrument), filter), distortion)| Track {
            // 足し合わせても桁があふれない大きさにする (処理の重さは変わらない)。
            gain_db: -48.0,
            drive_db: 12.0,
            instrument: *instrument,
            distortion: *distortion,
            crush_bits: 8,
            crush_rate_hz: 12_000.0,
            filter: *filter,
            cutoff_hz: 1_200.0,
            resonance: 0.5,
            clips: vec![Some(Clip {
                name: "Stress".to_owned(),
                length_beats: STRESS_CLIP_BEATS,
                notes: notes(index),
            })],
            playing: Some(1),
            ..Track::new(&format!("T{}", index + 1), 1)
        })
        .collect();
    let project = Project {
        tempo: 174.0,
        tracks,
        scenes: vec![Scene {
            name: "A".to_owned(),
        }],
    };
    project.validate().map_err(BuildError::Invalid)?;
    Ok(project)
}

/// MIDI のノート番号は 0..=127。`index` をその範囲に折りたたむ。
fn pitch_of(index: usize) -> u8 {
    u8::try_from(index % 128).unwrap_or(0)
}

/// 曲として作りうる重い状態: 上限の数のトラックすべてが、16 分音符で 4 音の和音を鳴らし続ける
/// (どの瞬間も 1 トラックあたり 4 音、全体で `MAX_TRACKS * 4` 音)。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_busy() -> Result<Project, BuildError> {
    every_track_playing(|track| {
        (0..16u8)
            .flat_map(|step| {
                [0usize, 4, 7, 11].into_iter().map(move |interval| Note {
                    pitch: pitch_of(36 + track % 36 + interval),
                    start: f64::from(step) * 0.25,
                    length: 0.25,
                    velocity: 100,
                })
            })
            .collect()
    })
}

/// コマンドが許すいちばん重い状態: 上限の数のトラックすべてで、上限 ([`MAX_NOTES_PER_CLIP`]) の数の
/// ノートが同時に鳴り続ける。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_notes_sounding() -> Result<Project, BuildError> {
    every_track_playing(|track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Note {
                pitch: pitch_of(track + index),
                start: 0.0,
                length: STRESS_CLIP_BEATS,
                velocity: 127,
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worst_case_sits_exactly_at_the_limits_commands_enforce() {
        let project = all_notes_sounding().expect("build");
        assert_eq!(project.tracks.len(), MAX_TRACKS);
        assert!(project.tracks.iter().all(|track| {
            track.playing == Some(1)
                && track.clips[0]
                    .as_ref()
                    .is_some_and(|clip| clip.notes.len() == MAX_NOTES_PER_CLIP)
        }));

        // 上限ちょうどなので、コマンドではこれ以上足せない。
        let mut session = Session::new(project);
        assert!(session
            .dispatch(&Command::TrackAdd {
                name: "One more".to_owned()
            })
            .is_err());
        assert!(session
            .dispatch(&Command::NoteAdd {
                track: MAX_TRACKS,
                scene: 1,
                pitch: 60,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            })
            .is_err());
        // 上限の内側の編集は通る (コマンドが扱える状態である)。
        session
            .dispatch(&Command::NoteRemove {
                track: 1,
                scene: 1,
                note: 1,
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
