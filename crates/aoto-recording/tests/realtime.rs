//! 2 つのコールバックの経路 (`Capturer::fill`、`CueSender::send`) が、メモリの確保も解放もしないこと。
//! 列がいっぱいのときも、受け手が先にいなくなったときも、コールバックの側を壊すときも。

#![cfg(test)]

use aoto_core::{Beats, RecordEdge, SampleFrame, TakeEnd};
use aoto_recording::{capture, cues, Block, Cue, Instant, Pick};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const STEREO: Pick = Pick { first: 2, count: 2 };

const fn at(nanos: u64) -> Instant {
    Instant { nanos, timed: true }
}

fn edge(frame: u64, end: Option<TakeEnd>) -> Cue {
    Cue::Edge(RecordEdge {
        frame: SampleFrame::new(frame),
        latency: 0,
        closed: None,
        complete: false,
        opened: None,
        end,
    })
}

#[test]
fn the_picked_channels_arrive_bit_for_bit_and_a_full_ring_counts_what_it_dropped() {
    let (mut device, mut writer) = capture(4, STEREO, 3, 100);
    // ふつうの数だけでなく、非数や符号つきの 0 も、ビットのまま。
    let odd = [f32::from_bits(0x7FC0_1234), -0.0, f32::MIN_POSITIVE / 2.0];
    let data: Vec<f32> = (0..160)
        .map(|index| odd.get(index).copied().unwrap_or(index as f32))
        .collect();
    let mut shifted = data.clone();
    shifted.rotate_right(2);
    assert_no_alloc(|| {
        device.fill(&shifted, at(1));
        device.fill(&data, at(2));
        // 100 フレームの列に、3 つめは入らない。4 つめも。
        device.fill(&data, at(3));
        device.fill(&data[..84], at(4));
    });
    let mut samples = Vec::new();
    let bits = |samples: &[f32]| samples.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    let expected = |data: &[f32]| {
        let picked = data.chunks(4).flat_map(|frame| [frame[2], frame[3]]);
        picked.map(f32::to_bits).collect::<Vec<_>>()
    };
    let block = |nanos, frames, dropped| Block {
        at: at(nanos),
        generation: 3,
        frames,
        dropped,
    };
    assert_eq!(writer.pop(&mut samples), Some(block(1, 40, 0)));
    assert_eq!(bits(&samples), expected(&shifted));
    assert_eq!(writer.pop(&mut samples), Some(block(2, 40, 0)));
    assert_eq!(writer.pop(&mut samples), None);
    assert_eq!(writer.dropped_since(), 61);
    // 次に入ったブロックが、落とした数を持ってくる。
    assert_no_alloc(|| device.fill(&data, at(5)));
    assert_eq!(writer.pop(&mut samples), Some(block(5, 40, 61)));
    assert_eq!(bits(&samples), expected(&data));
    assert_eq!(writer.dropped_since(), 0);
    assert!(!writer.is_released());
    assert_no_alloc(move || drop(device));
    assert!(writer.is_released());
}

/// 音の列に空きがあっても、見出しの列がいっぱいなら落とす。届いた数と落とした数を足すと、渡した数になる。
#[test]
fn more_callbacks_than_headers_are_dropped_and_counted() {
    let (mut device, mut writer) = capture(1, Pick { first: 0, count: 1 }, 0, 20_000);
    for frame in 0..10_000 {
        assert_no_alloc(|| device.fill(&[frame as f32], at(1)));
    }
    let (mut samples, mut arrived) = (Vec::new(), 0u64);
    while let Some(block) = writer.pop(&mut samples) {
        assert_eq!(samples, [arrived as f32]);
        arrived += u64::from(block.frames);
    }
    assert_eq!(arrived + writer.dropped_since(), 10_000);
    assert!(writer.dropped_since() > 0);
    device.fill(&[0.25, 0.5], at(1));
    let block = writer.pop(&mut samples).expect("a block");
    assert_eq!(
        (block.dropped, &samples[..]),
        (10_000 - arrived, &[0.25, 0.5][..])
    );
}

#[test]
fn a_channel_that_is_not_there_is_silence_of_the_same_length() {
    let (mut device, mut writer) = capture(1, Pick { first: 0, count: 2 }, 0, 8);
    assert_no_alloc(|| {
        device.fill(&[], at(0));
        device.fill(&[1.0, 2.0], at(1));
    });
    let mut samples = Vec::new();
    assert_eq!(writer.pop(&mut samples).expect("a block").frames, 2);
    assert_eq!(samples, [1.0, 0.0, 2.0, 0.0]);
}

#[test]
fn a_ring_full_of_clock_points_still_takes_the_edges() {
    let (mut sender, mut receiver) = cues();
    let clock = |frame| Cue::Clock {
        frame,
        at: at(frame),
        position: Beats::ZERO,
    };
    assert_no_alloc(|| {
        (0..10_000).for_each(|frame| sender.send(clock(frame)));
        (0..500).for_each(|frame| sender.send(edge(frame, None)));
    });
    assert!(!receiver.is_broken());
    let edges = std::iter::from_fn(|| receiver.pop()).filter(|cue| matches!(cue, Cue::Edge(_)));
    assert_eq!(edges.count(), 500);
    // 境まで落としたら、隠さない。
    assert_no_alloc(|| (0..5_000).for_each(|frame| sender.send(edge(frame, None))));
    assert!(receiver.is_broken());
    receiver.reset();
    assert!(!receiver.is_broken() && receiver.pop().is_none());
    assert_no_alloc(move || drop(sender));
    assert!(receiver.is_released());
}
