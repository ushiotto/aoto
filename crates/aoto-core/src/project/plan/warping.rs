//! クリップの伸び縮み (ワープ)の編集。

use crate::assets::AssetSource;
use crate::audio_clip::AudioClip;
use crate::change::Change;
use crate::command::family::Warping;
use crate::command::CommandError;
use crate::ids::{ClipRef, TrackRef};
use crate::project::{check_tempo, Project};
use crate::time::Bpm;
use crate::warp::{existing, Warp, WarpMarker};

impl Project {
    pub(super) fn plan_warping(&self, command: Warping<'_>) -> Result<Vec<Change>, CommandError> {
        match command {
            Warping::ClipSetWarp {
                track,
                scene,
                enabled,
            } => self.rewarp(*track, *scene, |audio, _| {
                let mut warp = existing(audio.warp.as_ref())?.clone();
                warp.enabled = *enabled;
                Ok(warp)
            }),
            Warping::ClipSetWarpTempo { track, scene, bpm } => {
                check_tempo(*bpm)?;
                let bpm = Bpm::clamped(*bpm);
                self.rewarp(*track, *scene, |audio, source| {
                    Ok(match &audio.warp {
                        Some(warp) => warp.at_tempo(bpm, source),
                        None => Warp::steady(audio.region, bpm, source),
                    }?)
                })
            }
            Warping::ClipSetWarpBars { track, scene, bars } => {
                let length = (*bars, self.signature_of_clip(*track, *scene)?);
                self.rewarp(*track, *scene, |audio, source| {
                    let before = audio.warp.as_ref();
                    Ok(Warp::of_bars(before, audio.region, length, source)?)
                })
            }
            Warping::ClipScaleWarp { track, scene, by } => {
                self.rewarp(*track, *scene, |audio, source| {
                    Ok(existing(audio.warp.as_ref())?.scaled(*by, source)?)
                })
            }
            Warping::WarpMarkerAdd {
                track,
                scene,
                frame,
                beat,
            } => self.rewarp(*track, *scene, |audio, source| {
                Ok(existing(audio.warp.as_ref())?.adding(*frame, *beat, source)?)
            }),
            Warping::WarpMarkerMove {
                track,
                scene,
                marker,
                frame,
                beat,
            } => self.rewarp(*track, *scene, |audio, source| {
                let to = WarpMarker {
                    frame: *frame,
                    beat: *beat,
                };
                Ok(existing(audio.warp.as_ref())?.moving(*marker, to, source)?)
            }),
            Warping::WarpMarkerRemove {
                track,
                scene,
                marker,
            } => self.rewarp(*track, *scene, |audio, source| {
                Ok(existing(audio.warp.as_ref())?.removing(*marker, source)?)
            }),
        }
    }

    /// オーディオのクリップのワープを、`edit` の答えに替える変更。
    fn rewarp(
        &self,
        track: TrackRef,
        scene: ClipRef,
        edit: impl FnOnce(&AudioClip, &AssetSource) -> Result<Warp, CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        self.resound(track, scene, |audio, source| {
            audio.warp = Some(edit(audio, source)?);
            Ok(())
        })
    }
}
