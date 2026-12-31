//! ミキサーと、サンプラーの音のコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::{Mixing, TrackSamples};

pub(crate) fn mixing(command: Mixing<'_>) -> Line {
    match command {
        Mixing::TrackSetMix {
            track,
            param,
            value: to,
        } => ("track-set-mix", vec![s(track), s(param), s(to)]),
        Mixing::TrackSetMute { track, muted } => ("track-set-mute", vec![s(track), s(muted)]),
        Mixing::TrackSetOff { track, off } => ("track-set-off", vec![s(track), s(off)]),
        Mixing::TrackSetSolo { track, soloed } => ("track-set-solo", vec![s(track), s(soloed)]),
        Mixing::TrackSetArm { track, armed } => ("track-set-arm", vec![s(track), s(armed)]),
        Mixing::TrackSetMonitor { track, monitor } => {
            ("track-set-monitor", vec![s(track), s(monitor)])
        }
        Mixing::MasterSetVolume { volume_db } => ("master-set-volume", vec![s(volume_db)]),
    }
}

pub(crate) fn track_samples(command: TrackSamples<'_>) -> Line {
    match command {
        TrackSamples::TrackSetSample { track, asset } => {
            ("track-set-sample", vec![s(track), s(asset)])
        }
        TrackSamples::TrackClearSample { track } => ("track-clear-sample", vec![s(track)]),
        TrackSamples::TrackSetTable { track, asset } => {
            ("track-set-table", vec![s(track), s(asset)])
        }
        TrackSamples::TrackClearTable { track } => ("track-clear-table", vec![s(track)]),
    }
}
