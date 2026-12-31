//! 状態を持つ音源の部品: オシレーター、雑音、フィルター、ウェーブテーブル。発音に組むのは [`crate::voices`]。
//!
//! 契約:
//!
//! - 確保するのは、[`wavetable::Wavetable`] (`aoto-pcm` のもの) を作るときだけ。`tick` は確保・ロック・I/O をしない。
//! - 状態は 1 フレームずつ進む。位相は毎フレーム足し込むので、音程を途中で変えても波形は途切れない。
//! - 設定の範囲は定数 (`MIN_*` / `MAX_*`) で、外の値は端に寄せる。範囲の中の設定なら出力は有限。
//! - 大きさは止めない。ラダー ([`group::Shape::Ladder`]) の中の曲線だけが例外で、これはその部品の音そのもの。
//! - 出力はモノラルの 64-bit float。

pub mod group;
mod lanes;
pub mod noise;
pub mod osc;

pub use aoto_pcm::table as wavetable;

/// MIDI ノート番号を周波数 (Hz) にする。69 が 440 Hz。
#[must_use]
pub fn pitch_to_hz(pitch: f64) -> f64 {
    440.0 * ((pitch - 69.0) / 12.0).exp2()
}
