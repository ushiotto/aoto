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
/// トラック数の上限。エンジンがトラックごとの状態をあらかじめ確保するための値。
pub const MAX_TRACKS: usize = 64;
pub const MAX_CRUSH_BITS: u8 = 16;
pub const MIN_CRUSH_RATE_HZ: f32 = 50.0;
pub const MAX_CRUSH_RATE_HZ: f32 = 48_000.0;
pub const MIN_CUTOFF_HZ: f32 = 20.0;
pub const MAX_CUTOFF_HZ: f32 = 20_000.0;
pub const DEFAULT_CUTOFF_HZ: f32 = 1_000.0;

/// トラックの音源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Instrument {
    /// ノコギリ波シンセ
    #[default]
    Saw,
    /// キック。ノートの高さが基音になる
    Kick,
    /// ハイハット。ノートが長いほど開いた音になる
    Hat,
}

/// 歪みの種類。強さは `drive_db`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Distortion {
    /// ウェーブフォルダー (はみ出した分を折り返す)
    #[default]
    Fold,
    /// ハードクリップ (±1 で切る)
    Clip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    #[default]
    Off,
    Lowpass,
    Highpass,
    Bandpass,
}

fn default_cutoff_hz() -> f32 {
    DEFAULT_CUTOFF_HZ
}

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
    #[must_use]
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
    /// 歪みの入力ゲイン (dB)。0 で歪みなし。
    pub drive_db: f32,
    // ここから下の音作りの項目は、古いプロジェクトファイルにはないので既定値で補う。
    #[serde(default)]
    pub instrument: Instrument,
    #[serde(default)]
    pub distortion: Distortion,
    /// ビットクラッシャーのビット数 (1..=16)。0 でオフ。
    #[serde(default)]
    pub crush_bits: u8,
    /// ビットクラッシャーのサンプルレート (Hz)。0 でオフ。
    #[serde(default)]
    pub crush_rate_hz: f32,
    #[serde(default)]
    pub filter: Filter,
    /// フィルターのカットオフ (Hz)。
    #[serde(default = "default_cutoff_hz")]
    pub cutoff_hz: f32,
    /// フィルターのレゾナンス (0..=1)。
    #[serde(default)]
    pub resonance: f32,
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

