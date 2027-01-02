//! 発音プール (`aoto_engine::voices`) を、エンジンを通して確かめる。決まりは、モジュール先頭のコメント。
//!
//! - 音とイベントのフレームは、エンジンの部品を使わない式 ([`oracle`]) と比べる。
//! - 鳴りっぱなしの発音がないことは、`Project` を直接読む別の計算 ([`should_sound`]) と比べる。
//!
//! 落ちたら、テストの期待値ではなくエンジンの側を直す。音を意図して変えたのなら、[`oracle`] の式も合わせる。

#![cfg(test)]

use aoto_core::strategies::any_command;
use aoto_core::{
    Beats, Bpm, Clip, Command, DeviceKind, DeviceSettings, Filter, FollowDeed, FollowUnit,
    Generation, Instrument, LaunchAction, LaunchQuantize, NoteId, ParamId, Project, Runtime,
    SampleFrame, SampleRate, Session, MAX_EFFECTS_PER_TRACK, MAX_NOTES_PER_CLIP, TICKS_PER_BEAT,
};
use aoto_engine::chain::{self, TailBound};
use aoto_engine::launch::Lane;
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::timeline::{Timeline, MIN_LOOP};
use aoto_engine::voices::{RELEASE_SECONDS, STEAL_FADE_SECONDS, VOICES_PER_TRACK};
use aoto_engine::Engine;
use proptest::prelude::*;

const SR: u32 = 48_000;
const RATES: [u32; 4] = [8_000, 44_100, 48_000, 96_000];
const INSTRUMENTS: [Instrument; 6] = [
    Instrument::Saw,
    Instrument::Kick,
    Instrument::Hat,
    Instrument::Fm,
    Instrument::Wavetable,
    Instrument::Analog,
];
/// どのフレームの音も式で書けるもの。アナログは、フィルターが前の音を覚えているので、書けない (`tests/analog.rs`)。
const BY_FORMULA: &[Instrument] = INSTRUMENTS.split_at(5).0;

/// まだ ID のないノート (pitch、start、length、velocity)。
type NoteSpec = (u8, f64, f64, u8);

/// 1 トラックに 1 クリップを置いて鳴らす。
fn session(instrument: Instrument, tempo: f64, length: f64, notes: &[NoteSpec]) -> Session {
    let mut commands = vec![
        Command::TrackAdd {
            name: "Voice".to_owned(),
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
            beats: length,
        },
        Command::tune(1, ParamId::Instrument, instrument),
        Command::TempoSet { bpm: tempo },
    ];
    commands.extend(
        notes
            .iter()
            .map(|&(pitch, start, length, velocity)| Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch,
                start,
                length,
                velocity,
            }),
    );
    commands.push(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    let mut session = Session::default();
    for command in &commands {
        session.dispatch(command).expect("setup");
    }
    session
}

fn edited(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    for command in commands {
        session.dispatch(command).expect("edit");
    }
    session
}

fn plan_at(session: &Session, rate: u32) -> RenderPlan {
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        rate,
    )
}

fn plan(session: &Session) -> RenderPlan {
    plan_at(session, SR)
}

/// 次の `frames` フレームの、左チャンネル。
fn render(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; frames * 2];
    // 1 つの計画を、いくつものエンジンで鳴らす: 写しを渡す (エフェクトの置き場は、1 つのエンジンしか受け取れない)。
    engine.render(&plan.clone(), &mut out);
    assert!(
        out.chunks(2)
            .all(|frame| frame[0].to_bits() == frame[1].to_bits()),
        "左右は同じ"
    );
    out.iter().step_by(2).copied().collect()
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

fn clip_of(session: &Session) -> &Clip {
    session.project().tracks[0].clips[0].as_ref().expect("clip")
}

fn note_ids(session: &Session) -> Vec<NoteId> {
    clip_of(session)
        .notes()
        .iter()
        .map(|note| note.id)
        .collect()
}

fn held(engine: &Engine) -> Vec<NoteId> {
    let mut held: Vec<NoteId> = engine.held().map(|(_, _, note)| note).collect();
    held.sort_unstable();
    held
}

/// 0 以上の値の整数部分。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ここで使う値は、小さな正の数だけ"
)]
fn whole(x: f64) -> usize {
    x as usize
}

fn release_frames(rate: u32) -> usize {
    whole((RELEASE_SECONDS * f64::from(rate)).round())
}

fn fade_frames(rate: u32) -> usize {
    whole((STEAL_FADE_SECONDS * f64::from(rate)).round()).max(1)
}

/// `total` フレームを、`sizes` を順に使って切る (足りなければ繰り返す)。
fn partition(total: usize, sizes: &[usize]) -> Vec<usize> {
    let mut blocks = Vec::new();
    let mut left = total;
    for size in sizes.iter().cycle() {
        if left == 0 {
            break;
        }
        let size = (*size).min(left);
        blocks.push(size);
        left -= size;
    }
    blocks
}

/// エンジンの部品を 1 つも使わずに、1 トラックの音を求める。発音は、発音からの経過フレームの式で書く
/// (エンジンは 1 フレームずつ足し込む)。発音が [`VOICES_PER_TRACK`] を超えない例にだけ使う。
mod oracle {
    use super::NoteSpec;

    const TICKS_PER_BEAT: u128 = 9_676_800;
    const PARTIALS: [f64; 6] = [2490.0, 3170.0, 4150.0, 5230.0, 6540.0, 8150.0];

    /// 0 以上の値の整数部分 (2^64 に届く値は、いちばん大きい値)。
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "ここで使う値は、0 以上の数だけ"
    )]
    fn whole(x: f64) -> u64 {
        x as u64
    }

    pub(super) struct Clock {
        pub(super) rate: u32,
        /// テンポ (BPM) の 1000 倍。
        pub(super) milli_bpm: u128,
    }

    impl Clock {
        /// 契約: フレームの頭の拍は、tick に切り捨てる。
        pub(super) fn tick_at(&self, frame: u64) -> u128 {
            u128::from(frame) * self.milli_bpm * TICKS_PER_BEAT / (60_000 * u128::from(self.rate))
        }

        /// 契約: 拍 `tick` のイベントは、`tick_at(f) <= tick` を満たす最後のフレーム `f` で起きる。
        pub(super) fn frame_of(&self, tick: u128) -> u64 {
            let mut frame = u64::try_from(
                tick * 60_000 * u128::from(self.rate) / (self.milli_bpm * TICKS_PER_BEAT),
            )
            .expect("frame");
            while self.tick_at(frame) > tick {
                frame -= 1;
            }
            while self.tick_at(frame + 1) <= tick {
                frame += 1;
            }
            frame
        }
    }

    /// 契約: 浮動小数の拍は、いちばん近い tick にする。
    pub(super) fn ticks(beats: f64) -> u128 {
        u128::from(whole(beats * TICKS_PER_BEAT as f64 + 0.5))
    }

    fn hz(pitch: u8) -> f64 {
        440.0 * 2f64.powf((f64::from(pitch) - 69.0) / 12.0)
    }

    fn white(n: u64, seed: u64) -> f64 {
        let mut z = n
            .wrapping_add(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93))
            .wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }

    /// 発音 1 つ。`on` と `off` は、発音と消音のフレーム。
    pub(super) struct Sounding {
        pub(super) on: u64,
        pub(super) off: u64,
        pub(super) pitch: u8,
        pub(super) velocity: u8,
        /// ノートの長さ (tick) と、雑音の種 (ノートの ID から)。
        pub(super) length: u128,
        pub(super) seed: u64,
    }

    /// 鍵の包絡: `attack` フレームで直線に立ち上がり、消音のフレームの値から `release` フレームで直線に 0 へ。
    fn gate(age: u64, held: u64, attack: u64, release: u64) -> f64 {
        let rise = |age: u64| {
            if attack == 0 {
                1.0
            } else {
                (age as f64 / attack as f64).min(1.0)
            }
        };
        if age < held {
            return rise(age);
        }
        let since = age - held;
        if since >= release {
            return 0.0;
        }
        rise(held) * (1.0 - since as f64 / release as f64)
    }

    /// (値, ハットの矩形波の段差ちょうどか)。`frame` での、この発音の値。
    pub(super) fn sample(
        instrument: super::Instrument,
        clock: &Clock,
        voice: &Sounding,
        frame: u64,
    ) -> (f64, bool) {
        if frame < voice.on {
            return (0.0, false);
        }
        let rate = f64::from(clock.rate);
        let (age, held) = (frame - voice.on, voice.off - voice.on);
        let release = whole((0.005 * rate).round());
        let velocity = f64::from(voice.velocity) / 127.0;
        let t = age as f64 / rate;
        match instrument {
            super::Instrument::Saw => {
                let attack = whole((0.002 * rate).round());
                let dt = hz(voice.pitch) / rate;
                let phase = (age as f64 * dt).fract();
                let blep = if phase < dt {
                    let x = phase / dt;
                    2.0 * x - x * x - 1.0
                } else if phase > 1.0 - dt {
                    let x = (phase - 1.0) / dt;
                    x * x + 2.0 * x + 1.0
                } else {
                    0.0
                };
                // 段差のすぐ前後は、足し込んだ位相の丸めで、補正のどちら側に入るかが分かれうる。
                let edge = phase < 1e-9 || phase > 1.0 - 1e-9;
                let wave = 2.0 * phase - 1.0 - blep;
                (
                    wave * gate(age, held, attack, release) * velocity * 0.2,
                    edge,
                )
            }
            super::Instrument::Kick => {
                let base = hz(voice.pitch);
                let cycles = base * (t + 4.0 * 0.025 * (1.0 - (-t / 0.025).exp()));
                let level = (-t / 0.18).exp();
                if level < 1e-6 {
                    return (0.0, false);
                }
                let wave = (std::f64::consts::TAU * cycles).sin();
                (
                    wave * level * gate(age, held, 0, release) * velocity * 0.8,
                    false,
                )
            }
            // 既定の設定: FM は同じ高さの波で深さ 2、ウェーブテーブルは最初の波形 (サイン。大きさはノコギリと同じ)。
            // 押さえているあいだは一定、離すと 10 ms の指数で 0 へ。
            super::Instrument::Fm | super::Instrument::Wavetable => {
                let turns = std::f64::consts::TAU * age as f64 * hz(voice.pitch) / rate;
                let wave = if instrument == super::Instrument::Fm {
                    (turns + 2.0 * turns.sin()).sin()
                } else {
                    (2.0_f64 / 3.0).sqrt() * turns.sin()
                };
                let ring = whole((0.01 * rate).round());
                let level = match age.checked_sub(held) {
                    None => 1.0,
                    Some(since) if since >= ring => return (0.0, false),
                    Some(since) => {
                        let end = -0.001 / 0.999;
                        end + (1.0 - end) * 0.001_f64.powf(since as f64 / ring as f64)
                    }
                };
                (wave * level * velocity * 0.2, false)
            }
            // サンプルを選ばないサンプラーと、ドラムは、鳴らない (鳴るほうは tests/sampler.rs)。
            super::Instrument::Sampler | super::Instrument::Drums | super::Instrument::Analog => {
                (0.0, false)
            }
            super::Instrument::Hat => {
                let scale = hz(voice.pitch) / hz(60);
                let mut metal = 0.0;
                let mut edge = false;
                for partial in PARTIALS {
                    let turns = (partial * scale / rate).fract();
                    let increment = whole(turns * 18_446_744_073_709_551_616.0);
                    let phase = increment.wrapping_mul(age);
                    metal += if phase < 1 << 63 { 1.0 } else { -1.0 };
                    // 進みの最後の桁は、2 の累乗の求め方で変わりうる。段差のすぐ近くは、符号が分かれてよい。
                    let near = (phase as f64 / 18_446_744_073_709_551_616.0 * 2.0).fract();
                    edge |= !(1e-9..=1.0 - 1e-9).contains(&near);
                }
                let hiss = (white(age + 1, voice.seed) - white(age, voice.seed)) * 0.5;
                let seconds = voice.length as f64 * 60_000.0
                    / (clock.milli_bpm as f64 * TICKS_PER_BEAT as f64);
                let decay = (seconds / 4.0).clamp(0.005, 0.5);
                let level = (-t / decay).exp();
                if level < 1e-6 {
                    return (0.0, false);
                }
                let wave = metal / 6.0 * 0.5 + hiss * 0.5;
                (
                    wave * level * gate(age, held, 0, release) * velocity * 0.3,
                    edge,
                )
            }
        }
    }

    /// `notes` を `loop_beats` 拍のループで頭から回したときの、`frames` フレームまでに始まる発音。
    /// 1 フレームも鳴らないノート (発音と消音が同じフレーム) は、発音しない。
    pub(super) fn voices(
        clock: &Clock,
        loop_beats: f64,
        notes: &[(u64, NoteSpec)],
        frames: u64,
    ) -> Vec<Sounding> {
        let length = ticks(loop_beats).max(TICKS_PER_BEAT / 480);
        let mut voices = Vec::new();
        let last = clock.tick_at(frames) / length;
        for iteration in 0..=last {
            for (id, (pitch, start, note_length, velocity)) in notes {
                let start = ticks(*start);
                if start >= length {
                    continue;
                }
                let end = (start + ticks(*note_length).max(1)).min(length);
                let (on_tick, off_tick) = (iteration * length + start, iteration * length + end);
                let (on, off) = (clock.frame_of(on_tick), clock.frame_of(off_tick));
                if on < off && on < frames {
                    voices.push(Sounding {
                        on,
                        off,
                        pitch: *pitch,
                        velocity: *velocity,
                        length: end - start,
                        seed: id.wrapping_mul(0x9E37_79B9_7F4A_7C15),
                    });
                }
            }
        }
        voices
    }
}

