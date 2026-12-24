use serde::{Deserialize, Serialize};

use std::collections::BTreeSet;

use crate::command::{Command, CommandError};
use crate::ids::{
    ClipId, ClipRef, IdAllocator, NoteId, NoteRef, Raw, Ref, SceneId, SceneRef, TrackId, TrackRef,
};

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
    pub id: NoteId,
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
    pub id: ClipId,
    pub name: String,
    /// ループの長さ (拍)
    pub length_beats: f64,
    pub notes: Vec<Note>,
}

impl Clip {
    #[must_use]
    pub fn empty(id: ClipId, name: &str) -> Self {
        Self {
            id,
            name: name.to_owned(),
            length_beats: DEFAULT_CLIP_BEATS,
            notes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Track {
    pub id: TrackId,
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
    pub id: SceneId,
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
    pub fn new(id: TrackId, name: &str, scenes: usize) -> Self {
        Self {
            id,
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
        let mut last_id = 0;
        let scenes = scenes
            .iter()
            .map(|name| Scene {
                id: demo_id(&mut last_id),
                name: (*name).to_owned(),
            })
            .collect();
        let mut tracks = Vec::new();
        for (name, clips) in grid {
            let mut track = Track::new(demo_id(&mut last_id), name, 0);
            track.instrument = match name {
                "Kick" => Instrument::Kick,
                "Hats" => Instrument::Hat,
                _ => Instrument::Saw,
            };
            for clip in clips {
                track
                    .clips
                    .push((!clip.is_empty()).then(|| demo_clip(name, clip, &mut last_id)));
            }
            tracks.push(track);
        }
        Self {
            tempo: 174.0,
            tracks,
            scenes,
        }
    }

    /// このプロジェクトで使われている最大の ID。
    pub(crate) fn max_id(&self) -> Option<u64> {
        let mut max = None;
        self.for_each_id(|raw, _| {
            max = max.max(Some(raw));
            Ok(())
        })
        .ok()?;
        max
    }

    /// すべての ID を、場所つきで順にたどる。
    fn for_each_id(
        &self,
        mut visit: impl FnMut(u64, Location) -> Result<(), InvalidProject>,
    ) -> Result<(), InvalidProject> {
        for scene in &self.scenes {
            visit(scene.id.raw(), Location::Project)?;
        }
        for (track_index, track) in self.tracks.iter().enumerate() {
            let track_number = track_index + 1;
            visit(track.id.raw(), Location::Track(track_number))?;
            for (scene_index, clip) in track.clips.iter().enumerate() {
                let Some(clip) = clip else { continue };
                let slot = Location::Slot {
                    track: track_number,
                    scene: scene_index + 1,
                };
                visit(clip.id.raw(), slot)?;
                for (note_index, note) in clip.notes.iter().enumerate() {
                    let here = Location::Note {
                        track: track_number,
                        scene: scene_index + 1,
                        note: note_index + 1,
                    };
                    visit(note.id.raw(), here)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn stop_all(&mut self) {
        for t in &mut self.tracks {
            t.playing = None;
        }
    }

    /// コマンドだけで作れる状態かどうかを検査する。ファイルのように、コマンドを通らずに
    /// 入ってきたプロジェクトは、使う前に必ずこれを通す。
    /// 値の範囲はコマンドと同じ `check_*` で判定する。
    ///
    /// # Errors
    ///
    /// コマンドが断る値、シーン数と合わないスロット、空のスロットを指す `playing`、
    /// 上限を超えるトラック数・ノート数、2 度使われている ID があるとき。最初に見つけた 1 つを、場所つきで返す。
    pub fn validate(&self) -> Result<(), InvalidProject> {
        let whole = Location::Project;
        located(whole, &self.tempo, check_tempo(self.tempo))?;
        let count = self.tracks.len();
        located(whole, &count, check_track_count(count))?;
        for (index, track) in self.tracks.iter().enumerate() {
            self.validate_track(index + 1, track)?;
        }
        let mut seen = BTreeSet::new();
        self.for_each_id(|raw, location| {
            if seen.insert(raw) {
                return Ok(());
            }
            Err(InvalidProject {
                location,
                problem: format!(
                    "id {raw} is used more than once, but every track, scene, clip and note needs its own id"
                ),
            })
        })
    }

    fn validate_track(&self, number: usize, track: &Track) -> Result<(), InvalidProject> {
        let here = Location::Track(number);
        located(here, &track.gain_db, check_gain(track.gain_db))?;
        located(here, &track.drive_db, check_drive(track.drive_db))?;
        located(here, &track.crush_bits, check_crush_bits(track.crush_bits))?;
        located(
            here,
            &track.crush_rate_hz,
            check_crush_rate(track.crush_rate_hz),
        )?;
        located(here, &track.cutoff_hz, check_cutoff(track.cutoff_hz))?;
        located(here, &track.resonance, check_resonance(track.resonance))?;
        if track.clips.len() != self.scenes.len() {
            return Err(InvalidProject {
                location: here,
                problem: format!(
                    "a track needs one clip slot per scene, but it has {} slots for {} scenes",
                    track.clips.len(),
                    self.scenes.len()
                ),
            });
        }
        if let Some(scene) = track.playing {
            let index = self
                .scene_index(Ref::Position(scene))
                .map_err(|e| InvalidProject {
                    location: here,
                    problem: format!("it is playing scene {scene}, but {e}"),
                })?;
            if !track.clips.get(index).is_some_and(Option::is_some) {
                return Err(InvalidProject {
                    location: here,
                    problem: format!("it is playing scene {scene}, but that slot is empty"),
                });
            }
        }
        for (index, clip) in track.clips.iter().enumerate() {
            if let Some(clip) = clip {
                validate_clip(number, index + 1, clip)?;
            }
        }
        Ok(())
    }

    // ここから clip_mut までが、selector (番号か ID) を「いまの状態での位置」にする唯一の場所。

    fn track_index(&self, track: TrackRef) -> Result<usize, CommandError> {
        position_of(&self.tracks, track).ok_or(CommandError::NoSuchTrack(track))
    }

    fn scene_index(&self, scene: SceneRef) -> Result<usize, CommandError> {
        position_of(&self.scenes, scene).ok_or(CommandError::NoSuchScene(scene))
    }

    fn track_mut(&mut self, track: TrackRef) -> Result<&mut Track, CommandError> {
        let index = self.track_index(track)?;
        self.tracks
            .get_mut(index)
            .ok_or(CommandError::NoSuchTrack(track))
    }

    /// トラックと、その中のスロットの位置 (0 始まりのシーン位置)。
    fn slot_index(&self, track: TrackRef, clip: ClipRef) -> Result<(usize, usize), CommandError> {
        let track_index = self.track_index(track)?;
        let scene_index = match clip {
            ClipRef::Scene(scene) => self.scene_index(scene)?,
            ClipRef::Clip { clip: id } => self
                .tracks
                .get(track_index)
                .and_then(|t| {
                    t.clips
                        .iter()
                        .position(|slot| slot.as_ref().is_some_and(|c| c.id == id))
                })
                .ok_or(CommandError::NoSuchClip { track, clip })?,
        };
        Ok((track_index, scene_index))
    }

    fn clip_mut(&mut self, track: TrackRef, scene: ClipRef) -> Result<&mut Clip, CommandError> {
        let (track_index, scene_index) = self.slot_index(track, scene)?;
        self.tracks
            .get_mut(track_index)
            .and_then(|t| t.clips.get_mut(scene_index))
            .and_then(Option::as_mut)
            .ok_or(CommandError::EmptySlot { track, scene })
    }

    /// 編集コマンドを適用する。`Undo` / `Redo` は [`crate::Session`] が処理する。
    /// 失敗時に中途半端な状態を残さないよう、Session は複製に対して呼ぶ。
    /// 新しく作るものの ID は `ids` から取る。
    pub(crate) fn apply(
        &mut self,
        command: &Command,
        ids: &mut IdAllocator,
    ) -> Result<(), CommandError> {
        match command {
            Command::TrackAdd { name } => {
                check_track_count(self.tracks.len() + 1)?;
                self.tracks
                    .push(Track::new(ids.allocate()?, name, self.scenes.len()));
            }
            Command::TrackRemove { track } => {
                let index = self.track_index(*track)?;
                self.tracks.remove(index);
            }
            Command::TrackRename { track, name } => {
                self.track_mut(*track)?.name.clone_from(name);
            }
            Command::TrackSetGain { track, db } => {
                check_gain(*db)?;
                self.track_mut(*track)?.gain_db = *db;
            }
            Command::TrackSetDrive { track, db } => {
                check_drive(*db)?;
                self.track_mut(*track)?.drive_db = *db;
            }
            Command::TrackSetInstrument { track, instrument } => {
                self.track_mut(*track)?.instrument = *instrument;
            }
            Command::TrackSetDistortion { track, distortion } => {
                self.track_mut(*track)?.distortion = *distortion;
            }
            Command::TrackSetCrushBits { track, bits } => {
                check_crush_bits(*bits)?;
                self.track_mut(*track)?.crush_bits = *bits;
            }
            Command::TrackSetCrushRate { track, hz } => {
                check_crush_rate(*hz)?;
                // -0.0 を保存しない (JSON を往復すると符号が変わりうる)
                self.track_mut(*track)?.crush_rate_hz = hz.abs();
            }
            Command::TrackSetFilter { track, filter } => {
                self.track_mut(*track)?.filter = *filter;
            }
            Command::TrackSetCutoff { track, hz } => {
                check_cutoff(*hz)?;
                self.track_mut(*track)?.cutoff_hz = *hz;
            }
            Command::TrackSetResonance { track, amount } => {
                check_resonance(*amount)?;
                self.track_mut(*track)?.resonance = amount.abs();
            }
            Command::TrackStop { track } => {
                self.track_mut(*track)?.playing = None;
            }
            Command::SceneAdd { name } => {
                self.scenes.push(Scene {
                    id: ids.allocate()?,
                    name: name.clone(),
                });
                for t in &mut self.tracks {
                    t.clips.push(None);
                }
            }
            Command::SceneLaunch { scene } => {
                let i = self.scene_index(*scene)?;
                for t in &mut self.tracks {
                    t.playing = t.clips.get(i).is_some_and(Option::is_some).then_some(i + 1);
                }
            }
            Command::ClipSet { track, scene, name } => {
                let (track_index, scene_index) = self.slot_index(*track, ClipRef::Scene(*scene))?;
                let slot = self
                    .tracks
                    .get_mut(track_index)
                    .and_then(|t| t.clips.get_mut(scene_index))
                    .ok_or(CommandError::NoSuchScene(*scene))?;
                *slot = Some(Clip::empty(ids.allocate()?, name));
            }
            Command::ClipClear { track, scene } => {
                let (_, scene_index) = self.slot_index(*track, *scene)?;
                let t = self.track_mut(*track)?;
                if let Some(slot) = t.clips.get_mut(scene_index) {
                    *slot = None;
                }
                if t.playing == Some(scene_index + 1) {
                    t.playing = None;
                }
            }
            Command::ClipSetLength {
                track,
                scene,
                beats,
            } => {
                check_clip_length(*beats)?;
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
                check_note_count(clip.notes.len() + 1)?;
                clip.notes.push(Note {
                    id: ids.allocate()?,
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
                let (_, scene_index) = self.slot_index(*track, *scene)?;
                self.track_mut(*track)?.playing = Some(scene_index + 1);
            }
            Command::TempoSet { bpm } => {
                check_tempo(*bpm)?;
                self.tempo = *bpm;
            }
            Command::Undo | Command::Redo => {}
        }
        Ok(())
    }
}

/// プロジェクトの中の場所。番号は 1 始まり。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    Project,
    Track(usize),
    Slot {
        track: usize,
        scene: usize,
    },
    Note {
        track: usize,
        scene: usize,
        note: usize,
    },
}

impl std::fmt::Display for Location {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Project => write!(f, "whole project"),
            Self::Track(track) => write!(f, "track {track}"),
            Self::Slot { track, scene } => write!(f, "track {track} / scene {scene}"),
            Self::Note { track, scene, note } => {
                write!(f, "track {track} / scene {scene} / note {note}")
            }
        }
    }
}

/// [`Project::validate`] が見つけた、コマンドでは作れない状態。どこの何がおかしいかを持つ。
#[derive(Debug, Clone, PartialEq)]
pub struct InvalidProject {
    pub location: Location,
    pub problem: String,
}

impl std::error::Error for InvalidProject {}

impl std::fmt::Display for InvalidProject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.location {
            Location::Project => write!(f, "{}", self.problem),
            location => write!(f, "{location}: {}", self.problem),
        }
    }
}

/// `check_*` の結果に、場所と実際の値を添える。
fn located(
    location: Location,
    found: &dyn std::fmt::Display,
    result: Result<(), CommandError>,
) -> Result<(), InvalidProject> {
    result.map_err(|e| InvalidProject {
        location,
        problem: format!("{e} (found {found})"),
    })
}

fn validate_clip(track: usize, scene: usize, clip: &Clip) -> Result<(), InvalidProject> {
    let here = Location::Slot { track, scene };
    located(
        here,
        &clip.length_beats,
        check_clip_length(clip.length_beats),
    )?;
    let count = clip.notes.len();
    located(here, &count, check_note_count(count))?;
    for (index, n) in clip.notes.iter().enumerate() {
        let here = Location::Note {
            track,
            scene,
            note: index + 1,
        };
        located(here, &n.pitch, check_pitch(n.pitch))?;
        located(here, &n.velocity, check_velocity(n.velocity))?;
        located(here, &n.start, check_start(n.start, clip.length_beats))?;
        located(here, &n.length, check_length(n.length))?;
    }
    Ok(())
}

/// ID を持つもの。[`position_of`] が、種類によらず同じやり方で探すためのもの。
trait Entity {
    type Id: PartialEq + Copy;
    fn id(&self) -> Self::Id;
}

impl Entity for Track {
    type Id = TrackId;
    fn id(&self) -> TrackId {
        self.id
    }
}

impl Entity for Scene {
    type Id = SceneId;
    fn id(&self) -> SceneId {
        self.id
    }
}

impl Entity for Note {
    type Id = NoteId;
    fn id(&self) -> NoteId {
        self.id
    }
}

/// selector が指すものの、いまの位置 (0 始まり)。番号は 1 始まりで読む。ID は、その ID を持つものだけを指す。
fn position_of<T: Entity>(items: &[T], selector: Ref<T::Id>) -> Option<usize> {
    match selector {
        Ref::Position(number) => number.checked_sub(1).filter(|index| *index < items.len()),
        Ref::Id { id } => items.iter().position(|item| item.id() == id),
    }
}

fn note_index(clip: &Clip, note: NoteRef) -> Result<usize, CommandError> {
    position_of(&clip.notes, note).ok_or(CommandError::NoSuchNote(note))
}

fn note_mut(clip: &mut Clip, note: NoteRef) -> Result<&mut Note, CommandError> {
    let index = note_index(clip, note)?;
    clip.notes
        .get_mut(index)
        .ok_or(CommandError::NoSuchNote(note))
}

// ここから下の check_* が値の範囲の唯一の定義。コマンド ([`Project::apply`]) と
// 読み込んだファイルの検査 ([`Project::validate`]) の両方がこれを呼ぶ。

fn check_track_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_TRACKS {
        return Err(CommandError::InvalidValue(format!(
            "a project holds at most {MAX_TRACKS} tracks"
        )));
    }
    Ok(())
}

fn check_tempo(bpm: f64) -> Result<(), CommandError> {
    if !bpm.is_finite() || !(MIN_BPM..=MAX_BPM).contains(&bpm) {
        return Err(CommandError::InvalidValue(format!(
            "tempo must be between {MIN_BPM} and {MAX_BPM} BPM"
        )));
    }
    Ok(())
}

fn check_gain(db: f32) -> Result<(), CommandError> {
    if !db.is_finite() || !(MIN_GAIN_DB..=MAX_GAIN_DB).contains(&db) {
        return Err(CommandError::InvalidValue(format!(
            "gain must be between {MIN_GAIN_DB} and {MAX_GAIN_DB} dB"
        )));
    }
    Ok(())
}

fn check_drive(db: f32) -> Result<(), CommandError> {
    if !db.is_finite() || !(0.0..=MAX_DRIVE_DB).contains(&db) {
        return Err(CommandError::InvalidValue(format!(
            "drive must be between 0 and {MAX_DRIVE_DB} dB"
        )));
    }
    Ok(())
}

fn check_crush_bits(bits: u8) -> Result<(), CommandError> {
    if bits > MAX_CRUSH_BITS {
        return Err(CommandError::InvalidValue(format!(
            "crush bits must be 0 (off) or 1 to {MAX_CRUSH_BITS}"
        )));
    }
    Ok(())
}

fn check_crush_rate(hz: f32) -> Result<(), CommandError> {
    if hz != 0.0 && !(MIN_CRUSH_RATE_HZ..=MAX_CRUSH_RATE_HZ).contains(&hz) {
        return Err(CommandError::InvalidValue(format!(
            "crush rate must be 0 (off) or {MIN_CRUSH_RATE_HZ} to {MAX_CRUSH_RATE_HZ} Hz"
        )));
    }
    Ok(())
}

fn check_cutoff(hz: f32) -> Result<(), CommandError> {
    if !(MIN_CUTOFF_HZ..=MAX_CUTOFF_HZ).contains(&hz) {
        return Err(CommandError::InvalidValue(format!(
            "cutoff must be between {MIN_CUTOFF_HZ} and {MAX_CUTOFF_HZ} Hz"
        )));
    }
    Ok(())
}

fn check_resonance(amount: f32) -> Result<(), CommandError> {
    if !(0.0..=1.0).contains(&amount) {
        return Err(CommandError::InvalidValue(
            "resonance must be between 0 and 1".to_owned(),
        ));
    }
    Ok(())
}

fn check_clip_length(beats: f64) -> Result<(), CommandError> {
    if !beats.is_finite() || beats <= 0.0 || beats > MAX_CLIP_BEATS {
        return Err(CommandError::InvalidValue(format!(
            "clip length must be above 0 and at most {MAX_CLIP_BEATS} beats"
        )));
    }
    Ok(())
}

fn check_note_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_NOTES_PER_CLIP {
        return Err(CommandError::InvalidValue(format!(
            "a clip holds at most {MAX_NOTES_PER_CLIP} notes"
        )));
    }
    Ok(())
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

/// デモの ID。シーン、トラック、クリップ、ノートの順に 1 から振る。
fn demo_id<I: Raw>(last: &mut u64) -> I {
    *last += 1;
    I::from_raw(*last)
}

/// デモ用のパターン。トラック名ごとに決め打ち。
fn demo_clip(track: &str, name: &str, last_id: &mut u64) -> Clip {
    let shapes: Vec<(u8, f64, f64)> = match track {
        "Kick" => (0..4).map(|i| (33, f64::from(i), 0.75)).collect(),
        "Bass" => (0..8).map(|i| (41, f64::from(i) * 0.5, 0.4)).collect(),
        "Lead" => [65, 68, 72, 75]
            .iter()
            .cycle()
            .zip(0..16u8)
            .map(|(pitch, i)| (*pitch, f64::from(i) * 0.25, 0.2))
            .collect(),
        "Pad" => [53, 56, 60].iter().map(|p| (*p, 0.0, 4.0)).collect(),
        "Hats" => (0..4).map(|i| (60, f64::from(i) + 0.5, 0.25)).collect(),
        _ => vec![(84, 0.0, 2.0)],
    };
    let mut clip = Clip::empty(demo_id(last_id), name);
    for (pitch, start, length) in shapes {
        clip.notes.push(Note {
            id: demo_id(last_id),
            pitch,
            start,
            length,
            velocity: 100,
        });
    }
    clip
}
