//! 版 4 のペイロードの型と、その検査。**凍結してある**: 版 4 を最後に読み書きした aoto (`10aa0b8`) の `aoto-core` の
//! モデル (`project.rs`・`history.rs`・`session.rs` の、ファイルの検査に使う部分) を、そのまま写したもの。
//!
//! # なぜ写しを持つか
//!
//! 版 4 → 5 の手順は、トラックの音作りの項目をデバイスに移し、履歴の `track_settings` を項目ごとの変更に作り直す。
//! 作り直したあとでは、版 4 のファイルとして正しかったかどうかが、もう確かめられない: 前とあとが同じ値の項目は変更にならず
//! (範囲の外の値でも消える)、版 5 の形をした中身に版 4 と書いてあっても見分けられない。
//! だから、作り直す **前** に、版 4 の型で読み、版 4 の aoto と同じ検査を通す ([`check`])。
//! 版 4 の aoto が断ったファイルは、いまの aoto も断る (`tests/differential.rs` が、版 4 の aoto の答えと比べる)。
//!
//! # 直さない
//!
//! ここは「版 4 の aoto が何を受け付けたか」の記録で、いまのモデルが変わっても変えない。値の範囲も、ここに書いてある
//! 数が版 4 のもの (いまの範囲は `aoto_core::ParamId::descriptor`)。エラーの文も、版 4 の aoto のもの。
//! 動かすのは検査だけで、コマンドも Undo もない (写したのは、履歴を端から端まで適用して確かめるのに要る部分だけ)。

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::migrations::Refusal;

const MAX_COUNTER: u64 = (1 << 53) - 1;
const MAX_GESTURE_BYTES: usize = 64;
const MIN_GAIN_DB: f32 = -70.0;
const MAX_GAIN_DB: f32 = 24.0;
const MIN_BPM: f64 = 20.0;
const MAX_BPM: f64 = 999.0;
const MAX_DRIVE_DB: f32 = 48.0;
const MAX_CLIP_BEATS: f64 = 1024.0;
const MAX_NOTES_PER_CLIP: usize = 4096;
const MAX_TRACKS: usize = 64;
const MAX_CRUSH_BITS: u8 = 16;
const MIN_CRUSH_RATE_HZ: f32 = 50.0;
const MAX_CRUSH_RATE_HZ: f32 = 48_000.0;
const MIN_CUTOFF_HZ: f32 = 20.0;
const MAX_CUTOFF_HZ: f32 = 20_000.0;

/// 版 4 のペイロードが、版 4 の aoto が開けるものか。型つきで読み、項目の過不足を見て、
/// プロジェクトと履歴を検査する (版 4 の aoto の `format::decode` と `validation::validate` と同じ順)。
///
/// # Errors
///
/// 版 4 の aoto が断るとき。理由は、版 4 の aoto が出したものと同じ文。
pub(crate) fn check(payload: &Value) -> Result<(), Refusal> {
    let session =
        Session::deserialize(payload).map_err(|error| Refusal::Shape(error.to_string()))?;
    let written =
        serde_json::to_value(&session).map_err(|error| Refusal::Shape(error.to_string()))?;
    crate::format::same_fields(payload, &written, &mut String::new())?;
    session
        .validate_counters()
        .and_then(|()| session.project.validate())
        .and_then(|()| session.validate_ids_of(&session.project))
        .map_err(|problem| Refusal::Invalid(format!("current project: {problem}")))?;
    let history = session.history.validate(&session.project, session.next_id);
    history.map_err(|error| Refusal::Invalid(format!("{}: {}", error.place, error.problem)))
}

/// 版 4 のペイロード。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Session {
    project: Project,
    history: History,
    revision: u64,
    next_id: u64,
}

impl Session {
    fn validate_counters(&self) -> Result<(), InvalidProject> {
        let whole = |problem: String| InvalidProject {
            location: Location::Project,
            problem,
        };
        if self.revision > MAX_COUNTER {
            return Err(whole(format!(
                "the revision is {}, but it can be at most {MAX_COUNTER}",
                self.revision
            )));
        }
        let next = self.next_id;
        if !(1..=MAX_COUNTER + 1).contains(&next) {
            return Err(whole(format!(
                "the next id is {next}, but it must be between 1 and {}",
                MAX_COUNTER + 1
            )));
        }
        Ok(())
    }

    fn validate_ids_of(&self, project: &Project) -> Result<(), InvalidProject> {
        let next = self.next_id;
        match project.max_id().filter(|max| *max >= next) {
            Some(max) => Err(InvalidProject {
                location: Location::Project,
                problem: format!(
                    "it uses id {max}, but the next id to hand out is {next}: ids at or above it are not in use yet"
                ),
            }),
            None => Ok(()),
        }
    }
}

/// 版 4 のコマンドが断る理由のうち、履歴の検査が出すもの。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
enum Refused {
    #[error("invalid value: {0}")]
    InvalidValue(String),
    #[error("the history does not fit the project: {0}")]
    BrokenHistory(String),
}

