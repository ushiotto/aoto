use super::*;
use proptest::prelude::*;

fn files() -> impl Strategy<Value = MidiFile> {
    let note = (0u64..10000, 0u64..10000, 0u8..16, 0u8..128, 1u8..128);
    let track = (
        prop::collection::vec(note, 0..20),
        prop::collection::vec((0u64..20000, 1u32..=0x00ff_ffff), 0..8),
        prop::collection::vec(any::<u8>(), 0..150),
    )
        .prop_map(|(notes, tempos, name)| {
            let mut events = vec![Event {
                tick: 0,
                kind: Kind::TrackName(name),
            }];
            for (start, len, channel, key, velocity) in notes {
                events.push(Event {
                    tick: start,
                    kind: Kind::NoteOn {
                        channel,
                        key,
                        velocity,
                    },
                });
                events.push(Event {
                    tick: start + len,
                    kind: Kind::NoteOff {
                        channel,
                        key,
                        velocity: 0,
                    },
                });
            }
            for (tick, t) in tempos {
                events.push(Event {
                    tick,
                    kind: Kind::Tempo(t),
                });
            }
            events.sort_by_key(|e| e.tick);
            Track {
                events,
                end_tick: 20000,
            }
        });
    (
        1u16..=32767,
        prop_oneof![
            prop::collection::vec(track.clone(), 1),
            prop::collection::vec(track, 1..5)
        ],
    )
        .prop_map(|(ppq, tracks)| MidiFile {
            format: if tracks.len() == 1 {
                Format::Single
            } else {
                Format::Parallel
            },
            ppq,
            tracks,
        })
}

fn encoded(file: &MidiFile, running: bool) -> Vec<u8> {
    let mut buf = Vec::new();
    write(&mut buf, file, running).unwrap();
    buf
}

proptest! {
    #![proptest_config(ProptestConfig { timeout: 5000, ..aoto_cases::usual(256) })]

    #[test]
    fn round_trip(file in files()) {
        for running in [false, true] {
            let buf = encoded(&file, running);
            let decoded = read(buf.as_slice()).unwrap();
            prop_assert_eq!(&decoded, &file);
            prop_assert_eq!(encoded(&decoded, running), buf);
        }
    }

    #[test]
    fn bounded_arbitrary(buf in prop::collection::vec(any::<u8>(), 0..4096)) {
        reader::check_bound(&buf);
    }

    #[test]
    fn bounded_corruption(
        file in files(),
        changes in prop::collection::vec((any::<usize>(), 1u8..=255), 1..12),
    ) {
        let mut buf = encoded(&file, true);
        for (pos, mask) in changes {
            let offset = pos % buf.len();
            buf[offset] ^= mask;
        }
        reader::check_bound(&buf);
    }
}

const HEADER: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk";
fn fixture(body: &[u8]) -> Result<MidiFile, Error> {
    let size = u32::try_from(body.len()).unwrap().to_be_bytes();
    read([HEADER, &size, body].concat().as_slice())
}

#[test]
fn running_fifo_and_end() {
    let file = fixture(&[
        0, 0x92, 60, 80, 2, 60, 70, 1, 0x91, 60, 90, 1, 0x92, 60, 0, 3, 60, 0, 5, 0xff, 0x2f, 0,
    ])
    .unwrap();
    assert_eq!(
        file.tracks[0].notes(),
        [
            Note {
                start_tick: 0,
                length_ticks: 4,
                key: 60,
                velocity: 80,
                channel: 2
            },
            Note {
                start_tick: 2,
                length_ticks: 5,
                key: 60,
                velocity: 70,
                channel: 2
            },
            Note {
                start_tick: 3,
                length_ticks: 9,
                key: 60,
                velocity: 90,
                channel: 1
            }
        ]
    );
    assert!(encoded(&file, true).len() < encoded(&file, false).len());
}

#[test]
fn metadata_and_skipped_payloads() {
    let file = fixture(&[
        0, 0xff, 3, 1, 0xfe, 1, 0xf0, 2, 7, 0xf7, 2, 0xff, 0x7f, 1, 0xff, 3, 0xff, 0x51, 3, 7,
        0xa1, 0x20, 0, 0xff, 0x58, 4, 3, 2, 24, 8, 0, 0xc0, 3, 1, 4, 0, 0xb1, 5, 6, 0, 0xff, 0x2f,
        0,
    ])
    .unwrap();
    assert_eq!(file.tempo_map()[&6], 500_000);
    assert_eq!(
        file.time_signature_map()[&6],
        TimeSignature {
            numerator: 3,
            denominator_power: 2,
            clocks_per_click: 24,
            thirty_seconds_per_quarter: 8
        }
    );
    assert_eq!(read(encoded(&file, true).as_slice()).unwrap(), file);
}