/// [`oracle`] と比べる。1 サンプルの差は `2e-6` まで (出力は 32-bit float)。段差ちょうどのサンプルだけは見ない。
fn assert_matches_the_oracle(
    instrument: Instrument,
    milli_bpm: u32,
    rate: u32,
    loop_beats: f64,
    notes: &[NoteSpec],
    frames: usize,
) {
    let session = session(instrument, f64::from(milli_bpm) / 1000.0, loop_beats, notes);
    let ids = note_ids(&session);
    let numbered: Vec<(u64, NoteSpec)> = ids
        .iter()
        .map(|id| id.get())
        .zip(notes.iter().copied())
        .collect();
    let clock = oracle::Clock {
        rate,
        milli_bpm: u128::from(milli_bpm),
    };
    let voices = oracle::voices(&clock, loop_beats, &numbered, frames as u64);
    assert!(!voices.is_empty(), "発音のない例です");
    let mut engine = Engine::new(rate);
    let actual = render(&mut engine, &plan_at(&session, rate), frames);
    assert_eq!(engine.census().started, voices.len() as u64, "発音の数");
    assert_eq!(engine.census().stolen, 0, "横取りのない例だけを比べる");
    let (mut heard, mut skipped) = (0usize, 0usize);
    for (frame, sample) in actual.iter().enumerate() {
        let (mut expected, mut edge) = (0.0, false);
        for voice in &voices {
            let (value, on_edge) = oracle::sample(instrument, &clock, voice, frame as u64);
            expected += value;
            edge |= on_edge && value != 0.0;
        }
        if edge {
            skipped += 1;
            continue;
        }
        heard += usize::from(expected.abs() > 1e-3);
        assert!(
            (f64::from(*sample) - expected).abs() <= 2e-6,
            "{instrument:?} {milli_bpm} mBPM {rate} Hz フレーム {frame}: エンジン {sample}、式 {expected}"
        );
    }
    assert!(heard > frames / 20, "ほとんど無音です ({heard} / {frames})");
    assert!(skipped < frames / 100, "段差が多すぎます ({skipped})");
}

/// 発音と消音のフレーム、波形、包絡、音量が、エンジンの部品を使わない式と合う。
/// ノートは拍の途中から始まり、ループをまたぎ、重なり、1 フレームだけ鳴るものと 1 フレームも鳴らないものを含む。
#[test]
fn every_instrument_matches_formulas_that_share_no_engine_code() {
    // (pitch, start, length, velocity)。120 BPM・48 kHz で 1 フレームは約 0.0000417 拍。
    let notes: Vec<NoteSpec> = vec![
        (45, 0.0, 0.5, 127),
        (52, 0.123_456, 0.25, 90),
        (33, 0.6, 0.05, 64),
        (57, 0.6, 0.39, 100),
        // 1 フレームに満たない長さ: 境をまたげば 1 フレームだけ鳴り、またがなければ鳴らない。
        (60, 0.700_02, 0.000_03, 127),
        (64, 0.750_01, 0.000_01, 127),
        // ループの終わりまで。次の回の頭のノートと、同じフレームで入れ替わる。
        (40, 0.9, 8.0, 110),
    ];
    // 1 フレームより長いノートだけのクリップは、イベントのあるフレームだけを見る走査を通る。
    let long: Vec<NoteSpec> = notes
        .iter()
        .copied()
        .filter(|note| note.2 > 0.001)
        .collect();
    assert_eq!(long.len(), notes.len() - 2);
    for &instrument in BY_FORMULA {
        assert_matches_the_oracle(instrument, 120_000, 48_000, 1.0, &long, 60_000);
        assert_matches_the_oracle(instrument, 120_000, 48_000, 1.0, &notes, 60_000);
        assert_matches_the_oracle(instrument, 173_250, 44_100, 1.0, &notes, 40_000);
        assert_matches_the_oracle(instrument, 90_500, 96_000, 1.0, &notes, 90_000);
    }
}

/// 鳴っているはずのノートか: `project` を `runtime` で鳴らしていて、拍 `position` (tick) の手前までのイベントを
/// すべて済ませた時点。索引も、エンジンの走査も使わない。
///
/// `rows` は、これまでの行の起動の世代。行が移すと、そのトラックに頼んでいない世代で鳴る (依頼は、報告を受け取ったセッションが作る。
/// ここでは報告を返さない)。
///
/// 何が鳴っているかと、クリップの頭がどこにあるかは、エンジンの報告 (`lane`) から。報告が正しいことは `tests/launch.rs` が見る。
fn should_sound(
    project: &Project,
    (runtime, rows): (&Runtime, &[u64]),
    (track, lane): (aoto_core::TrackId, Lane),
    clip: aoto_core::ClipId,
    note: NoteId,
    position: u64,
    steps: &[(u64, u64)],
) -> bool {
    let Some(track) = project
        .tracks
        .iter()
        .find(|candidate| candidate.id == track)
    else {
        return false;
    };
    // 鳴っているのは、起動の依頼のクリップか、フォローアクションで移った先のクリップ (依頼のほうは、もう消えていてもよい)。
    let mut requests = runtime.requests_of(track.id).iter();
    let launched = lane.source.active().is_some_and(|active| {
        let request = requests.find(|request| request.launch == active.launch);
        match active.moved {
            Some(moved) => moved == clip && (request.is_some() || rows.contains(&active.launch)),
            None => request.is_some_and(|own| own.action == LaunchAction::Start { clip }),
        }
    });
    let mut clips = track.clips.iter().flatten();
    let (Some(playing), Some(active), true) = (
        clips.find(|own| own.id == clip),
        lane.source.active(),
        launched,
    ) else {
        return false;
    };
    let length = Beats::from_f64(playing.length_beats)
        .map_or(MIN_LOOP, |length| length.max(MIN_LOOP))
        .ticks();
    let song = position;
    // クリップの頭から数えた位置。
    let position = i128::from(position) - i128::from(active.origin.ticks());
    let position = u64::try_from(position).expect("曲は、鳴っているクリップの頭より前にない");
    let notes = playing.notes().iter().take(MAX_NOTES_PER_CLIP);
    // アルペジエーターのあるトラックは、ノートそのものではなく、ステップの音を、ゲートの長さだけ鳴らす (どの音かは `tests/notes.rs`)。
    let arpeggiated = track
        .devices
        .iter()
        .any(|device| device.kind() == DeviceKind::Arpeggiator && !device.bypassed);
    if arpeggiated {
        // ループで戻った曲では、鳴っていたステップの頭が、曲の位置の格子に乗らない。
        let looped = project.transport.loop_range.active().is_some();
        let open = |(step, gate): &(u64, u64)| {
            let head = song.saturating_sub(1) / step * step;
            head < song && song <= head + gate
        };
        let sounds = looped || steps.iter().any(open);
        // もとのノートと、ループの中でのゲートは、`tests/notes.rs` が 1 フレームずつ比べる。
        return note != NoteId::PLAYED && sounds;
    }
    notes.filter(|candidate| candidate.id == note).any(|note| {
        let (Ok(start), Ok(note_length)) =
            (Beats::from_f64(note.start), Beats::from_f64(note.length))
        else {
            return false;
        };
        let start = start.ticks();
        if start >= length {
            return false;
        }
        let end = start.saturating_add(note_length.ticks().max(1)).min(length);
        let base = position.div_ceil(length).saturating_sub(1) * length;
        base + start < position && position <= base + end
    })
}

