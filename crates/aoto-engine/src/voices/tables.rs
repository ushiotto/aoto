//! ウェーブテーブルの音源の表。aoto の表はどれも式から作り、`own` は、置き場から借りる ([`Shared`])。
//!
//! 使う表だけを、計画を作る側 (音声スレッドの外) が 1 度だけ作り、作ったものは持ち続ける。だから、鳴っているあいだに
//! 表を替えても、何も解放しない。どの波形も、大きさ (RMS) はノコギリと同じ。

use std::f64::consts::TAU;
use std::ops::Deref;
use std::sync::OnceLock;

use aoto_core::WaveTable;
use aoto_pcm::Table;

use crate::synth::noise::WhiteNoise;
use crate::synth::wavetable::{Wavetable, WAVETABLE_SIZE};

/// 1 つの表の波形の数。
const FRAMES: usize = 16;
/// 倍音で書く表の、倍音の数。
const HARMONICS: usize = WAVETABLE_SIZE / 2 - 1;

static TABLES: [OnceLock<Option<Wavetable>>; WaveTable::ALL.len()] =
    [const { OnceLock::new() }; WaveTable::ALL.len()];

/// 作ってある表。写しても、捨てても、メモリは動かない。
#[derive(Debug, Clone)]
pub(crate) enum Shared {
    Built(&'static Wavetable),
    /// 音声ファイルから作ったもの。持っているあいだ、置き場は手放さない。
    Own(Table),
}

impl Shared {
    /// aoto の表。まだなければ、作る (確保する)。`own` は、ここにはない。
    pub(super) fn of(table: WaveTable) -> Option<Self> {
        let mut own = WaveTable::ALL.iter().zip(&TABLES);
        let (_, place) = own.find(|(own, _)| **own == table)?;
        place.get_or_init(|| made(table)).as_ref().map(Self::Built)
    }
}

impl Deref for Shared {
    type Target = Wavetable;

    #[inline]
    fn deref(&self) -> &Wavetable {
        match self {
            Self::Built(own) => own,
            Self::Own(own) => own,
        }
    }
}

/// 表は、種類かファイルごとに 1 つなので、中身は比べない。
impl PartialEq for Shared {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq::<Wavetable>(&raw const **self, &raw const **other)
    }
}

/// 画面に描く、`table` の波形 1 周期ずつ ([`FRAMES`] 個。`own` では、空)。1 周期を `columns` 等分した幅ごとの、いちばん低い値と高い値。
#[must_use]
pub fn wave_outlines(table: WaveTable, columns: usize) -> Vec<Vec<[f64; 2]>> {
    let width = WAVETABLE_SIZE / columns.clamp(1, WAVETABLE_SIZE);
    let outline = |wave: Vec<f64>| {
        let column = |start: usize| {
            // 次の幅の頭まで見るので、隣どうしはつながる。
            let own = wave.iter().cycle().skip(start).take(width + 1);
            own.fold([f64::MAX, f64::MIN], |[low, high], own| {
                [low.min(*own), high.max(*own)]
            })
        };
        (0..columns).map(|index| column(index * width)).collect()
    };
    waves(table).into_iter().flatten().map(outline).collect()
}

/// 長さも値もここで作るので、`own` のほかは、`None` になることはない (テスト `every_table_is_sixteen_different_waves_of_one_loudness`)。
fn made(table: WaveTable) -> Option<Wavetable> {
    Wavetable::from_frames(&waves(table)?.concat()).ok()
}

/// `table` の波形すべて、大きさをそろえたもの。`own` は、式で作るものではないので `None`。
fn waves(table: WaveTable) -> Option<Vec<Vec<f64>>> {
    let wave = |frame: usize| {
        let at = frame as f64 / (FRAMES - 1) as f64;
        Some(levelled(&wave(table, at, frame as u64)?))
    };
    (0..FRAMES).map(wave).collect()
}

/// 直流を除いて、大きさをノコギリにそろえる。
fn levelled(wave: &[f64]) -> Vec<f64> {
    let count = wave.len() as f64;
    let mean = wave.iter().sum::<f64>() / count;
    let power = wave.iter().map(|own| (own - mean).powi(2)).sum::<f64>() / count;
    let gain = (3.0 * power).sqrt().recip();
    wave.iter().map(|own| (own - mean) * gain).collect()
}

/// `table` の、位置 `at` (0 から 1、`frame` 番め) の波形 1 周期。
fn wave(table: WaveTable, at: f64, frame: u64) -> Option<Vec<f64>> {
    Some(match table {
        WaveTable::Own => return None,
        WaveTable::Shapes => sampled(|phase| shapes(at, phase)),
        WaveTable::Hollow => summed(|k| {
            let open = (9.0 * at).exp2();
            let slope = k.powf(-0.6) / (1.0 + (k / open).powi(4));
            if k % 2.0 == 1.0 {
                slope
            } else {
                0.0
            }
        }),
        WaveTable::Sync => sampled(|phase| 1.0 - 2.0 * (phase * (1.0 + 8.0 * at)).fract()),
        WaveTable::Vowel => summed(|k| vowel(at, k)),
        WaveTable::Steps => {
            let count = (5.0 - 4.0 * at).exp2();
            sampled(|phase| (TAU * ((phase * count).floor() + 0.5) / count).sin())
        }
        WaveTable::Comb => summed(|k| {
            let tooth = if k % 7.0 == 1.0 { 1.0 } else { 0.0 };
            tooth * hump(k.log2() - 2.0 - 6.0 * at, 1.2)
        }),
        WaveTable::Clang => summed(|k| {
            let place = k / (12.0 * (4.0 * at).exp2());
            let near = [1.0, 1.41, 1.93, 2.63, 3.87].map(|own| hump((place - own) * 12.0, 1.0));
            near.iter().sum::<f64>() + if k == 1.0 { 0.5 } else { 0.0 }
        }),
        WaveTable::Static => {
            let mut noise = WhiteNoise::new(0xA070 + frame);
            let held = (6.0 * (1.0 - at)).exp2();
            let (mut value, mut until) = (0.0, 0.0);
            let own = (0..WAVETABLE_SIZE).map(|index| {
                if index as f64 >= until {
                    value = noise.tick();
                    until += held;
                }
                value
            });
            own.collect()
        }
    })
}

