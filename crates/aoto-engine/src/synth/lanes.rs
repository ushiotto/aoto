//! 横に並べた値。1 つの列は 1 つの発音のもので、ほかの列の値には触れない: 1 列だけで計算したときと、1 ビットも違わない。
//!
//! 帰還のあるフィルターは、自分の前の答えを待つので、1 つずつ計算すると手が空く。横に並べると、待つあいだに隣を計算できる。

use std::ops::{Add, Mul, Sub};

/// 横に並べる発音の数。
pub(crate) const LANES: usize = 8;

/// 発音ごとの値。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Lanes([f64; LANES]);

impl Lanes {
    pub(crate) const fn all(value: f64) -> Self {
        Self([value; LANES])
    }

    /// `lane` 列めの値。
    pub(crate) fn at(&self, lane: usize) -> f64 {
        self.0.get(lane).copied().unwrap_or_default()
    }

    pub(crate) fn put(&mut self, lane: usize, value: f64) {
        if let Some(own) = self.0.get_mut(lane) {
            *own = value;
        }
    }

    #[inline]
    pub(crate) fn map(mut self, change: impl Fn(f64) -> f64) -> Self {
        for own in &mut self.0 {
            *own = change(*own);
        }
        self
    }

    #[inline]
    fn with(mut self, other: Self, join: impl Fn(f64, f64) -> f64) -> Self {
        for (own, other) in self.0.iter_mut().zip(other.0) {
            *own = join(*own, other);
        }
        self
    }

    /// 1 を、それぞれで割ったもの。
    #[inline]
    pub(crate) fn recip(self) -> Self {
        self.map(f64::recip)
    }
}

impl Add for Lanes {
    type Output = Self;

    #[inline]
    fn add(self, other: Self) -> Self {
        self.with(other, |own, other| own + other)
    }
}

impl Sub for Lanes {
    type Output = Self;

    #[inline]
    fn sub(self, other: Self) -> Self {
        self.with(other, |own, other| own - other)
    }
}

impl Mul for Lanes {
    type Output = Self;

    #[inline]
    fn mul(self, other: Self) -> Self {
        self.with(other, |own, other| own * other)
    }
}
