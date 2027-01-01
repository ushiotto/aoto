//! 音声と MIDI の依頼。

use super::*;

pub(crate) fn sound() -> Vec<(Request, bool)> {
    vec![
        (new(), true),
        // 音声の依頼。設定は、書いた項目だけが変わる。受け付けない組み合わせと、空の変更は断られる。
        (Request::AudioStatus, true),
        (Request::AudioDevices, true),
        (Request::Meters, true),
        (audio_set(AudioChange::default()), false),
        (
            audio_set(AudioChange {
                device: Some(DeviceChoice::Id(AUDIO_DEVICES[1].to_owned())),
                sample_rate: Some(RateChoice::Hz(96_000)),
                buffer: Some(BufferChoice::Frames(256)),
                pair: Some("3/4".parse().expect("pair")),
                input: aoto_ipc::InputChange {
                    device: Some(DeviceChoice::Id("mock:mic".to_owned())),
                    channels: Some("1/2".parse().expect("input")),
                    offset_frames: Some(-32),
                },
            }),
            true,
        ),
        (
            audio_set(AudioChange {
                pair: Some("5/6".parse().expect("pair")),
                ..AudioChange::default()
            }),
            false,
        ),
        (
            audio_set(AudioChange {
                device: Some(DeviceChoice::Id(AUDIO_DEVICES[2].to_owned())),
                ..AudioChange::default()
            }),
            false,
        ),
        (
            audio_set(AudioChange {
                sample_rate: Some(RateChoice::Hz(7)),
                ..AudioChange::default()
            }),
            false,
        ),
        (
            audio_set(AudioChange {
                device: Some(DeviceChoice::Default),
                sample_rate: Some(RateChoice::Default),
                buffer: Some(BufferChoice::Default),
                pair: Some(aoto_ipc::ChannelPair::FIRST),
                input: aoto_ipc::InputChange::default(),
            }),
            true,
        ),
        (Request::audio_restart(), true),
        (Request::AudioStatus, true),
        // MIDI の依頼。つながっていない入力と、読めないバイト列は断られる。
        (Request::MidiStatus, true),
        (
            Request::midi_set(MidiInputs::Only(vec![MIDI_PORTS[1].to_owned()])),
            true,
        ),
        (
            Request::midi_set(MidiInputs::Only(vec![MIDI_PORTS[2].to_owned()])),
            false,
        ),
        (Request::midi_set(MidiInputs::Only(Vec::new())), true),
        (Request::midi_set(MidiInputs::All), true),
        (Request::midi_send(vec![0x90, 60, 100, 0x80, 60, 0]), true),
        (Request::midi_send(vec![0x90, 60]), false),
        (Request::midi_learn(Some(MapTargetRef::MasterVolume)), true),
        (
            Request::midi_learn(Some(MapTargetRef::TrackMute { track: 99.into() })),
            false,
        ),
        (Request::midi_learn(None), true),
        (
            Request::MonitorListen {
                listening: false,
                turn: None,
                expected: Expected::NOTHING,
            },
            true,
        ),
        (
            Request::SoundPlay {
                path: KICK.into(),
                seen: None,
                over: true,
            },
            true,
        ),
        (Request::SoundStop, true),
        (Request::MeterReset, true),
        (
            Request::SoundPlaySet {
                change: PreviewChange {
                    level_db: Some(-20),
                    on_choosing: Some(true),
                    follow_tempo: Some(true),
                },
            },
            true,
        ),
        // 何を見て頼んだかのない「聞き始める」は、通さない。
        (
            Request::MonitorListen {
                listening: true,
                turn: Some(0),
                expected: Expected::NOTHING,
            },
            false,
        ),
        (
            Request::MidiLearn {
                target: None,
                only: Some(7),
                expected: Expected::NOTHING,
            },
            true,
        ),
        // 割り当て。同じ組と、値へのノートは断られる。
        (map("1/cc/7", "master_volume"), true),
        (map("1/cc/7", "master_volume"), false),
        (map("10/note/36", "master_volume"), false),
        (map("10/note/36/101", "play_stop"), true),
        (
            dispatch(Command::MappingSetSource {
                mapping: 2.into(),
                source: "10/note/37".parse().expect("source"),
            }),
            true,
        ),
        (
            dispatch(Command::MappingSetRange {
                mapping: 1.into(),
                from: 0.0,
                to: -12.0,
            }),
            true,
        ),
        (dispatch(Command::MappingRemove { mapping: 2.into() }), true),
    ]
}