/// 0 で 1、`width` 離れると約 0.6 の山。
fn hump(away: f64, width: f64) -> f64 {
    (-0.5 * (away / width).powi(2)).exp()
}

/// サイン → 三角 → ノコギリ → 矩形。基音の向きはそろえてある。
fn shapes(at: f64, phase: f64) -> f64 {
    let sine = (TAU * phase).sin();
    let triangle = 1.0 - 4.0 * ((phase + 0.25).fract() - 0.5).abs();
    let saw = 1.0 - 2.0 * phase;
    let square = if phase < 0.5 { 1.0 } else { -1.0 };
    let place = 3.0 * at;
    let weight = |own: f64| (1.0 - (place - own).abs()).max(0.0);
    sine * weight(0.0) + triangle * weight(1.0) + saw * weight(2.0) + square * weight(3.0)
}

/// 110 Hz のノートで、a → e → i → o → u の山の高さになる、`k` 倍音の強さ。
fn vowel(at: f64, k: f64) -> f64 {
    const PEAKS: [[f64; 3]; 5] = [
        [730.0, 1_090.0, 2_440.0],
        [530.0, 1_840.0, 2_480.0],
        [270.0, 2_290.0, 3_010.0],
        [570.0, 840.0, 2_410.0],
        [300.0, 870.0, 2_240.0],
    ];
    let place = 4.0 * at;
    let mut sum = 0.03 / k;
    for (formant, loud) in [1.0, 0.7, 0.4].into_iter().enumerate() {
        let hz = PEAKS.iter().enumerate().map(|(vowel, peaks)| {
            let weight = (1.0 - (place - vowel as f64).abs()).max(0.0);
            weight * peaks.get(formant).copied().unwrap_or_default()
        });
        sum += loud * hump(k * 110.0 - hz.sum::<f64>(), 90.0);
    }
    sum
}

/// 位相 (0 以上 1 未満) の式を、1 周期ぶん並べる。
fn sampled(shape: impl Fn(f64) -> f64) -> Vec<f64> {
    let own = (0..WAVETABLE_SIZE).map(|index| shape(index as f64 / WAVETABLE_SIZE as f64));
    own.collect()
}

/// `amplitude(k)` の強さの `k` 倍音 (サイン) を足した 1 周期。
fn summed(amplitude: impl Fn(f64) -> f64) -> Vec<f64> {
    let sine = sampled(|phase| (TAU * phase).sin());
    let mut own = vec![0.0; WAVETABLE_SIZE];
    for harmonic in 1..=HARMONICS {
        let loud = amplitude(harmonic as f64);
        if loud < 1e-9 {
            continue;
        }
        // 高い倍音は、始まりをばらす。そろえると、周期の頭に集まって、大きさのわりに飛び抜けた山になる。
        let from = if harmonic < 8 {
            0
        } else {
            harmonic * harmonic * 1_265
        };
        for (index, own) in own.iter_mut().enumerate() {
            *own += loud
                * sine
                    .get((index * harmonic + from) % WAVETABLE_SIZE)
                    .copied()
                    .unwrap_or_default();
        }
    }
    own
}

#[cfg(test)]
mod tests {
    use super::*;

    /// どの表のどの波形も、有限で、大きさがそろい、隣の波形とは違う。
    #[test]
    fn every_table_is_sixteen_different_waves_of_one_loudness() {
        for table in WaveTable::BUILT.iter().copied() {
            let waves = waves(table).expect("a table of aoto");
            assert_eq!(waves.len(), FRAMES);
            let mut peak = 0.0_f64;
            for own in &waves {
                assert_eq!(own.len(), WAVETABLE_SIZE);
                let power = own.iter().map(|own| own * own).sum::<f64>() / own.len() as f64;
                assert!((power - 1.0 / 3.0).abs() < 1e-9, "{table:?}: {power}");
                peak = own.iter().fold(peak, |peak, own| peak.max(own.abs()));
            }
            println!("{table:?}: peak {peak:.2}");
            for pair in waves.windows(2) {
                let far = pair[0].iter().zip(&pair[1]).map(|(a, b)| (a - b).powi(2));
                assert!(far.sum::<f64>() / 2_048.0 > 1e-5, "{table:?}");
            }
        }
    }

    /// サイン → 三角 → ノコギリ → 矩形は、どこで混ぜても、基音が打ち消し合わない。
    #[test]
    fn the_shapes_share_the_direction_of_their_fundamental() {
        for frame in 0..=30 {
            let own = wave(WaveTable::Shapes, f64::from(frame) / 30.0, 0);
            let own = levelled(&own.expect("a table of aoto"));
            let sine = sampled(|phase| (TAU * phase).sin());
            let along: f64 = own.iter().zip(&sine).map(|(a, b)| a * b).sum::<f64>() / 1_024.0;
            assert!(along > 0.6, "{frame}: {along}");
        }
    }

    #[test]
    fn a_table_is_made_once() {
        let own = |table| Shared::of(table).expect("a table");
        assert_eq!(own(WaveTable::Sync), own(WaveTable::Sync));
        assert_ne!(own(WaveTable::Sync), own(WaveTable::Comb));
    }
}
