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
//! 聞こえた時刻  = 出力フレーム (P の境のフレーム + 計画の遅れ) の時刻
//! テイクの頭    = 聞こえた時刻にマイクに届いた入力フレーム + 利用者のずらし (音声の設定)
//! ```
//!
//! # 時刻
//!
//! どの補正も、1 度だけ、1 か所で足す。
//!
//! | 補正 | 足すところ | 単位 |
//! | --- | --- | --- |
//! | 出力のバッファ・デバイス・安全のための遅れ | 渡される前に: [`Cue::Clock`] の `at` は、フレームが**スピーカーから出る**時刻 | ホストの時計 |
//! | 入力のバッファ・デバイス・安全のための遅れ | 渡される前に: [`Block`] の `at` は、フレームが**マイクに届いた**時刻 | ホストの時計 |
//! | 曲のデバイスの遅れ (先読み) | 境の `latency` ([`aoto_core::RecordEdge`])。組み立てが、境のフレームに足す | 出力のフレーム |
//! | 利用者のずらし | [`Shape::offset`]。組み立てが、頭に足す | 入力のフレーム |
//!
//! 2 つの `at` は、同じホストの時計の時刻。cpal の `playback` と `capture` が、これにあたる (どちらも、デバイスの遅れを足し引き
//! してある)。`callback` (コールバックの時刻そのもの) は補正前なので、渡さない。ここには、デバイスの遅れを受け取る口がない:
//! 2 度足すことは、書けない。
//!
//! 時刻は、コールバックごとの 1 点ではなく、前後 1 秒の点に直線を当てて読む ([`clock`])。長さは、時刻ではなくフレームの数で
//! 決める: 周の長さは、出力のフレーム数を入力のレートに直したもの。だから、時刻のゆらぎで長さが変わることはない。

pub mod assemble;
pub mod capture;
pub mod clock;
pub mod cue;
pub mod recorder;
pub mod session;

pub use assemble::{Assembler, Piece, Shape};
pub use capture::{capture, Block, Captured, Capturer, Pick};
pub use clock::Instant;
pub use cue::{cues, Cue, CueSender, Cues};
pub use recorder::{Outcome, Recorder, Sink, State, Taken};
pub use session::{
    record, Format, Husk, InputSide, Line, Microphone, OutputSide, Reel, Speaker, Stage, Tape,
};