/// 履歴の中の、状態 1 つの番号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct Position(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Instrument {
    #[default]
    Saw,
    Kick,
    Hat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Distortion {
    #[default]
    Fold,
    Clip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Filter {
    #[default]
    Off,
    Lowpass,
    Highpass,
    Bandpass,
}

/// 小数をビットで比べる。`==` は -0.0 と 0.0 を同じとみなすが、JSON にすると `-0.0` と `0.0` で違う。
/// プロジェクトの「同じ」は「保存したバイトが同じ」なので、符号まで見る
/// (履歴の変更が、いまの状態に合うかどうかを確かめるのも、この比較)。
trait SameBits {
    fn same_bits(&self, other: &Self) -> bool;
}

impl SameBits for f32 {
    fn same_bits(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
}

impl SameBits for f64 {
    fn same_bits(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
}

// `==` は、小数をビットまで見る (`SameBits`)。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Note {
    id: u64,
    /// MIDI ノート番号 (0..=127)
    pitch: u8,
    /// クリップ先頭からの位置 (拍)
    start: f64,
    /// 長さ (拍)
    length: f64,
    /// 1..=127
    velocity: u8,
}

impl PartialEq for Note {
    fn eq(&self, other: &Self) -> bool {
        // `..` を書かない: 項目を足すと、ここで比べ方を決めることになる。
        let Self {
            id,
            pitch,
            start,
            length,
            velocity,
        } = self;
        *id == other.id
            && *pitch == other.pitch
            && start.same_bits(&other.start)
            && length.same_bits(&other.length)
            && *velocity == other.velocity
    }
}

// `==` は、小数をビットまで見る (`SameBits`)。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Clip {
    id: u64,
    name: String,
    /// ループの長さ (拍)
    length_beats: f64,
    notes: Vec<Note>,
}

impl PartialEq for Clip {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            id,
            name,
            length_beats,
            notes,
        } = self;
        *id == other.id
            && *name == other.name
            && length_beats.same_bits(&other.length_beats)
            && *notes == other.notes
    }
}

// `==` は、小数をビットまで見る (`SameBits`)。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Track {
    id: u64,
    name: String,
    gain_db: f32,
    /// 歪みの入力ゲイン (dB)。0 で歪みなし。
    drive_db: f32,
    instrument: Instrument,
    distortion: Distortion,
    /// ビットクラッシャーのビット数 (1..=16)。0 でオフ。
    crush_bits: u8,
    /// ビットクラッシャーのサンプルレート (Hz)。0 でオフ。
    crush_rate_hz: f32,
    filter: Filter,
    /// フィルターのカットオフ (Hz)。
    cutoff_hz: f32,
    /// フィルターのレゾナンス (0..=1)。
    resonance: f32,
    /// シーンと同じ長さ。空スロットは `None`。
    clips: Vec<Option<Clip>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Scene {
    id: u64,
    name: String,
}

// `==` は、小数をビットまで見る (`SameBits`)。2 つのプロジェクトが等しければ、JSON も 1 バイトも違わない。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Project {
    tempo: f64,
    tracks: Vec<Track>,
    scenes: Vec<Scene>,
}

impl PartialEq for Track {
    fn eq(&self, other: &Self) -> bool {
        // 設定値の比べ方は TrackSettings が持つ (項目を足すと、そこで決めることになる)。
        self.id == other.id
            && TrackSettings::of(self) == TrackSettings::of(other)
            && self.clips == other.clips
    }
}

impl PartialEq for Project {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            tempo,
            tracks,
            scenes,
        } = self;
        tempo.same_bits(&other.tempo) && *tracks == other.tracks && *scenes == other.scenes
    }
}

impl Project {
    /// このプロジェクトで使われている最大の ID。
    fn max_id(&self) -> Option<u64> {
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
            visit(scene.id, Location::Project)?;
        }
        for (track_index, track) in self.tracks.iter().enumerate() {
            let track_number = track_index + 1;
            visit(track.id, Location::Track(track_number))?;
            for (scene_index, clip) in track.clips.iter().enumerate() {
                let Some(clip) = clip else { continue };
                let slot = Location::Slot {
                    track: track_number,
                    scene: scene_index + 1,
                };
                visit(clip.id, slot)?;
                for (note_index, note) in clip.notes.iter().enumerate() {
                    let here = Location::Note {
                        track: track_number,
                        scene: scene_index + 1,
                        note: note_index + 1,
                    };
                    visit(note.id, here)?;
                }
            }
        }
        Ok(())
    }

    /// コマンドだけで作れる状態かどうかを検査する。ファイルのように、コマンドを通らずに
    /// 入ってきたプロジェクトは、使う前に必ずこれを通す。
    /// 値の範囲はコマンドと同じ `check_*` で判定する。
    ///
    /// # Errors
    ///
    /// コマンドが断る値、シーン数と合わないスロット、
    /// 上限を超えるトラック数・ノート数、2 度使われている ID があるとき。最初に見つけた 1 つを、場所つきで返す。
    fn validate(&self) -> Result<(), InvalidProject> {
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
        for (index, clip) in track.clips.iter().enumerate() {
            if let Some(clip) = clip {
                validate_clip(number, index + 1, clip)?;
            }
        }
        Ok(())
    }
}

/// プロジェクトの中の場所。番号は 1 始まり。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Location {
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
struct InvalidProject {
    location: Location,
    problem: String,
}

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
    result: Result<(), Refused>,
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

fn check_track_count(count: usize) -> Result<(), Refused> {
    if count > MAX_TRACKS {
        return Err(Refused::InvalidValue(format!(
            "a project holds at most {MAX_TRACKS} tracks"
        )));
    }
    Ok(())
}

fn check_tempo(bpm: f64) -> Result<(), Refused> {
    if !bpm.is_finite() || !(MIN_BPM..=MAX_BPM).contains(&bpm) {
        return Err(Refused::InvalidValue(format!(
            "tempo must be between {MIN_BPM} and {MAX_BPM} BPM"
        )));
    }
    Ok(())
}

