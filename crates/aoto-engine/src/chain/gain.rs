//! 音量。状態は持たない。

use super::{db_to_gain, Frame};

#[derive(Debug, Clone, Copy)]
pub(super) struct Gain(f64);

impl Gain {
    pub(super) const fn new() -> Self {
        Self(1.0)
    }

    pub(super) fn tune(&mut self, db: f64) {
        self.0 = db_to_gain(db);
    }

    /// [`super::Unit::reach`]。
    pub(super) fn reach(self, input: f64) -> f64 {
        input * self.0
    }

    /// [`super::Unit::gain`]。
    pub(super) const fn gain(self) -> f64 {
        self.0
    }

    pub(super) fn run(self, buf: &mut [Frame]) {
        for x in buf.as_flattened_mut() {
            *x *= self.0;
        }
    }
}