const NOTE_KINDS: [DeviceKind; 3] = [
    DeviceKind::Scale,
    DeviceKind::Chord,
    DeviceKind::Arpeggiator,
];

/// アルペジエーターのステップの長さとゲート (tick)。
fn steps_of(project: &Project) -> Vec<(u64, u64)> {
    let devices = project.tracks.iter().flat_map(|track| &track.devices);
    let steps = devices.filter_map(|device| match &device.settings {
        DeviceSettings::Arpeggiator(own) => {
            let beats = own.arp_rate.beats().expect("a length");
            let step = Beats::from_f64(beats).expect("beats").ticks();
            let gate = Beats::from_f64(beats * f64::from(own.arp_gate));
            // 丸めのぶん、1 tick だけ長く見る。
            Some((step, gate.expect("beats").ticks() + 1))
        }
        _ => None,
    });
    steps.collect()
}

/// 起動と停止だけ。
fn launch_command() -> impl Strategy<Value = Command> {
    prop_oneof![
        3 => (1usize..=6, 1usize..=6).prop_map(|(track, scene)| Command::ClipLaunch {
            track: track.into(),
            scene: scene.into(),
        }),
        2 => (1usize..=6).prop_map(|scene| Command::SceneLaunch { scene: scene.into() }),
        1 => (1usize..=6).prop_map(|track| Command::TrackStop { track: track.into() }),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 出力は、ブロックの切り方によらない (1 ビットも)。フレームの境の前後の長さのノートを含むクリップで、どの音源でも、
    /// どのテンポでも。切り方には 1 フレームのブロックも含むので、ブロックの境ちょうどのイベントも通る。
    /// 発音を見る回数は、鳴っている発音の数とイベントの数で決まる (ノートの数にはよらない)。
    #[test]
    fn output_does_not_depend_on_how_the_blocks_are_cut(
        notes in prop::collection::vec(
            (
                24u8..96,
                prop_oneof![Just(0.0), 0.0..1.0f64],
                prop_oneof![1e-7..3e-3f64, 0.01..1.0f64, Just(8.0)],
                1u8..=127,
            ),
            1..48,
        ),
        length in prop_oneof![Just(1.0), Just(0.002), 0.001..2.0f64],
        tempo in prop_oneof![Just(120.0), Just(999.0), 20.0..999.0f64],
        rate in prop::sample::select(&RATES),
        instrument in prop::sample::select(&INSTRUMENTS),
        total in 1usize..5_000,
        sizes in prop_oneof![
            prop::collection::vec(1usize..=3000, 1..12),
            prop::collection::vec(1usize..=3, 1..12),
        ],
    ) {
        let notes: Vec<NoteSpec> = notes
            .into_iter()
            .map(|(pitch, start, note_length, velocity)| (pitch, start * length, note_length, velocity))
            .collect();
        let session = session(instrument, tempo, length, &notes);
        let plan = plan_at(&session, rate);
        let mut whole = Engine::new(rate);
        let expected = render(&mut whole, &plan, total);

        let mut engine = Engine::new(rate);
        let mut actual = Vec::new();
        for frames in partition(total, &sizes) {
            actual.extend(render(&mut engine, &plan, frames));
            let (work, census) = (engine.work(), engine.census());
            let chunks = frames.div_ceil(1024) as u64;
            // 区間ごとに、鳴っている発音 (上限 32) と、横取りされて消えていく発音 (上限 32)。
            prop_assert!(
                work.voice_visits <= (work.events + chunks + 1) * 2 * VOICES_PER_TRACK as u64,
                "{work:?}"
            );
            prop_assert!(census.sounding <= VOICES_PER_TRACK as u64);
            prop_assert_eq!(
                census.started,
                census.finished + census.stolen + census.cut + census.sounding
            );
        }
        prop_assert_eq!(bits(&actual), bits(&expected));
        prop_assert_eq!(engine.census(), whole.census());
    }

    /// どんなコマンドの並びのあとでも (編集、起動と停止、Undo、テンポ、トラックの出入り)、どう切っても:
    /// 押さえている発音は、どれも「いま鳴っているはずのノート」のもの (鳴りっぱなしがない)。始まった発音は、
    /// 鳴り終わるか、横取りされるか、捨てられるか、まだ鳴っているかの、ちょうど 1 つ。
    /// すべて止めたあとは、余韻の長さのうちにすべての発音が終わり、そのあとの出力は、ちょうど 0 が続く。
    #[test]
    fn no_voice_outlives_its_note_across_any_commands(
        steps in prop::collection::vec((any_command(), 1usize..900), 1..40),
        rate in prop::sample::select(&RATES),
        scene in 1usize..=4,
        quantize in prop::sample::select(&LaunchQuantize::ALL[..]),
        // 速い曲では、起動を待つ境界が、いくつも来る。
        fast in any::<bool>(),
        launches in prop::collection::vec((0usize..40, launch_command()), 0..12),
        // ノートを加工するデバイス。どのトラックにも同じものを挿し、でたらめなコマンドが、さらに足す・消す・動かす。
        kinds in prop::collection::vec(prop::sample::select(&NOTE_KINDS), 0..3),
    ) {
        let mut session = Session::demo();
        for track in 1..=session.project().tracks.len() {
            for kind in &kinds {
                let insert = Command::DeviceInsert { track: track.into(), position: 1, kind: *kind, chain: None };
                session.dispatch(&insert).expect("insert");
                if *kind == DeviceKind::Chord {
                    let set = |param, value: f32| Command::DeviceSetParam {
                        track: track.into(),
                        device: 1.into(),
                        param,
                        value: value.into(),
                    };
                    session.dispatch(&set(ParamId::Chord1, 7.0)).expect("chord");
                    session.dispatch(&set(ParamId::Chord2, 12.0)).expect("chord");
                }
            }
        }
        let _ = session.dispatch(&Command::LaunchSetQuantize { quantize });
        if fast {
            let _ = session.dispatch(&Command::TempoSet { bpm: 999.0 });
        }
        let mut steps = steps;
        for (at, command) in launches {
            let at = at.min(steps.len());
            steps.insert(at, (command, 700));
        }
        let _ = session.dispatch(&Command::SceneLaunch { scene: scene.into() });
        let mut planner = Planner::new(rate);
        // デバイスの余韻 (やまびこ、残響) を待つ長さは、短くしておく。
        let bound = TailBound { limit: 1_000, fade: 100 };
        let mut engine = Engine::new(rate).with_tail(bound);
        // これまでに使われたことのある、ステップの長さとゲート (設定を変えても、鳴っているステップは、始まったときのゲートまで鳴る)。
        let mut seen = steps_of(session.project());
        let mut rows: Vec<u64> = session.runtime().rows().iter().map(|row| row.launch).collect();
        for (command, frames) in steps {
            let _ = session.dispatch(&command);
            let (project, runtime) = (session.project(), session.runtime());
            rows.extend(runtime.rows().iter().map(|row| row.launch));
            for own in steps_of(project) {
                if !seen.contains(&own) {
                    seen.push(own);
                }
            }
            let plan = planner.plan(Generation::FIRST, project, runtime).expect("room");
            let mut out = vec![0.0f32; frames * 2];
            engine.render(&plan, &mut out);
            prop_assert!(out.iter().all(|sample| sample.is_finite() && !sample.is_subnormal()));
            prop_assert_eq!(engine.broken(), 0);

            // 位置は、トランスポートが決める (頭出し・ループ・停止で、フレームの数とは別に動く。`tests/transport.rs` が、
            // 1 フレームずつ進める実装と比べている)。曲が止まっているあいだは、何も押さえていない。
            let position = engine.beat_position().map_or(0, |position| position.beats().ticks());
            let rolling = engine.is_rolling();
            prop_assert_eq!(rolling, runtime.transport().playing() && !engine.is_counting_in());
            let launches = engine.launches();
            let lane_of = |track| {
                let lane = launches.lanes.iter().flatten().find(|lane| lane.track == track);
                lane.map_or_else(Lane::default, |lane| lane.lane)
            };
            for (track, clip, note) in engine.held() {
                prop_assert!(
                    rolling && should_sound(project, (runtime, &rows), (track, lane_of(track)), clip, note, position, &seen),
                    "{:?} のあと、{} フレームめで、鳴っていないはずのノート {} ({} の {}) を押さえています",
                    command, engine.position().get(), note, track, clip
                );
            }
            let census = engine.census();
            prop_assert!(engine.held().count() as u64 <= census.sounding);
            prop_assert!(census.sounding <= (VOICES_PER_TRACK * project.tracks.len()) as u64);
            prop_assert_eq!(
                census.started,
                census.finished + census.stolen + census.cut + census.sounding
            );
        }

        for track in 1..=session.project().tracks.len() {
            let _ = session.dispatch(&Command::TrackStopNow { track: track.into() });
        }
        // メトロノームとカウントインは、トラックの外で鳴る (発音ではない)。ここで見るのは発音なので、切っておく。
        let _ = session.dispatch(&Command::MetronomeSetEnabled { enabled: false });
        let _ = session.dispatch(&Command::CountInSet { bars: 0 });
        let plan = planner.plan(Generation::FIRST, session.project(), session.runtime()).expect("room");
        // 余韻と、そのあとに出し切る、エフェクトの遅れ。
        let late = DeviceKind::ALL.map(|kind| chain::latency(&DeviceSettings::default_of(kind), SampleRate::clamped(rate)).get()).into_iter().max();
        let late = late.unwrap_or(0) as usize * MAX_EFFECTS_PER_TRACK;
        let tail = release_frames(rate) + fade_frames(rate) + late;
        let mut out = vec![0.0f32; tail * 2];
        engine.render(&plan, &mut out);
        let census = engine.census();
        prop_assert_eq!((census.sounding, census.fading, engine.held().count()), (0, 0, 0));
        prop_assert_eq!(census.started, census.finished + census.stolen + census.cut);
        // 途中でやめたカウントインの最後の音は、鳴り終わるまで鳴る (発音ではないので、上の数には入らない)。
        let click = whole((aoto_engine::transport::CLICK_SECONDS * f64::from(rate)).ceil());
        // デバイスの余韻は、グループとリターンの段ごとに、入ってくる音が終わってから数える (判定は 64 フレームごと)。
        let stage = (bound.limit + bound.fade) as usize + 64 + late;
        let ringing = click.max(stage * session.project().tracks.len());
        let mut ringing = vec![0.0f32; ringing * 2];
        engine.render(&plan, &mut ringing);
        let mut silence = vec![1.0f32; 2_000];
        engine.render(&plan, &mut silence);
        prop_assert!(silence.iter().all(|sample| sample.to_bits() == 0));
    }
}

/// フォローアクションで移ると、移った先のノートだけが鳴り、[`should_sound`] もそう答える。起動したクリップを消しても、同じ。
#[test]
fn after_a_follow_action_only_the_notes_of_the_clip_it_moved_to_are_held() {
    let mut session = session(Instrument::Saw, 120.0, 1.0, &[(60, 0.0, 1.0, 100)]);
    session = edited(
        &session,
        &[
            Command::SceneAdd {
                name: "B".to_owned(),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 2.into(),
                name: "Next".to_owned(),
            },
            Command::NoteAdd {
                track: 1.into(),
                scene: 2.into(),
                pitch: 67,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            },
            Command::ClipSetFollow {
                track: 1.into(),
                scene: 1.into(),
                count: 1,
                unit: FollowUnit::Beats,
                a: FollowDeed::Next,
                chance_a: 1,
                b: FollowDeed::Nothing,
                chance_b: 0,
            },
        ],
    );
    let gone = Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    };
    let without = edited(&session, &[gone]);
    let clips = session.project().tracks[0].clips.iter().flatten();
    let clips: Vec<_> = clips.map(|clip| (clip.id, clip.notes()[0].id)).collect();
    let mut engine = Engine::new(SR);
    // 1 拍は 24,000 フレーム。
    for (now, frames, sounding) in [
        (&session, 12_000, 0),
        (&session, 24_000, 1),
        (&without, 100, 1),
    ] {
        render(&mut engine, &plan(now), frames);
        let held: Vec<_> = engine.held().map(|(_, clip, note)| (clip, note)).collect();
        assert_eq!(held, [clips[sounding]]);
        let lane = engine.launches().lanes[0].expect("a lane");
        let position = engine.beat_position().expect("rolling").beats().ticks();
        for (at, (clip, note)) in clips.iter().enumerate() {
            let here = (lane.track, lane.lane);
            let answer = should_sound(
                now.project(),
                (now.runtime(), &[]),
                here,
                *clip,
                *note,
                position,
                &[],
            );
            assert_eq!(answer, at == sounding, "{at}");
        }
    }
}