fn check_gain(db: f32) -> Result<(), Refused> {
    if !db.is_finite() || !(MIN_GAIN_DB..=MAX_GAIN_DB).contains(&db) {
        return Err(Refused::InvalidValue(format!(
            "gain must be between {MIN_GAIN_DB} and {MAX_GAIN_DB} dB"
        )));
    }
    Ok(())
}

fn check_drive(db: f32) -> Result<(), Refused> {
    if !db.is_finite() || !(0.0..=MAX_DRIVE_DB).contains(&db) {
        return Err(Refused::InvalidValue(format!(
            "drive must be between 0 and {MAX_DRIVE_DB} dB"
        )));
    }
    Ok(())
}

fn check_crush_bits(bits: u8) -> Result<(), Refused> {
    if bits > MAX_CRUSH_BITS {
        return Err(Refused::InvalidValue(format!(
            "crush bits must be 0 (off) or 1 to {MAX_CRUSH_BITS}"
        )));
    }
    Ok(())
}

fn check_crush_rate(hz: f32) -> Result<(), Refused> {
    if hz != 0.0 && !(MIN_CRUSH_RATE_HZ..=MAX_CRUSH_RATE_HZ).contains(&hz) {
        return Err(Refused::InvalidValue(format!(
            "crush rate must be 0 (off) or {MIN_CRUSH_RATE_HZ} to {MAX_CRUSH_RATE_HZ} Hz"
        )));
    }
    Ok(())
}

fn check_cutoff(hz: f32) -> Result<(), Refused> {
    if !(MIN_CUTOFF_HZ..=MAX_CUTOFF_HZ).contains(&hz) {
        return Err(Refused::InvalidValue(format!(
            "cutoff must be between {MIN_CUTOFF_HZ} and {MAX_CUTOFF_HZ} Hz"
        )));
    }
    Ok(())
}

fn check_resonance(amount: f32) -> Result<(), Refused> {
    if !(0.0..=1.0).contains(&amount) {
        return Err(Refused::InvalidValue(
            "resonance must be between 0 and 1".to_owned(),
        ));
    }
    Ok(())
}

fn check_clip_length(beats: f64) -> Result<(), Refused> {
    if !beats.is_finite() || beats <= 0.0 || beats > MAX_CLIP_BEATS {
        return Err(Refused::InvalidValue(format!(
            "clip length must be above 0 and at most {MAX_CLIP_BEATS} beats"
        )));
    }
    Ok(())
}

fn check_note_count(count: usize) -> Result<(), Refused> {
    if count > MAX_NOTES_PER_CLIP {
        return Err(Refused::InvalidValue(format!(
            "a clip holds at most {MAX_NOTES_PER_CLIP} notes"
        )));
    }
    Ok(())
}

fn check_pitch(pitch: u8) -> Result<(), Refused> {
    if pitch > 127 {
        return Err(Refused::InvalidValue("pitch must be 0-127".to_owned()));
    }
    Ok(())
}

fn check_velocity(velocity: u8) -> Result<(), Refused> {
    if !(1..=127).contains(&velocity) {
        return Err(Refused::InvalidValue("velocity must be 1-127".to_owned()));
    }
    Ok(())
}

fn check_start(start: f64, length_beats: f64) -> Result<(), Refused> {
    if !start.is_finite() || start < 0.0 || start >= length_beats {
        return Err(Refused::InvalidValue(
            "note start must be inside the clip".to_owned(),
        ));
    }
    Ok(())
}

fn check_length(length: f64) -> Result<(), Refused> {
    if !length.is_finite() || length <= 0.0 || length > MAX_CLIP_BEATS {
        return Err(Refused::InvalidValue(format!(
            "note length must be above 0 and at most {MAX_CLIP_BEATS} beats"
        )));
    }
    Ok(())
}

/// トラックの設定値 (音作りの項目) が、コマンドの範囲に収まっているか。
fn check_settings(track: &Track) -> Result<(), Refused> {
    check_gain(track.gain_db)?;
    check_drive(track.drive_db)?;
    check_crush_bits(track.crush_bits)?;
    check_crush_rate(track.crush_rate_hz)?;
    check_cutoff(track.cutoff_hz)?;
    check_resonance(track.resonance)
}

/// ノート 1 つが、長さ `clip_beats` のクリップに置ける値か。
fn check_note(note: &Note, clip_beats: f64) -> Result<(), Refused> {
    check_pitch(note.pitch)?;
    check_velocity(note.velocity)?;
    check_start(note.start, clip_beats)?;
    check_length(note.length)
}

/// クリップ 1 つ (長さ、ノートの数、ノートの値) が、コマンドの範囲に収まっているか。
fn check_clip(clip: &Clip) -> Result<(), Refused> {
    check_clip_length(clip.length_beats)?;
    check_note_count(clip.notes.len())?;
    clip.notes
        .iter()
        .try_for_each(|note| check_note(note, clip.length_beats))
}

/// 変更を適用する向き。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    /// 最初の適用と、やり直し (Redo)。
    Forward,
    /// 取り消し (Undo)。
    Back,
}

impl Direction {
    /// (適用する前の値, 適用したあとの値)。
    fn pick<'a, T: ?Sized>(self, before: &'a T, after: &'a T) -> (&'a T, &'a T) {
        match self {
            Self::Forward => (before, after),
            Self::Back => (after, before),
        }
    }
}

