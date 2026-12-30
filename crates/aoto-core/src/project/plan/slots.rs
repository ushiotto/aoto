//! クリップのスロットの、複数の組が使う変更。

use crate::assets::AssetSource;
use crate::audio_clip::AudioClip;
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::{ClipRef, TrackRef};
use crate::launch::ClipLaunchSettings;
use crate::project::{Clip, Project};

impl Project {
    /// オーディオのクリップの中身を `edit` で書き換える変更。`edit` には、使っているアセットも渡す。ノートのクリップは断る。
    pub(super) fn resound(
        &self,
        track: TrackRef,
        scene: ClipRef,
        edit: impl FnOnce(&mut AudioClip, &AssetSource) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, at, clip) = self.clip_position(track, scene)?;
        let before = clip
            .audio()
            .ok_or(CommandError::NotAnAudioClip { track, scene })?;
        let mut after = before.clone();
        edit(&mut after, &self.asset(before.asset.into())?.source)?;
        Ok(vec![Change::ClipAudio {
            track: track_index + 1,
            at,
            before: Box::new(before.clone()),
            after: Box::new(after),
        }])
    }

    /// スロットの中身を `after` にする変更。いまのクリップを名指ししているフォローアクションは、先に「何もしない」にする。
    pub(super) fn reslot(&self, track: usize, scene: usize, after: Option<Clip>) -> Vec<Change> {
        let clips = self.tracks.get(track).map(|track| &track.clips);
        let before = clips.and_then(|clips| clips.get(scene)?.as_ref());
        let mut changes = Vec::new();
        for (index, clip) in clips.into_iter().flatten().enumerate() {
            let (Some(gone), Some(clip)) = (before, clip) else {
                continue;
            };
            let launch = ClipLaunchSettings {
                follow: clip.launch.follow.map(|follow| follow.without(gone.id)),
                ..clip.launch
            };
            if clip.id != gone.id && launch != clip.launch {
                changes.push(Change::ClipLaunch {
                    track: track + 1,
                    scene: index + 1,
                    before: clip.launch,
                    after: launch,
                });
            }
        }
        changes.push(Change::Slot {
            track: track + 1,
            scene: scene + 1,
            before: before.cloned().map(Box::new),
            after: after.map(Box::new),
        });
        changes
    }
}
