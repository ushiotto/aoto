//! イベントの待ち行列と発音プールの決まりを確かめる。
//!
//! - ブロックをどう切っても、同じイベントが同じフレームで起き、出力が 1 ビットも変わらない。
//! - 同時に鳴る発音は容量を超えない。横取りする相手は発音と消音の順番だけで決まる。
//! - 離したノートは必ず鳴り終わる (横取りされたノートや、発音と同じフレームで離したノートも)。
//!
//! 落ちたら: `synth::pool` か `synth::event`、または発音 (`Voice`) がブロックの長さに左右される状態を
//! 持っていないかを見る。状態は 1 フレームずつ進め、鳴り終わりは `is_active` だけで伝える。

#![cfg(test)]

use std::sync::atomic::{AtomicUsize, Ordering};

use aoto_engine::synth::filter::{
    MAX_FILTER_HZ, MAX_LADDER_DRIVE, MIN_FILTER_HZ, MIN_LADDER_DRIVE,
};
use aoto_engine::synth::fm::{
    FmAlgorithm, FmOperatorParams, FmParams, FmVoice, MAX_FM_OPERATORS, MAX_FM_RATIO,
    MIN_FM_OPERATORS,
};
use aoto_engine::synth::legacy::{LegacyHat, LegacyKick, LegacySaw};
use aoto_engine::synth::osc::{Waveform, MAX_PULSE_WIDTH, MIN_PULSE_WIDTH};
use aoto_engine::synth::subtractive::{
    FilterKind, FilterParams, NoiseColor, OscParams, SubtractiveParams, SubtractiveVoice,
    MAX_FILTER_ENV_SEMITONES, MAX_KEY_TRACK, MAX_OSC_DETUNE_CENTS, MAX_OSC_SEMITONES,
};
use aoto_engine::synth::{
    AdsrParams, EventQueue, NoteKey, NoteOn, QueueFull, SynthEvent, Voice, VoicePool,
    MAX_ENVELOPE_SECONDS, MAX_GLIDE_SECONDS, MAX_LEVEL, MAX_PITCH, MAX_PITCH_BEND, MIN_PITCH,
};
use proptest::prelude::*;

const SR: f64 = 48_000.0;
const FRAMES: usize = 2400;

fn key(id: u32) -> NoteKey {
    NoteKey { channel: 0, id }
}

/// 鳴っているあいだ `pitch` をそのまま出す発音。離すと `TAIL` フレームだけ余韻が続く。
/// 出力の合計から、どのノートが鳴っているかが分かる。
#[derive(Clone, Copy, Default)]
struct Tag {
    value: f64,
    /// 残りのフレーム数。押さえているあいだは `None`。
    remaining: Option<u32>,
    active: bool,
}

const TAIL: u32 = 10;

impl Voice for Tag {
    type Params = ();
    fn note_on(&mut self, note: &NoteOn, _previous_pitch: Option<f64>) {
        *self = Self {
            value: note.pitch,
            remaining: None,
            active: true,
        };
    }
    fn note_off(&mut self) {
        self.remaining = Some(TAIL);
        self.active = TAIL > 0;
    }
    fn tick(&mut self, (): &()) -> f64 {
        if !self.active {
            return 0.0;
        }
        if let Some(remaining) = &mut self.remaining {
            *remaining -= 1;
            self.active = *remaining > 0;
        }
        self.value
    }
    fn is_active(&self) -> bool {
        self.active
    }
}

fn next(pool: &mut VoicePool<Tag>) -> f64 {
    let mut out = [0.0];
    pool.render(&(), &mut out);
    out[0]
}

fn on(pool: &mut VoicePool<Tag>, id: u32, value: f64) {
    pool.note_on(key(id), &NoteOn::new(value, 1.0));
}

// ---- 待ち行列 ----

