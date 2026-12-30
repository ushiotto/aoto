//! 接続の最初に交わす名乗り ([`Greeting`]) と、依頼 1 つを包む封筒 ([`Envelope`])。

use serde::{Deserialize, Serialize};

use crate::omitted::is_false;
use crate::{
    Failure, InstanceId, Request, RequestClass, RequestId, PROTOCOL_MADE, PROTOCOL_VERSION,
};

/// 接続の最初に交わす 1 行。クライアントが先に [`Greeting::Hello`] を送り、サーバーが同じ形で答える。
/// 版が合わないときのサーバーの答えは [`Greeting::Error`] ([`Failure::ProtocolMismatch`])。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireGreeting"))]
#[serde(rename_all = "snake_case")]
pub enum Greeting {
    Hello(Hello),
    Error(Failure),
}

/// 自分が話す版。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireHello"))]
pub struct Hello {
    /// [`PROTOCOL_VERSION`]。
    pub protocol: u32,
    /// [`PROTOCOL_MADE`]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub made: Option<u64>,
    /// この待ち受けの名前。サーバーだけが名乗る (待ち受けを始めるたびに変わる)。覚えている `id` は、同じ名前のあいだだけ通じる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub instance: Option<InstanceId>,
}

impl Hello {
    /// このビルドの名乗り。`instance` は、サーバーだけが持つ。
    #[must_use]
    pub const fn ours(instance: Option<InstanceId>) -> Self {
        Self {
            protocol: PROTOCOL_VERSION,
            made: PROTOCOL_MADE,
            instance,
        }
    }
}

/// 依頼 1 つを包む封筒。依頼そのもの ([`Request`]) の外側に、送り直しを見分けるための `id` を持つ。
///
/// 何かを変える依頼 ([`Request::class`] が [`RequestClass::Read`] でないもの) には `id` が要る
/// (なければ、実行せずに [`Failure::BadRequest`])。読むだけの依頼には要らない。
///
/// 封筒に書けるのは、ここにある項目だけ。知らない項目 (封筒の階層に書いてしまった `expected_revision` など) があれば、
/// 黙って無視せずに、実行せずに断る。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireEnvelope"))]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub id: Option<RequestId>,
    /// 送り直しの印。応答を受け取り損ねた依頼を、同じ `id` でもう 1 度尋ねるときに `true` にする。
    /// サーバーは、印の付いた依頼を決して実行しない: 覚えていれば前の応答を返し、覚えていなければ
    /// [`Failure::OutcomeUnknown`] と答える。
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub retry: bool,
    pub request: Request,
}

impl Envelope {
    /// `request` を包む。何かを変える依頼には、新しい `id` を付ける。
    #[must_use]
    pub fn new(request: Request) -> Self {
        let id = (request.class() != RequestClass::Read).then(RequestId::fresh);
        Self {
            id,
            retry: false,
            request,
        }
    }
}
