//! 発音と消音が起きるフレームを、エンジンの部品を 1 つも使わない計算 (ここに書いた式) と比べる。
//!
//! `tests/scheduler.rs` の期待値 (`timeline::EventBuffer`) は、時計 (`timeline`) を走査と分け合っているので、
//! そこに共通の誤りがあると、どちらも同じように間違えて一致してしまう。
//! ここの期待値は、契約 (`timeline.rs` の先頭、`time.rs`) だけから、フレームごとに直接求める:
//!
//! - 拍と tick、フレームと tick の対応は、整数の掛け算と割り算で (`aoto_core` の時計を使わない)。
//! - ノートがどのフレームで発音し、消音するかは、ループの回をすべて数えて (索引もイベントの列も使わない)。
//!
//! 比べるのは、ブロックを 1 つ書くたびの、エンジンが押さえている発音 (どのノートか) と、始めた発音・離した発音の数。
//! 波形を同じように式と比べるのは `tests/voices.rs` (こちらは、発音が上限を超えない例で)。
//!
//! 見るのは、決まった意地の悪い例: 999 BPM・48 kHz、1/480 拍 (約 6 フレーム) のループに、ループいっぱいのノート、
//! 1 フレームに満たないノート、ループの終わりを越えるノート、1e-12 拍のノートを混ぜたもの。
//! 10 フレームを、切り方 512 通りすべてで書き出す (ブロックの境ちょうどのイベントを、どの境でも通る)。
//! 音は、どの切り方でも 1 ビットも違わない。
//!
//! 落ちたら: 契約を意図して変えたのなら、ここの式も合わせる。そうでなければ、走査か時計か発音プールの側を直す。

#![cfg(test)]

use aoto_core::{Command, Generation, Instrument, NoteId, ParamId, Session};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;

const RATE: u32 = 48_000;
const BPM: u32 = 999;
/// 1 拍の tick 数 (`aoto_core::TICKS_PER_BEAT` と同じ値を、ここに書く)。
const TICKS_PER_BEAT: u128 = 9_676_800;
const LOOP_BEATS: f64 = 1.0 / 480.0;
const GAIN_DB: f32 = -3.0;
const VELOCITY: u8 = 100;

/// (位置, 長さ)。拍。1 フレームは約 0.000347 拍 (3,356.64 tick)、ループは 20,160 tick。
fn notes() -> Vec<(f64, f64)> {
    let whole = LOOP_BEATS;
    vec![
        // ループいっぱい。
        (0.0, whole),
        // 1 フレームに満たない長さ。フレームの境をまたぐものと、またがないもの。
        (whole * 0.10, 0.000_3),
        (whole * 0.30, 0.000_3),
        (whole * 0.55, 0.000_2),
        (whole * 0.70, 0.000_05),
        // 1 フレームより少し長い。
        (whole * 0.20, 0.000_5),
        // ループの終わりを越える (終わりで切れる)。
        (whole * 0.75, 8.0),
        (whole * 0.999, 1.0),
        // 1 tick に満たない (1 tick 鳴る)。
        (0.0, 1e-12),
        (whole * 0.5, 1e-12),
        // 同じ位置に重なるもの。
        (whole * 0.30, 0.000_3),
        // 位置が、ループの終わりの tick に丸まる (ループの外なので、鳴らない)。
        (whole * 0.999_999_999_999, 0.001),
    ]
}

fn pitch(index: usize) -> u8 {
    40 + u8::try_from(index * 5 % 40).expect("pitch")
}

fn session() -> Session {
    let mut session = Session::default();
    let mut commands = vec![
        Command::TrackAdd {
            name: "Hat".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Clip".to_owned(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: LOOP_BEATS,
        },
        Command::tune(1, ParamId::Instrument, Instrument::Hat),
        Command::tune(1, ParamId::GainDb, GAIN_DB),
        Command::TempoSet {
            bpm: f64::from(BPM),
        },
    ];
    for (index, (start, length)) in notes().into_iter().enumerate() {
        commands.push(Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: pitch(index),
            start,
            length,
            velocity: VELOCITY,
        });
    }
    commands.push(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    for command in &commands {
        session.dispatch(command).expect("setup");
    }
    session
}

/// 契約: フレームの頭の拍は、tick に切り捨てる。
fn tick_at(frame: u64) -> u128 {
    u128::from(frame) * u128::from(BPM) * TICKS_PER_BEAT / (60 * u128::from(RATE))
}

