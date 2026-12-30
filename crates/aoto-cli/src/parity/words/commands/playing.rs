//! 再生と、履歴のコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::{
    ArrangeReturns, ClipLaunches, EnvelopeHands, FollowSeeds, History, SceneLaunches, TrackStops,
    Transport,
};

pub(crate) fn track_stops(command: TrackStops<'_>) -> Line {
    match command {
        TrackStops::TrackStop { track } => ("track-stop", vec![s(track)]),
        TrackStops::TrackStopNow { track } => ("track-stop-now", vec![s(track)]),
    }
}

pub(crate) fn scene_launches(command: SceneLaunches<'_>) -> Line {
    match command {
        SceneLaunches::SceneLaunch { scene } => ("scene-launch", vec![s(scene)]),
    }
}

pub(crate) fn envelope_hands(command: EnvelopeHands<'_>) -> Line {
    match command {
        EnvelopeHands::EnvelopeArm { armed } => ("envelope-arm", vec![s(armed)]),
        EnvelopeHands::EnvelopeResume { scope } => (
            "envelope-resume",
            match scope {
                ResumeScope::All => vec![],
                ResumeScope::Track { track } => vec![s(track)],
                ResumeScope::Value { track, target } => vec![s(track), s(target)],
            },
        ),
    }
}

pub(crate) fn clip_launches(command: ClipLaunches<'_>) -> Line {
    match command {
        ClipLaunches::ClipLaunch { track, scene } => ("clip-launch", vec![s(track), s(scene)]),
    }
}

pub(crate) fn follow_seeds(command: FollowSeeds<'_>) -> Line {
    match command {
        FollowSeeds::FollowSetSeed { seed } => ("follow-set-seed", vec![s(seed)]),
    }
}

pub(crate) fn transport(command: Transport<'_>) -> Line {
    match command {
        Transport::TransportStart {} => ("transport-start", vec![]),
        Transport::TransportStop {} => ("transport-stop", vec![]),
        Transport::TransportToggle {} => ("transport-toggle", vec![]),
        Transport::TransportSeek { position } => ("transport-seek", vec![s(position)]),
    }
}

pub(crate) fn arrange_returns(command: ArrangeReturns<'_>) -> Line {
    match command {
        ArrangeReturns::ArrangeReturn { track, .. } => {
            ("arrange-return", track.iter().map(s).collect())
        }
    }
}

pub(crate) fn history(command: History) -> Line {
    match command {
        History::Undo {} => ("undo", vec![]),
        History::Redo {} => ("redo", vec![]),
    }
}
