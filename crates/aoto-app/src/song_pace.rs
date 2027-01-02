//! 書いた音のフレームと、曲の拍のあいだの換算 ([`SongPace`])。書き出し ([`crate::exports`]) とバウンス ([`crate::bounces`]) が使う。
//!
//! 途中でテンポの変わらない曲では、どの式も、曲のテンポ 1 つの割り算と掛け算。変わる曲では、変化をたどる。

use aoto_core::{Beats, Bpm, Project, Tempo, TempoChange};
use aoto_engine::{frame_in, frames_to};

/// 曲の進み方。
#[derive(Debug, Clone)]
pub(crate) struct SongPace {
    tempo: Tempo,
    /// 曲の頭のテンポ。[`Bpm`] に丸める前の値なので、書き出す長さが 1 フレームもずれない。
    start: f64,
}

impl SongPace {
    /// `project` の曲。
    pub(crate) fn of(project: &Project) -> Self {
        Self::new(project.song_tempo(), project.tempo_at_start())
    }

    /// `project` の曲に置かれていないもの (スロットのクリップ): 曲の頭のテンポのまま進む。
    pub(crate) fn off_the_song(project: &Project) -> Self {
        let start = project.tempo_at_start();
        Self::new(Tempo::constant(Bpm::clamped(start)), start)
    }

    pub(crate) const fn new(tempo: Tempo, start: f64) -> Self {
        Self { tempo, start }
    }

    /// どこでも同じなら、そのテンポ。
    pub(crate) const fn steady(&self) -> Option<f64> {
        if self.tempo.is_constant() {
            Some(self.start)
        } else {
            None
        }
    }

    /// 曲の頭から、拍 `until` より前までのあいだ、どこでも同じなら、そのテンポ。
    pub(crate) fn steady_until(&self, until: Beats) -> Option<f64> {
        let first = self.tempo.after(Beats::ZERO).first();
        first
            .is_none_or(|own| own.at >= until)
            .then_some(self.start)
    }

    /// 曲の頭のテンポと、途中の変化。始まる順。
    pub(crate) fn tempos(&self) -> (f64, &[TempoChange]) {
        (self.start, self.tempo.after(Beats::ZERO))
    }

    /// 曲の頭から鳴らした音で、`beat` を含むフレーム。
    pub(crate) fn frame(&self, beat: Beats, rate: u32) -> u64 {
        frame_in(&self.tempo, beat, rate)
    }

    /// 曲の頭から `frames` フレームのあいだに進む拍。
    #[expect(
        clippy::cast_precision_loss,
        reason = "書いた音のフレーム数は 2^53 よりずっと小さい"
    )]
    pub(crate) fn beats(&self, frames: u64, rate: u32) -> f64 {
        let seconds = frames as f64 / f64::from(rate);
        let changing = self.tempo.beats_in(0, seconds);
        changing.unwrap_or(seconds * self.start / 60.0)
    }

    /// 曲の頭から `beats` 拍の長さ (フレーム)。長さにならなければ `None`。
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "正と確かめてある。大きすぎる値は、端に止まる"
    )]
    pub(crate) fn length(&self, beats: f64, rate: u32) -> Option<usize> {
        if self.steady().is_none() {
            let end = Beats::from_f64(beats)
                .ok()
                .filter(|end| *end > Beats::ZERO)?;
            return usize::try_from(frames_to(&self.tempo, end, rate)).ok();
        }
        let seconds = beats * 60.0 / self.start;
        (seconds.is_finite() && seconds > 0.0).then(|| (seconds * f64::from(rate)).round() as usize)
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::TempoMap;

    use super::*;

    /// 120 BPM で始まり、`changes` (拍、BPM) で変わる曲。
    fn song(changes: &[(f64, f64)]) -> SongPace {
        let bpm = |own| Bpm::new(own).expect("a tempo");
        let changes = changes.iter().map(|(at, own)| TempoChange {
            at: Beats::from_f64(*at).expect("beats"),
            bpm: bpm(*own),
        });
        let map = TempoMap::new(bpm(120.0), changes.collect()).expect("in order");
        SongPace::new(Tempo::changing(map), 120.0)
    }

    /// 48 kHz で、はじめの 2 拍は 24,000 フレームずつ、次の 2 拍は 48,000 ずつ、そのあとは 12,000 ずつ。
    #[test]
    fn frames_and_beats_follow_every_change() {
        let own = song(&[(2.0, 60.0), (4.0, 240.0)]);
        assert_eq!(own.steady(), None);
        let until = |beat| own.steady_until(Beats::from_f64(beat).expect("beats"));
        assert_eq!(until(2.0), Some(120.0), "変化の手前まで");
        assert_eq!(until(2.01), None);
        for (beat, frame) in [
            (0.0, 0),
            (1.0, 24_000),
            (2.0, 48_000),
            (3.0, 96_000),
            (4.0, 144_000),
            (6.0, 168_000),
        ] {
            let at = Beats::from_f64(beat).expect("beats");
            assert_eq!(own.frame(at, 48_000), frame, "{beat}");
            let back = own.beats(frame, 48_000);
            assert!((back - beat).abs() < 1e-6, "{back} {beat}");
            let length = (beat > 0.0).then_some(frame);
            let found = own.length(beat, 48_000);
            assert_eq!(
                found,
                length.map(|own| usize::try_from(own).expect("small"))
            );
        }
        assert_eq!(own.length(f64::NAN, 48_000), None);
        assert_eq!(own.length(f64::INFINITY, 48_000), None);
    }

    #[test]
    fn one_tempo_is_one_division() {
        let own = song(&[]);
        assert_eq!(own.steady(), Some(120.0));
        assert_eq!(own.beats(36_000, 48_000), 1.5);
        assert_eq!(own.length(1.5, 48_000), Some(36_000));
        assert_eq!(own.length(0.0, 48_000), None);
        assert_eq!(own.length(f64::INFINITY, 48_000), None);
    }
}
