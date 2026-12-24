//! 状態を持つ音源の部品。イベントの待ち行列、固定容量の発音プール、オシレーター、フィルター、
//! それらを組んだ音源、いまの 3 つの音源 (saw / kick / hat) の移植。
//!
//! [`crate::Engine::render`] は、まだこの部品を使っていない (つなぐのは別の変更)。
//!
//! 契約:
//!
//! - 確保するのは `new` (と [`wavetable::Wavetable`] を作る関数) だけ。
//!   イベントの追加・発音・消音・`tick`・`render`・`process` は確保・ロック・I/O をしない。
//! - 状態は 1 フレームずつ進む。位相は毎フレーム足し込むので、音程を途中で変えても波形は途切れない。
//! - 同じイベントを同じフレームに置けば、ブロックをどう切っても同じ出力になる。
//! - 設定の範囲は定数 (`MIN_*` / `MAX_*`) で、外の値は端に寄せる。範囲の中の設定なら出力は有限。
//! - 大きさは止めない。[`filter::Ladder`] の `tanh` だけが例外で、これはその部品の音そのもの。
//! - 出力はモノラルの 64-bit float。

mod envelope;
pub mod event;
pub mod filter;
pub mod fm;
pub mod legacy;
pub mod noise;
pub mod osc;
pub mod pool;
pub mod subtractive;
pub mod wavetable;

pub use envelope::{AdsrParams, MAX_ENVELOPE_SECONDS};
pub use event::{EventQueue, QueueFull, Scheduled};
pub use pool::{SynthEvent, VoicePool};

/// 音程 (MIDI ノート番号、小数は半音より細かいずれ) の範囲。
pub const MIN_PITCH: f64 = 0.0;
pub const MAX_PITCH: f64 = 127.0;
/// ピッチベンドの範囲 (半音)。
pub const MAX_PITCH_BEND: f64 = 48.0;
/// グライド (前の音程から滑ってくる時間) の上限 (秒)。
pub const MAX_GLIDE_SECONDS: f64 = 10.0;
/// 音量の設定の上限 (1 が等倍)。
pub const MAX_LEVEL: f64 = 4.0;

/// どのノートかを指す名前。同じ名前の発音と消音が対になる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoteKey {
    pub channel: u8,
    /// ノート番号、またはノートごとの ID。
    pub id: u32,
}

/// 発音の中身。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteOn {
    /// MIDI ノート番号 ([`MIN_PITCH`] 以上 [`MAX_PITCH`] 以下)。小数も使える。
    pub pitch: f64,
    /// 強さ (0 以上 1 以下)。
    pub velocity: f64,
    /// 雑音の種。同じ種なら同じ雑音になる。
    pub seed: u64,
    /// ノートの本当の始まりが、発音するフレームより何フレーム前か (0 以上 1 未満)。
    /// 拍の上の位置はフレームの境目に乗らないので、その端数を渡す。
    /// [`legacy`] の音源は、これを位相と音量の出発点に使う。ほかの音源は使わない。
    pub sub_frame: f64,
    /// ノートの長さ (秒) が先に分かっているとき。[`legacy`] の音源だけが使う
    /// (終わりの手前から音量を絞る。ハットは長さで減り方が変わる)。
    pub gate_seconds: Option<f64>,
}

impl NoteOn {
    /// 端数も長さもない発音。
    #[must_use]
    pub const fn new(pitch: f64, velocity: f64) -> Self {
        Self {
            pitch,
            velocity,
            seed: 0,
            sub_frame: 0.0,
            gate_seconds: None,
        }
    }
}

/// 発音 1 つぶんの音源。[`VoicePool`] が固定の数だけ持ち、使い回す。
pub trait Voice {
    /// 発音どうしで共有する設定 (音色)。
    type Params;

    /// 鳴らし始める。前に鳴らしていた音の状態は残さない (横取りされた直後でも、新品と同じ音になる)。
    /// `previous_pitch` は、このプールで直前に発音されたノートの音程 (グライドの出発点)。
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