/// ブロックの切り方。合計が `FRAMES` になるまで、長さ 0 を含むブロックを並べる。
fn partition() -> impl Strategy<Value = Vec<usize>> {
    prop::collection::vec(0usize..400, 0..40).prop_map(|mut sizes| {
        let mut total = 0;
        for size in &mut sizes {
            *size = (*size).min(FRAMES - total);
            total += *size;
        }
        sizes.push(FRAMES - total);
        sizes
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn the_queue_fires_every_event_once_at_its_frame_for_any_partition(
        frames in prop::collection::vec(0u64..FRAMES as u64, 0..60),
        blocks in partition(),
    ) {
        let mut queue = EventQueue::new(frames.len());
        for (id, frame) in frames.iter().enumerate() {
            queue.push(*frame, id).expect("room");
        }
        let mut fired = Vec::new();
        let mut covered = 0u64;
        for block in blocks {
            let start = queue.now();
            let mut expected_offset = 0;
            queue.process(block, |range, events| {
                assert_eq!(range.start, expected_offset, "segments leave no gap");
                assert!(range.end > range.start, "segments are never empty");
                expected_offset = range.end;
                for scheduled in events {
                    assert_eq!(scheduled.frame, start + range.start as u64);
                    fired.push((scheduled.frame, scheduled.event));
                }
            });
            assert_eq!(expected_offset, block, "segments cover the block");
            covered += block as u64;
            assert_eq!(queue.now(), covered);
        }
        // 同じフレームのイベントは入れた順。
        let mut expected: Vec<(u64, usize)> =
            frames.iter().enumerate().map(|(id, frame)| (*frame, id)).collect();
        expected.sort_unstable();
        prop_assert_eq!(fired, expected);
        prop_assert!(queue.is_empty());
    }
}

#[test]
fn a_full_queue_hands_the_event_back_and_counts_it() {
    let mut queue = EventQueue::new(2);
    assert_eq!(queue.capacity(), 2);
    queue.push(5, 'a').expect("room");
    queue.push_at_offset(1, 'b').expect("room");
    assert_eq!(queue.push(0, 'c'), Err(QueueFull('c')));
    assert_eq!((queue.len(), queue.dropped()), (2, 1));
    let mut fired = Vec::new();
    queue.process(6, |range, events| {
        fired.extend(events.iter().map(|e| (range.start, e.event)));
    });
    assert_eq!(fired, [(1, 'b'), (5, 'a')]);
    queue.push(0, 'd').expect("room again");
}

#[test]
fn late_events_fire_next_and_block_end_events_wait_for_the_next_block() {
    let mut queue = EventQueue::new(8);
    queue
        .push(4, "at the end of the first block")
        .expect("room");
    let mut calls = 0;
    queue.process(0, |_, _| calls += 1);
    queue.process(4, |range, events| {
        calls += 1;
        assert_eq!((range, events.len()), (0..4, 0));
    });
    assert_eq!(calls, 1);
    queue.push(1, "late").expect("room");
    let mut fired = Vec::new();
    queue.process(4, |range, events| {
        fired.extend(events.iter().map(|e| (range.start, e.frame, e.event)));
    });
    assert_eq!(
        fired,
        [(0, 4, "at the end of the first block"), (0, 4, "late")]
    );
    queue.push(100, "dropped by reset").expect("room");
    queue.reset();
    assert!(queue.is_empty());
    assert_eq!(queue.now(), 0);
}

// ---- 割り当てと横取り ----

#[test]
fn stealing_takes_the_earliest_released_voice_then_the_oldest_held_one() {
    let mut pool = VoicePool::new(3, Tag::default);
    on(&mut pool, 1, 1.0);
    on(&mut pool, 2, 10.0);
    on(&mut pool, 3, 100.0);
    assert_eq!((next(&mut pool), pool.steals()), (111.0, 0));

    // 2 を離してから 4 を鳴らす。1 のほうが古いが、余韻に入っている 2 が先に取られる。
    pool.note_off(key(2));
    on(&mut pool, 4, 1000.0);
    assert_eq!((next(&mut pool), pool.steals()), (1101.0, 1));

    // 余韻のものがなければ、いちばん先に発音した 1 が取られる。
    on(&mut pool, 5, 10_000.0);
    assert_eq!((next(&mut pool), pool.steals()), (11_100.0, 2));

    // 3、4 の順に離すと、先に離した 3 が取られる。
    pool.note_off(key(3));
    pool.note_off(key(4));
    on(&mut pool, 6, 100_000.0);
    assert_eq!((next(&mut pool), pool.steals()), (111_000.0, 3));

    // 取られたノートを離しても、取った側は止まらない。
    pool.note_off(key(1));
    pool.note_off(key(3));
    assert_eq!(next(&mut pool), 111_000.0);
    assert_eq!(pool.active_voices(), 3);
}

#[test]
fn free_voices_are_reused_before_anything_is_stolen() {
    let mut pool = VoicePool::new(2, Tag::default);
    on(&mut pool, 1, 1.0);
    on(&mut pool, 2, 10.0);
    pool.note_off(key(1));
    for _ in 0..TAIL {
        next(&mut pool);
    }
    assert_eq!(pool.active_voices(), 1);
    on(&mut pool, 3, 100.0);
    assert_eq!((next(&mut pool), pool.steals()), (110.0, 0));
}

#[test]
fn retriggering_a_held_key_releases_the_old_voice_and_one_note_off_ends_the_new_one() {
    let mut pool = VoicePool::new(4, Tag::default);
    on(&mut pool, 1, 1.0);
    on(&mut pool, 1, 10.0);
    // 古いほうは余韻、新しいほうは押さえたまま。
    assert_eq!(next(&mut pool), 11.0);
    for _ in 0..TAIL {
        next(&mut pool);
    }
    assert_eq!(next(&mut pool), 10.0);
    pool.note_off(key(1));
    for _ in 0..TAIL {
        next(&mut pool);
    }
    assert_eq!((next(&mut pool), pool.active_voices()), (0.0, 0));
}

#[test]
fn notes_on_different_channels_are_different_notes() {
    let mut pool = VoicePool::new(4, Tag::default);
    pool.note_on(NoteKey { channel: 0, id: 60 }, &NoteOn::new(1.0, 1.0));
    pool.note_on(NoteKey { channel: 1, id: 60 }, &NoteOn::new(10.0, 1.0));
    pool.note_off(NoteKey { channel: 1, id: 60 });
    for _ in 0..TAIL {
        next(&mut pool);
    }
    assert_eq!(next(&mut pool), 1.0);
}

#[test]
fn all_notes_off_lets_the_tails_ring_and_then_everything_is_silent() {
    let mut pool = VoicePool::new(4, Tag::default);
    on(&mut pool, 1, 1.0);
    on(&mut pool, 2, 10.0);
    pool.all_notes_off();
    assert_eq!(next(&mut pool), 11.0);
    for _ in 1..TAIL {
        assert_eq!(next(&mut pool), 11.0);
    }
    assert_eq!((next(&mut pool), pool.active_voices()), (0.0, 0));
}

#[test]
fn reset_silences_everything_at_once_and_forgets_the_last_pitch() {
    let mut pool = VoicePool::new(2, Previous::default);
    pool.note_on(key(1), &NoteOn::new(50.0, 1.0));
    pool.reset();
    let mut out = [0.0];
    pool.render(&(), &mut out);
    assert_eq!((out, pool.active_voices()), ([0.0], 0));
    pool.note_on(key(2), &NoteOn::new(62.0, 1.0));
    pool.render(&(), &mut out);
    assert_eq!(out, [-1.0]);
}

#[test]
fn a_note_released_in_the_frame_it_starts_still_ends() {
    let mut queue = EventQueue::new(8);
    let note = NoteOn::new(60.0, 1.0);
    queue
        .push(3, SynthEvent::NoteOn { key: key(1), note })
        .expect("room");
    queue
        .push(3, SynthEvent::NoteOff { key: key(1) })
        .expect("room");
    // 消音が先に並んでいても、あとから来た発音は鳴る (消音は前のノートに効く)。
    queue
        .push(40, SynthEvent::NoteOff { key: key(2) })
        .expect("room");
    queue
        .push(40, SynthEvent::NoteOn { key: key(2), note })
        .expect("room");
    queue
        .push(45, SynthEvent::NoteOff { key: key(2) })
        .expect("room");

    let mut pool = VoicePool::new(2, || SubtractiveVoice::new(SR));
    let mut params = SubtractiveParams {
        amp_envelope: AdsrParams::new(0.001, 0.01, 0.5, 0.001),
        ..SubtractiveParams::default()
    };
    let mut out = vec![0.0; 400];
    pool.process(&mut queue, &mut params, &mut out, |_, _, _| {});
    assert_eq!(pool.active_voices(), 0, "a note is stuck");
    assert!(
        out[..40].iter().all(|x| *x == 0.0),
        "released at level 0: no sound"
    );
    assert!(
        out[40..120].iter().any(|x| *x != 0.0),
        "the second note sounds"
    );
    assert!(out[200..].iter().all(|x| *x == 0.0));
}

#[test]
fn an_empty_pool_stays_silent() {
    let mut pool = VoicePool::new(0, Tag::default);
    on(&mut pool, 1, 1.0);
    pool.note_off(key(1));
    pool.all_notes_off();
    assert_eq!(
        (next(&mut pool), pool.capacity(), pool.steals()),
        (0.0, 0, 0)
    );
}

#[test]
fn a_stolen_voice_restarts_exactly_like_a_fresh_one() {
    let params = SubtractiveParams {
        noise_level: 0.3,
        ..SubtractiveParams::default()
    };
    let second = NoteOn {
        seed: 9,
        ..NoteOn::new(72.0, 0.8)
    };
    let mut used = VoicePool::new(1, || SubtractiveVoice::new(SR));
    used.note_on(key(1), &NoteOn::new(40.0, 1.0));
    used.render(&params, &mut vec![0.0; 5000]);
    used.note_on(key(2), &second);
    assert_eq!(used.steals(), 1);
    let mut fresh = VoicePool::new(1, || SubtractiveVoice::new(SR));
    fresh.note_on(key(2), &second);
    let (mut a, mut b) = (vec![0.0; 5000], vec![0.0; 5000]);
    used.render(&params, &mut a);
    fresh.render(&params, &mut b);
    assert_eq!(a, b);
}

/// 直前の音程を出力にする発音 (グライドの出発点が渡ってくることを確かめる)。
#[derive(Default)]
struct Previous(Option<f64>);

impl Voice for Previous {
    type Params = ();
    fn note_on(&mut self, _note: &NoteOn, previous_pitch: Option<f64>) {
        self.0 = Some(previous_pitch.unwrap_or(-1.0));
    }
    fn note_off(&mut self) {
        self.0 = None;
    }
    fn tick(&mut self, (): &()) -> f64 {
        self.0.unwrap_or(0.0)
    }
    fn is_active(&self) -> bool {
        self.0.is_some()
    }
}

#[test]
fn each_note_learns_the_pitch_of_the_note_before_it() {
    let mut pool = VoicePool::new(2, Previous::default);
    let mut out = [0.0];
    pool.note_on(key(1), &NoteOn::new(50.0, 1.0));
    pool.render(&(), &mut out);
    assert_eq!(out, [-1.0]);
    pool.note_off(key(1));
    pool.note_on(key(2), &NoteOn::new(62.0, 1.0));
    out = [0.0];
    pool.render(&(), &mut out);
    assert_eq!(out, [50.0]);
}

static TICKS: AtomicUsize = AtomicUsize::new(0);

/// `tick` が呼ばれた回数を数える発音。
#[derive(Default)]
struct Counted(Tag);

impl Voice for Counted {
    type Params = ();
    fn note_on(&mut self, note: &NoteOn, previous_pitch: Option<f64>) {
        self.0.note_on(note, previous_pitch);
    }
    fn note_off(&mut self) {
        self.0.note_off();
    }
    fn tick(&mut self, (): &()) -> f64 {
        TICKS.fetch_add(1, Ordering::Relaxed);
        self.0.tick(&())
    }
    fn is_active(&self) -> bool {
        self.0.is_active()
    }
}

/// 1 フレームの手間は、鳴っている発音の数に比例する。容量や、これまでに鳴らしたノートの数にはよらない。
#[test]
fn rendering_only_touches_voices_that_are_sounding() {
    let mut pool = VoicePool::new(256, Counted::default);
    let mut out = vec![0.0; 1000];
    // 4096 個のノートを鳴らし終えたあと (クリップのノート数の上限)。
    for id in 0..4096 {
        pool.note_on(key(id), &NoteOn::new(1.0, 1.0));
        pool.note_off(key(id));
        pool.render(&(), &mut out[..TAIL as usize]);
    }
    assert_eq!(pool.active_voices(), 0);
    TICKS.store(0, Ordering::Relaxed);
    pool.render(&(), &mut out);
    assert_eq!(TICKS.load(Ordering::Relaxed), 0, "idle voices were ticked");
    for id in 0..3 {
        pool.note_on(key(id), &NoteOn::new(1.0, 1.0));
    }
    pool.render(&(), &mut out);
    assert_eq!(TICKS.load(Ordering::Relaxed), 3 * out.len());
    pool.all_notes_off();
    pool.render(&(), &mut out);
    assert_eq!(
        TICKS.load(Ordering::Relaxed),
        3 * out.len() + 3 * TAIL as usize,
        "voices were ticked after they ended"
    );
}

// ---- でたらめなイベント列での性質 ----

#[derive(Debug, Clone, Copy)]
enum Action {
    On { id: u32, pitch: f64, velocity: f64 },
    Off { id: u32 },
    AllOff,
    Param(f64),
}

fn actions(max: usize) -> impl Strategy<Value = Vec<(usize, Action)>> {
    let action = prop_oneof![
        6 => (0u32..6, 24.0..108.0f64, 0.0..=1.0f64)
            .prop_map(|(id, pitch, velocity)| Action::On { id, pitch, velocity }),
        4 => (0u32..6).prop_map(|id| Action::Off { id }),
        1 => Just(Action::AllOff),
        2 => (-1.0..1.0f64).prop_map(Action::Param),
    ];
    // フレームの幅を狭くして、同じフレームに重なるイベントを多くする。
    let frame = prop_oneof![0..FRAMES, (0..FRAMES / 100).prop_map(|f| f * 100)];
    prop::collection::vec((frame, action), 0..max).prop_map(|mut events| {
        events.sort_by_key(|(frame, _)| *frame);
        events
    })
}

fn event(index: usize, action: Action) -> SynthEvent {
    match action {
        Action::On {
            id,
            pitch,
            velocity,
        } => SynthEvent::NoteOn {
            key: key(id),
            note: NoteOn {
                pitch,
                velocity,
                seed: index as u64,
                sub_frame: velocity * 0.99,
                gate_seconds: (id % 2 == 0).then_some(velocity * 0.02),
            },
        },
        Action::Off { id } => SynthEvent::NoteOff { key: key(id) },
        Action::AllOff => SynthEvent::AllNotesOff,
        Action::Param(value) => SynthEvent::Param { id: 0, value },
    }
}

/// `blocks` の切り方で鳴らす。イベントは、それが入るブロックの直前に待ち行列へ入れる (実際の使い方と同じ)。
fn run<V: Voice>(
    capacity: usize,
    make: impl FnMut() -> V,
    mut params: V::Params,
    on_param: impl Fn(&mut V::Params, f64) + Copy,
    actions: &[(usize, Action)],
    blocks: &[usize],
) -> (Vec<f64>, u64, usize)
where
    V::Params: Clone,
{
    let mut pool = VoicePool::new(capacity, make);
    let mut queue = EventQueue::new(actions.len());
    let mut out = vec![0.0; blocks.iter().sum()];
    let mut pending = actions.iter().enumerate().peekable();
    let mut start = 0;
    let mut most = 0;
    for block in blocks {
        while let Some((index, (frame, action))) = pending.next_if(|(_, (f, _))| *f < start + block)
        {
            queue
                .push(*frame as u64, event(index, *action))
                .expect("room");
        }
        pool.process(
            &mut queue,
            &mut params,
            &mut out[start..start + block],
            |params, _, value| on_param(params, value),
        );
        most = most.max(pool.active_voices());
        start += block;
    }
    (out, pool.steals(), most)
}

/// 1 ブロックで鳴らしたときと、`blocks` で切って鳴らしたときで、出力と横取りの回数が同じ。
fn assert_partition_invariant<V: Voice>(
    make: impl Fn() -> V + Copy,
    params: &V::Params,
    on_param: impl Fn(&mut V::Params, f64) + Copy,
    actions: &[(usize, Action)],
    blocks: &[usize],
) -> Result<(), TestCaseError>
where
    V::Params: Clone,
{
    let whole = run(3, make, params.clone(), on_param, actions, &[FRAMES]);
    let split = run(3, make, params.clone(), on_param, actions, blocks);
    prop_assert!(whole.0.iter().all(|x| x.is_finite()));
    prop_assert_eq!(whole.1, split.1, "steal counts differ");
    let first = whole.0.iter().zip(&split.0).position(|(a, b)| a != b);
    prop_assert_eq!(first, None, "outputs differ from this frame on");
    Ok(())
}

/// 状態を持つ処理をひととおり使う音色。
fn busy_patches() -> [SubtractiveParams; 3] {
    let base = SubtractiveParams {
        amp_envelope: AdsrParams::new(0.003, 0.01, 0.6, 0.008),
        filter_envelope: AdsrParams::new(0.001, 0.015, 0.3, 0.004),
        noise_level: 0.2,
        ..SubtractiveParams::default()
    };
    let mut ladder = SubtractiveParams {
        glide_seconds: 0.01,
        noise_color: NoiseColor::Pink,
        ..base
    };
    ladder.filter.kind = FilterKind::Ladder;
    ladder.filter.resonance = 1.0;
    ladder.filter.drive = 4.0;
    ladder.osc[0].waveform = Waveform::Square;
    ladder.osc[1].waveform = Waveform::Triangle;
    ladder.osc[1].pulse_width = 0.2;
    let mut highpass = base;
    highpass.filter.kind = FilterKind::Highpass;
    highpass.filter.key_track = 1.0;
    highpass.osc[1].waveform = Waveform::Sine;
    highpass.osc[1].semitones = 7.0;
    [base, ladder, highpass]
}

fn busy_fm() -> FmParams {
    let mut params = FmParams {
        algorithm: FmAlgorithm::Pairs,
        operators: 4,
        ..FmParams::default()
    };
    for (index, operator) in params.operator.iter_mut().enumerate() {
        operator.ratio = [1.0, 2.0, 0.5, 7.0][index];
        operator.feedback = 0.3;
        operator.envelope = AdsrParams::new(0.002, 0.01, 0.5, 0.006);
    }
    params
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn the_subtractive_voice_does_not_depend_on_the_block_partition(
        actions in actions(40),
        blocks in partition(),
        patch in 0usize..3,
    ) {
        assert_partition_invariant(
            || SubtractiveVoice::new(SR),
            &busy_patches()[patch],
            |params, value| params.pitch_bend = value * 12.0,
            &actions,
            &blocks,
        )?;
    }

    #[test]
    fn the_fm_voice_does_not_depend_on_the_block_partition(
        actions in actions(40),
        blocks in partition(),
    ) {
        assert_partition_invariant(
            || FmVoice::new(SR),
            &busy_fm(),
            |params, value| params.pitch_bend = value * 12.0,
            &actions,
            &blocks,
        )?;
    }

    #[test]
    fn the_legacy_voices_do_not_depend_on_the_block_partition(
        actions in actions(40),
        blocks in partition(),
    ) {
        assert_partition_invariant(|| LegacySaw::new(SR), &(), |(), _| {}, &actions, &blocks)?;
        assert_partition_invariant(|| LegacyKick::new(SR), &(), |(), _| {}, &actions, &blocks)?;
        assert_partition_invariant(|| LegacyHat::new(SR), &(), |(), _| {}, &actions, &blocks)?;
    }

    /// 発音 1 つが 1 フレームに `pitch` (ここでは 1) を出すので、出力がそのまま鳴っている数になる。
    #[test]
    fn never_more_voices_than_the_capacity_are_sounding(
        actions in actions(80),
        blocks in partition(),
        capacity in 0usize..5,
    ) {
        let ones: Vec<(usize, Action)> = actions
            .iter()
            .map(|(frame, action)| match action {
                Action::On { id, velocity, .. } => {
                    (*frame, Action::On { id: *id, pitch: 1.0, velocity: *velocity })
                }
                other => (*frame, *other),
            })
            .collect();
        let (out, steals, most) = run(capacity, Tag::default, (), |(), _| {}, &ones, &blocks);
        prop_assert!(most <= capacity);
        prop_assert!(out.iter().all(|count| *count <= capacity as f64));
        let whole = run(capacity, Tag::default, (), |(), _| {}, &ones, &[FRAMES]);
        prop_assert_eq!((out, steals), (whole.0, whole.1));
    }

    /// 押さえたノートをすべて離せば、余韻の長さだけ待ったあとは何も鳴っていない。
    #[test]
    fn every_note_ends_once_it_is_released(
        actions in actions(60),
        blocks in partition(),
        capacity in 1usize..5,
        release_all_at_once in any::<bool>(),
    ) {
        let mut pool = VoicePool::new(capacity, || SubtractiveVoice::new(SR));
        let mut queue = EventQueue::new(actions.len() + 8);
        for (index, (frame, action)) in actions.iter().enumerate() {
            queue.push(*frame as u64, event(index, *action)).expect("room");
        }
        if release_all_at_once {
            queue.push(FRAMES as u64, SynthEvent::AllNotesOff).expect("room");
        } else {
            for id in 0..6 {
                queue.push(FRAMES as u64, SynthEvent::NoteOff { key: key(id) }).expect("room");
            }
        }
        let mut params = SubtractiveParams {
            amp_envelope: AdsrParams::new(0.003, 0.01, 0.6, 0.008),
            filter: FilterParams {
                cutoff_hz: MAX_FILTER_HZ,
                ..SubtractiveParams::default().filter
            },
            ..SubtractiveParams::default()
        };
        for block in &blocks {
            let mut out = vec![0.0; *block];
            pool.process(&mut queue, &mut params, &mut out, |_, _, _| {});
        }
        // リリースは 8 ms (384 フレーム)。
        let mut tail = vec![0.0; 400];
        pool.process(&mut queue, &mut params, &mut tail, |_, _, _| {});
        prop_assert_eq!(pool.active_voices(), 0, "a note is stuck");
        let mut silence = vec![0.0; 256];
        pool.process(&mut queue, &mut params, &mut silence, |_, _, _| {});
        prop_assert!(silence.iter().all(|x| *x == 0.0));
    }
}

// ---- 範囲の中のどんな設定でも、出力は有限 ----

/// 範囲の両端が出やすい値。
fn ranged(low: f64, high: f64) -> BoxedStrategy<f64> {
    prop_oneof![2 => low..=high, 1 => Just(low), 1 => Just(high)].boxed()
}

fn envelope() -> BoxedStrategy<AdsrParams> {
    let seconds =
        || prop_oneof![3 => 0.0..0.05f64, 1 => Just(0.0), 1 => Just(MAX_ENVELOPE_SECONDS)];
    (seconds(), seconds(), ranged(0.0, 1.0), seconds())
        .prop_map(|(attack, decay, sustain, release)| {
            AdsrParams::new(attack, decay, sustain, release)
        })
        .boxed()
}

fn osc_params() -> BoxedStrategy<OscParams> {
    (
        prop::sample::select(vec![
            Waveform::Sine,
            Waveform::Saw,
            Waveform::Square,
            Waveform::Triangle,
        ]),
        ranged(0.0, MAX_LEVEL),
        ranged(-MAX_OSC_SEMITONES, MAX_OSC_SEMITONES),
        ranged(-MAX_OSC_DETUNE_CENTS, MAX_OSC_DETUNE_CENTS),
        ranged(MIN_PULSE_WIDTH, MAX_PULSE_WIDTH),
    )
        .prop_map(
            |(waveform, level, semitones, detune_cents, pulse_width)| OscParams {
                waveform,
                level,
                semitones,
                detune_cents,
                pulse_width,
            },
        )
        .boxed()
}

fn filter_params() -> BoxedStrategy<FilterParams> {
    (
        prop::sample::select(vec![
            FilterKind::Lowpass,
            FilterKind::Bandpass,
            FilterKind::Highpass,
            FilterKind::Ladder,
        ]),
        ranged(MIN_FILTER_HZ, MAX_FILTER_HZ),
        ranged(0.0, 1.0),
        ranged(MIN_LADDER_DRIVE, MAX_LADDER_DRIVE),
        ranged(-MAX_FILTER_ENV_SEMITONES, MAX_FILTER_ENV_SEMITONES),
        ranged(0.0, MAX_KEY_TRACK),
    )
        .prop_map(
            |(kind, cutoff_hz, resonance, drive, envelope_semitones, key_track)| FilterParams {
                kind,
                cutoff_hz,
                resonance,
                drive,
                envelope_semitones,
                key_track,
            },
        )
        .boxed()
}

fn subtractive_params() -> BoxedStrategy<SubtractiveParams> {
    (
        [osc_params(), osc_params()],
        ranged(0.0, MAX_LEVEL),
        prop::sample::select(vec![NoiseColor::White, NoiseColor::Pink]),
        filter_params(),
        [envelope(), envelope()],
        ranged(-MAX_PITCH_BEND, MAX_PITCH_BEND),
        ranged(0.0, MAX_GLIDE_SECONDS),
        ranged(0.0, MAX_LEVEL),
    )
        .prop_map(
            |(
                osc,
                noise_level,
                noise_color,
                filter,
                envelopes,
                pitch_bend,
                glide_seconds,
                gain,
            )| {
                SubtractiveParams {
                    osc,
                    noise_level,
                    noise_color,
                    filter,
                    amp_envelope: envelopes[0],
                    filter_envelope: envelopes[1],
                    pitch_bend,
                    glide_seconds,
                    gain,
                }
            },
        )
        .boxed()
}

fn fm_params() -> BoxedStrategy<FmParams> {
    let operator = || {
        (
            ranged(0.0, MAX_FM_RATIO),
            ranged(0.0, 1.0),
            ranged(0.0, 1.0),
            envelope(),
        )
            .prop_map(|(ratio, level, feedback, envelope)| FmOperatorParams {
                ratio,
                level,
                feedback,
                envelope,
            })
            .boxed()
    };
    (
        prop::sample::select(vec![
            FmAlgorithm::Stack,
            FmAlgorithm::Pairs,
            FmAlgorithm::Fan,
            FmAlgorithm::Spread,
            FmAlgorithm::Parallel,
        ]),
        MIN_FM_OPERATORS..=MAX_FM_OPERATORS,
        [operator(), operator(), operator(), operator()],
        ranged(-MAX_PITCH_BEND, MAX_PITCH_BEND),
        ranged(0.0, MAX_LEVEL),
    )
        .prop_map(
            |(algorithm, operators, operator, pitch_bend, gain)| FmParams {
                algorithm,
                operators,
                operator,
                pitch_bend,
                gain,
            },
        )
        .boxed()
}

/// 音程と強さも範囲の端まで使うイベント列。
fn extreme_actions() -> impl Strategy<Value = Vec<(usize, Action)>> {
    (
        actions(30),
        prop::collection::vec((ranged(MIN_PITCH, MAX_PITCH), ranged(0.0, 1.0)), 30),
    )
        .prop_map(|(mut actions, notes)| {
            for ((_, action), (new_pitch, new_velocity)) in actions.iter_mut().zip(notes) {
                if let Action::On {
                    pitch, velocity, ..
                } = action
                {
                    (*pitch, *velocity) = (new_pitch, new_velocity);
                }
            }
            actions
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn the_subtractive_voice_is_finite_for_any_in_range_settings(
        params in subtractive_params(),
        other in subtractive_params(),
        actions in extreme_actions(),
        sample_rate in prop::sample::select(vec![8_000.0, 44_100.0, 48_000.0, 192_000.0]),
    ) {
        // 設定の変更イベントが来るたびに、2 つの音色を入れ替える (鳴っている途中で全項目が飛ぶ)。
        let patches = [params, other];
        let swap = |current: &mut SubtractiveParams, _: f64| {
            *current = if *current == patches[0] { patches[1] } else { patches[0] };
        };
        let make = || SubtractiveVoice::new(sample_rate);
        let (out, _, _) = run(4, make, params, swap, &actions, &[FRAMES]);
        let worst = out.iter().fold(0.0f64, |m, x| if x.is_finite() { m.max(x.abs()) } else { f64::INFINITY });
        prop_assert!(worst.is_finite(), "non-finite output");
    }

    #[test]
    fn the_fm_voice_is_finite_and_bounded_for_any_in_range_settings(
        params in fm_params(),
        other in fm_params(),
        actions in extreme_actions(),
        sample_rate in prop::sample::select(vec![8_000.0, 44_100.0, 48_000.0, 192_000.0]),
    ) {
        let patches = [params, other];
        let swap = |current: &mut FmParams, _: f64| {
            *current = if *current == patches[0] { patches[1] } else { patches[0] };
        };
        let (out, _, _) = run(4, || FmVoice::new(sample_rate), params, swap, &actions, &[FRAMES]);
        // 音になるオペレーターは 4 つまで、発音は 4 つ、音量は MAX_LEVEL まで。
        let bound = 4.0 * MAX_FM_OPERATORS as f64 * MAX_LEVEL;
        prop_assert!(out.iter().all(|x| x.is_finite() && x.abs() <= bound));
    }
}
