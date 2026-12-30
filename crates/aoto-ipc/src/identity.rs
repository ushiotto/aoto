//! 文書と依頼の名前。どちらも、JSON では 1 つの文字列。

use std::fmt;
use std::hash::{BuildHasher, RandomState};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// どの文書か。書き方は `<出どころ 16 桁の 16 進>.<世代>` (`9f3c2a1b00e4d571.2`)。
///
/// - **出どころ** は、文書がどこにあるか: 起動中のアプリなら、その起動 1 回ごとの乱数 ([`DocumentId::fresh`])。
///   プロジェクトファイルなら、その場所から決まる数 ([`DocumentId::named`])。
/// - **世代** は、その出どころの中で、別のプロジェクトに替わった (新規・開く) 回数 ([`DocumentId::next`])。
///
/// 同じ値なら、同じ文書。アプリを起動し直しても、同じファイルを開き直しても、別の値になる
/// (開き直すと、保存していなかった変更が消えて、同じ revision が別の中身を指しうるため)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
pub struct DocumentId {
    pub(crate) origin: u64,
    pub(crate) generation: u64,
}

impl DocumentId {
    /// 新しい出どころの、最初の文書。呼ぶたびに別の値になる (プロセスが違っても)。
    #[must_use]
    pub fn fresh() -> Self {
        Self {
            origin: random(),
            generation: 0,
        }
    }

    /// 名前から決まる出どころの、最初の文書。同じ名前なら、いつ・どのプロセスで呼んでも同じ値になる。
    #[must_use]
    pub fn named(name: &[u8]) -> Self {
        Self {
            origin: fnv1a(name),
            generation: 0,
        }
    }

    /// 同じ出どころの、次の文書。
    #[must_use]
    pub fn next(self) -> Self {
        Self {
            origin: self.origin,
            generation: self.generation.wrapping_add(1),
        }
    }
}

impl fmt::Display for DocumentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}.{}", self.origin, self.generation)
    }
}

/// [`DocumentId`] として読めない文字列。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not a document id: copy the \"document\" that show prints (like 9f3c2a1b00e4d571.2)"
)]
pub struct InvalidDocumentId(String);

impl FromStr for DocumentId {
    type Err = InvalidDocumentId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let parsed = || {
            let (origin, generation) = text.split_once('.')?;
            let plain = |digits: &str| digits.bytes().all(|byte| byte.is_ascii_alphanumeric());
            if origin.len() != 16 || !plain(origin) || !plain(generation) {
                return None;
            }
            Some(Self {
                origin: u64::from_str_radix(origin, 16).ok()?,
                generation: generation.parse().ok()?,
            })
        };
        // 読めたものは、書き直すと同じ文字列になる (`+1` や大文字は通さない)。
        parsed()
            .filter(|id| id.to_string() == text)
            .ok_or_else(|| InvalidDocumentId(text.to_owned()))
    }
}

impl TryFrom<String> for DocumentId {
    type Error = InvalidDocumentId;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<DocumentId> for String {
    fn from(id: DocumentId) -> Self {
        id.to_string()
    }
}

/// 依頼 1 つの名前。クライアントが決める。同じ依頼を送り直すときは、同じ名前を使う。
///
/// 1 文字以上 [`RequestId::MAX_BYTES`] バイト以下の、空白を含まない ASCII の文字列。
/// ほかの依頼とぶつからないよう、十分に長い乱数にする ([`RequestId::fresh`])。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
pub struct RequestId(String);

impl RequestId {
    /// 名前の長さの上限。
    pub const MAX_BYTES: usize = 64;

    /// 新しい名前 (128 ビットの乱数)。
    #[must_use]
    pub fn fresh() -> Self {
        Self(format!("{:016x}{:016x}", random(), random()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// [`RequestId`] にできない文字列。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error(
    "a request id is 1 to {} visible ASCII characters (no spaces)",
    RequestId::MAX_BYTES
)]
pub struct InvalidRequestId;

impl FromStr for RequestId {
    type Err = InvalidRequestId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.to_owned().try_into()
    }
}

impl TryFrom<String> for RequestId {
    type Error = InvalidRequestId;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let fits = (1..=Self::MAX_BYTES).contains(&text.len());
        if fits && text.bytes().all(|byte| byte.is_ascii_graphic()) {
            Ok(Self(text))
        } else {
            Err(InvalidRequestId)
        }
    }
}

impl From<RequestId> for String {
    fn from(id: RequestId) -> Self {
        id.0
    }
}

/// 待ち受け 1 回の名前。サーバーが待ち受けを始めるたびに新しく決め、版を交わす 1 行で名乗る ([`crate::Hello::instance`])。
///
/// 覚えている `id` ([`RequestId`]) は、この待ち受けのあいだだけのもの。クライアントは、送り直しのためにつなぎ直した相手が
/// 同じ名前を名乗るときだけ、送り直す ([`crate::call`])。書き方は 16 桁の 16 進。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
pub struct InstanceId(u64);

impl InstanceId {
    /// 新しい名前。呼ぶたびに別の値になる (プロセスが違っても)。
    #[must_use]
    pub fn fresh() -> Self {
        Self(random())
    }
}

impl fmt::Display for InstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// [`InstanceId`] として読めない文字列。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an instance id is 16 lowercase hexadecimal digits")]
pub struct InvalidInstanceId;

impl TryFrom<String> for InstanceId {
    type Error = InvalidInstanceId;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let id = u64::from_str_radix(&text, 16).map(Self);
        // 読めたものは、書き直すと同じ文字列になる (`+1` や大文字は通さない)。
        id.ok()
            .filter(|id| id.to_string() == text)
            .ok_or(InvalidInstanceId)
    }
}

