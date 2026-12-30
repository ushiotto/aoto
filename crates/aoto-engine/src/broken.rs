//! 有限でない値 (NaN と無限大) を、音の通り道で止めて数える。
//!
//! 音声ファイルと入力は、入るときにきれいにしてある (`aoto_pcm`、[`crate::monitor`]) ので、ここで見つかるのは、エンジンの中で
//! 出来たもの: aoto の間違い。フィルターや残響が 1 度持つと、いつまでも残り、足し合わせた相手も失う。だから、音源・デバイス 1 つ・マスターの
//! 出口ごとに見て、その値だけを 0 にし、作ったデバイスは状態を捨てる。**数は、間違いを隠さないためにある**: アプリは知らせ、
//! テストは 0 であることを確かめる。大きさは止めない (有限なら、0 dBFS をどれだけ超えていても通す)。

use std::ops::AddAssign;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::chain::Frame;

/// 有限でない値の入っていた、フレームの数。同じフレームを、違うところで見つければ、そのたびに数える。
#[derive(Debug, Default)]
pub(crate) struct Broken(AtomicU64);

impl Broken {
    pub(crate) fn count(&self) -> u64 {
        self.0.load(Relaxed)
    }

    /// `buf` の、有限でない値を 0 にして数える。返すのは、あったかどうか。確保しない。
    #[inline]
    pub(crate) fn cleanse(&self, buf: &mut [Frame]) -> bool {
        let sum = sum(buf.as_flattened());
        !sum.is_finite() && self.silence(buf, f64::is_finite)
    }

    /// 出力の形式での [`cleanse`](Self::cleanse)。
    pub(crate) fn cleanse_output(&self, out: &mut [[f32; 2]]) {
        let sum = sum(out.as_flattened());
        if !sum.is_finite() {
            self.silence(out, f32::is_finite);
        }
    }

    #[cold]
    fn silence<T: Copy + Default>(&self, buf: &mut [[T; 2]], sound: impl Fn(T) -> bool) -> bool {
        let mut found = false;
        for frame in buf {
            if frame.iter().all(|x| sound(*x)) {
                continue;
            }
            *frame = frame.map(|x| if sound(x) { x } else { T::default() });
            self.0.fetch_add(1, Relaxed);
            found = true;
        }
        found
    }
}

/// すべての和。有限でない値が 1 つでもあれば、和も有限でない (有限な値だけでも、あふれることはある: 見直せばよい)。
/// 値を 1 つずつ確かめるより速い。何本かに分けて足すので、まとめて計算できる。
#[inline]
fn sum<T: Copy + Default + AddAssign>(values: &[T]) -> T {
    let mut lanes = [T::default(); 16];
    let (whole, rest) = values.as_chunks::<16>();
    for own in whole {
        for (lane, x) in lanes.iter_mut().zip(own) {
            *lane += *x;
        }
    }
    let mut sum = T::default();
    lanes.iter().chain(rest).for_each(|x| sum += *x);
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_values_that_are_not_finite_are_silenced_and_their_frames_counted() {
        let broken = Broken::default();
        let mut loud = [[1e300, -0.0], [f64::MIN_POSITIVE / 2.0, -7.0]];
        let same = loud;
        assert!(!broken.cleanse(&mut loud));
        assert_eq!(
            loud.as_flattened()
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>(),
            same.as_flattened()
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>()
        );
        assert_eq!(broken.count(), 0);

        let mut bad = [
            [f64::NAN, 2.0],
            [3.0, 4.0],
            [f64::INFINITY, f64::NEG_INFINITY],
        ];
        assert!(broken.cleanse(&mut bad));
        assert_eq!(bad, [[0.0, 2.0], [3.0, 4.0], [0.0, 0.0]]);
        assert_eq!(broken.count(), 2);

        let mut out = [[f32::MAX, 1.0], [0.5, f32::NAN]];
        broken.cleanse_output(&mut out);
        assert_eq!(out, [[f32::MAX, 1.0], [0.5, 0.0]]);
        assert_eq!(broken.count(), 3);
    }
}