/// 同時に鳴らせる数を 1 つ超える発音が同じフレームに来ると、鳴るのはちょうど上限の数で、横取りされるのは
/// いちばん先に発音したもの (同じフレームなら、ノートの並び順で先のもの)。
#[test]
fn one_note_too_many_leaves_exactly_the_limit_and_steals_the_first_started() {
    let notes: Vec<NoteSpec> = (0..=VOICES_PER_TRACK)
        .map(|index| (30 + u8::try_from(index).expect("pitch"), 0.0, 1.0, 100))
        .collect();
    let session = session(Instrument::Saw, 120.0, 4.0, &notes);
    let ids = note_ids(&session);
    let mut engine = Engine::new(SR);
    // 発音のフレームだけを書いたところで見る (消えていく発音があれば、まだ消えきっていない)。
    render(&mut engine, &plan(&session), 1);
    let census = engine.census();
    assert_eq!(census.sounding, VOICES_PER_TRACK as u64);
    assert_eq!((census.started, census.stolen, census.rejected), (33, 1, 0));
    // まだ 1 フレームも鳴っていなかったので、消すものがない。
    assert_eq!(census.fading, 0);
    assert_eq!(held(&engine), ids[1..]);
    let out = render(&mut engine, &plan(&session), 2_000);
    assert!(out.iter().any(|sample| *sample != 0.0));
    assert_eq!(held(&engine), ids[1..]);

    // 余韻に入った発音があれば、押さえている発音より先に、いちばん先に離したものを横取りする。
    let mut notes: Vec<NoteSpec> = (0..VOICES_PER_TRACK)
        .map(|index| (30 + u8::try_from(index).expect("pitch"), 0.0, 1.0, 100))
        .collect();
    // 2 番めと 5 番めを先に離す (2 番めが先)。離して 1 ms 後 (余韻のうち) に、3 つ発音する。
    notes[1].2 = 0.5;
    notes[4].2 = 0.500_5;
    notes.extend([
        (80, 0.502, 0.3, 100),
        (81, 0.502, 0.3, 100),
        (82, 0.502, 0.3, 100),
    ]);
    let session = self::session(Instrument::Saw, 120.0, 4.0, &notes);
    let ids = note_ids(&session);
    let mut engine = Engine::new(SR);
    render(&mut engine, &plan(&session), 12_070);
    let census = engine.census();
    assert_eq!((census.stolen, census.rejected, census.fading), (3, 0, 3));
    assert_eq!(census.sounding, VOICES_PER_TRACK as u64);
    // 余韻の 2 つと、押さえているうちでいちばん先に発音したもの (1 番め) がいなくなる。
    let mut expected: Vec<NoteId> = ids.clone();
    expected.retain(|id| ![ids[0], ids[1], ids[4]].contains(id));
    assert_eq!(held(&engine), expected);
}

/// 横取りされた発音は、その場では切れない: 1 ms かけて消える。横取りの前後で、隣り合うサンプルの差が跳ねない。
#[test]
fn a_stolen_voice_fades_out_without_a_click() {
    // その場で切れば見分けられる大きさ。アナログは、止められるときの値が、この 4 か所では 0.045 まで。
    for (instrument, enough) in [
        (Instrument::Kick, 0.2),
        (Instrument::Fm, 0.05),
        (Instrument::Wavetable, 0.05),
        (Instrument::Analog, 0.04),
    ] {
        let mut loudest = 0.0f64;
        // 横取りが起きる位置を少しずつ変える (止められる発音の、波形のどこで起きても)。
        for late in [0.02, 0.021, 0.022_3, 0.0237] {
            let mut notes: Vec<NoteSpec> =
                (0..VOICES_PER_TRACK).map(|_| (36, 0.0, 2.0, 100)).collect();
            // いちばん先に発音したノートだけ、高さを変えておく (止められるのは、これ)。
            notes[0].0 = 31;
            let without: Vec<NoteSpec> = notes[1..]
                .iter()
                .copied()
                .chain([(48, late, 1.0, 100)])
                .collect();
            notes.push((48, late, 1.0, 100));
            let frames = 2_400;
            let mut engine = Engine::new(SR);
            let all = render(
                &mut engine,
                &plan(&session(instrument, 120.0, 4.0, &notes)),
                frames,
            );
            assert_eq!(engine.census().stolen, 1);
            let rest = render(
                &mut Engine::new(SR),
                &plan(&session(instrument, 120.0, 4.0, &without)),
                frames,
            );
            // 止められた発音だけの音。
            let victim: Vec<f64> = all
                .iter()
                .zip(&rest)
                .map(|(all, rest)| f64::from(*all) - f64::from(*rest))
                .collect();
            let steal = whole(late * 24_000.0f64);
            let fade = fade_frames(SR);
            loudest = loudest.max(victim[steal - 1].abs());
            let natural = victim[..steal]
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).abs())
                .fold(0.0, f64::max);
            let step = victim[steal - 1..steal + fade + 2]
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).abs())
                .fold(0.0, f64::max);
            assert!(
            step <= natural + 0.8 / fade as f64,
            "横取りのところで、隣り合うサンプルの差が {step} あります (ふだんは {natural} まで)"
        );
            assert!(
                victim[steal + fade..]
                    .iter()
                    .all(|sample| sample.abs() < 1e-5),
                "消えきっていません"
            );
            assert!(victim[steal + fade / 2].abs() > 0.0, "すぐに切れています");
        }
        assert!(
        loudest > enough,
        "止められる発音が、どの例でも小さすぎます ({instrument:?}: {loudest})。その場で切っても見分けられません"
    );
    }
}