#[test]
fn vlq_edges() {
    let body = [0xff, 0xff, 0xff, 0x7f, 0xff, 0x2f, 0];
    let file = fixture(&body).unwrap();
    assert_eq!(file.tracks[0].end_tick, 0x0fff_ffff);
    assert!(encoded(&file, true).ends_with(&body));
    assert!(matches!(
        fixture(&[0x81, 0x80, 0x80, 0x80, 0, 0xff, 0x2f, 0]),
        Err(Error::Invalid)
    ));
}

#[test]
fn malformed() {
    for suffix in [
        b"\0\0\0\x04\0\xff".as_slice(),
        b"\xff\xff\xff\xff\0\xff\x2f\0",
        b"\0\0",
    ] {
        let buf = [HEADER, suffix].concat();
        reader::check_bound(&buf);
        assert!(matches!(read(buf.as_slice()), Err(Error::Truncated)));
    }
    for body in [
        &[0, 0x90, 60, 128][..],
        &[0, 60, 1],
        &[0, 0xff, 3, 0xff, 0xff, 0xff, 127],
        &[0, 0xf7, 1],
        &[0, 0x90, 60, 1],
        &[0, 0x90, 60, 1, 0, 0xff, 1, 0, 0, 60, 0, 0, 0xff, 47, 0],
    ] {
        assert!(fixture(body).is_err());
    }
    for header in [
        b"MThd\0\0\0\x06\0\x02\0\x01\x01\xe0",
        b"MThd\0\0\0\x06\0\0\0\x01\xe7\x28",
    ] {
        assert!(matches!(read(header.as_slice()), Err(Error::Unsupported)));
    }
}

/// テンポ 0 は、BPM にすると無限大になる。分子 0 の拍子には、小節がない。どちらも、読む側に渡さない。
#[test]
fn a_tempo_or_a_meter_of_zero_is_refused() {
    let tempo = |last| fixture(&[0, 0xff, 0x51, 3, 0, 0, last, 0, 0xff, 0x2f, 0]);
    let meter = |numerator| fixture(&[0, 0xff, 0x58, 4, numerator, 2, 24, 8, 0, 0xff, 0x2f, 0]);
    assert!(tempo(1).is_ok() && meter(1).is_ok());
    assert!(matches!(tempo(0), Err(Error::Invalid)));
    assert!(matches!(meter(0), Err(Error::Invalid)));
}

#[test]
fn million_notes() {
    for i in 0..1_000_000u64 {
        for tick in [i * 481, i * 481 + 237] {
            let scaled = rescale_tick(tick, 480, 960).unwrap();
            assert_eq!(scaled, tick * 2);
            assert_eq!(rescale_tick(scaled, 960, 480).unwrap(), tick);
        }
    }
    assert_eq!(rescale_tick(1, 3, 2).unwrap(), 1);
    assert_eq!(
        rescale_tick(u64::MAX, u64::MAX, u64::MAX).unwrap(),
        u64::MAX
    );
    assert!(rescale_tick(u64::MAX, 1, 2).is_err());
    assert!(rescale_tick(1, 0, 2).is_err());
}

#[test]
fn input_limit() {
    assert!(matches!(read(std::io::repeat(0)), Err(Error::TooLarge)));
}

#[test]
fn writer_rejects_invalid_events_and_lengths() {
    let mut file = fixture(&[1, 0x90, 60, 64, 0, 0xff, 47, 0]).unwrap();
    file.tracks[0].end_tick = 0;
    assert!(matches!(
        write(std::io::sink(), &file, false),
        Err(Error::Invalid)
    ));
    file.tracks[0].end_tick = 0x1000_0001;
    assert!(matches!(
        write(std::io::sink(), &file, false),
        Err(Error::TooLarge)
    ));
    file.tracks[0].end_tick = 1;
    for kind in [
        Kind::Tempo(0),
        Kind::Tempo(0x0100_0000),
        Kind::NoteOn {
            channel: 16,
            key: 0,
            velocity: 1,
        },
        Kind::NoteOff {
            channel: 0,
            key: 128,
            velocity: 0,
        },
    ] {
        file.tracks[0].events[0].kind = kind;
        assert!(matches!(
            write(std::io::sink(), &file, false),
            Err(Error::Invalid)
        ));
    }
}
