//! MIDI のバイト列を読む (`MidiParser`)。どんな列でも止まらず、範囲の外の値を返さない。

#![cfg(test)]

use aoto_core::{MidiMessage, MidiParser};
use proptest::prelude::*;

fn read(bytes: &[u8]) -> Vec<MidiMessage> {
    let mut parser = MidiParser::new();
    bytes.iter().filter_map(|byte| parser.feed(*byte)).collect()
}

const fn on(channel: u8, key: u8, velocity: u8) -> MidiMessage {
    MidiMessage::NoteOn {
        channel,
        key,
        velocity,
    }
}

const fn off(channel: u8, key: u8) -> MidiMessage {
    MidiMessage::NoteOff { channel, key }
}

const fn control(channel: u8, controller: u8, value: u8) -> MidiMessage {
    MidiMessage::Control {
        channel,
        controller,
        value,
    }
}

#[test]
fn every_kind_that_is_used_is_read_with_its_channel() {
    assert_eq!(read(&[0x90, 60, 100]), [on(0, 60, 100)]);
    assert_eq!(read(&[0x9F, 0, 1]), [on(15, 0, 1)]);
    assert_eq!(read(&[0x83, 60, 64]), [off(3, 60)]);
    assert_eq!(read(&[0x92, 60, 0]), [off(2, 60)], "velocity 0 は消音");
    assert_eq!(read(&[0xB1, 64, 127]), [control(1, 64, 127)]);
    let bend = |bytes: &[u8]| match read(bytes)[..] {
        [MidiMessage::Bend { value, .. }] => value,
        ref other => panic!("{other:?}"),
    };
    assert_eq!(bend(&[0xE0, 0, 0]), -8192);
    assert_eq!(bend(&[0xE0, 0, 64]), 0);
    assert_eq!(bend(&[0xE0, 1, 64]), 1, "先に届くのが下の 7 bit");
    assert_eq!(bend(&[0xE0, 127, 127]), 8191);
}

#[test]
fn running_status_repeats_until_a_system_message_forgets_it() {
    assert_eq!(
        read(&[0x90, 60, 100, 60, 0, 61, 90]),
        [on(0, 60, 100), off(0, 60), on(0, 61, 90)]
    );
    // エクスクルーシブのあとのデータは、だれのものでもない。
    assert_eq!(
        read(&[0x90, 60, 100, 0xF0, 1, 2, 0xF7, 61, 90, 0x90, 62, 1]),
        [on(0, 60, 100), on(0, 62, 1)]
    );
    // 使わない種類も、ランニングステータスを持つ: 前の発音には戻らない。
    assert_eq!(read(&[0x90, 60, 100, 0xC0, 5, 6, 7]), [on(0, 60, 100)]);
    assert_eq!(read(&[0xA0, 60, 1, 61, 2, 0x90, 1, 2]), [on(0, 1, 2)]);
}

#[test]
fn a_truncated_message_is_dropped_and_does_not_shift_the_next_one() {
    assert_eq!(read(&[0x90, 60, 0x80, 61, 0]), [off(0, 61)]);
    assert_eq!(read(&[60, 100, 0x90, 61, 90]), [on(0, 61, 90)]);
    let mut parser = MidiParser::new();
    assert_eq!(parser.feed(0x90), None);
    assert!(!parser.is_partial());
    assert_eq!(parser.feed(60), None);
    assert!(parser.is_partial());
}

fn message() -> impl Strategy<Value = (MidiMessage, Vec<u8>)> {
    let seven = 0u8..128;
    (0u8..16, seven.clone(), seven, 0u8..4).prop_map(|(channel, a, b, kind)| match kind {
        0 => (on(channel, a, b.max(1)), vec![0x90 | channel, a, b.max(1)]),
        1 => (off(channel, a), vec![0x80 | channel, a, b]),
        2 => (control(channel, a, b), vec![0xB0 | channel, a, b]),
        _ => (
            MidiMessage::Bend {
                channel,
                value: i16::from(b) * 128 + i16::from(a) - 8192,
            },
            vec![0xE0 | channel, a, b],
        ),
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    /// 続けて届いたメッセージは、ステータスを省いても、どこにリアルタイムのバイトが入っても、同じものとして読める。
    #[test]
    fn messages_survive_running_status_and_real_time_bytes_anywhere(
        messages in prop::collection::vec(message(), 0..24),
        real_time in prop::collection::vec((any::<prop::sample::Index>(), 0xF8u8..=0xFF), 0..16),
        squeeze: bool,
    ) {
        let mut bytes = Vec::new();
        let mut last = 0;
        for (_, wire) in &messages {
            let same = squeeze && wire[0] == last;
            bytes.extend_from_slice(&wire[usize::from(same)..]);
            last = wire[0];
        }
        for (at, byte) in real_time {
            let at = at.index(bytes.len() + 1);
            bytes.insert(at, byte);
        }
        let expected: Vec<MidiMessage> = messages.iter().map(|(message, _)| *message).collect();
        prop_assert_eq!(read(&bytes), expected);
    }

    /// でたらめな列でも、値は範囲の中で、完全なメッセージを続ければ必ず読める (前のごみを引きずらない)。
    #[test]
    fn any_bytes_give_values_in_range_and_never_spoil_what_follows(
        junk in prop::collection::vec(any::<u8>(), 0..200),
        next in message(),
    ) {
        for message in read(&junk) {
            match message {
                MidiMessage::NoteOn { channel, key, velocity } => {
                    prop_assert!(channel < 16 && key < 128 && (1..128).contains(&velocity));
                }
                MidiMessage::NoteOff { channel, key } => prop_assert!(channel < 16 && key < 128),
                MidiMessage::Control { channel, controller, value } => {
                    prop_assert!(channel < 16 && controller < 128 && value < 128);
                }
                MidiMessage::Bend { channel, value } => {
                    prop_assert!(channel < 16 && (-8192..8192).contains(&value));
                }
            }
        }
        let mut bytes = junk;
        let before = read(&bytes).len();
        bytes.extend_from_slice(&next.1);
        let all = read(&bytes);
        prop_assert_eq!(&all[before..], &[next.0][..]);
    }
}