/// トラックの設定値 (名前と音作り)。ID とクリップ以外のすべて。比べるときは、小数をビットまで見る。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct TrackSettings {
    name: String,
    gain_db: f32,
    drive_db: f32,
    instrument: Instrument,
    distortion: Distortion,
    crush_bits: u8,
    crush_rate_hz: f32,
    filter: Filter,
    cutoff_hz: f32,
    resonance: f32,
}

impl PartialEq for TrackSettings {
    fn eq(&self, other: &Self) -> bool {
        self.differing(other) == 0
    }
}

impl TrackSettings {
    /// `other` と違う項目の集まり (1 ビットが 1 項目)。小数はビットで比べる。
    fn differing(&self, other: &Self) -> u16 {
        let bit = |differs: bool, bit: u16| if differs { 1 << bit } else { 0 };
        // `..` を書かない: 設定値を足すと、ここで比べ方と、そのパラメータの番号を決めることになる。
        let Self {
            name,
            gain_db,
            drive_db,
            instrument,
            distortion,
            crush_bits,
            crush_rate_hz,
            filter,
            cutoff_hz,
            resonance,
        } = self;
        bit(*name != other.name, 0)
            | bit(!gain_db.same_bits(&other.gain_db), 1)
            | bit(!drive_db.same_bits(&other.drive_db), 2)
            | bit(*instrument != other.instrument, 3)
            | bit(*distortion != other.distortion, 4)
            | bit(*crush_bits != other.crush_bits, 5)
            | bit(!crush_rate_hz.same_bits(&other.crush_rate_hz), 6)
            | bit(*filter != other.filter, 7)
            | bit(!cutoff_hz.same_bits(&other.cutoff_hz), 8)
            | bit(!resonance.same_bits(&other.resonance), 9)
    }

    /// `track` のいまの設定値。
    fn of(track: &Track) -> Self {
        // `..` を書かない: Track に項目を足すと、ここがコンパイルできなくなる
        // (設定値なら TrackSettings に足す。そうしないと、その項目の編集が Undo で戻らない)。
        let Track {
            id: _,
            name,
            gain_db,
            drive_db,
            instrument,
            distortion,
            crush_bits,
            crush_rate_hz,
            filter,
            cutoff_hz,
            resonance,
            clips: _,
        } = track;
        Self {
            name: name.clone(),
            gain_db: *gain_db,
            drive_db: *drive_db,
            instrument: *instrument,
            distortion: *distortion,
            crush_bits: *crush_bits,
            crush_rate_hz: *crush_rate_hz,
            filter: *filter,
            cutoff_hz: *cutoff_hz,
            resonance: *resonance,
        }
    }

    fn write(&self, track: &mut Track) {
        let Self {
            name,
            gain_db,
            drive_db,
            instrument,
            distortion,
            crush_bits,
            crush_rate_hz,
            filter,
            cutoff_hz,
            resonance,
        } = self;
        track.name.clone_from(name);
        track.gain_db = *gain_db;
        track.drive_db = *drive_db;
        track.instrument = *instrument;
        track.distortion = *distortion;
        track.crush_bits = *crush_bits;
        track.crush_rate_hz = *crush_rate_hz;
        track.filter = *filter;
        track.cutoff_hz = *cutoff_hz;
        track.resonance = *resonance;
    }
}

/// プロジェクトへの変更 1 つ。逆向きにも適用できるだけの中身を持つ。
///
/// `track` / `scene` / `note` は 1 始まりの番号で、その変更を適用する時点の並びでの位置。
/// 足す変更では「足したあとの位置」、消す変更では「消す前の位置」。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Change {
    Tempo {
        before: f64,
        after: f64,
    },
    TrackAdded {
        track: usize,
        value: Box<Track>,
    },
    TrackRemoved {
        track: usize,
        value: Box<Track>,
    },
    TrackSettings {
        track: usize,
        before: Box<TrackSettings>,
        after: Box<TrackSettings>,
    },
    /// シーンを足す。どのトラックにも、その位置に空のスロットが入る。
    SceneAdded {
        scene: usize,
        value: Scene,
    },
    /// シーンを消す。その位置のスロットは、どのトラックでも空でなければならない。
    SceneRemoved {
        scene: usize,
        value: Scene,
    },
    /// スロットの中身を、丸ごと入れ替える (クリップを置く・消す・置き換える・ノートをすべて消す)。
    Slot {
        track: usize,
        scene: usize,
        before: Option<Box<Clip>>,
        after: Option<Box<Clip>>,
    },
    /// クリップの長さ。短くするときは、はみ出すノートを先に `NoteRemoved` で消しておく。
    ClipLength {
        track: usize,
        scene: usize,
        before: f64,
        after: f64,
    },
    NoteAdded {
        track: usize,
        scene: usize,
        note: usize,
        value: Note,
    },
    NoteRemoved {
        track: usize,
        scene: usize,
        note: usize,
        value: Note,
    },
    /// ノートの値 (高さ・位置・長さ・強さ) の書き換え。ID は変わらない。
    Note {
        track: usize,
        scene: usize,
        note: usize,
        before: Note,
        after: Note,
    },
}

fn broken(what: impl Into<String>) -> Refused {
    Refused::BrokenHistory(what.into())
}

