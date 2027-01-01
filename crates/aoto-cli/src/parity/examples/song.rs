//! 曲。

use super::*;

pub(crate) fn song() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    let clip: ClipRef = 1.into();
    vec![
        // 曲に置き、上書きで分け、動かし、縮め、分け、消す。
        ok(Command::ArrangeAdd {
            track,
            scene: clip,
            start: 0.0.into(),
            length: Some(16.0),
        }),
        ok(Command::ArrangeAdd {
            track,
            scene: clip,
            start: aoto_core::SongPosition::Bar {
                bar: 2,
                beat: 1,
                tick: 0,
            },
            length: None,
        }),
        no(Command::ArrangeAdd {
            track,
            scene: clip,
            start: 0.0.into(),
            length: Some(0.01),
        }),
        ok(Command::ArrangeMove {
            track,
            placement: 3.into(),
            start: 20.0.into(),
            to_track: None,
        }),
        no(Command::ArrangeMove {
            track,
            placement: 3.into(),
            start: 20.0.into(),
            to_track: Some(99.into()),
        }),
        ok(Command::ArrangeTrim {
            track,
            placement: 3.into(),
            start: 18.5.into(),
            end: 24.0.into(),
        }),
        no(Command::ArrangeTrim {
            track,
            placement: 9.into(),
            start: 0.0.into(),
            end: 1.0.into(),
        }),
        ok(Command::ArrangeSplit {
            track,
            placement: 3.into(),
            at: 20.0.into(),
        }),
        no(Command::ArrangeSplit {
            track,
            placement: 1.into(),
            at: 9.0.into(),
        }),
        ok(Command::ArrangeDuplicate {
            track,
            placement: 1.into(),
            at: None,
        }),
        ok(Command::ArrangeDuplicate {
            track,
            placement: 1.into(),
            at: Some(aoto_core::SongPosition::Bar {
                bar: 20,
                beat: 1,
                tick: 0,
            }),
        }),
        no(Command::ArrangeDuplicate {
            track,
            placement: 99.into(),
            at: None,
        }),
        ok(Command::ArrangeOffset {
            track,
            placement: 1.into(),
            beats: 1.5,
        }),
        no(Command::ArrangeOffset {
            track,
            placement: 1.into(),
            beats: -1.0,
        }),
        // ノートの配置には、フェードを付けられない。
        no(Command::ArrangeFade {
            track,
            placement: 1.into(),
            fade_in: Some(1.0),
            fade_out: None,
        }),
        ok(Command::ArrangeScene {
            scene: 1.into(),
            start: 100.0.into(),
            length: None,
            rests: false,
        }),
        ok(Command::ArrangeScene {
            scene: 1.into(),
            start: 104.0.into(),
            length: Some(2.5),
            rests: true,
        }),
        no(Command::ArrangeScene {
            scene: 99.into(),
            start: 0.0.into(),
            length: Some(4.0),
            rests: true,
        }),
        ok(Command::ArrangeRemove {
            track,
            placement: 1.into(),
        }),
        ok(Command::PlacementsMove {
            placements: PlacementsRef::All,
            beats: 1.5,
            tracks: 0,
        }),
        no(Command::PlacementsMove {
            placements: PlacementsRef::All,
            beats: -1000.0,
            tracks: 0,
        }),
        ok(Command::PlacementsCopy {
            placements: PlacementsRef::All,
            beats: 200.0,
            tracks: 0,
        }),
        no(Command::PlacementsCopy {
            placements: PlacementsRef::These(vec![ClipId::from_number(9_999)]),
            beats: 0.0,
            tracks: -1,
        }),
        no(Command::PlacementsRemove {
            placements: PlacementsRef::These(Vec::new()),
        }),
        ok(Command::PlacementsRemove {
            placements: PlacementsRef::All,
        }),
        no(Command::ArrangeRemove {
            track,
            placement: 99.into(),
        }),
    ]
}

/// 曲の時間を入れて、同じところを抜く。
pub(crate) fn times() -> Vec<(Request, bool)> {
    vec![
        ok(Command::ArrangeAdd {
            track: 1.into(),
            scene: 1.into(),
            start: 100.0.into(),
            length: Some(4.0),
        }),
        ok(Command::ArrangeInsertTime {
            at: 101.0.into(),
            length: 8.0,
        }),
        no(Command::ArrangeInsertTime {
            at: 101.0.into(),
            length: 0.0,
        }),
        no(Command::ArrangeInsertTime {
            at: 0.0.into(),
            length: 999_999.0,
        }),
        ok(Command::ArrangeDeleteTime {
            start: 101.0.into(),
            end: 109.0.into(),
        }),
        no(Command::ArrangeDeleteTime {
            start: 4.0.into(),
            end: 4.0.into(),
        }),
        ok(Command::PlacementsRemove {
            placements: PlacementsRef::All,
        }),
    ]
}