/// 契約: 拍 `tick` のイベントは、`tick_at(f) <= tick` を満たす最後のフレーム `f` で起きる。
fn frame_of(tick: u128) -> u64 {
    let mut frame =
        u64::try_from(tick * 60 * u128::from(RATE) / (u128::from(BPM) * TICKS_PER_BEAT))
            .expect("frame");
    while tick_at(frame) > tick {
        frame -= 1;
    }
    while tick_at(frame + 1) <= tick {
        frame += 1;
    }
    frame
}

/// 契約: 浮動小数の拍は、いちばん近い tick にする。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ここで使う値は、小さな正の数だけ"
)]
fn ticks(beats: f64) -> u128 {
    (beats * TICKS_PER_BEAT as f64).round() as u128
}

/// フレーム `end` の手前までのイベントをすべて済ませた時点の、(押さえているノートの添字, 始めた発音の数, 離した発音の数)。
/// 発音するのは、発音のフレームと消音のフレームが違うノートだけ。エンジンを使わずに求める。
fn expected(end: u64) -> (Vec<usize>, u64, u64) {
    let length = ticks(LOOP_BEATS).max(TICKS_PER_BEAT / 480);
    let (mut held, mut started, mut released) = (Vec::new(), 0, 0);
    for (index, (start, note_length)) in notes().into_iter().enumerate() {
        let start = ticks(start);
        if start >= length {
            continue;
        }
        let note_end = (start + ticks(note_length).max(1)).min(length);
        for iteration in 0..=tick_at(end) / length {
            let on = frame_of(iteration * length + start);
            let off = frame_of(iteration * length + note_end);
            if on == off || on >= end {
                continue;
            }
            started += 1;
            if off < end {
                released += 1;
            } else {
                held.push(index);
            }
        }
    }
    held.sort_unstable();
    (held, started, released)
}

/// 10 フレームの切り方。`cuts` の下から `i` 番めの bit が立っていれば、フレーム `i + 1` の前で切る。
fn partition(cuts: u32) -> Vec<usize> {
    let mut blocks = vec![0usize];
    for frame in 0..10u32 {
        if frame > 0 && cuts & (1 << (frame - 1)) != 0 {
            blocks.push(0);
        }
        *blocks.last_mut().expect("a block") += 1;
    }
    blocks
}

#[test]
fn every_partition_of_the_adversarial_clip_matches_an_oracle_that_shares_no_engine_code() {
    let session = session();
    let ids: Vec<NoteId> = session.project().tracks[0].clips[0]
        .as_ref()
        .expect("clip")
        .notes()
        .iter()
        .map(|note| note.id)
        .collect();
    let plan = RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        RATE,
    );
    assert_eq!(
        plan.clips().next().expect("clip").note_count(),
        notes().len()
    );
    let mut whole = vec![0.0f32; 20];
    Engine::new(RATE).render(&plan, &mut whole);
    let whole: Vec<u32> = whole.iter().map(|sample| sample.to_bits()).collect();
    assert!(whole.iter().filter(|bits| **bits != 0).count() >= 12);
    let (_, started, released) = expected(10);
    assert!(
        started >= 10 && released >= 8,
        "10 フレームのあいだに、発音も消音も何度も起きる例のはず ({started} / {released})"
    );
    let mut checked = 0usize;
    for cuts in 0..512u32 {
        let mut engine = Engine::new(RATE);
        let plan = plan.clone();
        let mut actual = Vec::with_capacity(20);
        let mut end = 0u64;
        for frames in partition(cuts) {
            let mut block = vec![0.0f32; frames * 2];
            engine.render(&plan, &mut block);
            actual.extend(block.iter().map(|sample| sample.to_bits()));
            end += frames as u64;
            let mut held: Vec<usize> = engine
                .held()
                .map(|(_, _, note)| ids.iter().position(|id| *id == note).expect("a note"))
                .collect();
            held.sort_unstable();
            let census = engine.census();
            assert_eq!(
                (held, census.started, census.released),
                expected(end),
                "フレーム {end} まで、切り方 {cuts:#011b}"
            );
            assert_eq!(census.stolen + census.rejected, 0);
            checked += 1;
        }
        assert_eq!(actual, whole, "切り方 {cuts:#011b}");
    }
    assert_eq!(checked, 512 + 9 * 256);
}

/// 切り方の数え方そのもの: 512 通りは、どれも 10 フレームで、互いに違う。
#[test]
fn the_512_partitions_are_all_different_and_all_ten_frames_long() {
    let all: std::collections::BTreeSet<Vec<usize>> = (0..512).map(partition).collect();
    assert_eq!(all.len(), 512);
    assert!(all.iter().all(|blocks| blocks.iter().sum::<usize>() == 10));
    assert!(all.contains(&vec![10]) && all.contains(&vec![1; 10]));
}
