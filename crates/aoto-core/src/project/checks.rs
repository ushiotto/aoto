//! 値と個数の検査。check_* が値の範囲の唯一の定義で、コマンド ([`Project::plan`]) と
//! 読み込んだファイルの検査 ([`Project::validate`]) の両方がこれを呼ぶ。

use crate::command::CommandError;
use crate::devices::check_chain;
use crate::envelope::check_envelopes;
use crate::ids::LineHome;
use crate::project::{
    Clip, ClipContent, Note, Track, MAX_BPM, MAX_CLIP_BEATS, MAX_NOTES_PER_CLIP, MAX_TRACKS,
    MIN_BPM,
};
use crate::racks::check_racks;

pub(crate) fn check_track_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_TRACKS {
        return Err(CommandError::InvalidValue(format!(
            "a project holds at most {MAX_TRACKS} tracks"
        )));
    }
    Ok(())
}

pub(crate) fn check_tempo(bpm: f64) -> Result<(), CommandError> {
    if !bpm.is_finite() || !(MIN_BPM..=MAX_BPM).contains(&bpm) {
        return Err(CommandError::InvalidValue(format!(
            "tempo must be between {MIN_BPM} and {MAX_BPM} BPM"
        )));
    }
    Ok(())
}

pub(crate) fn check_clip_length(beats: f64) -> Result<(), CommandError> {
    if !beats.is_finite() || beats <= 0.0 || beats > MAX_CLIP_BEATS {
        return Err(CommandError::InvalidValue(format!(
            "clip length must be above 0 and at most {MAX_CLIP_BEATS} beats"
        )));
    }
    Ok(())
}

pub(crate) fn check_note_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_NOTES_PER_CLIP {
        return Err(CommandError::InvalidValue(format!(
            "a clip holds at most {MAX_NOTES_PER_CLIP} notes"
        )));
    }
    Ok(())
}

/// トラックのクリップのフォローアクションが、どれも範囲の中の値で、同じトラックのクリップだけを名指ししているか。
/// 通らなければ、何番めのスロットの、何がおかしいか。
pub(crate) fn check_follows(track: &Track) -> Result<(), (usize, String)> {
    for (clip, scene) in track.clips.iter().zip(1..) {
        let follow = clip.as_ref().and_then(|clip| clip.launch.follow);
        let Some(follow) = follow else { continue };
        follow.check().map_err(|error| (scene, error.to_string()))?;
        let here = |id| track.clips.iter().flatten().any(|clip| clip.id == id);
        if let Some(target) = follow.targets().find(|target| !here(*target)) {
            return Err((
                scene,
                format!("its follow action starts clip {target}, which is not on this track"),
            ));
        }
    }
    Ok(())
}

pub(super) fn check_pitch(pitch: u8) -> Result<(), CommandError> {
    if pitch > 127 {
        return Err(CommandError::InvalidValue("pitch must be 0-127".to_owned()));
    }
    Ok(())
}

/// ノートとパッドの強さか。
///
/// # Errors
///
/// 1 から 127 でないとき。
pub fn check_velocity(velocity: u8) -> Result<(), CommandError> {
    if !(1..=127).contains(&velocity) {
        return Err(CommandError::InvalidValue(
            "velocity must be 1-127".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn check_start(start: f64, length_beats: f64) -> Result<(), CommandError> {
    if !start.is_finite() || start < 0.0 || start >= length_beats {
        return Err(CommandError::InvalidValue(
            "note start must be inside the clip".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn check_length(length: f64) -> Result<(), CommandError> {
    if !length.is_finite() || length <= 0.0 || length > MAX_CLIP_BEATS {
        return Err(CommandError::InvalidValue(format!(
            "note length must be above 0 and at most {MAX_CLIP_BEATS} beats"
        )));
    }
    Ok(())
}

/// トラックのチェーンが、決まり ([`crate::devices`]) どおりか。
pub(crate) fn check_devices(track: &Track) -> Result<(), CommandError> {
    check_chain(track.role.has_instrument(), &track.devices).map_err(|(device, problem)| {
        CommandError::BrokenHistory(format!("device {device}: {problem}"))
    })?;
    check_racks(&track.devices, &track.racks)
        .map_err(|error| CommandError::BrokenHistory(error.to_string()))
}

/// ノート 1 つが、長さ `clip_beats` のクリップに置ける値か。
pub(crate) fn check_note(note: &Note, clip_beats: f64) -> Result<(), CommandError> {
    check_pitch(note.pitch)?;
    check_velocity(note.velocity)?;
    check_start(note.start, clip_beats)?;
    check_length(note.length)
}

/// クリップ 1 つ (長さ、ノートの数、ノートの値、音の区間と値) が、コマンドの範囲に収まっているか。
pub(crate) fn check_clip(clip: &Clip) -> Result<(), CommandError> {
    check_clip_length(clip.length_beats)?;
    check_envelopes(LineHome::Clip(()), &clip.envelopes)?;
    match &clip.content {
        ClipContent::Notes(notes) => {
            check_note_count(notes.len())?;
            let mut notes = notes.iter();
            notes.try_for_each(|note| check_note(note, clip.length_beats))
        }
        ClipContent::Audio(audio) => audio.check(),
    }
}
