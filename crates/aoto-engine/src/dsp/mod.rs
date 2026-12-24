//! エフェクトの部品。音声スレッドで動かすので、作るとき (`new`) だけメモリを確保し、
//! `process`・`tick`・設定の変更 (`set_*`) では確保・ロック・I/O をしない (`tests/dsp_realtime.rs`)。
//!
//! どの部品にも共通の契約 (`tests/dsp_properties.rs` と `tests/dsp_contract.rs` が検査する):
//!
//! - **1 フレームずつ進む。** 状態はフレーム単位でしか動かないので、ブロックをどう切っても出力は同じ。
//!   設定の変更は、次に処理するフレームから効く。同じ値をもう一度設定しても何も変わらない。
//! - **範囲は定数。** 設定できる値の範囲は `MIN_*` / `MAX_*` で、外の値は端に寄せる。NaN は無視する (前の値のまま)。
//! - **出力は有限。** 入力が有限なら出力も有限。計算があふれたとき (入力が NaN・無限大のときも) は、
//!   そのフレームを無音にして状態を消す。
//! - **大きさを勝手に止めない。** 0 dBFS を超えてもそのまま通す。止めるのは [`Limiter`] と [`Saturator`] だけ。
//! - **デノーマル数を持ち越さない。** 持ち越す状態は [`DENORMAL_FLOOR`] 未満になったら 0 にする。
//! - **`reset` は作りたてに戻す。** 状態を消し、動かしている途中の設定を目標の値にそろえる。
//!
//! 内部は 64-bit float のステレオ ([`Frame`])。32-bit の interleaved には
//! [`Processor::process_interleaved`] を使う。拍からフレームへの変換は呼ぶ側が `aoto_core` の
//! `TempoClock` で行い、ここへはフレーム数だけを渡す。

mod adsr;
mod biquad;
mod chorus;
mod delay;
mod dynamics;
mod eq;
mod reverb;
mod saturator;
mod smoother;

pub use adsr::{Adsr, AdsrStage, MAX_SEGMENT_SECONDS};
pub use biquad::{
    Biquad, BiquadKind, BiquadParams, Coefficients, COEFFICIENT_RAMP_SECONDS, DEFAULT_Q,
    MAX_FREQ_RATIO, MAX_GAIN_DB, MAX_Q, MIN_FREQ_HZ, MIN_GAIN_DB, MIN_Q,
};
pub use chorus::{
    Chorus, CHORUS_CENTER_SECONDS, CHORUS_DEPTH_SECONDS, MAX_CHORUS_FEEDBACK, MAX_CHORUS_RATE_HZ,
    MIN_CHORUS_RATE_HZ,
};
pub use delay::{
    Delay, DelayLine, Interpolation, MAX_DELAY_LINE_FRAMES, MAX_FEEDBACK, MIN_DELAY_FRAMES,
};
pub use dynamics::{
    gain_computer_db, Compressor, Detector, EnvelopeFollower, Limiter, MAX_CEILING_DB,
    MAX_DETECTOR_LEVEL, MAX_ENVELOPE_SECONDS, MAX_KNEE_DB, MAX_LOOKAHEAD_SECONDS, MAX_MAKEUP_DB,
    MAX_RATIO, MAX_THRESHOLD_DB, MIN_CEILING_DB, MIN_LEVEL_DB, MIN_MAKEUP_DB, MIN_RATIO,
    MIN_THRESHOLD_DB,
};
pub use eq::{Eq, EqBand};
pub use reverb::{Reverb, MAX_DECAY_SECONDS, MIN_DECAY_SECONDS};
pub use saturator::{
    saturate, Oversampling, Saturator, SaturatorShape, MAX_DRIVE_DB, MAX_OUTPUT_DB, MIN_DRIVE_DB,
    MIN_OUTPUT_DB, OVERSAMPLING_LATENCY_FRAMES,
};
pub use smoother::{Smoother, Smoothing, MAX_SMOOTH_SECONDS};

use aoto_core::SampleRate;

/// ステレオの 1 フレーム (左、右)。
pub type Frame = [f64; 2];

/// 無音のフレーム。
pub const SILENCE: Frame = [0.0; 2];

/// 持ち越す状態がこれより小さくなったら 0 にする (-600 dBFS。32-bit のデノーマル数より十分大きい)。
pub const DENORMAL_FLOOR: f64 = 1e-30;

/// 設定の変更をならす時間 (秒)。音が途切れない (クリックしない) 長さ。
pub const PARAM_SMOOTH_SECONDS: f64 = 0.01;

/// ステレオを 1 フレームずつ処理する部品。
pub trait Processor {
    /// 状態を消し、動かしている途中の設定を目標の値にそろえる。
    fn reset(&mut self);

    /// 次の 1 フレームを処理する。
    fn process(&mut self, input: Frame) -> Frame;

    /// 出力が入力より何フレーム遅れるか (先読みなど)。作ったあとは変わらない。
    fn latency_frames(&self) -> usize {
        0
    }

    /// ブロックをその場で処理する。1 フレームずつ [`Processor::process`] を呼ぶのと同じ結果になる。
    fn process_block(&mut self, frames: &mut [Frame]) {
        for frame in frames {
            *frame = self.process(*frame);
        }
    }

    /// 32-bit float のステレオ interleaved をその場で処理する。半端な 1 サンプルには触れない。
    fn process_interleaved(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            let [left, right] = self.process([f64::from(frame[0]), f64::from(frame[1])]);
            frame[0] = to_f32(left);
            frame[1] = to_f32(right);
        }
    }
}

/// dB を倍率にする。
#[must_use]
pub fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// 倍率を dB にする。0 以下は負の無限大。
#[must_use]
pub fn gain_to_db(gain: f64) -> f64 {
    if gain > 0.0 {
        20.0 * gain.log10()
    } else {
        f64::NEG_INFINITY
    }
}

/// 32-bit float にする。大きさは止めないが、32-bit で表せる端は超えない (無限大にしない)。
#[expect(
    clippy::cast_possible_truncation,
    reason = "出力は f32 と決まっている。ここで桁を落とすのがこの関数の役目"
)]
fn to_f32(x: f64) -> f32 {
    x.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32
}

fn hz(sample_rate: SampleRate) -> f64 {
    f64::from(sample_rate.hz())
}

/// 秒をフレーム数にする (四捨五入)。負の値と NaN は 0。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "f64 から整数への as は、負の値と NaN を 0 に、大きすぎる値を上限に寄せる"
)]
fn seconds_to_frames(seconds: f64, sample_rate: f64) -> usize {
    (seconds * sample_rate).round() as usize
}

/// 設定する値を範囲に寄せる。NaN なら前の値のまま。
fn param(value: f64, min: f64, max: f64, current: f64) -> f64 {
    if value.is_nan() {
        current
    } else {
        value.clamp(min, max)
    }
}

/// 1 次のならしの係数。`seconds` たつと差の 63% (1 - 1/e) が埋まる。0 秒なら即座 (係数 1)。
fn one_pole_coefficient(seconds: f64, sample_rate: f64) -> f64 {
    let frames = seconds * sample_rate;
    if frames > 0.0 {
        1.0 - (-1.0 / frames).exp()
    } else {
        1.0
    }
}

/// デノーマル数になる前に 0 にする。
fn flush(x: f64) -> f64 {
    if x.abs() < DENORMAL_FLOOR {
        0.0
    } else {
        x
    }
}

fn is_finite(frame: Frame) -> bool {
    frame.iter().all(|x| x.is_finite())
}