impl Track {
    /// 音作りの項目がすべて既定値 (ノコギリ波、歪みなし、フィルターなし) のトラック。
    #[must_use]
    pub fn new(name: &str, scenes: usize) -> Self {
        Self {
            name: name.to_owned(),
            gain_db: 0.0,
            drive_db: 0.0,
            instrument: Instrument::default(),
            distortion: Distortion::default(),
            crush_bits: 0,
            crush_rate_hz: 0.0,
            filter: Filter::default(),
            cutoff_hz: DEFAULT_CUTOFF_HZ,
            resonance: 0.0,
            clips: vec![None; scenes],
            playing: None,
        }
    }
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
    #[must_use]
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
                    instrument: match *name {
                        "Kick" => Instrument::Kick,
                        "Hats" => Instrument::Hat,
                        _ => Instrument::Saw,
                    },
                    clips: clips
                        .iter()
                        .map(|c| (!c.is_empty()).then(|| demo_clip(name, c)))
                        .collect(),
                    ..Track::new(name, 0)
                })
                .collect(),
        }
    }

    pub(crate) fn stop_all(&mut self) {
        for t in &mut self.tracks {
            t.playing = None;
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

    fn slot_mut(&mut self, track: usize, scene: usize) -> Result<&mut Option<Clip>, CommandError> {
        let i = self.scene_index(scene)?;
        self.track_mut(track)?
            .clips
            .get_mut(i)
            .ok_or(CommandError::NoSuchScene(scene))
    }

    fn clip_mut(&mut self, track: usize, scene: usize) -> Result<&mut Clip, CommandError> {
        self.slot_mut(track, scene)?
            .as_mut()
            .ok_or(CommandError::EmptySlot { track, scene })
    }

    /// 編集コマンドを適用する。`Undo` / `Redo` は [`crate::Session`] が処理する。
    /// 失敗時に中途半端な状態を残さないよう、Session は複製に対して呼ぶ。
    pub(crate) fn apply(&mut self, command: &Command) -> Result<(), CommandError> {
        match command {
            Command::TrackAdd { name } => {
                if self.tracks.len() >= MAX_TRACKS {
                    return Err(CommandError::InvalidValue(format!(
                        "a project holds at most {MAX_TRACKS} tracks"
                    )));
                }
                self.tracks.push(Track::new(name, self.scenes.len()));
            }
            Command::TrackRemove { track } => {
                self.track_mut(*track)?;
                self.tracks.remove(track - 1);
            }
            Command::TrackRename { track, name } => {
                self.track_mut(*track)?.name.clone_from(name);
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
            Command::TrackSetInstrument { track, instrument } => {
                self.track_mut(*track)?.instrument = *instrument;
            }
            Command::TrackSetDistortion { track, distortion } => {
                self.track_mut(*track)?.distortion = *distortion;
            }
            Command::TrackSetCrushBits { track, bits } => {
                if *bits > MAX_CRUSH_BITS {
                    return Err(CommandError::InvalidValue(format!(
                        "crush bits must be 0 (off) or 1 to {MAX_CRUSH_BITS}"
                    )));
                }
                self.track_mut(*track)?.crush_bits = *bits;
            }
            Command::TrackSetCrushRate { track, hz } => {
                if *hz != 0.0 && !(MIN_CRUSH_RATE_HZ..=MAX_CRUSH_RATE_HZ).contains(hz) {
                    return Err(CommandError::InvalidValue(format!(
                        "crush rate must be 0 (off) or {MIN_CRUSH_RATE_HZ} to {MAX_CRUSH_RATE_HZ} Hz"
                    )));
                }
                // -0.0 を保存しない (JSON を往復すると符号が変わりうる)
                self.track_mut(*track)?.crush_rate_hz = hz.abs();
            }
            Command::TrackSetFilter { track, filter } => {
                self.track_mut(*track)?.filter = *filter;
            }
            Command::TrackSetCutoff { track, hz } => {
                if !(MIN_CUTOFF_HZ..=MAX_CUTOFF_HZ).contains(hz) {
                    return Err(CommandError::InvalidValue(format!(
                        "cutoff must be between {MIN_CUTOFF_HZ} and {MAX_CUTOFF_HZ} Hz"
                    )));
                }
                self.track_mut(*track)?.cutoff_hz = *hz;
            }
            Command::TrackSetResonance { track, amount } => {
                if !(0.0..=1.0).contains(amount) {
                    return Err(CommandError::InvalidValue(
                        "resonance must be between 0 and 1".to_owned(),
                    ));
                }
                self.track_mut(*track)?.resonance = amount.abs();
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
                    t.playing = t
                        .clips
                        .get(i)
                        .is_some_and(Option::is_some)
                        .then_some(*scene);
                }
            }
            Command::ClipSet { track, scene, name } => {
                *self.slot_mut(*track, *scene)? = Some(Clip::empty(name));
            }
            Command::ClipClear { track, scene } => {
                *self.slot_mut(*track, *scene)? = None;
                let t = self.track_mut(*track)?;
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
                check_pitch(*pitch)?;
                check_velocity(*velocity)?;
                check_start(*start, clip.length_beats)?;
                check_length(*length)?;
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
                let index = note_index(clip, *note)?;
                clip.notes.remove(index);
            }
            Command::NoteMove {
                track,
                scene,
                note,
                pitch,
                start,
            } => {
                let clip = self.clip_mut(*track, *scene)?;
                let length_beats = clip.length_beats;
                let target = note_mut(clip, *note)?;
                check_pitch(*pitch)?;
                check_start(*start, length_beats)?;
                target.pitch = *pitch;
                target.start = *start;
            }
            Command::NoteSetLength {
                track,
                scene,
                note,
                length,
            } => {
                let target = note_mut(self.clip_mut(*track, *scene)?, *note)?;
                check_length(*length)?;
                target.length = *length;
            }
            Command::NoteSetVelocity {
                track,
                scene,
                note,
                velocity,
            } => {
                let target = note_mut(self.clip_mut(*track, *scene)?, *note)?;
                check_velocity(*velocity)?;
                target.velocity = *velocity;
            }
            Command::NotesClear { track, scene } => {
                self.clip_mut(*track, *scene)?.notes.clear();
            }
            Command::ClipLaunch { track, scene } => {
                self.clip_mut(*track, *scene)?;
                self.track_mut(*track)?.playing = Some(*scene);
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

/// 1 始まりのノート番号を添字にする。
fn note_index(clip: &Clip, note: usize) -> Result<usize, CommandError> {
    note.checked_sub(1)
        .filter(|i| *i < clip.notes.len())
        .ok_or_else(|| CommandError::InvalidValue(format!("note {note} does not exist")))
}

/// 1 始まりのノート番号からノートを取り出す。
fn note_mut(clip: &mut Clip, note: usize) -> Result<&mut Note, CommandError> {
    let index = note_index(clip, note)?;
    clip.notes
        .get_mut(index)
        .ok_or_else(|| CommandError::InvalidValue(format!("note {note} does not exist")))
}

fn check_pitch(pitch: u8) -> Result<(), CommandError> {
    if pitch > 127 {
        return Err(CommandError::InvalidValue("pitch must be 0-127".to_owned()));
    }
    Ok(())
}

fn check_velocity(velocity: u8) -> Result<(), CommandError> {
    if !(1..=127).contains(&velocity) {
        return Err(CommandError::InvalidValue(
            "velocity must be 1-127".to_owned(),
        ));
    }
    Ok(())
}

fn check_start(start: f64, length_beats: f64) -> Result<(), CommandError> {
    if !start.is_finite() || start < 0.0 || start >= length_beats {
        return Err(CommandError::InvalidValue(
            "note start must be inside the clip".to_owned(),
        ));
    }
    Ok(())
}

fn check_length(length: f64) -> Result<(), CommandError> {
    if !length.is_finite() || length <= 0.0 || length > MAX_CLIP_BEATS {
        return Err(CommandError::InvalidValue(format!(
            "note length must be above 0 and at most {MAX_CLIP_BEATS} beats"
        )));
    }
    Ok(())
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
        "Kick" => (0..4).map(|i| note(33, f64::from(i), 0.75)).collect(),
        "Bass" => (0..8).map(|i| note(41, f64::from(i) * 0.5, 0.4)).collect(),
        "Lead" => [65, 68, 72, 75]
            .iter()
            .cycle()
            .zip(0..16u8)
            .map(|(pitch, i)| note(*pitch, f64::from(i) * 0.25, 0.2))
            .collect(),
        "Pad" => [53, 56, 60].iter().map(|p| note(*p, 0.0, 4.0)).collect(),
        "Hats" => (0..4).map(|i| note(60, f64::from(i) + 0.5, 0.25)).collect(),
        _ => vec![note(84, 0.0, 2.0)],
    };
    Clip {
        name: name.to_owned(),
        length_beats: DEFAULT_CLIP_BEATS,
        notes,
    }
}