impl From<InstanceId> for String {
    fn from(id: InstanceId) -> Self {
        id.to_string()
    }
}

/// OS の乱数から作る 64 ビット (標準ライブラリがハッシュの鍵に使うもの)。0 にはならない。
fn random() -> u64 {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let salt = (
        std::process::id(),
        now,
        CALLS.fetch_add(1, Ordering::Relaxed),
    );
    RandomState::new().hash_one(salt).max(1)
}

/// FNV-1a (64 ビット)。Rust の版が変わっても、同じ入力に同じ値を返す。
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_id_reads_back_from_what_it_prints_and_nothing_else_is_read() {
        let id = DocumentId::fresh().next().next();
        assert_eq!(id.to_string().parse(), Ok(id));
        assert_eq!(
            serde_json::to_string(&id).expect("json"),
            format!("\"{id}\"")
        );
        let named = DocumentId::named(b"/songs/a.aoto");
        assert_eq!(named, DocumentId::named(b"/songs/a.aoto"));
        assert_ne!(named, DocumentId::named(b"/songs/b.aoto"));
        assert_eq!(named.to_string(), "e34aa22798b83abf.0");
        for bad in [
            "",
            "0",
            "86b0e2ab0b7d0a25",
            "86b0e2ab0b7d0a25.",
            "86b0e2ab0b7d0a25.+1",
            "86b0e2ab0b7d0a25.01",
            "86B0E2AB0B7D0A25.0",
            "+6b0e2ab0b7d0a25.0",
            "86b0e2ab0b7d0a25.0.0",
            "86b0e2ab0b7d0a2.0",
        ] {
            assert!(bad.parse::<DocumentId>().is_err(), "{bad}");
        }
    }

    #[test]
    fn fresh_names_do_not_repeat() {
        let documents: std::collections::HashSet<DocumentId> =
            (0..1000).map(|_| DocumentId::fresh()).collect();
        assert_eq!(documents.len(), 1000);
        let requests: std::collections::HashSet<RequestId> =
            (0..1000).map(|_| RequestId::fresh()).collect();
        assert_eq!(requests.len(), 1000);
        assert!(documents.iter().all(|id| id.origin != 0));
        let instances: std::collections::HashSet<InstanceId> =
            (0..1000).map(|_| InstanceId::fresh()).collect();
        assert_eq!(instances.len(), 1000);
    }

    #[test]
    fn an_instance_id_reads_back_from_what_it_prints_and_nothing_else_is_read() {
        let id = InstanceId::fresh();
        assert_eq!(InstanceId::try_from(id.to_string()), Ok(id));
        assert_eq!(
            serde_json::to_string(&id).expect("json"),
            format!("\"{id}\"")
        );
        for bad in [
            "",
            "0",
            "+6b0e2ab0b7d0a25",
            "86B0E2AB0B7D0A25",
            "86b0e2ab0b7d0a250",
        ] {
            assert_eq!(
                InstanceId::try_from(bad.to_owned()),
                Err(InvalidInstanceId),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_request_id_is_short_visible_ascii() {
        let longest = "x".repeat(RequestId::MAX_BYTES);
        for good in ["a", "0f-3_Z:9", longest.as_str()] {
            assert_eq!(
                good.parse::<RequestId>().map(String::from).as_deref(),
                Ok(good)
            );
        }
        let too_long = "x".repeat(RequestId::MAX_BYTES + 1);
        for bad in ["", "a b", "a\n", "é", too_long.as_str()] {
            assert_eq!(bad.parse::<RequestId>(), Err(InvalidRequestId), "{bad:?}");
        }
        assert!(serde_json::from_str::<RequestId>("\"a b\"").is_err());
    }
}
