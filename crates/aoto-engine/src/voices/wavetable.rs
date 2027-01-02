//! ウェーブテーブルの発音: 並んだ波形のあいだの位置を、包絡と、動く値 ([`Waving`]) が動かす。
//!
//! 位相は、高さが動かないあいだはフレームの 1 次式なので、途中から鳴らすときの状態は式で求まる。鳴っているあいだは足し込む。
//!
//! 表は、高さに合う段を読むので、折り返さない。ワープは位相を曲げるので折り返す。抑えていない (音色のうち)。

use aoto_core::{DeviceSettings, SampleRate, WaveTable};
use aoto_pcm::Table;

use super::amp::{Amp, Loudness, BATCH};
use super::envelope::{Contour, Envelope};
use super::moving::{Own, Waving};
use super::sampler::frames;
use super::source::Fade;
use super::sway::Sweep;
use super::tables::Shared;
use crate::synth::osc::MAX_PHASE_INCREMENT;
use crate::synth::wavetable::Steps;

/// ワープ 1 で、周期の前半が縮む先 (周期に対する割合)。画面の絵も、これで曲げる。
pub const NARROWEST: f64 = 0.01;

/// 音作りの済んだウェーブテーブル。時間はエンジンのフレーム。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Patch {
    pub(super) loudness: Loudness,
    pub(super) table: Shared,
    pub(super) position: f64,
    pub(super) warp: f64,
    /// 位置を動かす幅と、その包絡。包絡は、鍵を離しても続く。
    pub(super) amount: f64,
    pub(super) sweep: Contour,
}

impl Patch {
    /// 音源の設定から、`rate` のエンジンのための 1 組を作る。aoto の表がまだなければ、作る。`own` は、選んだファイルの表 `own` を読む
    /// (まだ届いていなければ `None`: 鳴らない)。
    pub(super) fn of(
        settings: &DeviceSettings,
        own: Option<&Table>,
        rate: SampleRate,
    ) -> Option<Self> {
        let DeviceSettings::Instrument {
            sampler, wavetable, ..
        } = settings
        else {
            return None;
        };
        Some(Self {
            loudness: Loudness::of(sampler, rate),
            table: match wavetable.wt_table {
                WaveTable::Own => Shared::Own(own?.clone()),
                built => Shared::of(built)?,
            },
            position: wavetable.wt_position.into(),
            warp: wavetable.wt_warp.into(),
            amount: wavetable.wt_amount.into(),
            sweep: Contour {
                attack: frames(wavetable.wt_attack_ms, rate),
                decay: frames(wavetable.wt_decay_ms, rate),
                sustain: f64::from(wavetable.wt_sustain),
            },
        })
    }
}

/// 位相を、周期の頭へ寄せる。前半の半周期を `half` (0.5 で、そのまま) に縮め、残りを伸ばす。
#[inline]
fn bent(phase: f64, half: f64) -> f64 {
    if phase < half {
        phase * (0.5 / half)
    } else {
        0.5 + (phase - half) * (0.5 / (1.0 - half))
    }
}

/// ウェーブテーブルの発音 1 つ。
#[derive(Debug, Clone)]
pub(super) struct Wave {
    /// `position` と `warp` は、最後に聞いた値 ([`Waving`])。
    patch: Patch,
    /// 位相 (周期)。
    phase: f64,
    /// 1 フレームの位相の進みと、それに合う段。
    increment: f64,
    steps: Steps,
    amp: Amp,
    sweep: Envelope,
}

