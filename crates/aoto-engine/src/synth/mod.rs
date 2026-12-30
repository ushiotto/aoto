//! 状態を持つ音源の部品: オシレーター、雑音、フィルター、それらを組んだ減算方式の発音。
//!
//! エンジンの発音 ([`crate::voices`]) が使うのは、[`osc::Oscillator`]・[`noise::WhiteNoise`]・[`pitch_to_hz`]。
//! ほかは、これからの音源 (ウェーブテーブル、減算方式) の部品。置き場と横取りは `voices` が持つ。
//!
//! 契約:
//!
//! - 確保するのは `new` (と [`wavetable::Wavetable`] を作る関数) だけ。
//!   発音・消音・`tick` は確保・ロック・I/O をしない。
//! - 状態は 1 フレームずつ進む。位相は毎フレーム足し込むので、音程を途中で変えても波形は途切れない。
//! - 設定の範囲は定数 (`MIN_*` / `MAX_*`) で、外の値は端に寄せる。範囲の中の設定なら出力は有限。
//! - 大きさは止めない。[`filter::Ladder`] の `tanh` だけが例外で、これはその部品の音そのもの。
//! - 出力はモノラルの 64-bit float。

mod envelope;
pub mod filter;
pub mod noise;
pub mod osc;
pub mod subtractive;
pub mod wavetable;

pub use envelope::{AdsrParams, MAX_ENVELOPE_SECONDS};

/// 音程 (MIDI ノート番号、小数は半音より細かいずれ) の範囲。
pub const MIN_PITCH: f64 = 0.0;
pub const MAX_PITCH: f64 = 127.0;
/// ピッチベンドの範囲 (半音)。
pub const MAX_PITCH_BEND: f64 = 48.0;
/// グライド (前の音程から滑ってくる時間) の上限 (秒)。
pub const MAX_GLIDE_SECONDS: f64 = 10.0;
/// 音量の設定の上限 (1 が等倍)。
pub const MAX_LEVEL: f64 = 4.0;

/// 発音の中身。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteOn {
    /// MIDI ノート番号 ([`MIN_PITCH`] 以上 [`MAX_PITCH`] 以下)。小数も使える。
    pub pitch: f64,
    /// 強さ (0 以上 1 以下)。
    pub velocity: f64,
    /// 雑音の種。同じ種なら同じ雑音になる。
    pub seed: u64,
}

impl NoteOn {
    /// 種 0 の発音。
    #[must_use]
    pub const fn new(pitch: f64, velocity: f64) -> Self {
        Self {
            pitch,
            velocity,
            seed: 0,
        }
    }
}

/// 発音 1 つぶんの音源。使い回す。
pub trait Voice {
    /// 発音どうしで共有する設定 (音色)。
    type Params;

    /// 鳴らし始める。前に鳴らしていた音の状態は残さない (横取りされた直後でも、新品と同じ音になる)。
    /// `previous_pitch` は、直前に発音されたノートの音程 (グライドの出発点)。
    fn note_on(&mut self, note: &NoteOn, previous_pitch: Option<f64>);

    /// 鍵を離す。余韻があれば鳴らし続け、鳴り終わったら [`Voice::is_active`] が `false` になる。
    /// 余韻は必ず有限の時間で終わる。
    fn note_off(&mut self);

    /// 次の 1 フレーム。鳴り終わったあとは 0 を返す。
    fn tick(&mut self, params: &Self::Params) -> f64;

    /// まだ鳴っているか (余韻を含む)。
    fn is_active(&self) -> bool;
}

/// MIDI ノート番号を周波数 (Hz) にする。69 が 440 Hz。
#[must_use]
pub fn pitch_to_hz(pitch: f64) -> f64 {
    440.0 * ((pitch - 69.0) / 12.0).exp2()
}
