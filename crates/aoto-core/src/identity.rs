//! 中身の指紋の値 ([`Identity`])。計算はしない: ファイルを読んで指紋を作るのは `aoto-file`。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// ファイルの中身そのものから決まる指紋: 長さと SHA-256。
///
/// 更新時刻や大きさだけでは比べない (同じ大きさ・同じ時刻で中身だけ違うファイルを、同じと見てしまう)。
/// 同じ値なら、同じバイト列。
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, type = "{ bytes: number, sha256: string }"))]
#[serde(try_from = "Written", into = "Written")]
pub struct Identity {
    bytes: u64,
    sha256: [u8; 32],
}

impl Identity {
    /// 長さと、計算済みの SHA-256 から作る。
    #[must_use]
    pub const fn from_digest(bytes: u64, sha256: [u8; 32]) -> Self {
        Self { bytes, sha256 }
    }

    /// 長さと、SHA-256 の 16 進 (小文字 64 桁) から作る。
    ///
    /// # Errors
    ///
    /// `sha256` が SHA-256 の 16 進でないとき。
    pub fn from_parts(bytes: u64, sha256: &str) -> Result<Self, InvalidIdentity> {
        let invalid = || InvalidIdentity(sha256.to_owned());
        let digits = sha256.as_bytes();
        if digits.len() != 64 {
            return Err(invalid());
        }
        let nibble = |digit: u8| match digit {
            b'0'..=b'9' => Some(digit - b'0'),
            b'a'..=b'f' => Some(digit - b'a' + 10),
            _ => None,
        };
        let mut digest = [0_u8; 32];
        for (byte, [high, low]) in digest.iter_mut().zip(digits.as_chunks::<2>().0) {
            *byte = nibble(*high)
                .zip(nibble(*low))
                .map(|(high, low)| high << 4 | low)
                .ok_or_else(invalid)?;
        }
        Ok(Self {
            bytes,
            sha256: digest,
        })
    }

    /// SHA-256 の 16 進 (小文字 64 桁)。
    #[must_use]
    pub fn sha256(&self) -> String {
        use fmt::Write as _;
        let mut hex = String::with_capacity(64);
        for byte in self.sha256 {
            // `String` への書き込みは失敗しない。
            let _ = write!(hex, "{byte:02x}");
        }
        hex
    }

    /// コマンドラインに書く形: `sha256:<64 桁の 16 進>:<長さ>` ([`FromStr`] が読む形)。
    #[must_use]
    pub fn token(&self) -> String {
        format!("sha256:{}:{}", self.sha256(), self.bytes)
    }

    /// 中身の長さ (バイト)。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl fmt::Display for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sha256:{} ({} bytes)", self.sha256(), self.bytes)
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identity({self})")
    }
}

impl FromStr for Identity {
    type Err = InvalidIdentity;

    fn from_str(token: &str) -> Result<Self, Self::Err> {
        let parts = token
            .strip_prefix("sha256:")
            .and_then(|rest| rest.split_once(':'))
            .and_then(|(sha256, bytes)| Some((sha256, bytes.parse().ok()?)));
        let (sha256, bytes) = parts.ok_or_else(|| InvalidIdentity(token.to_owned()))?;
        Self::from_parts(bytes, sha256)
    }
}

/// JSON での形: `{"bytes":1234,"sha256":"<64 桁の 16 進>"}`。
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    bytes: u64,
    sha256: String,
}

impl From<Identity> for Written {
    fn from(identity: Identity) -> Self {
        Self {
            bytes: identity.bytes,
            sha256: identity.sha256(),
        }
    }
}

impl TryFrom<Written> for Identity {
    type Error = InvalidIdentity;

    fn try_from(written: Written) -> Result<Self, Self::Error> {
        Self::from_parts(written.bytes, &written.sha256)
    }
}

/// 指紋として読めないもの。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a SHA-256 (64 lowercase hexadecimal digits)")]
pub struct InvalidIdentity(String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_token_and_parts_all_name_the_same_identity_and_nothing_else_is_accepted() {
        let identity = Identity::from_digest(3, [0xba; 32]);
        let json = serde_json::to_string(&identity).expect("json");
        assert_eq!(
            serde_json::from_str::<Identity>(&json).expect("back"),
            identity
        );
        assert_eq!(
            identity.token().parse::<Identity>().expect("token"),
            identity
        );
        assert_eq!(
            Identity::from_parts(3, &identity.sha256()).expect("parts"),
            identity
        );
        for bad in ["ba", &"BA".repeat(32), &"zz".repeat(32), "../../etc/passwd"] {
            assert!(Identity::from_parts(3, bad).is_err(), "{bad}");
        }
        for bad in ["", "sha256:", "sha256:ba:3", &"ba".repeat(32)] {
            assert!(bad.parse::<Identity>().is_err(), "{bad}");
        }
    }
}
