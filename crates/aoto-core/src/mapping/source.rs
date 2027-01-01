//! 割り当ての出どころ ([`MapSource`]) と、届いた数の読み方。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::{MAX_INPUT_BYTES, MAX_MAPPED_CC};
use crate::command::CommandError;
use crate::ids::InvalidSelector;
use crate::midi::MidiMessage;
use crate::value_error::ValueError;

/// 14 bit の位置の、下の 7 bit の番号が、上のものからどれだけ離れているか (MIDI の決まり)。上になれるのは、これより小さい番号。
const LOWER_HALF: u8 = 32;

/// つまみかパッドか。番号は、機器が送る数のまま (0 から)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum MapControl {
    /// コントロールチェンジ (つまみ、フェーダー、ボタン)。
    Cc(u8),
    /// ノート (パッド、鍵盤)。
    Note(u8),
    /// 2 つの CC で送る、14 bit の位置。番号 (0 から 31) が上の 7 bit、それに 32 を足した番号が下の 7 bit。
    Cc14(u8),
    /// 回した量。2 の補数: 1 が +1、127 が -1。
    CcTwos(u8),
    /// 回した量。符号と大きさ: 1 が +1、65 が -1。
    CcSign(u8),
    /// 回した量。64 からの差: 65 が +1、63 が -1。
    CcOffset(u8),
}

impl MapControl {
    /// この出どころに届く番号。値を 2 つに分けて送るものだけ、2 つめがある。ノートなら `None`。
    const fn ccs(self) -> Option<(u8, Option<u8>)> {
        match self {
            Self::Note(_) => None,
            Self::Cc14(upper) => Some((upper, Some(upper.saturating_add(LOWER_HALF)))),
            Self::Cc(cc) | Self::CcTwos(cc) | Self::CcSign(cc) | Self::CcOffset(cc) => {
                Some((cc, None))
            }
        }
    }

    /// 同じつまみの動きが、両方に当たりうるか。
    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        match (self.ccs(), other.ccs()) {
            (Some((a, low_a)), Some((b, low_b))) => a == b || low_a == Some(b) || low_b == Some(a),
            (None, None) => self == other,
            _ => false,
        }
    }

    /// 届いた値 `value` が言う、回した目盛りの数。位置を送るものなら `None`。
    #[must_use]
    pub fn steps(self, value: u8) -> Option<i32> {
        let value = i32::from(value.min(127));
        match self {
            Self::Cc(_) | Self::Note(_) | Self::Cc14(_) => None,
            Self::CcTwos(_) => Some(if value < 64 { value } else { value - 128 }),
            Self::CcSign(_) => Some(if value < 64 { value } else { 64 - value }),
            Self::CcOffset(_) => Some(value - 64),
        }
    }

    const fn words(self) -> (&'static str, u8) {
        match self {
            Self::Cc(number) => ("cc", number),
            Self::Note(number) => ("note", number),
            Self::Cc14(number) => ("cc14", number),
            Self::CcTwos(number) => ("cc-twos", number),
            Self::CcSign(number) => ("cc-sign", number),
            Self::CcOffset(number) => ("cc-offset", number),
        }
    }

    fn of_words(kind: &str, number: u8) -> Option<Self> {
        Some(match kind {
            "cc" => Self::Cc(number),
            "note" => Self::Note(number),
            "cc14" => Self::Cc14(number),
            "cc-twos" => Self::CcTwos(number),
            "cc-sign" => Self::CcSign(number),
            "cc-offset" => Self::CcOffset(number),
            _ => return None,
        })
    }
}

/// 割り当ての出どころ。
///
/// CLI では `<チャンネル>/cc/<番号>` か `<チャンネル>/note/<番号>`。決まった入力だけにするなら、うしろに `/<入力の id>`
/// (`1/cc/74/101`)。`cc` のところを `cc14`・`cc-twos`・`cc-sign`・`cc-offset` にすれば、値の別の送り方 ([`MapControl`])。
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct MapSource {
    /// 入力の `id` (`midi-status` の。つなぎ直しても変わらない)。null なら、どの入力でも。
    pub input: Option<String>,
    /// チャンネル (1 から 16)。
    pub channel: u8,
    pub control: MapControl,
}

