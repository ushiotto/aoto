//! ファイルの中身の指紋の、依頼と応答での形。

use serde::{Deserialize, Serialize};

/// ファイルの中身の指紋: 長さと SHA-256 (`aoto_file::Identity` の、依頼と応答での形)。
///
/// コマンドラインでは `sha256:<64 桁の 16 進>:<長さ>` と書く (`aoto --live save --overwrite sha256:…:1234`)。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct FileIdentity {
    /// 長さ (バイト)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// SHA-256 (小文字の 16 進 64 桁)。
    pub sha256: String,
}

impl std::fmt::Display for FileIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "sha256:{}:{}", self.sha256, self.bytes)
    }
}

/// 指紋として読めない書き方。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not a file identity: write sha256:<64 lowercase hexadecimal digits>:<bytes> \
     (it is printed as \"found\" when a save is refused as a conflict)"
)]
pub struct InvalidFileIdentity(String);

impl std::str::FromStr for FileIdentity {
    type Err = InvalidFileIdentity;

    fn from_str(written: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidFileIdentity(written.to_owned());
        let rest = written.strip_prefix("sha256:").ok_or_else(invalid)?;
        let (sha256, bytes) = rest.split_once(':').ok_or_else(invalid)?;
        let hex = sha256.len() == 64
            && sha256
                .bytes()
                .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
        if !hex {
            return Err(invalid());
        }
        Ok(Self {
            bytes: bytes.parse().map_err(|_| invalid())?,
            sha256: sha256.to_owned(),
        })
    }
}