pub(crate) fn playing() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    vec![
        ok(Command::FollowSetSeed { seed: 7 }),
        ok(Command::EnvelopeArm { armed: true }),
        ok(Command::EnvelopeArm { armed: false }),
        ok(Command::EnvelopeResume {
            scope: ResumeScope::All,
        }),
        ok(Command::EnvelopeResume {
            scope: ResumeScope::Track {
                track: Host::Track(track),
            },
        }),
        ok(Command::EnvelopeResume {
            scope: ResumeScope::Track {
                track: Host::Master,
            },
        }),
        ok(Command::EnvelopeResume {
            scope: ResumeScope::Value {
                track: Host::Track(track),
                target: "track_mix/pan".parse().expect("target"),
            },
        }),
        no(Command::EnvelopeResume {
            scope: ResumeScope::Track { track: 99.into() },
        }),
        no(Command::SceneLaunch { scene: 99.into() }),
        ok(Command::TransportStop),
        ok(Command::TransportToggle),
        ok(Command::TransportToggle),
        ok(Command::TransportSeek {
            position: aoto_core::SongPosition::Bar {
                bar: 3,
                beat: 2,
                tick: 240,
            },
        }),
        ok(Command::TransportStart),
        ok(Command::TransportSeek {
            position: 6.5.into(),
        }),
        no(Command::TransportSeek {
            position: (-1.0).into(),
        }),
        ok(Command::TimeSignatureSet {
            numerator: 7,
            denominator: 8,
        }),
        no(Command::TimeSignatureSet {
            numerator: 4,
            denominator: 3,
        }),
        ok(Command::SignatureChangeSet {
            at: 30.0.into(),
            numerator: 5,
            denominator: 4,
        }),
        no(Command::SignatureChangeSet {
            at: 0.0.into(),
            numerator: 5,
            denominator: 4,
        }),
        ok(Command::SignatureChangeMove {
            from: 30.0.into(),
            to: 32.5.into(),
        }),
        ok(Command::SignatureChangeMove {
            from: 32.5.into(),
            to: 34.0.into(),
        }),
        no(Command::SignatureChangeMove {
            from: 30.0.into(),
            to: 33.0.into(),
        }),
        ok(Command::SignatureChangeRemove { at: 34.0.into() }),
        no(Command::SignatureChangeRemove { at: 34.0.into() }),
        ok(Command::TempoChangeSet {
            at: 30.0.into(),
            bpm: 90.5,
        }),
        no(Command::TempoChangeSet {
            at: 0.0.into(),
            bpm: 90.0,
        }),
        no(Command::TempoChangeSet {
            at: 30.03.into(),
            bpm: 90.0,
        }),
        ok(Command::TempoChangeMove {
            from: 30.0.into(),
            to: 32.5.into(),
        }),
        no(Command::TempoChangeMove {
            from: 30.0.into(),
            to: 33.0.into(),
        }),
        ok(Command::TempoChangeRemove { at: 32.5.into() }),
        no(Command::TempoChangeRemove { at: 32.5.into() }),
        ok(Command::LoopSet {
            start: aoto_core::SongPosition::Bar {
                bar: 2,
                beat: 1,
                tick: 0,
            },
            end: 12.0.into(),
        }),
        no(Command::LoopSet {
            start: 4.0.into(),
            end: 4.0.into(),
        }),
        ok(Command::LoopSetEnabled { enabled: true }),
        ok(Command::PunchSet {
            start: 1.0.into(),
            end: 2.5.into(),
        }),
        ok(Command::PunchSetEnabled { enabled: true }),
        ok(Command::MetronomeSetEnabled { enabled: true }),
        ok(Command::MetronomeSetLevel { db: -6.0 }),
        no(Command::MetronomeSetLevel { db: 7.0 }),
        ok(Command::CountInSet { bars: 2 }),
        no(Command::CountInSet { bars: 9 }),
        ok(Command::TempoSet { bpm: 140.0 }),
        (
            Request::Dispatch {
                command: Command::TempoSet { bpm: 150.0 },
                expected: Expected::revision(0.into()),
                gesture: None,
            },
            false,
        ),
    ]
}