impl MapSource {
    /// 番号が、範囲の中にあるか。
    ///
    /// # Errors
    ///
    /// チャンネル・番号・入力の名前の長さが、範囲の外のとき。
    pub fn check(&self) -> Result<(), CommandError> {
        let Self {
            input,
            channel,
            control,
        } = self;
        if !(1..=16).contains(channel) {
            return Err(ValueError::MidiChannel { found: *channel }.into());
        }
        if input
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > MAX_INPUT_BYTES)
        {
            return Err(ValueError::MidiInput.into());
        }
        match control {
            MapControl::Cc14(number) if *number >= LOWER_HALF => {
                Err(ValueError::MidiPairedCc { found: *number }.into())
            }
            MapControl::Cc(number)
            | MapControl::CcTwos(number)
            | MapControl::CcSign(number)
            | MapControl::CcOffset(number)
                if *number > MAX_MAPPED_CC =>
            {
                Err(ValueError::MidiCc { found: *number }.into())
            }
            MapControl::Note(number) if *number > 127 => {
                Err(ValueError::MidiNote { found: *number }.into())
            }
            _ => Ok(()),
        }
    }

    /// 入力 `input` から届いた、チャンネル `channel` (1 始まり) の `control` ([`control_of`]) が、この出どころを動かすか。
    #[must_use]
    pub fn matches(&self, input: Option<&str>, channel: u8, control: MapControl) -> bool {
        self.channel == channel
            && self.control.overlaps(control)
            && self.input.as_deref().is_none_or(|own| Some(own) == input)
    }

    /// 同じ先に、両方は割り当てられないか: 入力の決め方が同じで、同じつまみを読む (読み方が違っても)。1 度回して、同じ先が 2 度動くことになる。
    pub(super) fn doubles(&self, other: &Self) -> bool {
        self.input == other.input && self.overlaps(other)
    }

    /// 1 つのつまみが、2 つの出どころの両方に当たりうるか (同じ番号で、入力が同じか、片方が「どの入力でも」)。
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        let inputs = self.input.is_none() || other.input.is_none() || self.input == other.input;
        inputs && self.channel == other.channel && self.control.overlaps(other.control)
    }
}

/// MIDI のメッセージが動かすつまみかパッドと、その値 (ノートは強さ。離したら 0)。割り当てられないものは `None`。
#[must_use]
pub fn control_of(message: MidiMessage) -> Option<(u8, MapControl, u8)> {
    match message {
        MidiMessage::NoteOn {
            channel,
            key,
            velocity,
        } => Some((channel + 1, MapControl::Note(key), velocity)),
        MidiMessage::NoteOff { channel, key } => Some((channel + 1, MapControl::Note(key), 0)),
        MidiMessage::Control {
            channel,
            controller,
            value,
        } if controller <= MAX_MAPPED_CC => Some((channel + 1, MapControl::Cc(controller), value)),
        MidiMessage::Control { .. } | MidiMessage::Bend { .. } => None,
    }
}

impl fmt::Display for MapSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, number) = self.control.words();
        write!(f, "{}/{kind}/{number}", self.channel)?;
        match &self.input {
            Some(input) => write!(f, "/{input}"),
            None => Ok(()),
        }
    }
}

impl FromStr for MapSource {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || {
            InvalidSelector::expected(
                "a control as <channel>/cc/<number> or <channel>/note/<number> (or cc14, cc-twos, cc-sign, cc-offset in place of cc), optionally followed by /<input id>",
                text,
            )
        };
        let mut words = text.splitn(4, '/');
        let mut word = || words.next();
        let (channel, kind, number) = (word(), word(), word());
        let input = word().map(str::to_owned);
        let read = |word: Option<&str>| word.and_then(|word| word.parse::<u8>().ok());
        let number = read(number).ok_or_else(wrong)?;
        Ok(Self {
            input,
            channel: read(channel).ok_or_else(wrong)?,
            control: kind
                .and_then(|kind| MapControl::of_words(kind, number))
                .ok_or_else(wrong)?,
        })
    }
}

/// 7 bit の値の、範囲の中の位置 (0 から 1)。0 が 0、64 がちょうど 1/2、127 が 1。
#[must_use]
pub fn share_of(value: u8) -> f64 {
    let value = f64::from(value.min(127));
    if value <= 64.0 {
        value / 128.0
    } else {
        0.5 + (value - 64.0) / 126.0
    }
}

/// 14 bit の値 (上と下の 7 bit) の、範囲の中の位置。0 が 0、8192 がちょうど 1/2、16383 が 1。
#[must_use]
pub fn share_of_pair(upper: u8, lower: u8) -> f64 {
    let value = f64::from(u16::from(upper.min(127)) * 128 + u16::from(lower.min(127)));
    if value <= 8_192.0 {
        value / 16_384.0
    } else {
        0.5 + (value - 8_192.0) / 16_382.0
    }
}
