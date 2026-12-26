//! 音源の前に並ぶ、ノートを加工するデバイス。

use aoto_core::Device;

/// トラックのチェーンの、音源の前の部分。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct NoteChain {}

impl NoteChain {
    /// `devices` (音源の前に並ぶもの。チェーンの順) の、鳴らすときの形。
    pub(crate) fn of(devices: &[Device]) -> Self {
        let _ = devices;
        Self {}
    }
}