/// 1 始まりの番号を、`len` 個の並びの位置 (0 始まり) にする。
fn position(number: usize, len: usize, what: &str) -> Result<usize, Refused> {
    number
        .checked_sub(1)
        .filter(|index| *index < len)
        .ok_or_else(|| broken(format!("there is no {what} {number}")))
}

/// 1 始まりの番号を、`len` 個の並びに 1 つ足すときの位置 (0 始まり) にする。末尾の次まで。
fn insertion(number: usize, len: usize, what: &str) -> Result<usize, Refused> {
    number
        .checked_sub(1)
        .filter(|index| *index <= len)
        .ok_or_else(|| {
            broken(format!(
                "{what} {number} cannot be added: there are only {len}"
            ))
        })
}

fn track_at(project: &mut Project, track: usize) -> Result<&mut Track, Refused> {
    let index = position(track, project.tracks.len(), "track")?;
    project
        .tracks
        .get_mut(index)
        .ok_or_else(|| broken(format!("there is no track {track}")))
}

fn slot_at(
    project: &mut Project,
    track: usize,
    scene: usize,
) -> Result<&mut Option<Clip>, Refused> {
    let scene_index = position(scene, project.scenes.len(), "scene")?;
    track_at(project, track)?
        .clips
        .get_mut(scene_index)
        .ok_or_else(|| broken(format!("track {track} has no slot {scene}")))
}

fn clip_at(project: &mut Project, track: usize, scene: usize) -> Result<&mut Clip, Refused> {
    slot_at(project, track, scene)?
        .as_mut()
        .ok_or_else(|| broken(format!("slot track {track} / scene {scene} is empty")))
}

fn insert_track(project: &mut Project, track: usize, value: &Track) -> Result<(), Refused> {
    let index = insertion(track, project.tracks.len(), "track")?;
    check_track_count(project.tracks.len() + 1)?;
    if value.clips.len() != project.scenes.len() {
        return Err(broken(format!(
            "track {track} comes back with {} slots for {} scenes",
            value.clips.len(),
            project.scenes.len()
        )));
    }
    check_settings(value)?;
    for clip in value.clips.iter().flatten() {
        check_clip(clip)?;
    }
    project.tracks.insert(index, value.clone());
    Ok(())
}

fn remove_track(project: &mut Project, track: usize, value: &Track) -> Result<(), Refused> {
    let index = position(track, project.tracks.len(), "track")?;
    if project.tracks.get(index) != Some(value) {
        return Err(broken(format!(
            "track {track} is not the one that was recorded"
        )));
    }
    project.tracks.remove(index);
    Ok(())
}

fn insert_scene(project: &mut Project, scene: usize, value: &Scene) -> Result<(), Refused> {
    let index = insertion(scene, project.scenes.len(), "scene")?;
    project.scenes.insert(index, value.clone());
    for track in &mut project.tracks {
        track.clips.insert(index, None);
    }
    Ok(())
}

fn remove_scene(project: &mut Project, scene: usize, value: &Scene) -> Result<(), Refused> {
    let index = position(scene, project.scenes.len(), "scene")?;
    if project.scenes.get(index) != Some(value) {
        return Err(broken(format!(
            "scene {scene} is not the one that was recorded"
        )));
    }
    let empty = |track: &Track| track.clips.get(index).is_some_and(Option::is_none);
    if !project.tracks.iter().all(empty) {
        return Err(broken(format!("scene {scene} still holds a clip")));
    }
    project.scenes.remove(index);
    for track in &mut project.tracks {
        track.clips.remove(index);
    }
    Ok(())
}

fn insert_note(
    project: &mut Project,
    (track, scene, note): (usize, usize, usize),
    value: &Note,
) -> Result<(), Refused> {
    let clip = clip_at(project, track, scene)?;
    let index = insertion(note, clip.notes.len(), "note")?;
    check_note_count(clip.notes.len() + 1)?;
    check_note(value, clip.length_beats)?;
    clip.notes.insert(index, value.clone());
    Ok(())
}

fn remove_note(
    project: &mut Project,
    (track, scene, note): (usize, usize, usize),
    value: &Note,
) -> Result<(), Refused> {
    let clip = clip_at(project, track, scene)?;
    let index = position(note, clip.notes.len(), "note")?;
    if clip.notes.get(index) != Some(value) {
        return Err(broken(format!(
            "note {note} of track {track} / scene {scene} is not the one that was recorded"
        )));
    }
    clip.notes.remove(index);
    Ok(())
}

