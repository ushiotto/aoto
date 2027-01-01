//! 記録に書くもの: 先頭の行に入る出どころ ([`Origin`]) と、そのあとの 1 行ずつ ([`Entry`])。

use std::path::PathBuf;

use aoto_core::{Command, Drawn, Noted, Performed, Position, Session};
use serde::{Deserialize, Serialize};

use super::JournalError;
use crate::Identity;

/// 記録が、どの文書の、どの時点から始まったものか。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    /// 文書のファイル。まだどこにも保存していない文書なら `None`。
    pub path: Option<PathBuf>,
    /// そのファイルを読んだとき・最後に保存したときの、中身の指紋。記録を当ててよいのは、ファイルがいまもこの中身のとき。
    pub base: Option<Identity>,
    /// ファイルの中身と同じ状態の、履歴の中での位置 (未保存の印が比べる相手)。
    pub saved: Option<Position>,
    /// `base` のほかに、ファイルにあるかもしれない中身: 書き終えたと確かめられなかった保存の、前と後。どれも、この文書のもの。
    /// なければ、記録に項目もない (前の aoto も読める)。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Landing>,
}

/// [`Origin::also`] の数の上限。先頭の行の長さの上限 (`HEADER_BYTES`) に、余裕をもって入る。
const LANDINGS: usize = 64;

/// この文書のファイルに、あるかもしれない中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Landing {
    /// 中身の指紋。`None` は、ファイルがない。
    pub content: Option<Identity>,
    /// それと同じ状態の、履歴の中での位置。
    pub saved: Option<Position>,
}

impl Origin {
    /// ファイルに `landing` があるかもしれないと、覚える。古いものから忘れる。
    pub fn may_hold(&mut self, landing: Landing) {
        self.also.retain(|own| own.content != landing.content);
        self.also.push(landing);
        let over = self.also.len().saturating_sub(LANDINGS);
        self.also.drain(..over);
    }

    /// `entry` が、この文書のファイルへの保存の始まりなら、それがあるかもしれないと覚える。別の場所への保存は、済んだと分かるまで、
    /// 文書を動かさない。済んだら ([`Entry::Saved`])、そこが、この文書のファイル。
    pub fn see(&mut self, entry: &Entry) {
        match entry {
            Entry::Saving {
                path,
                writing,
                saved,
            } if self.path.as_ref() == Some(path) => self.may_hold(Landing {
                content: Some(*writing),
                saved: Some(*saved),
            }),
            Entry::Saved { path, base, saved } => {
                *self = Self {
                    path: Some(path.clone()),
                    base: Some(*base),
                    saved: Some(*saved),
                    also: Vec::new(),
                };
            }
            _ => {}
        }
    }

    /// ファイルに、いま `now` がある。この文書のものなら、それを出どころにする ([`Origin::base`])。前の出どころは、
    /// 電源が切れれば戻ってくるかもしれないので、覚えておく。返すのは、この文書のものだったか。
    ///
    /// まだどこにも保存していない文書には、比べる相手がない: いつも `true`。
    pub fn settle_on(&mut self, now: Option<Identity>) -> bool {
        if self.path.is_none() || now == self.base {
            return true;
        }
        let Some(found) = self.also.iter().position(|own| own.content == now) else {
            return false;
        };
        let landed = self.also.remove(found);
        let before = Landing {
            content: self.base,
            saved: self.saved,
        };
        self.may_hold(before);
        self.base = landed.content;
        self.saved = landed.saved;
        true
    }
}

/// 通った編集 1 つ。記録の 1 行になる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Entry {
    /// コマンド 1 つ (編集、Undo、Redo)。
    Dispatch {
        command: Command,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gesture: Option<String>,
    },
    /// まとめて実行した編集。
    Batch {
        commands: Vec<Command>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gesture: Option<String>,
    },
    /// つまみの動きを書いた線 ([`Session::draw`])。
    Draw { lines: Vec<Drawn> },
    /// 曲に並べた演奏 ([`Session::perform`])。
    Perform {
        performed: Vec<Performed>,
        /// そのあいだの、つまみの動きを書いた曲の線。なかったころの記録には、項目がない。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<Drawn>,
    },
    /// 録っている演奏の下書き: いま終えたら曲に並ぶもの。編集ではない。
    Draft {
        performed: Vec<Performed>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<Drawn>,
    },
    /// クリップにした、手で弾いたノート ([`Session::note`])。
    Noted { noted: Noted },
    /// 弾いているノートの下書き: いま終えたらクリップになるもの。編集ではない。
    DraftNotes { noted: Noted },
    /// これから `path` に、`writing` を書く (保存)。`saved` は、それと同じ状態の、履歴の中での位置。書けたかどうかは、分からない。
    /// 続いているジェスチャーは、ここで終わる。編集ではない。
    Saving {
        path: PathBuf,
        writing: Identity,
        saved: Position,
    },
    /// 保存が済んだ: `path` に `base` があり、`saved` の状態と同じ。そのあいだに通った編集は、この行の前にもある。編集ではない。
    Saved {
        path: PathBuf,
        base: Identity,
        saved: Position,
    },
}

/// 記録の行の中身にした [`Entry`]。錠なしで作っておける ([`Journal::append_ready`](super::Journal::append_ready))。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready(pub(super) String);

impl Ready {
    /// 行の、およその長さ。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.0.len() as u64
    }
}

impl Entry {
    /// # Errors
    ///
    /// JSON にできないとき。
    pub fn ready(&self) -> Result<Ready, JournalError> {
        Ok(Ready(serde_json::to_string(self)?))
    }

    /// 下書きか (編集ではない)。
    #[must_use]
    pub const fn is_draft(&self) -> bool {
        matches!(self, Self::Draft { .. } | Self::DraftNotes { .. })
    }

    /// 編集か。編集でないものは、当てても、プロジェクトも履歴も変えない。
    pub(super) const fn is_edit(&self) -> bool {
        !self.is_draft() && !matches!(self, Self::Saving { .. } | Self::Saved { .. })
    }

    pub(super) fn apply(&self, session: &mut Session) -> Result<(), aoto_core::CommandError> {
        match self {
            Self::Dispatch { command, gesture } => session.replay(command, gesture.as_deref()),
            Self::Batch { commands, gesture } => session.replay_batch(commands, gesture.as_deref()),
            Self::Draw { lines } => session.draw(lines),
            Self::Perform { performed, lines } => session.perform(performed, lines).map(|_| ()),
            Self::Noted { noted } => session.note(noted).map(|_| ()),
            Self::Draft { .. } | Self::DraftNotes { .. } | Self::Saved { .. } => Ok(()),
            Self::Saving { .. } => session.end_gesture_with(|_| Ok(())),
        }
    }
}

/// 編集でない行 ([`Entry::is_edit`]) の、SHA-256 と空白のうしろの始まり。
pub(super) const NOT_EDITS: [&[u8]; 4] = [
    br#"{"draft":"#,
    br#"{"draft_notes":"#,
    br#"{"saving":"#,
    SAVED,
];

/// 済んだ保存 ([`Entry::Saved`]) の、SHA-256 と空白のうしろの始まり。
pub(super) const SAVED: &[u8] = br#"{"saved":"#;
