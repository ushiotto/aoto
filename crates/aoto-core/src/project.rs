use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};

pub const MIN_GAIN_DB: f32 = -70.0;
pub const MAX_GAIN_DB: f32 = 24.0;
pub const MIN_BPM: f64 = 20.0;
pub const MAX_BPM: f64 = 999.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub name: String,
    pub gain_db: f32,
    /// シーンと同じ長さ。空スロットは `None`。
    pub clips: Vec<Option<Clip>>,
    /// 再生中のシーン番号 (1 始まり)。
    pub playing: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
                    clips: clips
                        .iter()
                        .map(|c| {
                            (!c.is_empty()).then(|| Clip {
                                name: (*c).to_owned(),
                            })
                        })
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

    /// 編集コマンドを適用する。`Undo` / `Redo` は [`crate::Session`] が処理する。
    /// 失敗時に中途半端な状態を残さないよう、Session は複製に対して呼ぶ。
    pub(crate) fn apply(&mut self, command: &Command) -> Result<(), CommandError> {
        match command {
            Command::TrackAdd { name } => {
                self.tracks.push(Track {
                    name: name.clone(),
                    gain_db: 0.0,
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
                self.track_mut(*track)?.clips[i] = Some(Clip { name: name.clone() });
            }
            Command::ClipClear { track, scene } => {
                let i = self.scene_index(*scene)?;
                let t = self.track_mut(*track)?;
                t.clips[i] = None;
                if t.playing == Some(*scene) {
                    t.playing = None;
                }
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