impl Change {
    /// 変更を `project` に適用する。`Back` なら、逆向きに (取り消す)。
    ///
    /// # Errors
    ///
    /// いまの状態が、この変更の前提と合わないとき ([`Refused::BrokenHistory`])、
    /// 適用したあとの値がコマンドの範囲の外になるとき。その場合、`project` は変わらない。
    #[expect(clippy::too_many_lines, reason = "版 4 の履歴の読み方で、もう変えない")]
    fn apply(&self, project: &mut Project, direction: Direction) -> Result<(), Refused> {
        use Direction::{Back, Forward};
        match (self, direction) {
            (Self::Tempo { before, after }, _) => {
                let (from, to) = direction.pick(before, after);
                if !project.tempo.same_bits(from) {
                    return Err(broken(format!("the tempo is not {from}")));
                }
                check_tempo(*to)?;
                project.tempo = *to;
                Ok(())
            }
            (Self::TrackAdded { track, value }, Forward)
            | (Self::TrackRemoved { track, value }, Back) => insert_track(project, *track, value),
            (Self::TrackAdded { track, value }, Back)
            | (Self::TrackRemoved { track, value }, Forward) => {
                remove_track(project, *track, value)
            }
            (
                Self::TrackSettings {
                    track,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let target = track_at(project, *track)?;
                if TrackSettings::of(target) != **from {
                    return Err(broken(format!(
                        "the settings of track {track} are not the ones that were recorded"
                    )));
                }
                let mut changed = target.clone_settings_only();
                to.write(&mut changed);
                check_settings(&changed)?;
                to.write(target);
                Ok(())
            }
            (Self::SceneAdded { scene, value }, Forward)
            | (Self::SceneRemoved { scene, value }, Back) => insert_scene(project, *scene, value),
            (Self::SceneAdded { scene, value }, Back)
            | (Self::SceneRemoved { scene, value }, Forward) => {
                remove_scene(project, *scene, value)
            }
            (
                Self::Slot {
                    track,
                    scene,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let slot = slot_at(project, *track, *scene)?;
                if slot.as_ref() != from.as_deref() {
                    return Err(broken(format!(
                        "slot track {track} / scene {scene} does not hold what was recorded"
                    )));
                }
                if let Some(clip) = to {
                    check_clip(clip)?;
                }
                *slot = to.as_deref().cloned();
                Ok(())
            }
            (
                Self::ClipLength {
                    track,
                    scene,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, *track, *scene)?;
                if !clip.length_beats.same_bits(from) {
                    return Err(broken(format!(
                        "the clip at track {track} / scene {scene} is not {from} beats long"
                    )));
                }
                check_clip_length(*to)?;
                if clip.notes.iter().any(|note| note.start >= *to) {
                    return Err(broken(format!(
                        "the clip at track {track} / scene {scene} has notes beyond {to} beats"
                    )));
                }
                clip.length_beats = *to;
                Ok(())
            }
            (
                Self::NoteAdded {
                    track,
                    scene,
                    note,
                    value,
                },
                Forward,
            )
            | (
                Self::NoteRemoved {
                    track,
                    scene,
                    note,
                    value,
                },
                Back,
            ) => insert_note(project, (*track, *scene, *note), value),
            (
                Self::NoteAdded {
                    track,
                    scene,
                    note,
                    value,
                },
                Back,
            )
            | (
                Self::NoteRemoved {
                    track,
                    scene,
                    note,
                    value,
                },
                Forward,
            ) => remove_note(project, (*track, *scene, *note), value),
            (
                Self::Note {
                    track,
                    scene,
                    note,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let clip = clip_at(project, *track, *scene)?;
                let length_beats = clip.length_beats;
                let index = position(*note, clip.notes.len(), "note")?;
                let target = clip
                    .notes
                    .get_mut(index)
                    .filter(|target| *target == from && from.id == to.id)
                    .ok_or_else(|| {
                        broken(format!(
                            "note {note} of track {track} / scene {scene} is not the one that was recorded"
                        ))
                    })?;
                check_note(to, length_beats)?;
                target.clone_from(to);
                Ok(())
            }
        }
    }
}

impl Track {
    /// 設定値だけを写したトラック (クリップは持たない)。値の検査に使う。
    fn clone_settings_only(&self) -> Self {
        let mut copy = self.clone();
        copy.clips = Vec::new();
        copy
    }
}

/// `changes` を順に適用する (`Back` なら、逆順に逆向きで)。途中で失敗したら、適用したぶんを戻す。
///
/// # Errors
///
/// [`Change::apply`] が失敗したとき。その場合、`project` は変わらない。
fn apply_all(
    changes: &[Change],
    project: &mut Project,
    direction: Direction,
) -> Result<(), Refused> {
    let opposite = match direction {
        Direction::Forward => Direction::Back,
        Direction::Back => Direction::Forward,
    };
    let order: Vec<&Change> = match direction {
        Direction::Forward => changes.iter().collect(),
        Direction::Back => changes.iter().rev().collect(),
    };
    for (done, change) in order.iter().enumerate() {
        if let Err(error) = change.apply(project, direction) {
            for applied in order.iter().take(done).rev() {
                applied.apply(project, opposite)?;
            }
            return Err(error);
        }
    }
    Ok(())
}

/// 履歴の 1 段。Undo 1 回で取り消される変更のまとまり (コマンド 1 つ、バッチ 1 つ、ジェスチャー 1 つ)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    /// この変更を適用したあとの状態の位置。
    position: Position,
    changes: Vec<Change>,
}

/// 版 4 の履歴。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct History {
    /// いちばん古い変更 (`undo` の先頭) を取り消したあとの状態の位置。
    base: Position,
    /// 取り消せる変更 (古い順)。
    undo: VecDeque<Entry>,
    /// やり直せる変更 (最後に取り消したものが末尾)。
    redo: Vec<Entry>,
    /// 次に付ける位置の番号。
    next_position: u64,
    /// 続いているジェスチャーの合言葉。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gesture: Option<String>,
}

/// 読み込んだ履歴の、どこがおかしいか。番号は 1 始まりで、ファイルに並んでいる順。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryPlace {
    /// 履歴全体 (位置の番号)。
    Whole,
    /// Undo をすべて行ったあとの、いちばん古い状態。
    Oldest,
    Undo(usize),
    Redo(usize),
}

