//! 鳴らしながら少しずつ読む音 ([`SampleStatus::Streamed`]) の、うまくいっていないこと。

use aoto_core::Identity;
use serde::{Deserialize, Serialize};

use crate::SampleStatus;

/// 少しずつ読む音の、うまくいっていないこと。何もなければ、どちらも既定の値。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LongSounds {
    /// 音のフォルダがあるドライブ。
    pub drive: LongDrive,
    /// 鳴らせなかったところのある音 (名前の順)。
    pub troubles: Vec<LongTrouble>,
}

impl LongSounds {
    /// 言うことがないか。
    #[must_use]
    pub fn is_calm(&self) -> bool {
        *self == Self::default()
    }
}

/// 少しずつ読む音の、ドライブ。答えないあいだ、先に読んであったところのほかは鳴らない。再生も編集も、止まらない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum LongDrive {
    #[default]
    Answers,
    /// 読もうとして、答えが返らない。答えるか、別のところに保存し直せば、また読む。
    NotAnswering,
    /// 答えを待ったままの読み手が多すぎるので、もう新しくは読まない。どれかが答えるまで、別のところに移しても読まない。
    GaveUp,
}

/// 少しずつ読む音 1 つの、うまくいっていないこと。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LongTrouble {
    /// プロジェクトでの名前。
    pub name: String,
    pub content: Identity,
    /// 読むのが間に合わず、鳴らなかった長さの合計 (ミリ秒。文書を開いてから)。重なって鳴るところは、それぞれ数える。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub late_ms: u64,
    /// 最後に読もうとして、読めなかったなら、その理由 (`missing`・`damaged`・`unreadable`・`no_memory`)。読めるようになれば消える。
    pub unread: Option<SampleStatus>,
}
