//! 依頼が前提にする、文書とその revision。

use aoto_core::Revision;
use serde::{Deserialize, Serialize};

use crate::DocumentId;

#[cfg(doc)]
use crate::Failure;

/// 依頼が前提にする、文書とその revision。どちらも、見たもの (`show` や前の応答の `document` / `revision`) を
/// そのまま添える。添えたものがいまと違えば、依頼は何も変えずに断られる ([`Failure::Stale`])。
///
/// revision だけでは足りない: 文書 A の revision 0 を見たあとに「新規」が挟まると、別の文書 B も revision 0 から始まる。
/// 文書も添えれば、見ていない文書に編集を当てることも、見ていない文書を「新規」「開く」で捨てることもない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Expected {
    /// この文書のときだけ。JSON では `expected_document`。
    #[serde(
        default,
        rename = "expected_document",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub document: Option<DocumentId>,
    /// プロジェクトがこの revision のときだけ。JSON では `expected_revision`。
    #[serde(
        default,
        rename = "expected_revision",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub revision: Option<Revision>,
}

impl Expected {
    /// 前提なし。
    pub const NOTHING: Self = Self {
        document: None,
        revision: None,
    };

    /// revision だけを前提にする。
    #[must_use]
    pub fn revision(revision: Revision) -> Self {
        Self {
            document: None,
            revision: Some(revision),
        }
    }

    /// 文書と revision の両方を前提にする (見た表示の `document` と `revision`)。
    #[must_use]
    pub fn seen(document: DocumentId, revision: Revision) -> Self {
        Self {
            document: Some(document),
            revision: Some(revision),
        }
    }
}