impl std::fmt::Display for HistoryPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Whole => write!(f, "history"),
            Self::Oldest => write!(f, "the state before the whole undo history"),
            Self::Undo(n) => write!(f, "undo history entry {n}"),
            Self::Redo(n) => write!(f, "redo history entry {n}"),
        }
    }
}

/// 読み込んだ履歴が、コマンドでは作れないものだった理由。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{place}: {problem}")]
struct InvalidHistory {
    place: HistoryPlace,
    problem: String,
}

impl History {
    /// ファイルから読んだ履歴を、端から端まで適用して確かめる。`project` はいまのプロジェクト (検査済みのもの)、
    /// `next_id` は次に配る ID。
    ///
    /// 確かめること: どの変更も、その時点の状態に合っていて、適用したあとの値がコマンドの範囲に収まること。
    /// 履歴を古い順にたどったとき、ID の指すものが途中で替わらないこと (消えた ID が、あとの段でまた現れない。
    /// 種類や入っている先が変わらない。同じ状態に同じ ID が 2 つない。まだ配っていない ID がない)。
    /// 位置の番号が、どれも別々で、次に付ける番号より小さいこと。続いているジェスチャーに、その編集があること。
    /// いまの状態から端まで戻って、進んで、また戻ったとき、いまの状態とビットまで同じものに帰ってくること。
    ///
    /// # Errors
    ///
    /// 上のどれかが崩れているとき。最初に見つけた 1 つを、場所つきで返す。
    fn validate(&self, project: &Project, next_id: u64) -> Result<(), InvalidHistory> {
        self.validate_positions()?;
        if let Some(key) = &self.gesture {
            // 続いているジェスチャーは、直前の段を作ったもの。合言葉の長さは、コマンドが受け付ける範囲。
            let problem = if self.undo.is_empty() {
                Some("a gesture is open, but there is no edit it could belong to".to_owned())
            } else if key.is_empty() || key.len() > MAX_GESTURE_BYTES {
                Some(format!(
                    "a gesture key must be 1 to {MAX_GESTURE_BYTES} bytes long"
                ))
            } else {
                None
            };
            if let Some(problem) = problem {
                return Err(InvalidHistory {
                    place: HistoryPlace::Whole,
                    problem,
                });
            }
        }
        let invalid = |place| move |problem: String| InvalidHistory { place, problem };
        let undo_place = |index: usize| HistoryPlace::Undo(index + 1);
        let redo_place = |index: usize| HistoryPlace::Redo(index + 1);

        // いちばん古い状態まで戻る。
        let mut state = project.clone();
        for (index, entry) in self.undo.iter().enumerate().rev() {
            apply_all(&entry.changes, &mut state, Direction::Back)
                .map_err(|error| invalid(undo_place(index))(error.to_string()))?;
        }
        state
            .validate()
            .map_err(|error| invalid(HistoryPlace::Oldest)(error.to_string()))?;
        let mut ids = Ids::of(&state, next_id).map_err(invalid(HistoryPlace::Oldest))?;

        // そこから、いちばん新しい状態まで進む。途中でいまの状態を通るとき、ファイルにあるものと
        // ビットまで同じでなければならない (Undo → Redo で、保存したものと違う状態になる履歴を断る)。
        let stored = |state: &Project, place| {
            if state == project {
                return Ok(());
            }
            Err(invalid(place)(
                "undoing and redoing from here does not lead back to the current project"
                    .to_owned(),
            ))
        };
        let undo = self
            .undo
            .iter()
            .enumerate()
            .map(|(i, e)| (undo_place(i), e));
        let redo = self.redo.iter().enumerate().rev();
        for (place, entry) in undo.chain(redo.map(|(i, e)| (redo_place(i), e))) {
            if matches!(place, HistoryPlace::Redo(n) if n == self.redo.len()) {
                stored(&state, HistoryPlace::Whole)?;
            }
            ids.begin_entry();
            for change in &entry.changes {
                change
                    .apply(&mut state, Direction::Forward)
                    .map_err(|error| invalid(place)(error.to_string()))?;
                ids.follow(change, &state).map_err(invalid(place))?;
            }
        }
        // いちばん新しい状態から、いまの状態まで戻る。
        for (index, entry) in self.redo.iter().enumerate() {
            apply_all(&entry.changes, &mut state, Direction::Back)
                .map_err(|error| invalid(redo_place(index))(error.to_string()))?;
        }
        stored(&state, HistoryPlace::Whole)
    }

    fn validate_positions(&self) -> Result<(), InvalidHistory> {
        let whole = |problem: String| InvalidHistory {
            place: HistoryPlace::Whole,
            problem,
        };
        if !(1..=MAX_COUNTER + 1).contains(&self.next_position) {
            return Err(whole(format!(
                "the next position is {}, but it must be between 1 and {}",
                self.next_position,
                MAX_COUNTER + 1
            )));
        }
        let entries = self.undo.iter().chain(&self.redo);
        let mut seen = std::collections::BTreeSet::new();
        for position in std::iter::once(self.base).chain(entries.map(|entry| entry.position)) {
            if position.0 >= self.next_position {
                return Err(whole(format!(
                    "it uses position {}, but the next position to hand out is {}",
                    position.0, self.next_position
                )));
            }
            if !seen.insert(position.0) {
                return Err(whole(format!(
                    "position {} names two different states",
                    position.0
                )));
            }
        }
        Ok(())
    }
}

/// ID を持つものの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Scene,
    Track,
    Clip,
    Note,
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Scene => "scene",
            Self::Track => "track",
            Self::Clip => "clip",
            Self::Note => "note",
        })
    }
}