/// 横取りが続きすぎたとき ([`STEAL_FADE_SECONDS`] のあいだに、鳴っている発音の横取りが [`VOICES_PER_TRACK`] 回を超える) は、
/// 新しいノートを鳴らさない: 32 回めまでは鳴り、33 回めが断られる。消えていく途中の音を、切らない。
#[test]
fn a_note_that_would_cut_a_fading_voice_is_not_played() {
    let mut notes: Vec<NoteSpec> = (0..VOICES_PER_TRACK).map(|_| (36, 0.0, 2.0, 100)).collect();
    // 2 フレームあと (0.0001 拍) に、上限と同じ数 + 1 個を、1 つずつ別のフレームで発音する。
    notes.extend(
        (0..=VOICES_PER_TRACK).map(|index| (48, 0.000_1 + index as f64 / 24_000.0, 1.0, 100)),
    );
    let session = session(Instrument::Kick, 120.0, 4.0, &notes);
    let mut engine = Engine::new(SR);
    let out = render(&mut engine, &plan(&session), 2_000);
    let census = engine.census();
    assert_eq!(census.stolen, VOICES_PER_TRACK as u64);
    assert_eq!(census.rejected, 1);
    assert_eq!(census.sounding, VOICES_PER_TRACK as u64);
    let step = out
        .windows(2)
        .map(|pair| f64::from((pair[1] - pair[0]).abs()))
        .fold(0.0, f64::max);
    // 33 個の kick が重なった音。1 つをその場で切れば、0.6 ほど跳ねる。
    assert!(step < 0.6 * 32.0 / 48.0 + 2.5, "差が {step} あります");
}

/// 発音が終わったあとは、ちょうど 0 が続く (小さな値が残らない)。音源ごとに、余韻の終わりまでを測る。
#[test]
fn after_the_last_voice_ends_the_output_is_exactly_zero() {
    for (instrument, ring) in [
        // saw: 消音から 5 ms。kick と hat: 消音から 5 ms か、-120 dB まで減ったところの早いほう。
        (Instrument::Saw, 240),
        (Instrument::Kick, 240),
        (Instrument::Hat, 240),
        // fm: 既定のリリースは 10 ms。
        (Instrument::Fm, 480),
        (Instrument::Wavetable, 480),
        (Instrument::Analog, 480),
    ] {
        // 0.25 拍 (6000 フレーム) のノート。
        let session = session(instrument, 120.0, 4.0, &[(45, 0.0, 0.25, 127)]);
        let mut engine = Engine::new(SR);
        let out = render(&mut engine, &plan(&session), 24_000);
        let last = out
            .iter()
            .rposition(|sample| *sample != 0.0)
            .expect("sound");
        assert!(
            (6_000..6_000 + ring).contains(&last),
            "{instrument:?}: 最後に音が出たのはフレーム {last}"
        );
        assert!(out[last + 1..].iter().all(|sample| sample.to_bits() == 0));
        assert!(out.iter().all(|sample| !sample.is_subnormal()));
        let census = engine.census();
        assert_eq!(
            (census.started, census.finished, census.sounding),
            (1, 1, 0)
        );
    }
    // 押さえたままでも、減っていく音 (kick) は -120 dB で終わる: 0.18 秒 × ln(10^6) ≒ 2.49 秒。
    let session = session(Instrument::Kick, 60.0, 8.0, &[(33, 0.0, 8.0, 127)]);
    let mut engine = Engine::new(SR);
    let out = render(&mut engine, &plan(&session), 48_000 * 4);
    let last = out
        .iter()
        .rposition(|sample| *sample != 0.0)
        .expect("sound");
    assert!((118_000..120_000).contains(&last), "{last}");
    assert!(out.iter().all(|sample| !sample.is_subnormal()));
    assert_eq!(engine.census().finished, 1);
}

/// 鳴り続けるクリップのフィルターの余韻も、非正規化数にならずに、ちょうど 0 まで消える。
#[test]
fn a_resonant_filter_tail_reaches_exact_zero_without_denormals() {
    let mut session = session(Instrument::Kick, 20.0, 16.0, &[(60, 0.0, 0.01, 127)]);
    for command in [
        Command::tune(1, ParamId::Filter, Filter::Bandpass),
        Command::tune(1, ParamId::CutoffHz, 2_000.0),
        Command::tune(1, ParamId::Resonance, 1.0),
    ] {
        session.dispatch(&command).expect("shape");
    }
    let mut engine = Engine::new(SR);
    let out = render(&mut engine, &plan(&session), 48_000 * 20);
    assert!(out.iter().all(|sample| !sample.is_subnormal()));
    let last = out
        .iter()
        .rposition(|sample| *sample != 0.0)
        .expect("sound");
    assert!(last > 48_000 / 10, "余韻がありません ({last})");
    assert!(last < 48_000 * 10, "いつまでも消えません ({last})");
    assert!(out[last].is_normal());
}

/// テンポを変えても、鳴っている発音は鳴り直さず、位相も音量も途切れない (発音は、実際に鳴ったフレームで進む)。
/// 消音は拍で決まる: 遅くすれば、そのぶん後のフレームになる。
#[test]
fn a_tempo_change_mid_note_keeps_the_voice_and_moves_its_note_off() {
    for instrument in [Instrument::Saw, Instrument::Kick] {
        // 1 拍のノート (120 BPM で 24000 フレーム)。
        let fast = session(instrument, 120.0, 4.0, &[(40, 0.0, 1.0, 100)]);
        let slow = edited(&fast, &[Command::TempoSet { bpm: 60.0 }]);
        let longer = edited(
            &fast,
            &[Command::NoteSetLength {
                track: 1.into(),
                scene: 1.into(),
                note: 1.into(),
                length: 2.0,
            }],
        );
        // 0.5 拍 (12000 フレーム) 鳴らしたところで、半分のテンポにする。残りの 0.5 拍は 24000 フレーム。
        let mut engine = Engine::new(SR);
        let mut heard = render(&mut engine, &plan(&fast), 12_000);
        heard.extend(render(&mut engine, &plan(&slow), 40_000));
        assert_eq!(
            engine.census().started,
            1,
            "{instrument:?}: 鳴り直しています"
        );
        // 120 BPM のまま、2 拍 (48000 フレーム) 鳴るノートと、消音 (フレーム 36000) まで 1 ビットも違わない。
        let steady = render(&mut Engine::new(SR), &plan(&longer), 52_000);
        assert_eq!(
            bits(&heard[..36_000]),
            bits(&steady[..36_000]),
            "{instrument:?}"
        );
        assert_ne!(
            heard[36_001..36_100],
            steady[36_001..36_100],
            "{instrument:?}: 消音していません"
        );
        if instrument == Instrument::Saw {
            let last = heard
                .iter()
                .rposition(|sample| *sample != 0.0)
                .expect("sound");
            assert!((36_230..36_240).contains(&last), "{last}");
        }
    }
    // ハットの減り方はノートの長さ (秒) で決まる。遅くすると、そこからゆっくり減る (音量は飛ばない)。
    let fast = session(Instrument::Hat, 120.0, 4.0, &[(60, 0.0, 1.0, 127)]);
    let slow = edited(&fast, &[Command::TempoSet { bpm: 30.0 }]);
    let level = |samples: &[f32]| {
        (samples.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
    };
    let mut engine = Engine::new(SR);
    let mut changed = render(&mut engine, &plan(&fast), 6_000);
    changed.extend(render(&mut engine, &plan(&slow), 12_000));
    let steady = render(&mut Engine::new(SR), &plan(&fast), 18_000);
    assert_eq!(engine.census().started, 1);
    assert_eq!(bits(&changed[..6_000]), bits(&steady[..6_000]));
    let (kept, dropped) = (
        level(&changed[12_000..18_000]),
        level(&steady[12_000..18_000]),
    );
    assert!(
        kept > dropped * 1.5,
        "テンポを落としたあとの減り方が変わっていません ({kept} / {dropped})"
    );
    let (before, after) = (level(&changed[5_500..6_000]), level(&changed[6_000..6_500]));
    assert!(
        (after / before - 1.0).abs() < 0.25,
        "音量が飛んでいます ({before} → {after})"
    );
}

/// 計画を取り替えたとき、鳴っている発音は、自分のノート (クリップの ID とノートの ID) がまだあれば鳴り続ける。
#[test]
fn a_plan_switch_mid_note_keeps_releases_or_retunes_the_voice_by_note_id() {
    // ノート 1 は 0 拍めから 2 拍、ノート 2 は 0.25 拍めから 2 拍。0.5 拍 (12000 フレーム) で取り替える。
    let base = session(
        Instrument::Hat,
        120.0,
        4.0,
        &[(50, 0.0, 2.0, 100), (62, 0.25, 2.0, 100)],
    );
    let ids = note_ids(&base);
    let switch = |next: &Session, frames: usize| {
        let mut engine = Engine::new(SR);
        let mut heard = render(&mut engine, &plan(&base), 12_000);
        heard.extend(render(&mut engine, &plan(next), frames));
        (heard, engine)
    };
    let (steady, _) = switch(&base, 30_000);

    // 前のノートを消すと、後ろのノートの添字がずれる。それでも、後ろのノートは 1 ビットも変わらずに鳴り続ける
    // (ハットの雑音は、添字ではなくノートの ID で決まる)。消したノートは、余韻に入る。
    let removed = edited(
        &base,
        &[Command::NoteRemove {
            track: 1.into(),
            scene: 1.into(),
            note: 1.into(),
        }],
    );
    let (heard, engine) = switch(&removed, 30_000);
    assert_eq!(held(&engine), [ids[1]]);
    assert_eq!(engine.census().started, 2, "鳴り直しています");
    let only_second = session(Instrument::Hat, 120.0, 4.0, &[(62, 0.25, 2.0, 100)]);
    assert_eq!(note_ids(&only_second).len(), 1);
    let release = release_frames(SR);
    // 余韻が終わったあとは、後ろのノートだけの音。
    let tail = |samples: &[f32]| bits(&samples[12_000 + release..]);
    let alone: Vec<f32> = heard
        .iter()
        .zip(&steady)
        .map(|(heard, steady)| steady - heard)
        .collect();
    assert!(
        alone[12_000 + release..]
            .iter()
            .any(|sample| *sample != 0.0),
        "消したノートが鳴り続けています"
    );
    assert!(alone[12_000..12_000 + release]
        .iter()
        .any(|sample| *sample != 0.0));
    assert_ne!(tail(&heard), tail(&steady));

    // 再生位置を含んだまま動かしたノート (始まりを手前へ) は、鳴り直さない。
    let earlier = edited(
        &base,
        &[Command::NoteMove {
            track: 1.into(),
            scene: 1.into(),
            note: 2.into(),
            pitch: 62,
            start: 0.1,
        }],
    );
    let (heard, engine) = switch(&earlier, 30_000);
    assert_eq!(engine.census().started, 2);
    assert_eq!(held(&engine), ids);
    assert_eq!(
        bits(&heard),
        bits(&steady),
        "動かしただけで、音が変わっています"
    );

    // 再生位置より後ろへ動かしたノートは、離して、発音の拍が来たときに鳴り直す。
    let later = edited(
        &base,
        &[Command::NoteMove {
            track: 1.into(),
            scene: 1.into(),
            note: 2.into(),
            pitch: 62,
            start: 1.0,
        }],
    );
    let (_, engine) = switch(&later, 6_000);
    assert_eq!((held(&engine), engine.census().started), (vec![ids[0]], 2));
    let (_, engine) = switch(&later, 13_000);
    assert_eq!((held(&engine), engine.census().started), (ids.clone(), 3));

    // 高さを変えたノートは、鳴り直さずに、高さだけが変わる。
    let higher = edited(
        &base,
        &[Command::NoteMove {
            track: 1.into(),
            scene: 1.into(),
            note: 1.into(),
            pitch: 74,
            start: 0.0,
        }],
    );
    let (heard, engine) = switch(&higher, 30_000);
    assert_eq!((held(&engine), engine.census().started), (ids.clone(), 2));
    assert_eq!(bits(&heard[..12_000]), bits(&steady[..12_000]));
    assert_ne!(bits(&heard[12_000..]), bits(&steady[12_000..]));
}

/// 止めると余韻に入り、余韻は止めたあとも鳴って、決まった長さで終わる。起動し直すと、クリップは、そのフレームから、頭から鳴る。
#[test]
fn stopping_releases_the_voices_and_relaunching_starts_the_clip_from_its_beginning() {
    let playing = session(Instrument::Saw, 120.0, 1.0, &[(45, 0.0, 0.5, 127)]);
    let stopped = edited(&playing, &[Command::TrackStopNow { track: 1.into() }]);
    let relaunched = edited(
        &stopped,
        &[
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            },
            Command::ClipLaunch {
                track: 1.into(),
                scene: 1.into(),
            },
        ],
    );
    let steady = render(&mut Engine::new(SR), &plan(&playing), 28_000);
    let mut engine = Engine::new(SR);
    render(&mut engine, &plan(&playing), 6_000);
    let tail = render(&mut engine, &plan(&stopped), 2_000);
    let release = release_frames(SR);
    assert!(tail[..release].iter().all(|sample| *sample != 0.0) || tail[1] != 0.0);
    assert!(
        tail[release - 1] != 0.0,
        "余韻が、決まった長さより早く終わっています"
    );
    assert!(tail[release..].iter().all(|sample| sample.to_bits() == 0));
    assert_eq!(engine.census().sounding, 0);
    // ノートの途中 (0.33 拍め、フレーム 8000) で起動し直す: そのフレームから、曲の頭で起動したときと同じ音が鳴る。
    let rest = render(&mut engine, &plan(&relaunched), 20_000);
    assert_close(&rest, &steady[..20_000], "起動し直したあと");
    assert_eq!(engine.census().started, 2);
}

