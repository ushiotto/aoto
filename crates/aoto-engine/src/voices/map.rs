//! ワープの写し ([`aoto_core::Warp`]) の、発音への貸し方。
//!
//! 発音は、計画が替わったあとも、少しのあいだ前の写しを読む (消えていく音、次のブロックまで待つ交代)。写しはメモリを持つので、
//! 最後に手放すのが音声スレッドになってはいけない。だから、音 ([`aoto_pcm::Shelf`]) と同じ決まりにする: 写し ([`Map`]) を作れるのは
//! [`Lender`] だけで、[`Lender`] は、貸した写しをいつも 1 つ持っている。手放すのは、ほかに誰も持っていないときだけで、いつも制御側。

use std::sync::Arc;

use aoto_core::Warp;

use super::ring::Rings;

/// 傾きが、読む速さと同じだとみなす違い (割合)。120 BPM・48 kHz で 1,024 拍を鳴らしきっても 1 フレームずれず、
/// いちばん長いクリップ (16,384 拍) の終わりでも 8 フレーム (0.16 ms) まで。
pub(super) const SAME: f64 = 2e-8;

/// 発音が読む写し。
#[derive(Debug, Clone)]
pub(crate) struct Map(Arc<Lent>);

#[derive(Debug, PartialEq)]
struct Lent {
    warp: Warp,
    /// どの区間も同じ傾き (1 拍のフレーム数) なら、その傾き。
    slope: Option<f64>,
}

impl PartialEq for Map {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl Map {
    pub(super) fn frame_at(&self, beat: f64) -> f64 {
        self.0.warp.frame_at(beat)
    }

    pub(super) fn beat_at(&self, frame: f64) -> f64 {
        self.0.warp.beat_at(frame)
    }

    /// `beat` を含む、隣りあうマーカーのあいだ (拍)。最初のマーカーより前と、最後のマーカーより後は、いちばん近い区間の続き。
    pub(super) fn section(&self, beat: f64) -> (f64, f64) {
        let markers = &*self.0.warp.markers;
        let last = markers.len().saturating_sub(1);
        let next = markers.partition_point(|marker| marker.beat <= beat);
        let next = next.clamp(1, last.max(1));
        let beat_of = |index: usize| markers.get(index).map(|marker| marker.beat);
        let from = beat_of(next - 1).filter(|_| next > 1);
        let to = beat_of(next).filter(|_| next < last);
        (
            from.unwrap_or(f64::NEG_INFINITY),
            to.unwrap_or(f64::INFINITY),
        )
    }

    /// 1 フレームに `pace` 拍進む曲で、音がどこでも `speed` の速さで進むか (伸び縮みさせなくてよい)。
    pub(super) fn runs_at(&self, speed: f64, pace: f64) -> bool {
        let slope = self.0.slope;
        slope.is_some_and(|slope| (slope * pace / speed - 1.0).abs() < SAME)
    }
}

/// 貸した写しすべて。計画を作る側 ([`crate::plan::Planner`]) が持つ。
#[derive(Debug, Default)]
pub(crate) struct Lender {
    maps: Vec<Arc<Lent>>,
    /// 短いループの写し。
    pub(super) rings: Rings,
}

impl Lender {
    pub(crate) fn lend(&mut self, warp: &Warp) -> Map {
        let slopes = || {
            let next = warp.markers.iter().skip(1);
            next.zip(warp.markers.iter())
                .map(|(b, a)| (b.frame - a.frame) as f64 / (b.beat - a.beat))
        };
        let first = slopes().next();
        let even = |first: &f64| slopes().all(|slope| (slope / first - 1.0).abs() < SAME);
        let lent = Arc::new(Lent {
            warp: warp.clone(),
            slope: first.filter(even),
        });
        self.maps.push(Arc::clone(&lent));
        Map(lent)
    }

    /// 誰も借りていない写しを手放す。借りている側が写しを増やせるのは、自分が 1 つ持っているあいだだけなので、数えたあとで増えない。
    pub(crate) fn sweep(&mut self) {
        self.maps.retain(|lent| Arc::strong_count(lent) > 1);
        self.rings.sweep();
    }

    /// 短いループの写しを貸さないもの。鳴る音は同じはず。
    #[cfg(test)]
    pub(crate) fn without_rings() -> Self {
        Self {
            maps: Vec::new(),
            rings: Rings::with_ceiling(0),
        }
    }

    #[cfg(test)]
    pub(crate) fn rings_held(&self) -> usize {
        self.rings.held().0
    }

    #[cfg(test)]
    pub(super) const fn count(&self) -> usize {
        self.maps.len()
    }
}

impl Drop for Lender {
    fn drop(&mut self) {
        leave_behind(std::mem::take(&mut self.maps).into_iter());
    }
}

/// まだ借りられている写しは、解放せずに置いていく (理由は [`aoto_pcm::Shelf`] と同じ)。
pub(super) fn leave_behind<T>(lent: impl Iterator<Item = Arc<T>>) {
    for lent in lent {
        if Arc::strong_count(&lent) > 1 {
            #[expect(
                clippy::mem_forget,
                reason = "制御側より長く鳴る写しを、音声スレッドに解放させない。起きるのは、エンジンを替えるときだけ"
            )]
            std::mem::forget(lent);
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{WarpMarker, WarpMarkers, WarpMode};

    use super::{Arc, Lender, Warp};

    fn warp(markers: &[(u64, f64)]) -> Warp {
        let markers = markers.iter();
        let markers = markers.map(|&(frame, beat)| WarpMarker { frame, beat });
        Warp {
            enabled: true,
            mode: WarpMode::Beats,
            markers: WarpMarkers::new(markers.collect()).expect("markers"),
        }
    }

    /// 貸した写しは、借りた側が全部捨てるまで、貸した側に残る: 最後の 1 つを捨てるのは、いつも貸した側。
    #[test]
    fn a_map_is_let_go_only_where_it_was_made() {
        let mut lender = Lender::default();
        let map = lender.lend(&warp(&[(0, 0.0), (48_000, 2.0)]));
        let copy = map.clone();
        lender.sweep();
        assert_eq!(lender.count(), 1);
        drop(map);
        lender.sweep();
        assert_eq!(lender.count(), 1);
        drop(copy);
        assert_eq!(lender.count(), 1);
        lender.sweep();
        assert_eq!(lender.count(), 0);

        let map = lender.lend(&warp(&[(0, 0.0), (48_000, 2.0)]));
        drop(lender);
        assert_eq!(Arc::strong_count(&map.0), 2, "貸した側が先に終わっても");
    }

    #[test]
    fn a_map_runs_at_the_speed_of_the_sound_only_when_it_does_so_everywhere() {
        let mut lender = Lender::default();
        // 120 BPM: 1 フレームに 1/24,000 拍。
        let pace = 1.0 / 24_000.0;
        let even = lender.lend(&warp(&[(0, 0.0), (24_000, 1.0), (96_000, 4.0)]));
        assert!(even.runs_at(1.0, pace));
        assert!(!even.runs_at(1.0, pace * 1.000_001));
        assert!(even.runs_at(2.0, pace * 2.0), "同じだけ高くした音");
        let uneven = lender.lend(&warp(&[(0, 0.0), (24_100, 1.0), (96_000, 4.0)]));
        assert!(!uneven.runs_at(1.0, pace));
        assert_eq!(even.frame_at(2.0), 48_000.0);
        assert_eq!(even.beat_at(48_000.0), 2.0);
    }
}