/// ID 1 つが指すもの: 種類と、それが入っているもの (クリップならトラック、ノートならクリップ) の ID。
type Named = (Kind, Option<u64>);

/// 履歴を古い順にたどりながら、ID の指すものを追う ([`History::validate`])。
struct Ids {
    next_id: u64,
    /// これまでに現れた ID すべて。
    known: BTreeMap<u64, Named>,
    /// いまの状態にある ID。
    alive: BTreeMap<u64, Named>,
    /// いまの段の中で消えた ID。同じ段の中でなら、同じものとして戻ってよい (スロットの入れ替えなど)。
    removed_here: BTreeMap<u64, Named>,
}

fn clip_ids(clip: &Clip, track: u64, out: &mut Vec<(u64, Named)>) {
    out.push((clip.id, (Kind::Clip, Some(track))));
    let notes = clip.notes.iter();
    out.extend(notes.map(|note| (note.id, (Kind::Note, Some(clip.id)))));
}

fn track_ids(track: &Track, out: &mut Vec<(u64, Named)>) {
    out.push((track.id, (Kind::Track, None)));
    for clip in track.clips.iter().flatten() {
        clip_ids(clip, track.id, out);
    }
}

impl Ids {
    fn of(project: &Project, next_id: u64) -> Result<Self, String> {
        let mut all = Vec::new();
        all.extend(
            project
                .scenes
                .iter()
                .map(|scene| (scene.id, (Kind::Scene, None))),
        );
        for track in &project.tracks {
            track_ids(track, &mut all);
        }
        let mut ids = Self {
            next_id,
            known: BTreeMap::new(),
            alive: BTreeMap::new(),
            removed_here: BTreeMap::new(),
        };
        ids.add(&all)?;
        Ok(ids)
    }

    fn begin_entry(&mut self) {
        self.removed_here.clear();
    }

    fn add(&mut self, added: &[(u64, Named)]) -> Result<(), String> {
        for &(id, named) in added {
            if id >= self.next_id {
                return Err(format!(
                    "it uses id {id}, but the next id to hand out is {}: ids at or above it are not in use yet",
                    self.next_id
                ));
            }
            if self.alive.contains_key(&id) {
                return Err(format!(
                    "id {id} is used more than once, but every track, scene, clip and note needs its own id"
                ));
            }
            if let Some(&(was_kind, was_parent)) = self.known.get(&id) {
                let (kind, parent) = named;
                if !self.removed_here.contains_key(&id) {
                    return Err(format!(
                        "id {id} was removed earlier in the history, but it is back here: an id is never used again"
                    ));
                }
                if was_kind != kind {
                    return Err(format!(
                        "id {id} was a {was_kind} earlier in the history, but here it is a {kind}"
                    ));
                }
                if was_parent != parent {
                    let name = |parent: Option<u64>| {
                        parent.map_or_else(|| "nothing".to_owned(), |p| format!("id {p}"))
                    };
                    return Err(format!(
                        "id {id} belonged to {} earlier in the history, but here it belongs to {}",
                        name(was_parent),
                        name(parent)
                    ));
                }
            }
            self.known.insert(id, named);
            self.alive.insert(id, named);
        }
        Ok(())
    }

    fn remove(&mut self, removed: &[(u64, Named)]) {
        for (id, _) in removed {
            if let Some(named) = self.alive.remove(id) {
                self.removed_here.insert(*id, named);
            }
        }
    }

    /// 前向きに適用し終えた `change` で、消えた ID と現れた ID を追う。`project` は適用したあとの状態。
    fn follow(&mut self, change: &Change, project: &Project) -> Result<(), String> {
        let track_id = |track: usize| {
            let found = track.checked_sub(1).and_then(|i| project.tracks.get(i));
            found.map(|track| track.id)
        };
        let clip_id = |track: usize, scene: usize| {
            let track = track.checked_sub(1).and_then(|i| project.tracks.get(i))?;
            let slot = scene.checked_sub(1).and_then(|i| track.clips.get(i))?;
            slot.as_ref().map(|clip| clip.id)
        };
        let (mut removed, mut added) = (Vec::new(), Vec::new());
        match change {
            Change::Tempo { .. }
            | Change::TrackSettings { .. }
            | Change::ClipLength { .. }
            | Change::Note { .. } => {}
            Change::TrackAdded { value, .. } => track_ids(value, &mut added),
            Change::TrackRemoved { value, .. } => track_ids(value, &mut removed),
            Change::SceneAdded { value, .. } => added.push((value.id, (Kind::Scene, None))),
            Change::SceneRemoved { value, .. } => {
                removed.push((value.id, (Kind::Scene, None)));
            }
            Change::Slot {
                track,
                before,
                after,
                ..
            } => {
                if let Some(track) = track_id(*track) {
                    if let Some(clip) = before {
                        clip_ids(clip, track, &mut removed);
                    }
                    if let Some(clip) = after {
                        clip_ids(clip, track, &mut added);
                    }
                }
            }
            Change::NoteAdded {
                track,
                scene,
                value,
                ..
            } => added.push((value.id, (Kind::Note, clip_id(*track, *scene)))),
            Change::NoteRemoved {
                track,
                scene,
                value,
                ..
            } => removed.push((value.id, (Kind::Note, clip_id(*track, *scene)))),
        }
        self.remove(&removed);
        self.add(&added)
    }
}
