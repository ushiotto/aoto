//! 起動と、エンベロープ・LFO。

use super::*;

pub(crate) fn launching() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    let scene = 1.into();
    let clip: ClipRef = 1.into();
    vec![
        ok(Command::ClipLaunch { track, scene: clip }),
        (export(ExportWhat::Playing { bars: 0.02 }), true),
        ok(Command::SceneLaunch { scene }),
        ok(Command::TrackStop { track }),
        ok(Command::TrackStopNow { track }),
        ok(Command::ArrangeReturn {
            track: Some(track),
            now: false,
        }),
        ok(Command::ArrangeReturn {
            track: None,
            now: true,
        }),
        ok(Command::LaunchSetQuantize {
            quantize: LaunchQuantize::Quarter,
        }),
        ok(Command::LaunchSetEmptySlots {
            empty_slots: EmptySlots::Leave,
        }),
        ok(Command::ClipSetLaunchMode {
            track,
            scene: clip,
            mode: LaunchMode::Toggle,
        }),
        ok(Command::ClipSetLaunchQuantize {
            track,
            scene: clip,
            quantize: Some(LaunchQuantize::EightBars),
        }),
        ok(Command::ClipSetLaunchQuantize {
            track,
            scene: clip,
            quantize: None,
        }),
        ok(Command::ClipSetFollow {
            track,
            scene: clip,
            count: 4,
            unit: FollowUnit::Bars,
            a: FollowDeed::Clip { clip },
            chance_a: 70,
            b: FollowDeed::Previous,
            chance_b: 30,
        }),
        no(Command::ClipSetFollow {
            track,
            scene: clip,
            count: 0,
            unit: FollowUnit::Loops,
            a: FollowDeed::Next,
            chance_a: 100,
            b: FollowDeed::Nothing,
            chance_b: 0,
        }),
        ok(Command::ClipClearFollow { track, scene: clip }),
        ok(envelope_set("track_mix/volume_db", "0:-12 2:0:hold 9:-3")),
        ok(envelope_set("track_mix/volume_db", "0:-12:0.5 2:0:-1 9:-3")),
        no(envelope_set("track_mix/volume_db", "0:-12:1.5 2:0")),
        no(envelope_set("track_mix/volume_db", "2:0 1:0")),
        no(envelope_set("device_param/1/instrument", "0:kick:hold")),
        ok(song_line(1.into(), "0:-12 2000:0:hold")),
        no(song_line(1.into(), "")),
        ok(song_line(HostRef::Master, "0:0 64:-60")),
        (
            Request::LineDetail {
                track: HostRef::Master,
                target: "track_mix/volume_db".parse().expect("target"),
            },
            true,
        ),
    ]
}

pub(crate) fn envelopes() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    let clip: ClipRef = 1.into();
    vec![
        no(Command::EnvelopeSet {
            track: HostRef::Master,
            scene: LineHome::Song,
            target: "track_mix/pan".parse().expect("target"),
            points: vec!["0:0".parse().expect("point")],
        }),
        ok(Command::EnvelopeSetPoint {
            track: track.into(),
            scene: LineHome::Song,
            target: "track_mix/volume_db".parse().expect("target"),
            point: "1:-3".parse().expect("point"),
        }),
        ok(Command::EnvelopeMovePoint {
            track: track.into(),
            scene: LineHome::Song,
            target: "track_mix/volume_db".parse().expect("target"),
            point: 1,
            beat: 3.0,
            value: aoto_core::ParamValue::Number(-6.0),
        }),
        (line_detail("track_mix/volume_db"), true),
        (line_detail("track_mix/pan"), false),
        ok(Command::EnvelopeRemovePoint {
            track: track.into(),
            scene: LineHome::Song,
            target: "track_mix/volume_db".parse().expect("target"),
            point: 1,
        }),
        ok(Command::EnvelopeClear {
            track: track.into(),
            scene: LineHome::Song,
            target: "track_mix/volume_db".parse().expect("target"),
        }),
        ok(Command::EnvelopeSetPoint {
            track: track.into(),
            scene: clip.into(),
            target: "track_mix/pan".parse().expect("target"),
            point: "1:-0.5".parse().expect("point"),
        }),
        ok(Command::EnvelopeMovePoint {
            track: track.into(),
            scene: clip.into(),
            target: "track_mix/volume_db".parse().expect("target"),
            point: 1,
            beat: 3.0,
            value: aoto_core::ParamValue::Number(-6.0),
        }),
        ok(Command::EnvelopeRemovePoint {
            track: track.into(),
            scene: clip.into(),
            target: "track_mix/volume_db".parse().expect("target"),
            point: 1,
        }),
        ok(Command::EnvelopeClear {
            track: track.into(),
            scene: clip.into(),
            target: "track_mix/volume_db".parse().expect("target"),
        }),
        ok(Command::LfoAdd {
            track: Host::Track(track),
            shape: aoto_core::LfoShape::SawDown,
            rate: aoto_core::LfoRate::Beats(0.25),
        }),
        no(Command::LfoAdd {
            track: Host::Track(track),
            shape: aoto_core::LfoShape::Sine,
            rate: aoto_core::LfoRate::Hz(200.0),
        }),
        ok(Command::LfoSetStart {
            track: Host::Track(track),
            lfo: 1.into(),
            start: aoto_core::LfoStart::Note,
        }),
        no(Command::LfoSetDepth {
            track: Host::Track(track),
            lfo: 1.into(),
            target: "track_mix/pan".parse().expect("target"),
            depth: 0.5,
        }),
        ok(Command::LfoSetStart {
            track: Host::Track(track),
            lfo: 1.into(),
            start: aoto_core::LfoStart::Track,
        }),
        ok(Command::LfoAdd {
            track: Host::Master,
            shape: aoto_core::LfoShape::Sine,
            rate: aoto_core::LfoRate::Hz(0.5),
        }),
    ]
}
