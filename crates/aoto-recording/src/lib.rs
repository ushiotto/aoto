//! 入力の録音: 届いた音を、曲の上の位置に、欠けたところまで分かる形で並べる。
//!
//! ```text
//!  入力のコールバック          Capturer::fill ─▶ [ 音の列・見出しの列 ] ─▶ Captured ┐
//!  出力のコールバック          CueSender::send ▶ [ 時計と境の列 ] ───────▶ Cues     ┤ Recorder::step (書くスレッド)
//!                                                                                  │   Assembler: どのフレームから・どこが欠けたか
//!                                                                                  └─▶ Sink: 書いて、届かせる (aoto-file の takes)
//! ```
//!
//! ここには、デバイスも、ファイルも、スレッドもない。だから、録音の決まり (位置・欠け・周・時計のずれ) は、作り物の入力と
//! 出力だけで、どの OS でも確かめられる (`tests/loopback.rs`)。
//!
//! # 位置
//!
//! 演奏する人は、スピーカーから聞こえた音に合わせる。だから、曲の拍 P が**聞こえた時刻**に**マイクに届いていた**音が、テイクの P。
//!
//! ```text
//! 聞こえた時刻  = 出力フレーム (P の境のフレーム + 計画の遅れ) の時刻 + 出力デバイスの遅れ
//! 録った時刻    = 入力フレームの時刻 − 入力デバイスの遅れ
//! テイクの頭    = 録った時刻が聞こえた時刻になる入力フレーム + 利用者のずらし (音声の設定)
//! ```
//!
//! 時刻は、コールバックごとの 1 点ではなく、前後 1 秒の点に直線を当てて読む ([`clock`])。長さは、時刻ではなくフレームの数で
//! 決める: 周の長さは、出力のフレーム数を入力のレートに直したもの。だから、時刻のゆらぎで長さが変わることはない。

pub mod assemble;
pub mod capture;
pub mod clock;
pub mod cue;
pub mod recorder;

pub use assemble::{Assembler, Piece, Shape};
pub use capture::{capture, Block, Captured, Capturer, Pick};
pub use clock::Instant;
pub use cue::{cues, Cue, CueSender, Cues};
pub use recorder::{Outcome, Recorder, Sink, State, Taken};