/// `actual` が、`expected` と (足し込みと式の丸めの違いを除いて) 同じ音か。無音どうしを比べていないことも確かめる。
fn assert_close(actual: &[f32], expected: &[f32], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}");
    assert!(expected.iter().any(|sample| *sample != 0.0), "{what}: 無音");
    let worst = actual
        .iter()
        .zip(expected)
        .map(|(a, b)| f64::from((a - b).abs()))
        .fold(0.0, f64::max);
    assert!(worst < 1e-6, "{what}: 差が {worst} あります");
}

/// 鳴っている途中のノートは、途中から鳴る (chase): 再生位置を移したとき、
/// 鳴らせる計画が遅れて届いたとき (デバイスのレートが分かる前に通り過ぎたノート)。発音は、そのフレームで、
/// 発音からの経過フレームぶん進んだ状態 (位相、音量、雑音の列) から始まる: 頭から鳴らし続けたときと同じ音になる。
/// 消音は、もとの拍で来る。
#[test]
fn a_note_under_way_sounds_from_the_frame_playback_enters_it() {
    /// エンジンを、フレーム [`ENTER`] でクリップに入る直前の状態にする。
    type Enter<'a> = Box<dyn Fn(&mut Engine) + 'a>;
    const ENTER: usize = 7_000;
    const TOTAL: usize = 50_000;
    for &instrument in BY_FORMULA {
        // 2 拍 (48000 フレーム) のノートと、その途中で始まって終わる短いノート。
        let notes = [(45, 0.0, 2.0, 127), (57, 0.5, 0.25, 90)];
        let playing = session(instrument, 120.0, 4.0, &notes);
        let ids = note_ids(&playing);
        let steady = render(&mut Engine::new(SR), &plan(&playing), TOTAL);
        let entered: [(&str, Enter<'_>); 2] = [
            (
                "位置の移動",
                Box::new(|engine| engine.locate(SampleFrame::new(ENTER as u64))),
            ),
            (
                "レートの合わない計画のあと",
                Box::new(|engine| {
                    render(engine, &plan_at(&playing, 44_100), ENTER);
                }),
            ),
        ];
        for (how, enter) in entered {
            let what = format!("{instrument:?}、{how}");
            let mut engine = Engine::new(SR);
            enter(&mut engine);
            let first = render(&mut engine, &plan(&playing), 1);
            assert_eq!(held(&engine), vec![ids[0]], "{what}");
            assert!(first[0] != 0.0 || instrument == Instrument::Saw, "{what}");
            let rest = render(&mut engine, &plan(&playing), TOTAL - ENTER - 1);
            assert_close(&rest, &steady[ENTER + 1..], &what);
            let census = engine.census();
            assert_eq!((census.started, census.sounding), (2, 0), "{what}");
        }
    }
}

/// 途中から鳴らすのは、まだ聞こえるノートだけ: 減りきった kick は鳴らさない。そのフレームで消音するノートも鳴らさない
/// (余韻だけが鳴ることはない)。
#[test]
fn a_note_that_has_died_away_or_ends_on_the_frame_is_not_resumed() {
    // 4 秒のノート。3.1 秒めには、kick は -120 dB より小さい。
    let long = plan(&session(
        Instrument::Kick,
        120.0,
        8.0,
        &[(36, 0.0, 8.0, 127)],
    ));
    let mut engine = Engine::new(SR);
    engine.locate(SampleFrame::new(150_000));
    let out = render(&mut engine, &long, 2_000);
    assert_eq!(engine.census().started, 0);
    assert!(out.iter().all(|sample| sample.to_bits() == 0));

    // フレーム 48000 ちょうどで消音するノート。そのフレームへ移る。
    let ending = plan(&session(
        Instrument::Saw,
        120.0,
        4.0,
        &[(45, 0.0, 2.0, 127)],
    ));
    let mut engine = Engine::new(SR);
    engine.locate(SampleFrame::new(48_000));
    let out = render(&mut engine, &ending, 2_000);
    assert_eq!(engine.held().count(), 0);
    assert!(out.iter().all(|sample| sample.to_bits() == 0));
    // 1 フレーム手前なら、1 フレームだけ鳴って、余韻に入る。
    let mut engine = Engine::new(SR);
    engine.locate(SampleFrame::new(47_999));
    let out = render(&mut engine, &ending, 2_000);
    assert!(out[0] != 0.0 && out[release_frames(SR)] != 0.0);
    assert!(out[release_frames(SR) + 1..]
        .iter()
        .all(|sample| sample.to_bits() == 0));
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 再生位置を移したとき、途中から鳴るのは、ちょうど「そのフレームの頭より前に発音していて、次のフレームでも
    /// 鳴っている、1 フレームより長いノート」。`Project` を直接読む別の計算 (全ノートをなめる) と比べる。
    /// 上限を超えるぶんは、発音の早い順 (同じなら並び順) に上限の数まで。
    #[test]
    fn locating_resumes_exactly_the_notes_under_way(
        notes in prop::collection::vec(
            (
                prop_oneof![Just(0.0), 0.0..1.0f64],
                prop_oneof![1e-7..3e-3f64, 0.01..1.0f64, Just(8.0)],
            ),
            1..80,
        ),
        length in prop_oneof![Just(1.0), Just(0.002), 0.001..2.0f64],
        tempo in prop_oneof![Just(120.0), Just(999.0), 20.0..999.0f64],
        rate in prop::sample::select(&RATES),
        frame in prop_oneof![0u64..2_000, 0u64..500_000],
    ) {
        let notes: Vec<NoteSpec> = notes
            .into_iter()
            .map(|(start, note_length)| (60, start * length, note_length, 100))
            .collect();
        let session = session(Instrument::Saw, tempo, length, &notes);
        let timeline = Timeline::new(
            SampleRate::new(rate).expect("rate"),
            Bpm::clamped(session.project().tempo_at_start()),
        );
        let position = timeline.beats_at(SampleFrame::new(frame)).ticks();
        let next = timeline.beats_at(SampleFrame::new(frame + 1)).ticks();
        let clip = clip_of(&session);
        let loop_ticks = Beats::from_f64(clip.length_beats)
            .map_or(MIN_LOOP, |length| length.max(MIN_LOOP))
            .ticks();
        let base = position.div_ceil(loop_ticks).saturating_sub(1) * loop_ticks;
        let mut expected: Vec<(u64, usize, NoteId)> = clip
            .notes()
            .iter()
            .enumerate()
            .filter_map(|(index, note)| {
                let start = Beats::from_f64(note.start).ok()?.ticks();
                let ticks = Beats::from_f64(note.length).ok()?.ticks().max(1);
                let end = start.saturating_add(ticks).min(loop_ticks);
                let long = end.saturating_sub(start) > timeline.whole_ticks_per_frame();
                let under_way = start < loop_ticks && base + start < position && base + end >= next;
                (long && under_way).then_some((start, index, note.id))
            })
            .collect();
        expected.sort_unstable();
        expected.truncate(VOICES_PER_TRACK);
        let mut expected: Vec<NoteId> = expected.into_iter().map(|(_, _, id)| id).collect();
        expected.sort_unstable();

        let mut engine = Engine::new(rate);
        engine.locate(SampleFrame::new(frame));
        // 0 フレームのブロック: 計画に合わせるだけで、このフレームのイベントは当てない。
        render(&mut engine, &plan_at(&session, rate), 0);
        prop_assert_eq!(held(&engine), expected);
    }
}

/// 途中から鳴らすノートを探す仕事は、クリップのノートの数によらない: 再生位置をまたぐノートを、索引の木から、
/// 発音の早い順に [`VOICES_PER_TRACK`] 個まで取り出すだけ。
#[test]
fn resuming_reads_a_bounded_number_of_notes_however_many_are_under_way() {
    let notes: Vec<NoteSpec> = (0..MAX_NOTES_PER_CLIP)
        .map(|_| (45, 0.0, 4.0, 100))
        .collect();
    let crowd = session(Instrument::Saw, 174.0, 4.0, &notes);
    let plan = plan(&crowd);
    let mut engine = Engine::new(SR);
    engine.locate(SampleFrame::new(20_000));
    let out = render(&mut engine, &plan, 512);
    let (work, census) = (engine.work(), engine.census());
    assert!(out.iter().any(|sample| *sample != 0.0));
    assert_eq!((census.started, census.sounding), (32, 32), "{census:?}");
    // 途中から鳴らすノート 1 つにつき、木を根から葉まで (行きと帰り)。それと、このブロックの走査のぶん。
    let log = u64::from(MAX_NOTES_PER_CLIP.ilog2());
    assert!(
        work.index_reads <= (VOICES_PER_TRACK as u64 + 2) * 2 * (log + 1) + 4 * (log + 1) + 2,
        "{work:?}"
    );
    // 発音の早い順 (同じなら並び順) に、上限の数まで。
    let ids = note_ids(&crowd);
    assert_eq!(held(&engine), ids[..VOICES_PER_TRACK]);
}

/// ループの終わりまで鳴るノートは、次の回の頭の発音と同じフレームで消音する。回ごとに発音は 1 つずつ増え、
/// 鳴っているのは、押さえている 1 つと、前の回の余韻だけ。
#[test]
fn a_loop_wrap_releases_the_previous_pass_and_starts_the_next() {
    let session = session(Instrument::Saw, 120.0, 0.25, &[(45, 0.0, 0.25, 127)]);
    let plan = plan(&session);
    let mut engine = Engine::new(SR);
    for pass in 1..=6u64 {
        // ループは 6000 フレーム。頭から 100 フレームめ (前の回の余韻のうち) で見る。
        render(&mut engine, &plan, if pass == 1 { 100 } else { 6_000 });
        let census = engine.census();
        assert_eq!(census.started, pass);
        assert_eq!(census.sounding, if pass == 1 { 1 } else { 2 });
        assert_eq!(engine.held().count(), 1);
    }
}

/// 再生位置を移すと、押さえている発音は離す (余韻は鳴る)。移った先で鳴っている途中のノートは、そこから鳴る。
/// 頭出し (`reset`) は、余韻ごと捨てる。
#[test]
fn locating_releases_and_resetting_cuts() {
    let session = session(Instrument::Saw, 120.0, 4.0, &[(45, 0.0, 2.0, 127)]);
    let plan = plan(&session);
    let mut engine = Engine::new(SR);
    render(&mut engine, &plan, 1_000);
    // ノートの外 (3 拍め) へ移る。
    engine.locate(SampleFrame::new(60_000));
    assert_eq!(engine.held().count(), 0);
    let tail = render(&mut engine, &plan, 1_000);
    let release = release_frames(SR);
    assert!(tail[release - 1] != 0.0);
    assert!(tail[release..].iter().all(|sample| sample.to_bits() == 0));
    assert_eq!(engine.census().started, 1);

    let mut engine = Engine::new(SR);
    render(&mut engine, &plan, 1_000);
    engine.reset();
    let census = engine.census();
    assert_eq!((census.sounding, census.cut), (0, 1));
    assert_eq!(engine.position(), SampleFrame::ZERO);
    // 頭からなので、もう一度発音する。
    let again = render(&mut engine, &plan, 1_000);
    assert_eq!(
        bits(&again),
        bits(&render(&mut Engine::new(SR), &plan, 1_000))
    );
}

/// 1 フレームより短いノートが 1 フレームに集まっても、仕事は上限までで止まる (#164): 発音は鳴る数の 3 倍まで、消音は押さえている
/// 発音のぶんだけ。索引を読む数も、二分探索のぶんしか増えない。少しずつずれて、木のいくつもの節に分かれていても、
/// ノートのデバイスがあっても (#459)。
#[test]
fn a_crowd_of_notes_shorter_than_a_frame_costs_no_more_than_the_voices_that_can_sound() {
    // 120 BPM・48 kHz の 1 フレーム。
    let frame = 1.0 / 24_000.0;
    let kinds = [None, Some(DeviceKind::Scale), Some(DeviceKind::Arpeggiator)];
    for (apart, kind) in [0.0, frame * 0.4]
        .into_iter()
        .flat_map(|own| kinds.map(|kind| (own, kind)))
    {
        let work = |notes: usize| {
            let all: Vec<NoteSpec> = (0..notes)
                .map(|own| own as f64 / notes as f64 * apart)
                .map(|own| (45, 100.5 * frame + own, 0.7 * frame, 100))
                .collect();
            let mut session = session(Instrument::Saw, 120.0, 4.0, &all);
            if let Some(kind) = kind {
                let insert = Command::DeviceInsert {
                    track: 1.into(),
                    position: 1,
                    kind,
                    chain: None,
                };
                session.dispatch(&insert).expect("a note device");
            }
            let plan = plan(&session);
            let mut engine = Engine::new(SR);
            let out = render(&mut engine, &plan, 512);
            // アルペジエーターのステップの頭は、ここにはない。
            let steps = kind == Some(DeviceKind::Arpeggiator);
            assert!(steps || out.iter().any(|x| *x != 0.0));
            let census = engine.census();
            let all = if steps { 0 } else { notes as u64 };
            assert!(
                steps || census.started + census.rejected == all,
                "{census:?}"
            );
            engine.work()
        };
        let (few, many) = (work(100), work(MAX_NOTES_PER_CLIP));
        let burst = 3 * VOICES_PER_TRACK as u64;
        assert!(
            many.events <= burst + VOICES_PER_TRACK as u64,
            "{kind:?}: {many:?}"
        );
        assert!(
            many.index_reads <= few.index_reads + 512 * 2 * 6 + 2 * 14 * 14,
            "{few:?} -> {many:?}"
        );
    }
}

/// 1 ブロックの仕事は、鳴っている発音の数と、そのブロックのイベントの数で決まる。ノートの数にはよらない。
#[test]
fn work_per_block_depends_on_active_voices_and_events_not_on_the_number_of_notes() {
    let log = |notes: usize| u64::from(notes.max(1).ilog2());
    // 上限の数のノートが 3 拍めから鳴るクリップと、16 個だけのクリップ。鳴り始める前のブロック。
    let waiting = |notes: usize| {
        let notes: Vec<NoteSpec> = (0..notes).map(|_| (45, 3.0, 1.0, 100)).collect();
        let plan = plan(&session(Instrument::Saw, 174.0, 4.0, &notes));
        let mut engine = Engine::new(SR);
        render(&mut engine, &plan, 512);
        render(&mut engine, &plan, 512);
        engine.work()
    };
    let (few, many) = (waiting(16), waiting(MAX_NOTES_PER_CLIP));
    assert_eq!((many.events, many.voice_visits), (0, 0));
    assert!(
        many.index_reads <= few.index_reads + 4 * 8 + 8,
        "{few:?} → {many:?}"
    );
    assert!(many.index_reads <= 4 * (log(MAX_NOTES_PER_CLIP) + 1) + 2);

    // 上限の数のノートが同時に鳴り続けるクリップ。発音のブロックは、ノートの数のイベントが来る。
    // そのあとのブロックは、鳴っている発音 (上限 32) だけを見る。
    let notes: Vec<NoteSpec> = (0..MAX_NOTES_PER_CLIP)
        .map(|_| (45, 0.0, 4.0, 100))
        .collect();
    let crowd = session(Instrument::Saw, 174.0, 4.0, &notes);
    let ids = note_ids(&crowd);
    let plan = plan(&crowd);
    let mut engine = Engine::new(SR);
    render(&mut engine, &plan, 512);
    // 同じフレームに来た発音は、鳴る数 (上限) の 3 倍より多くは当てない: 当てても、鳴る前に横取りされる。
    // 数えたものは、1 つずつ当てたときと同じ (4096 個が始まり、最後の 32 個が残る)。
    let burst = 3 * VOICES_PER_TRACK as u64;
    assert!(engine.work().events <= burst, "{:?}", engine.work());
    assert!(
        engine.work().index_reads <= burst + 8 * (log(MAX_NOTES_PER_CLIP) + 1),
        "{:?}",
        engine.work()
    );
    let census = engine.census();
    assert_eq!(
        (
            census.started,
            census.stolen,
            census.rejected,
            census.sounding
        ),
        (4096, 4096 - 32, 0, 32),
        "{census:?}"
    );
    assert_eq!(held(&engine), ids[MAX_NOTES_PER_CLIP - VOICES_PER_TRACK..]);
    // ループの折り返し (4 拍 = 66206.9 フレーム) のブロックも同じ: 4096 個の消音と 4096 個の発音が、同じフレームに来る。
    // 消音は、押さえている発音 (上限 32) のぶんだけを当てる。
    let mut wrap = Engine::new(SR);
    render(&mut wrap, &plan, 512);
    render(&mut wrap, &plan, 65_536);
    assert_eq!(wrap.work().events, 0);
    render(&mut wrap, &plan, 512);
    assert!(
        wrap.work().events <= burst + VOICES_PER_TRACK as u64,
        "{:?}",
        wrap.work()
    );
    assert!(
        wrap.work().index_reads <= burst + 16 * (log(MAX_NOTES_PER_CLIP) + 1),
        "{:?}",
        wrap.work()
    );
    let census = wrap.census();
    assert_eq!(
        (
            census.started,
            census.released,
            census.stolen,
            census.rejected
        ),
        (8192, 32, 8192 - 32, 0),
        "{census:?}"
    );
    // 前の回の 32 個は、横取りされて 1 ms で消えた (折り返しは、このブロックの 158 フレームめ)。
    assert_eq!((census.sounding, census.fading), (32, 0), "{census:?}");
    assert_eq!(held(&wrap), ids[MAX_NOTES_PER_CLIP - VOICES_PER_TRACK..]);
    render(&mut wrap, &plan, 512);
    for _ in 0..20 {
        render(&mut engine, &plan, 512);
        let work = engine.work();
        assert_eq!(
            (work.events, work.voice_visits),
            (0, VOICES_PER_TRACK as u64)
        );
        assert!(
            work.index_reads <= 4 * (log(MAX_NOTES_PER_CLIP) + 1) + 2,
            "{work:?}"
        );
    }
    // 計画を取り替えたブロックだけ、押さえている発音を、もう 1 度ずつ見る。
    let again = self::plan(&session(
        Instrument::Saw,
        174.0,
        4.0,
        &[(45, 0.0, 4.0, 100)],
    ));
    render(&mut engine, &again, 512);
    assert_eq!(engine.work().voice_visits, 2 * VOICES_PER_TRACK as u64);
}

/// 1 拍の tick 数は、[`oracle`] に書き写した値と同じ。
#[test]
fn the_oracle_uses_the_same_tick_resolution() {
    assert_eq!(TICKS_PER_BEAT, 9_676_800);
    assert_eq!(oracle::ticks(1.0), u128::from(TICKS_PER_BEAT));
}

/// 止めたあとの無音の区間をどう切っても、起動し直したあとの音は同じ: 止めたトラックのエフェクトの状態
/// (フィルターの積分器、向かっている途中の値、クラッシャーが持っているサンプル) は、余韻の最後のフレームで捨てる。
/// 次のブロックの先頭まで持ち越すと、そのブロックが起動の計画だったときに、古い状態のまま鳴り始める。
#[test]
fn the_cut_of_the_silent_gap_while_stopped_does_not_change_the_relaunch() {
    type Shape = (&'static str, Vec<Command>, Vec<Command>);
    // 止めてから起動し直すまでは 241 フレーム (余韻の 240 フレームより 1 フレーム長い)。後ろの 141 フレームの切り方を変える。
    const GAP: usize = 141;
    let shapes: [Shape; 3] = [
        (
            "filter",
            vec![
                Command::tune(1, ParamId::Filter, Filter::Lowpass),
                Command::tune(1, ParamId::CutoffHz, 200.0),
                Command::tune(1, ParamId::Resonance, 1.0),
            ],
            vec![],
        ),
        (
            "ramp",
            vec![Command::tune(1, ParamId::GainDb, 0.0)],
            // 止めてから 100 フレームめに動かす: 余韻が終わるとき、値はまだ向かっている途中。
            vec![Command::tune(1, ParamId::GainDb, -30.0)],
        ),
        (
            "crusher",
            vec![
                Command::tune(1, ParamId::CrushBits, 4.0),
                Command::tune(1, ParamId::CrushRateHz, 300.0),
            ],
            vec![],
        ),
    ];
    let mut cuts: Vec<Vec<usize>> = (0..=GAP).map(|first| vec![first, GAP - first]).collect();
    cuts.extend([
        vec![28, 113],
        vec![1; GAP],
        vec![70, 1, 69, 1],
        vec![139, 1, 1],
    ]);
    let mut different = Vec::new();
    for (name, shape, moved) in shapes {
        // 2 つめのノートは、クリップの頭から 11 フレームあとに発音する。
        let notes = [(45, 0.0, 0.5, 127), (57, 0.000_5, 0.2, 127)];
        let mut playing = session(Instrument::Saw, 120.0, 1.0, &notes);
        for command in &shape {
            playing.dispatch(command).expect("shape");
        }
        let stopped = edited(
            &playing,
            &[
                Command::TrackStopNow { track: 1.into() },
                Command::LaunchSetQuantize {
                    quantize: LaunchQuantize::None,
                },
            ],
        );
        let waiting = edited(&stopped, &moved);
        let relaunched = edited(
            &waiting,
            &[Command::ClipLaunch {
                track: 1.into(),
                scene: 1.into(),
            }],
        );
        let after = |cut: &[usize]| {
            let mut engine = Engine::new(SR);
            render(&mut engine, &plan(&playing), 6_000);
            render(&mut engine, &plan(&stopped), 100);
            let waiting = plan(&waiting);
            for frames in cut {
                render(&mut engine, &waiting, *frames);
            }
            bits(&render(&mut engine, &plan(&relaunched), 500))
        };
        let expected = after(&[GAP]);
        if let Some(cut) = cuts.iter().find(|cut| after(cut) != expected) {
            different.push(format!("{name}: {cut:?}"));
        }
    }
    assert!(
        different.is_empty(),
        "止めているあいだの切り方で、起動し直したあとの音が変わります (エフェクト: 切り方): {different:?}"
    );
}

/// 再生位置を、発音のフレームちょうどへ移しても、鳴っていた発音は 1 ms かけて消える (その場では切れない)。
/// 「まだ 1 フレームも鳴っていない」かどうかは、発音したフレームと再生位置を比べては決められない: 位置は巻き戻る。
#[test]
fn locating_onto_a_note_on_frame_still_fades_the_stolen_voices() {
    let notes: Vec<NoteSpec> = (0..VOICES_PER_TRACK).map(|_| (45, 0.0, 1.0, 127)).collect();
    let plan = plan(&session(Instrument::Saw, 120.0, 4.0, &notes));
    let mut engine = Engine::new(SR);
    let before = render(&mut engine, &plan, 6_000);
    // 32 個とも、フレーム 0 で発音している。そこへ戻ると、同じ 32 個がもう一度発音して、前の 32 個を横取りする。
    engine.locate(SampleFrame::ZERO);
    let after = render(&mut engine, &plan, 1);
    let census = engine.census();
    assert_eq!(
        (census.stolen, census.fading, census.rejected),
        (32, 32, 0),
        "{census:?}"
    );
    let (last, first) = (f64::from(before[5_999]), f64::from(after[0]));
    assert!(last.abs() > 1.0, "鳴っていません ({last})");
    assert!(
        (first - last).abs() < 0.2,
        "位置を移したフレームで、{last} から {first} へ跳ねています"
    );
    let fade = fade_frames(SR);
    let rest = render(&mut engine, &plan, fade);
    assert_eq!(engine.census().fading, 0);
    let step = rest
        .windows(2)
        .map(|pair| f64::from((pair[1] - pair[0]).abs()))
        .fold((f64::from(rest[0]) - first).abs(), f64::max);
    assert!(step < 0.2, "消えていく途中で、差が {step} あります");
}

/// サンプルレートの合わない計画が来ているあいだ (無音で、位置だけ進む) に過ぎた消音を、落とさない:
/// 合わない計画に入ったところで、発音もエフェクトも捨てる。合う計画に戻ったとき、押さえたままの発音は残っていない。
#[test]
fn a_note_off_that_passes_under_a_mismatched_plan_is_not_lost() {
    let session = session(Instrument::Saw, 120.0, 4.0, &[(45, 0.0, 0.5, 127)]);
    let matching = plan(&session);
    let other = plan_at(&session, 44_100);
    let mut engine = Engine::new(SR);
    render(&mut engine, &matching, 6_000);
    assert_eq!(engine.held().count(), 1);
    let silent = render(&mut engine, &other, 8_000);
    assert!(silent.iter().all(|sample| sample.to_bits() == 0));
    let census = engine.census();
    assert_eq!(
        (engine.held().count(), census.sounding, census.cut),
        (0, 0, 1),
        "{census:?}"
    );
    // 消音はフレーム 12000 だった。同じ計画 (同じ印) に戻っても、鳴らない。
    let back = render(&mut engine, &matching, 12_000);
    let census = engine.census();
    assert_eq!(
        (engine.held().count(), census.sounding),
        (0, 0),
        "{census:?}"
    );
    assert!(back.iter().all(|sample| sample.to_bits() == 0));
}

/// 横取りが 1 ms のあいだに 2 度あっても、2 度めの新しいノートは鳴る: 消えていく途中の発音は、発音の置き場とは別の
/// 置き場 (同じ数だけある) で消える。前に横取りした置き場が、すぐにまた選ばれても、断らない。
#[test]
fn a_second_steal_within_the_fade_still_plays_the_new_note() {
    let mut notes: Vec<NoteSpec> = (0..VOICES_PER_TRACK).map(|_| (36, 0.0, 2.0, 100)).collect();
    // フレーム 6000 で 12 フレームだけのノート、フレーム 6024 (前の横取りが消えきる前) で 1 拍のノート。
    notes.extend([(60, 0.25, 0.000_5, 100), (72, 0.251, 1.0, 100)]);
    let session = session(Instrument::Saw, 120.0, 4.0, &notes);
    let ids = note_ids(&session);
    let mut engine = Engine::new(SR);
    render(&mut engine, &plan(&session), 6_025);
    let census = engine.census();
    assert_eq!(
        (census.stolen, census.fading, census.rejected),
        (2, 2, 0),
        "{census:?}"
    );
    assert!(held(&engine).contains(&ids[VOICES_PER_TRACK + 1]));
}
