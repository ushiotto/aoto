//! 当てたあとの姿が、プロジェクトの決まりに合うか。合わなければ、もとに戻して断る。

use crate::assets::AssetSlot;
use crate::change::find::broken;
use crate::command::CommandError;
use crate::envelope::{check_song_lines, check_targets};
use crate::ids::AssetId;
use crate::lfo::check_lfos;
use crate::mixer::Master;
use crate::project::{check_follows, Clip, Project, Track};

/// `clip` が鳴らすアセットが、表にあるか。
pub(crate) fn check_clip_asset(project: &Project, clip: &Clip) -> Result<(), CommandError> {
    let audio = clip.audio();
    audio.map_or(Ok(()), |audio| check_asset_exists(project, audio.asset))
}

/// サンプラーかクリップが指すアセットが、表にあるか。
pub(super) fn check_asset_exists(project: &Project, asset: AssetId) -> Result<(), CommandError> {
    let known = project.assets.iter().any(|known| known.id == asset);
    known
        .then_some(())
        .ok_or_else(|| broken(format!("there is no asset {asset}")))
}

/// デバイスの `slot` が指すアセットが、表にあって、そこに置けるか。
pub(super) fn check_slot_asset(
    project: &Project,
    slot: AssetSlot,
    asset: AssetId,
) -> Result<(), CommandError> {
    check_asset_exists(project, asset)?;
    let found = project.assets.iter().find(|known| known.id == asset);
    found.map_or(Ok(()), |known| slot.takes(&known.source))?;
    Ok(())
}

/// 変更を当てたあとの (か、これから入れる) `track` のエンベロープと LFO の先が、どれもそのトラックにあるか。
pub(super) fn check_track_targets(track: &Track) -> Result<(), CommandError> {
    check_targets(track).map_err(|(spot, problem)| broken(format!("{spot}: {problem}")))?;
    check_song_lines(track).map_err(|problem| broken(format!("along the song: {problem}")))?;
    check_lfos(track).map_err(|(lfo, problem)| broken(format!("LFO {lfo}: {problem}")))
}

/// 変更を当てたあとのマスターの、曲の線と LFO の先が、どれもマスターにあるか。
pub(super) fn check_master_targets(master: &Master) -> Result<(), CommandError> {
    let checked = master.check_lines();
    checked.map_err(|problem| broken(format!("the master along the song: {problem}")))?;
    let checked = master.check_lfos();
    checked.map_err(|(lfo, problem)| broken(format!("LFO {lfo} of the master: {problem}")))
}

/// 変更を当てたあとの (か、これから入れる) `track` のフォローアクションが、そのトラックにあるクリップだけを名指ししているか。
pub(super) fn check_track_follows(track: &Track) -> Result<(), CommandError> {
    check_follows(track).map_err(|(scene, problem)| broken(format!("scene {scene}: {problem}")))
}

/// 適用し終えた変更のあと、MIDI の割り当てが、どれもまだあるものを指しているかを確かめる。だめなら `revert` で戻して断る。
pub(super) fn keep_mapped(
    project: &mut Project,
    revert: impl FnOnce(&mut Project),
) -> Result<(), CommandError> {
    let checked = project.check_mappings();
    checked.map_err(|(mapping, error)| {
        revert(project);
        broken(format!("MIDI mapping {mapping}: {error}"))
    })
}

/// 適用し終えた変更のあと、音の行き先が決まりどおりかを確かめる。だめなら `revert` で戻して断る。
pub(super) fn keep_routed(
    project: &mut Project,
    revert: impl FnOnce(&mut Project),
) -> Result<(), CommandError> {
    let checked = project.check_routing();
    checked.map_err(|(_, error)| {
        revert(project);
        error.into()
    })
}

/// 適用し終えた変更のあと、長い履歴を持つデバイスが多すぎないかを確かめる。だめなら `revert` で戻して断る。
pub(super) fn keep_histories(
    project: &mut Project,
    revert: impl FnOnce(&mut Project),
) -> Result<(), CommandError> {
    let checked = project.check_histories();
    checked.map_err(|(_, error)| {
        revert(project);
        error.into()
    })
}
