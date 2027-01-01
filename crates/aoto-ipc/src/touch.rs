//! つまみの動きを、エンベロープに書く依頼 ([`crate::Request::Touch`]) と、書いているところの知らせ ([`Writing`])。

use std::fmt;
use std::str::FromStr;

use aoto_core::{Automated, ClipId, Host, LineTarget, MacroId, ParamValue, TrackId};
use serde::{Deserialize, Serialize};

/// 手がつまみに触っているか。時刻は、どれも UNIX 時刻のミリ秒: 頼む側とアプリが同じ機械にいるので、依頼が待たされても、動かしたときが
/// 分かる。
///
/// CLI では `held`、`loose`、`released:<時刻>`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum HandGrip {
    /// 掴んでいる。`released` が届くまで、動かなくても触っている。
    Held,
    /// 放すときが分からない (MIDI のつまみ、キー、1 刻み)。しばらく動かなければ、放したことになる。
    Loose,
    /// 放した。
    Released {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        at: u64,
    },
}

/// つまみの動き 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct HandMove {
    /// `commands` の何番めのつまみか (1 始まり)。
    pub command: usize,
    /// 動かしたとき (UNIX 時刻のミリ秒)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub at: u64,
    pub value: ParamValue,
}

/// `held` でも `loose` でも `released:<時刻>` でもない。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("expected held, loose or released:<unix time in milliseconds>, found \"{0}\"")]
pub struct InvalidHandGrip(String);

impl fmt::Display for HandGrip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Held => f.write_str("held"),
            Self::Loose => f.write_str("loose"),
            Self::Released { at } => write!(f, "released:{at}"),
        }
    }
}

impl FromStr for HandGrip {
    type Err = InvalidHandGrip;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || InvalidHandGrip(text.to_owned());
        match text {
            "held" => Ok(Self::Held),
            "loose" => Ok(Self::Loose),
            _ => {
                let at = text.strip_prefix("released:").ok_or_else(wrong)?;
                Ok(Self::Released {
                    at: at.parse().map_err(|_| wrong())?,
                })
            }
        }
    }
}

/// つまみの動きを、エンベロープに書くところ ([`crate::Playhead::writing`])。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Writing {
    /// 書くことになっているか (`envelope-arm`)。
    pub armed: bool,
    /// いま触っていて、放したら書かれるもの。
    pub hands: Vec<WritingHand>,
    /// 触ったものを、書かなかった・途中までしか書かなかった理由。先 1 つに 1 つ。触り直すと消える。
    pub refused: Vec<WriteRefusal>,
    /// 書いたマクロ。触り直すと消える。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<MacroWritten>>", optional))]
    pub macros: Vec<MacroWritten>,
}

/// マクロを回した動きを、線にしたもの。マクロの線では聞こえたとおりにならない先は、自分の線を持つ: もう自分の線があった先、触る前に
/// マクロの位置からずれていた先、じかにも動かした先。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MacroWritten {
    pub track: Host<TrackId>,
    pub r#macro: MacroId,
    /// マクロの線を書いたか。どの先にも自分の線が要ったなら、書いていない。
    pub line: bool,
    /// 自分の線を書いた先。
    pub beside: Vec<Automated>,
}

/// いま触っているもの 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct WritingHand {
    pub track: TrackId,
    pub clip: ClipId,
    pub target: LineTarget,
}

/// 書かなかった理由と、何に触ったか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct WriteRefusal {
    pub reason: WriteRefusalReason,
    /// トラックの値でなければ `null`。
    pub track: Option<TrackId>,
    pub target: Option<LineTarget>,
}

/// エンベロープに書かなかった理由。つまみの値は、どれでも、いつものとおり変わっている。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum WriteRefusalReason {
    /// 曲が動いていない。
    Stopped,
    /// そのトラックで、起動したクリップが鳴っていない (曲の配置には、書かない)。
    NoClip,
    /// 時間で動かせない値。
    NotAutomatable,
    /// マスターの値。クリップは、自分のトラックのものしか動かせない。
    Master,
    /// クリップのエンベロープが、もう上限の数だけある。
    TooManyEnvelopes,
    /// 点が上限に届いた。そこまでは書いた。
    TooManyPoints,
    /// 文書の全体のノートと点が、上限に届く。この線は、どこも書いていない。
    DocumentFull,
    /// 書く前に、クリップか、つまみがなくなった。
    Gone,
    /// 届いたときには、動かしたときの起動が、もう終わっていた。その動きだけを書いていない。
    Late,
}
