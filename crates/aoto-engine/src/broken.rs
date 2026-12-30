//! 有限でない値 (NaN と無限大) を、音の通り道で止めて数える。
//!
//! 音声ファイルと入力は、入るときにきれいにしてある (`aoto_pcm`、[`crate::monitor`]) ので、ここで見つかるのは、エンジンの中で
//! 出来たもの: aoto の間違い。フィルターや残響が 1 度持つと、いつまでも残り、足し合わせた相手も失う。だから、音源・デバイス 1 つ・マスターの
//! 出口ごとに見て、その値だけを 0 にし、作ったデバイスは状態を捨てる。**数は、間違いを隠さないためにある**: アプリは知らせ、
//! テストは 0 であることを確かめる。大きさは止めない (有限なら、0 dBFS をどれだけ超えていても通す)。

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
        // 途中でやめずに全部を見る: そのほうが、まとめて計算できて速い。
        let whole = buf.as_flattened().iter();
        let sound = whole.fold(true, |sound, x| sound & x.is_finite());
        if !sound {
            self.silence(buf, |x| x.is_finite());
        }
        !sound
    }

    /// 出力の形式での [`cleanse`](Self::cleanse)。
    pub(crate) fn cleanse_output(&self, out: &mut [[f32; 2]]) {
        let whole = out.as_flattened().iter();
        if !whole.fold(true, |sound, x| sound & x.is_finite()) {
            self.silence(out, |x| x.is_finite());
        }
    }

    #[cold]
    fn silence<T: Copy + Default>(&self, buf: &mut [[T; 2]], sound: impl Fn(T) -> bool) {
        for frame in buf {
            if frame.iter().all(|x| sound(*x)) {
                continue;
            }
            *frame = frame.map(|x| if sound(x) { x } else { T::default() });
            self.0.fetch_add(1, Relaxed);
        }
    }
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