impl Wave {
    /// 発音から `age` フレームめ。`increment` は、ノートの高さの 1 フレームの位相の進み。
    pub(super) fn at(patch: &Patch, increment: f64, velocity: f64, age: u64) -> Self {
        #[expect(
            clippy::cast_precision_loss,
            reason = "経過フレーム数は、2^53 (48 kHz で 5900 年) よりずっと小さい"
        )]
        let frames = age as f64;
        let increment = increment.min(MAX_PHASE_INCREMENT);
        Self {
            patch: patch.clone(),
            phase: (frames * increment).fract(),
            increment,
            steps: Steps::of(increment),
            amp: Amp::at(patch.loudness, velocity, age),
            sweep: Envelope::at(&patch.sweep, age),
        }
    }

    /// 高さを変える。位相と音量は途切れない。
    pub(super) fn tune(&mut self, increment: f64) {
        self.increment = increment.min(MAX_PHASE_INCREMENT);
        self.steps = Steps::of(self.increment);
    }

    pub(super) fn release(&mut self) {
        self.amp.release();
    }

    pub(super) fn is_done(&self) -> bool {
        self.amp.is_done()
    }

    /// `out` に足す。`moves` があれば、そのフレームごとの値を、`sweep` で揺らして聞く。足したフレーム数 (鳴り終わるか、`fade` が消えきるまで) を返す。
    pub(super) fn render(
        &mut self,
        fade: Option<&mut Fade>,
        (moves, sweep): (Option<Waving<'_>>, Option<Sweep<'_>>),
        out: &mut [f64],
    ) -> usize {
        if let (Some(moves), Some(sweep)) = (moves, sweep) {
            return self.swaying(fade, (moves, sweep), out);
        }
        let mut amp = self.amp;
        let written = amp.render(fade, out, |range| {
            let count = range.len();
            self.waves(moves.map(|own| own.part(range)), count)
        });
        self.amp = amp;
        written
    }

    /// 自分の揺れのある発音の [`render`](Self::render)。揺れないノートの道に、この計算を混ぜない (混ぜると、揺れのない曲が 2〜4 % 重くなる)。
    #[inline(never)]
    fn swaying(
        &mut self,
        mut fade: Option<&mut Fade>,
        (moves, mut sweep): (Waving<'_>, Sweep<'_>),
        out: &mut [f64],
    ) -> usize {
        let mut written = 0;
        for chunk in out.chunks_mut(BATCH) {
            let mut own = Own::default();
            let moves = moves.part(written..written + chunk.len());
            let moves = moves.swung(&sweep.next(chunk.len()), &mut own);
            let count = self.render(fade.as_deref_mut(), (Some(moves), None), chunk);
            written += count;
            if count < chunk.len() {
                break;
            }
        }
        written
    }

    /// 次の `count` フレームの波。
    #[inline]
    fn waves(&mut self, moves: Option<Waving<'_>>, count: usize) -> [f64; BATCH] {
        let mut positions = [self.patch.position; BATCH];
        let mut warps = [self.patch.warp; BATCH];
        if let Some(moves) = moves {
            let heard = moves.position.iter().zip(moves.warp);
            for ((position, warp), own) in positions.iter_mut().zip(&mut warps).zip(heard) {
                (*position, *warp) = (*own.0, *own.1);
                (self.patch.position, self.patch.warp) = (*own.0, *own.1);
            }
        }
        if self.patch.amount != 0.0 {
            for position in positions.iter_mut().take(count) {
                *position += self.patch.amount * self.sweep.tick(&self.patch.sweep);
            }
        }
        let mut waves = [0.0; BATCH];
        let mut reader = self.patch.table.reader(self.steps);
        let places = positions.into_iter().zip(warps).take(count);
        for (wave, (position, warp)) in waves.iter_mut().zip(places) {
            let half = 0.5 - (0.5 - NARROWEST) * warp;
            let phase = bent(self.phase, half);
            *wave = reader.read(position, phase, 2.0 * half - 1.0);
            self.phase += self.increment;
            self.phase -= f64::from(u8::from(self.phase >= 1.0));
        }
        waves
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{AssetSource, Identity};
    use aoto_pcm::{Cut, Loader, Shelf, SoundKey};
    use proptest::prelude::*;

    use super::super::amp::SYNTH_AMP;
    use super::*;

    const RATE: f64 = 48_000.0;

    fn patch(table: WaveTable, position: f64, warp: f64) -> Patch {
        with(Shared::of(table).expect("a table"), position, warp)
    }

    /// 音声ファイルにした波形 `waves` (何周期でも) の表。
    fn own(waves: &[f64]) -> Shared {
        let rate = SampleRate::new(44_100).expect("rate");
        let mut loader = Loader::new(waves.len() as u64, 1, rate).expect("memory");
        loader.push(waves);
        let sound = loader.finish().expect("a sound");
        let source = AssetSource {
            name: "own.wav".to_owned(),
            content: Identity::from_digest(100, [1; 32]),
            channels: 1,
            sample_rate: 44_100,
            frames: waves.len() as u64,
        };
        // 借りているものがあるあいだに捨てた置き場は、それを置いていく。
        let mut shelf = Shelf::new(1 << 26);
        let room = shelf.reserve(1).expect("room");
        let cut = Cut::of(source.content, &sound).expect("a length that fits");
        shelf.insert_table(room, cut).expect("room");
        let lent = shelf.lend(SoundKey::table(&source));
        Shared::Own(lent.table(&source).expect("a table").clone())
    }

    fn with(table: Shared, position: f64, warp: f64) -> Patch {
        let held = Contour {
            attack: 0,
            decay: 0,
            sustain: 1.0,
        };
        Patch {
            loudness: Loudness {
                contour: held,
                release: 480,
                gain: 1.0,
            },
            table,
            position,
            warp,
            amount: 0.0,
            sweep: held,
        }
    }

    fn play(voice: &mut Wave, frames: usize) -> Vec<f64> {
        let mut out = vec![0.0; frames];
        voice.render(None, (None, None), &mut out);
        out
    }

    fn furthest(left: &[f64], right: &[f64]) -> f64 {
        assert_eq!(left.len(), right.len());
        let far = left.iter().zip(right).map(|(l, r)| (l - r).abs());
        far.fold(0.0, f64::max)
    }

    /// 部品を使わない式と比べる: 位置 1/3 と 2/3 と 1 は、三角・ノコギリ・矩形。ワープは、位相だけを変える。
    #[test]
    fn it_is_the_wave_at_the_position() {
        type Shape = fn(f64) -> f64;
        // 大きさ (RMS) は、ノコギリ (1/√3) にそろえてある。
        let root = 3.0_f64.sqrt().recip();
        // 3 つめは、前半の平均: ワープで残る直流は、引いてある。
        let shapes: [(f64, f64, f64, Shape); 3] = [
            (1.0 / 3.0, 1.0, 0.5, |p| {
                1.0 - 4.0 * ((p + 0.25).fract() - 0.5).abs()
            }),
            (2.0 / 3.0, 1.0, 0.5, |p| 1.0 - 2.0 * p),
            (1.0, root, 1.0, |p| if p < 0.5 { 1.0 } else { -1.0 }),
        ];
        for (position, level, mean, shape) in shapes {
            for (warp, half) in [(0.0, 0.5), (0.5, 0.255), (1.0, 0.01)] {
                let own = patch(WaveTable::Shapes, position, warp);
                let heard = play(&mut Wave::at(&own, 40.0 / RATE, 1.0, 0), 4_800);
                let told = (0..4_800).map(|frame| {
                    let phase = (40.0 / RATE * f64::from(frame)).fract();
                    let phase = if phase < half {
                        0.5 * phase / half
                    } else {
                        0.5 + 0.5 * (phase - half) / (1.0 - half)
                    };
                    let offset = mean * (2.0 * half - 1.0);
                    (phase, (shape(phase) - offset) * level * SYNTH_AMP)
                });
                // 段差のそばは、帯域を制限してあるので違う。
                let near =
                    |phase: f64| (phase - phase.round()).abs().min((phase - 0.5).abs()) < 0.03;
                for (own, (phase, told)) in heard.iter().zip(told) {
                    let far = (own - told).abs();
                    assert!(
                        near(phase) || far < 0.004,
                        "{position} {warp} {phase}: {far}"
                    );
                }
            }
        }
    }

    /// 包絡は、位置を動かす。範囲の外へは、出ない。
    #[test]
    fn the_sweep_moves_the_position_and_stops_at_the_ends() {
        let still = |position| {
            let own = patch(WaveTable::Sync, position, 0.0);
            play(&mut Wave::at(&own, 110.0 / RATE, 1.0, 0), 2_000)
        };
        for (position, amount, told) in [(0.2, 0.3, 0.5), (0.2, 1.0, 1.0), (0.8, -1.0, 0.0)] {
            let mut own = patch(WaveTable::Sync, position, 0.0);
            own.amount = amount;
            let heard = play(&mut Wave::at(&own, 110.0 / RATE, 1.0, 0), 2_000);
            assert!(furthest(&heard, &still(told)) < 1e-7);
        }
    }

    /// 動いている値を聞き、止まったあとは、その値で鳴り続ける。
    #[test]
    fn a_moved_value_is_heard_and_held() {
        let (from, to) = (
            patch(WaveTable::Comb, 0.1, 0.0),
            patch(WaveTable::Comb, 0.9, 0.7),
        );
        let increment = 110.0 / RATE;
        let mut voice = Wave::at(&from, increment, 1.0, 0);
        let (position, warp) = (vec![0.9; 1_000], vec![0.7; 1_000]);
        let moves = Waving {
            position: &position,
            warp: &warp,
        };
        let mut heard = vec![0.0; 1_000];
        voice.render(None, (Some(moves), None), &mut heard);
        heard.extend(play(&mut voice, 1_000));
        let told = play(&mut Wave::at(&to, increment, 1.0, 0), 2_000);
        assert_eq!(heard, told);
    }

    /// 高さを変えると、読む段も替わる: 上げても折り返さず、下げても暗いままにならない。
    #[test]
    fn a_new_pitch_reads_the_steps_that_fit_it() {
        let own = patch(WaveTable::Shapes, 1.0, 0.0);
        for (from, to) in [(0.001, 0.08), (0.08, 0.001)] {
            let mut tuned = Wave::at(&own, from, 1.0, 0);
            tuned.tune(to);
            assert_eq!(
                play(&mut tuned, 2_000),
                play(&mut Wave::at(&own, to, 1.0, 0), 2_000)
            );
        }
    }

    /// ワープしても、真ん中はずれない (直流は、鳴り始めと鳴り終わりのクリックになり、ほかの音の余裕も減らす)。
    #[test]
    fn a_warped_wave_stays_centred() {
        for table in WaveTable::BUILT.iter().copied() {
            for (position, warp) in [(0.0, 1.0), (0.37, 0.5), (0.63, 0.9), (1.0, 1.0)] {
                let own = patch(table, position, warp);
                // 101 周期。位相はどれも違うので、平均が 1 周期の平均になる。
                let wave = play(&mut Wave::at(&own, 101.0 / 65_536.0, 1.0, 0), 65_536);
                let mean = wave.iter().sum::<f64>() / wave.len() as f64;
                assert!(
                    mean.abs() < 1e-3 * SYNTH_AMP,
                    "{table:?} {position} {warp}: {mean}"
                );
            }
        }
    }

    /// 倍音でないところ (折り返しと、読むときの誤差) の、音全体に対する大きさ (dB)。`note` は、2^16 フレームの中の周期の数で、奇数。
    fn folded_db(own: &Patch, note: usize) -> f64 {
        const LENGTH: usize = 1 << 16;
        let mut voice = Wave::at(own, note as f64 / LENGTH as f64, 1.0, 0);
        let wave = play(&mut voice, LENGTH);
        // 1 周期の中の同じ場所の値を平均すると、倍音だけが残る: 周期の数が奇数なので、場所は全部違い、並べ替えると 1 周期の形になる。
        let mut shape = vec![0.0; LENGTH];
        for (frame, value) in wave.iter().enumerate() {
            shape[frame * note % LENGTH] = *value;
        }
        // 倍音は、ナイキスト周波数までの、なめらかな成分。
        let harmonics = LENGTH / 2 / note;
        let total: f64 = shape.iter().map(|own| own * own).sum::<f64>() / LENGTH as f64;
        let kept: f64 = (1..=harmonics)
            .map(|k| {
                let turn = std::f64::consts::TAU * k as f64 / LENGTH as f64;
                let (mut re, mut im) = (0.0, 0.0);
                for (at, own) in shape.iter().enumerate() {
                    let (sin, cos) = (turn * at as f64).sin_cos();
                    re += own * cos;
                    im += own * sin;
                }
                2.0 * (re * re + im * im) / (LENGTH as f64).powi(2)
            })
            .sum();
        10.0 * ((total - kept).max(1e-30) / total).log10()
    }

    /// 表は、高いノートでも折り返さない。折り返すのは、ワープだけ (ヘルプに書いてある)。
    #[test]
    fn only_the_warp_folds_back() {
        // 1 kHz、2.1 kHz、4.2 kHz の近く。
        for note in [1_427, 2_857, 5_717] {
            for table in WaveTable::BUILT.iter().copied() {
                let [still, half, full] =
                    [0.0, 0.5, 1.0].map(|warp| folded_db(&patch(table, 0.6, warp), note));
                println!(
                    "{} Hz {table:?}: warp 0 {still:.0} dB, 0.5 {half:.0} dB, 1 {full:.0} dB",
                    (note as f64 * RATE / 65_536.0).round()
                );
                assert!(still < -60.0, "{table:?} {note}: {still}");
                assert!(full > -40.0, "{table:?} {note}: {full}");
            }
        }
    }

    /// 音声ファイルから作った表も、aoto の表と同じだけしか折り返さない: 段差だけの波でも、雑音でも、1 を大きく超える波でも。
    #[test]
    fn a_table_from_a_file_folds_no_more_than_the_tables_of_aoto() {
        let pulse = |at: usize| if at % 2_048 < 300 { 8.0 } else { -8.0 };
        let saw = |at: usize| 1.0 - (at % 2_048) as f64 / 1_024.0;
        let mut noise = crate::synth::noise::WhiteNoise::new(7);
        let hiss: Vec<f64> = (0..4 * 2_048).map(|_| noise.tick()).collect();
        let sounds = [
            ("pulse", (0..2_048).map(pulse).collect::<Vec<f64>>()),
            (
                "saw to pulse",
                (0..4_096)
                    .map(|at| if at < 2_048 { saw(at) } else { pulse(at) })
                    .collect(),
            ),
            ("noise", hiss),
            (
                "a short square",
                (0..100)
                    .map(|at| if at < 50 { 1.0 } else { -1.0 })
                    .collect(),
            ),
        ];
        for note in [1_427, 2_857, 5_717] {
            let built = WaveTable::BUILT.iter().copied();
            let worst = built.map(|table| folded_db(&patch(table, 0.6, 0.0), note));
            let worst = worst.fold(f64::MIN, f64::max);
            for (name, waves) in &sounds {
                let found = folded_db(&with(own(waves), 0.6, 0.0), note);
                println!("{note} {name}: {found:.0} dB, the worst of aoto {worst:.0} dB");
                assert!(
                    found < -60.0 && found < worst + 3.0,
                    "{name} {note}: {found} {worst}"
                );
            }
        }
    }

    /// 同じ波形なら、aoto の表と 1 ビットも違わない音: 作り方も読み方も同じ。
    #[test]
    fn the_same_wave_from_a_file_is_the_same_sound() {
        // 32-bit のファイルに書いても変わらない値の、段々の波。
        let steps: Vec<f64> = (0..4_096)
            .map(|at| f64::from((at / 128) % 7) / 8.0 - 0.375)
            .collect();
        let built = crate::synth::wavetable::Wavetable::from_frames(&steps).expect("a table");
        let from_file = own(&steps);
        assert_eq!(*from_file, built);
    }

    fn contour() -> impl Strategy<Value = Contour> {
        (0..3_000_u32, 0..3_000_u32, 0.0..=1.0_f64).prop_map(|(attack, decay, sustain)| Contour {
            attack,
            decay,
            sustain,
        })
    }

    fn patches() -> impl Strategy<Value = Patch> {
        let table = prop::sample::select(WaveTable::BUILT.to_vec());
        let sound = (table, 0.0..=1.0_f64, 0.0..=1.0_f64, -1.0..=1.0_f64);
        (contour(), contour(), 1..3_000_u32, sound).prop_map(
            |(contour, sweep, release, (table, position, warp, amount))| Patch {
                loudness: Loudness {
                    contour,
                    release,
                    gain: 1.0,
                },
                amount,
                sweep,
                ..patch(table, position, warp)
            },
        )
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(100))]

        /// どこで区切っても同じ音で、途中から鳴らしても、頭から鳴らしたときと同じ音になる。いつかは鳴り終わる。
        #[test]
        fn it_does_not_depend_on_blocks_or_on_where_it_starts(
            patch in patches(),
            hz in 20.0..12_000.0_f64,
            cuts in prop::collection::vec(1..700_usize, 1..8),
            age in 0..6_000_u64,
        ) {
            let increment = hz / RATE;
            let begun = || Wave::at(&patch, increment, 1.0, 0);
            let mut whole_voice = begun();
            let whole = play(&mut whole_voice, 8_000);
            let (mut voice, mut parts) = (begun(), Vec::new());
            for cut in cuts.iter().cycle() {
                let left = 8_000 - parts.len();
                if left == 0 {
                    break;
                }
                parts.extend(play(&mut voice, left.min(*cut)));
            }
            prop_assert_eq!(&parts, &whole);
            prop_assert!(whole.iter().all(|own| own.is_finite()));

            let from = usize::try_from(age).expect("small");
            let late = play(&mut Wave::at(&patch, increment, 1.0, age), 8_000 - from);
            // 段差のそばでは、位相の丸めの違いが、傾きのぶん大きくなる。
            prop_assert!(furthest(&late, &whole[from..]) < 1e-5);

            whole_voice.release();
            play(&mut whole_voice, 3_100);
            prop_assert!(whole_voice.is_done());
        }
    }
}
