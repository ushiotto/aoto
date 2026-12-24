//! 計画を通した音を、エンジンの部品を 1 つも使わない計算 (ここに書いた式) と 1 ビットずつ比べる。
//!
//! `tests/plan.rs` の期待値 (`Engine::render_reference`) は、時計 (`timeline`)・状態の片づけ・声の合成を
//! 計画を使う側と分け合っているので、そこに共通の誤りがあると、どちらも同じように間違えて一致してしまう。
//! ここの期待値は、契約 (`timeline.rs` の先頭、`time.rs`) と音源の式だけから、フレームごとに直接求める:
//!
//! - 拍と tick、フレームと tick の対応は、整数の掛け算と割り算で (`aoto_core` の時計を使わない)。
//! - ノートがどのフレームで鳴っているかは、ループの回をすべて数えて (索引もイベントの列も使わない)。
//! - ハイハットの波形は、式をここに書き写して。
//!
//! 見るのは、決まった意地の悪い例: 999 BPM・48 kHz、1/480 拍 (約 6 フレーム) のループに、ループいっぱいのノート、
//! 1 フレームに満たないノート、ループの終わりを越えるノート、1e-12 拍のノートを混ぜたもの。
//! 10 フレームを、切り方 512 通りすべてで書き出す。
//!
//! 落ちたら: 式を変えた (音源を意図して変えた) のなら、ここの式も合わせる。そうでなければ、計画か時計の側を直す。

#![cfg(test)]

use aoto_core::{Command, Generation, Instrument, SampleFrame, Session};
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
        Command::TrackSetInstrument {
            track: 1.into(),
            instrument: Instrument::Hat,
        },
        Command::TrackSetGain {
            track: 1.into(),
            db: GAIN_DB,
        },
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

/// 位置 `n` だけで決まる白色雑音 (splitmix64)。
fn white(n: u64, seed: u64) -> f64 {
    let mut z = n
        .wrapping_add(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93))
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

/// ハイハット 1 音の、発音から `age` フレームめの値。`span` は、発音から消音までのフレーム数。
fn hat(pitch: u8, index: usize, age: u64, span: u64) -> f64 {
    const PARTIALS: [f64; 6] = [2490.0, 3170.0, 4150.0, 5230.0, 6540.0, 8150.0];
    let rate = f64::from(RATE);
    let t = age as f64 / rate;
    let scale = 2f64.powf((f64::from(pitch) - 60.0) / 12.0);
    let mut metal = 0.0;
    for partial in PARTIALS {
        metal += if (t * partial * scale).fract() < 0.5 {
            1.0
        } else {
            -1.0
        };
    }
    let seed = index as u64;
    let hiss = (white(age, seed) - white(age.wrapping_sub(1), seed)) * 0.5;
    let decay = (span as f64 / rate / 4.0).clamp(0.005, 0.5);
    (metal / 6.0 * 0.5 + hiss * 0.5) * (-t / decay).exp() * 0.3
}

/// フレーム `frame` の出力 (片方のチャンネル)。エンジンを使わずに求める。
fn expected(frame: u64) -> f32 {
    let rate = f64::from(RATE);
    let length = ticks(LOOP_BEATS).max(TICKS_PER_BEAT / 480);
    let mut dry = 0.0f64;
    // ノートの並び順に足す。
    for (index, (start, note_length)) in notes().into_iter().enumerate() {
        let start = ticks(start);
        if start >= length {
            continue;
        }
        let end = (start + ticks(note_length).max(1)).min(length);
        // このフレームで鳴っているのは、発音のフレーム <= frame < 消音のフレーム の回 (あっても 1 つ)。
        let last = tick_at(frame + 1) / length;
        for iteration in last.saturating_sub(2)..=last {
            let on = frame_of(iteration * length + start);
            let off = frame_of(iteration * length + end);
            if on <= frame && frame < off {
                let (age, left) = (frame - on, off - frame);
                let release = (left as f64 / rate / 0.005).min(1.0);
                let velocity = f64::from(VELOCITY) / 127.0;
                dry += release * velocity * hat(pitch(index), index, age, off - on);
            }
        }
    }
    let gain = 10f64.powf(f64::from(GAIN_DB) / 20.0);
    #[expect(clippy::cast_possible_truncation, reason = "出力は f32 と決まっている")]
    let sample = (dry * gain) as f32;
    0.0f32 + sample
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
    let mut heard = 0usize;
    for start in [0u64, 4, 6, 7] {
        let oracle: Vec<u32> = (start..start + 10)
            .flat_map(|frame| {
                let bits = expected(frame).to_bits();
                [bits, bits]
            })
            .collect();
        heard += oracle.iter().filter(|bits| **bits != 0).count();
        for cuts in 0..512u32 {
            let mut engine = Engine::new(RATE);
            engine.locate(SampleFrame::new(start));
            let mut actual = Vec::with_capacity(20);
            for frames in partition(cuts) {
                let mut block = vec![0.0f32; frames * 2];
                engine.render(&plan, &mut block);
                actual.extend(block.iter().map(|sample| sample.to_bits()));
            }
            assert_eq!(
                actual, oracle,
                "フレーム {start} から 10 フレーム、切り方 {cuts:#011b}"
            );
        }
    }
    assert!(
        heard > 40,
        "ほとんどのフレームで音が出ているはず ({heard} / 80)"
    );
}

/// 切り方の数え方そのもの: 512 通りは、どれも 10 フレームで、互いに違う。
#[test]
fn the_512_partitions_are_all_different_and_all_ten_frames_long() {
    let all: std::collections::BTreeSet<Vec<usize>> = (0..512).map(partition).collect();
    assert_eq!(all.len(), 512);
    assert!(all.iter().all(|blocks| blocks.iter().sum::<usize>() == 10));
    assert!(all.contains(&vec![10]) && all.contains(&vec![1; 10]));
}
