use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};

pub const MIN_GAIN_DB: f32 = -70.0;
pub const MAX_GAIN_DB: f32 = 24.0;
pub const MIN_BPM: f64 = 20.0;
pub const MAX_BPM: f64 = 999.0;
pub const MAX_DRIVE_DB: f32 = 48.0;
pub const MAX_CLIP_BEATS: f64 = 1024.0;
pub const MAX_NOTES_PER_CLIP: usize = 4096;
pub const DEFAULT_CLIP_BEATS: f64 = 4.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Note {
    /// MIDI ノート番号 (0..=127)
    pub pitch: u8,
    /// クリップ先頭からの位置 (拍)
    pub start: f64,
    /// 長さ (拍)
    pub length: f64,
    /// 1..=127
    pub velocity: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Clip {
    pub name: String,
    /// ループの長さ (拍)
    pub length_beats: f64,
    pub notes: Vec<Note>,
}

impl Clip {
    pub fn empty(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            length_beats: DEFAULT_CLIP_BEATS,
            notes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Track {
    pub name: String,
    pub gain_db: f32,
    /// ウェーブフォルダーの入力ゲイン (dB)。0 で歪みなし。
    pub drive_db: f32,
    /// シーンと同じ長さ。空スロットは `None`。
    pub clips: Vec<Option<Clip>>,
    /// 再生中のシーン番号 (1 始まり)。
    pub playing: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Scene {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Project {
    pub tempo: f64,
    pub tracks: Vec<Track>,
    pub scenes: Vec<Scene>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            tempo: 120.0,
            tracks: Vec::new(),
            scenes: Vec::new(),
        }
    }
}

impl Project {
    /// 画面確認用のデモプロジェクト。
    pub fn demo() -> Self {
        let scenes = ["Intro", "Build", "Drop", "Break", "Drop 2", "Outro"];
        let grid: [(&str, [&str; 6]); 6] = [
            (
                "Kick",
                [
                    "Kick 4x4",
                    "Kick 4x4",
                    "Kick Dist",
                    "",
                    "Kick Dist",
                    "Kick Out",
                ],
            ),
            (
                "Bass",
                ["", "Reese A", "Reese Fold", "Sub Only", "Reese Fold", ""],
            ),
            ("Lead", ["", "Arp Rise", "Saw Stab", "", "Saw Stab 2", ""]),
            (
                "Pad",
                [
                    "Glass Pad",
                    "Glass Pad",
                    "",
                    "Glass Wide",
                    "Glass Wide",
                    "Glass Pad",
                ],
            ),
            (
                "Hats",
                ["", "Hat 16th", "Hat Roll", "", "Hat Roll", "Hat 8th"],
            ),
            ("FX", ["Noise In", "Riser", "", "Tape Stop", "Impact", ""]),
        ];
        Self {
            tempo: 174.0,
            scenes: scenes
                .iter()
                .map(|name| Scene {
                    name: (*name).to_owned(),
                })
                .collect(),
            tracks: grid
                .iter()
                .map(|(name, clips)| Track {
                    name: (*name).to_owned(),
                    gain_db: 0.0,
                    drive_db: 0.0,
                    clips: clips
                        .iter()
                        .map(|c| (!c.is_empty()).then(|| demo_clip(name, c)))
                        .collect(),
                    playing: None,
                })
                .collect(),
        }
    }

    fn track_mut(&mut self, track: usize) -> Result<&mut Track, CommandError> {
        track
            .checked_sub(1)
            .and_then(|i| self.tracks.get_mut(i))
            .ok_or(CommandError::NoSuchTrack(track))
    }

    fn scene_index(&self, scene: usize) -> Result<usize, CommandError> {
        scene
            .checked_sub(1)
            .filter(|i| *i < self.scenes.len())
            .ok_or(CommandError::NoSuchScene(scene))
    }

    fn clip_mut(&mut self, track: usize, scene: usize) -> Result<&mut Clip, CommandError> {
        let i = self.scene_index(scene)?;
        self.track_mut(track)?.clips[i]
            .as_mut()
            .ok_or(CommandError::EmptySlot { track, scene })
    }

    /// 編集コマンドを適用する。`Undo` / `Redo` は [`crate::Session`] が処理する。
    /// 失敗時に中途半端な状態を残さないよう、Session は複製に対して呼ぶ。
    pub(crate) fn apply(&mut self, command: &Command) -> Result<(), CommandError> {
        match command {
            Command::TrackAdd { name } => {
                self.tracks.push(Track {
                    name: name.clone(),
                    gain_db: 0.0,
                    drive_db: 0.0,
                    clips: vec![None; self.scenes.len()],
                    playing: None,
                });
            }
            Command::TrackRemove { track } => {
                self.track_mut(*track)?;
                self.tracks.remove(track - 1);
            }
            Command::TrackRename { track, name } => {
                self.track_mut(*track)?.name = name.clone();
            }
            Command::TrackSetGain { track, db } => {
                if !db.is_finite() || !(MIN_GAIN_DB..=MAX_GAIN_DB).contains(db) {
                    return Err(CommandError::InvalidValue(format!(
                        "gain must be between {MIN_GAIN_DB} and {MAX_GAIN_DB} dB"
                    )));
                }
                self.track_mut(*track)?.gain_db = *db;
            }
            Command::TrackSetDrive { track, db } => {
                if !db.is_finite() || !(0.0..=MAX_DRIVE_DB).contains(db) {
                    return Err(CommandError::InvalidValue(format!(
                        "drive must be between 0 and {MAX_DRIVE_DB} dB"
                    )));
                }
                self.track_mut(*track)?.drive_db = *db;
            }
            Command::TrackStop { track } => {
                self.track_mut(*track)?.playing = None;
            }
            Command::SceneAdd { name } => {
                self.scenes.push(Scene { name: name.clone() });
                for t in &mut self.tracks {
                    t.clips.push(None);
                }
            }
            Command::SceneLaunch { scene } => {
                let i = self.scene_index(*scene)?;
                for t in &mut self.tracks {
                    t.playing = t.clips[i].is_some().then_some(*scene);
                }
            }
            Command::ClipSet { track, scene, name } => {
                let i = self.scene_index(*scene)?;
                self.track_mut(*track)?.clips[i] = Some(Clip::empty(name));
            }
            Command::ClipClear { track, scene } => {
                let i = self.scene_index(*scene)?;
                let t = self.track_mut(*track)?;
                t.clips[i] = None;
                if t.playing == Some(*scene) {
                    t.playing = None;
                }
            }
            Command::ClipSetLength {
                track,
                scene,
                beats,
            } => {
                if !beats.is_finite() || *beats <= 0.0 || *beats > MAX_CLIP_BEATS {
                    return Err(CommandError::InvalidValue(format!(
                        "clip length must be above 0 and at most {MAX_CLIP_BEATS} beats"
                    )));
                }
                let clip = self.clip_mut(*track, *scene)?;
                clip.length_beats = *beats;
                clip.notes.retain(|n| n.start < *beats);
            }
            Command::NoteAdd {
                track,
                scene,
                pitch,
                start,
                length,
                velocity,
            } => {
                let clip = self.clip_mut(*track, *scene)?;
                if *pitch > 127 || !(1..=127).contains(velocity) {
                    return Err(CommandError::InvalidValue(
                        "pitch must be 0-127 and velocity 1-127".to_owned(),
                    ));
                }
                if !start.is_finite() || *start < 0.0 || *start >= clip.length_beats {
                    return Err(CommandError::InvalidValue(
                        "note start must be inside the clip".to_owned(),
                    ));
                }
                if !length.is_finite() || *length <= 0.0 || *length > MAX_CLIP_BEATS {
                    return Err(CommandError::InvalidValue(
                        "note length must be above 0".to_owned(),
                    ));
                }
                if clip.notes.len() >= MAX_NOTES_PER_CLIP {
                    return Err(CommandError::InvalidValue(format!(
                        "a clip holds at most {MAX_NOTES_PER_CLIP} notes"
                    )));
                }
                clip.notes.push(Note {
                    pitch: *pitch,
                    start: *start,
                    length: *length,
                    velocity: *velocity,
                });
            }
            Command::NoteRemove { track, scene, note } => {
                let clip = self.clip_mut(*track, *scene)?;
                let index = note
                    .checked_sub(1)
                    .filter(|i| *i < clip.notes.len())
                    .ok_or_else(|| {
                        CommandError::InvalidValue(format!("note {note} does not exist"))
                    })?;
                clip.notes.remove(index);
            }
            Command::NotesClear { track, scene } => {
                self.clip_mut(*track, *scene)?.notes.clear();
            }
            Command::ClipLaunch { track, scene } => {
                let i = self.scene_index(*scene)?;
                let t = self.track_mut(*track)?;
                if t.clips[i].is_none() {
                    return Err(CommandError::EmptySlot {
                        track: *track,
                        scene: *scene,
                    });
                }
                t.playing = Some(*scene);
            }
            Command::TempoSet { bpm } => {
                if !bpm.is_finite() || !(MIN_BPM..=MAX_BPM).contains(bpm) {
                    return Err(CommandError::InvalidValue(format!(
                        "tempo must be between {MIN_BPM} and {MAX_BPM} BPM"
                    )));
                }
                self.tempo = *bpm;
            }
            Command::Undo | Command::Redo => {}
        }
        Ok(())
    }
}

/// デモ用のパターン。トラック名ごとに決め打ち。
fn demo_clip(track: &str, name: &str) -> Clip {
    let note = |pitch: u8, start: f64, length: f64| Note {
        pitch,
        start,
        length,
        velocity: 100,
    };
    let notes: Vec<Note> = match track {
        "Kick" => (0..4).map(|i| note(36, f64::from(i), 0.25)).collect(),
        "Bass" => (0..8).map(|i| note(41, f64::from(i) * 0.5, 0.4)).collect(),
        "Lead" => (0..16u8)
            .map(|i| {
                note(
                    [65, 68, 72, 75][usize::from(i % 4)],
                    f64::from(i) * 0.25,
                    0.2,
                )
            })
            .collect(),
        "Pad" => [53, 56, 60].iter().map(|p| note(*p, 0.0, 4.0)).collect(),
        "Hats" => (0..4).map(|i| note(96, f64::from(i) + 0.5, 0.05)).collect(),
        _ => vec![note(84, 0.0, 2.0)],
    };
    Clip {
        name: name.to_owned(),
        length_beats: DEFAULT_CLIP_BEATS,
        notes,
    }
}
