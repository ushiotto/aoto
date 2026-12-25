//! ファイルの中身の指紋。「読んだときと同じ中身か」を、これで比べる。

use std::fmt;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// ファイルの中身そのものから決まる指紋: 長さと SHA-256。
///
/// 更新時刻や大きさだけでは比べない (同じ大きさ・同じ時刻で中身だけ違うファイルを、同じと見てしまう)。
/// 同じ値なら、同じバイト列。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Written", into = "Written")]
pub struct Identity {
    bytes: u64,
    sha256: [u8; 32],
}

impl Identity {
    /// `content` の指紋。
    #[must_use]
    pub fn of(content: &[u8]) -> Self {
        Self {
            bytes: content.len() as u64,
            sha256: Sha256::digest(content).into(),
        }
    }

    /// `file` を終わりまで読んだ中身の指紋。
    ///
    /// # Errors
    ///
    /// 読めないとき。
    pub fn of_reader(mut file: impl Read) -> std::io::Result<Self> {
        let mut hasher = Sha256::new();
        let mut bytes = 0_u64;
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            let read = match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            hasher.update(buffer.get(..read).unwrap_or_default());
            bytes = bytes.saturating_add(read as u64);
        }
        Ok(Self {
            bytes,
            sha256: hasher.finalize().into(),
        })
    }

    /// `path` にいまあるファイルの指紋。ファイルがなければ `None`。
    ///
    /// # Errors
    ///
    /// ファイルはあるのに読めないとき。
    pub fn of_file(path: &Path) -> std::io::Result<Option<Self>> {
        match std::fs::File::open(path) {
            Ok(file) => Self::of_reader(file).map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// 長さと、SHA-256 の 16 進 (小文字 64 桁) から作る。
    ///
    /// # Errors
    ///
    /// `sha256` が SHA-256 の 16 進でないとき。
    pub fn from_parts(bytes: u64, sha256: &str) -> Result<Self, InvalidIdentity> {
        Self::try_from(Written {
            bytes,
            sha256: sha256.to_owned(),
        })
    }

    /// SHA-256 の 16 進 (小文字 64 桁)。
    #[must_use]
    pub fn sha256(&self) -> String {
        self.hex()
    }

    /// コマンドラインに書く形: `sha256:<64 桁の 16 進>:<長さ>` (`aoto --live save --overwrite` の引数)。
    #[must_use]
    pub fn token(&self) -> String {
        format!("sha256:{}:{}", self.hex(), self.bytes)
    }

    /// 中身の長さ (バイト)。
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    fn hex(&self) -> String {
        use fmt::Write as _;
        let mut hex = String::with_capacity(64);
        for byte in self.sha256 {
            // `String` への書き込みは失敗しない。
            let _ = write!(hex, "{byte:02x}");
        }
        hex
    }
}

impl fmt::Display for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sha256:{} ({} bytes)", self.hex(), self.bytes)
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identity({self})")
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
            sha256: identity.hex(),
        }
    }
}

/// 指紋として読めない JSON。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a SHA-256 (64 lowercase hexadecimal digits)")]
pub struct InvalidIdentity(String);

impl TryFrom<Written> for Identity {
    type Error = InvalidIdentity;

    fn try_from(written: Written) -> Result<Self, Self::Error> {
        let invalid = || InvalidIdentity(written.sha256.clone());
        let digits = written.sha256.as_bytes();
        if digits.len() != 64 {
            return Err(invalid());
        }
        let nibble = |digit: u8| match digit {
            b'0'..=b'9' => Some(digit - b'0'),
            b'a'..=b'f' => Some(digit - b'a' + 10),
            _ => None,
        };
        let mut sha256 = [0_u8; 32];
        for (byte, [high, low]) in sha256.iter_mut().zip(digits.as_chunks::<2>().0) {
            *byte = nibble(*high)
                .zip(nibble(*low))
                .map(|(high, low)| high << 4 | low)
                .ok_or_else(invalid)?;
        }
        Ok(Self {
            bytes: written.bytes,
            sha256,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_is_the_length_and_the_sha_256_of_the_bytes() {
        // FIPS 180-4 の見本。
        let identity = Identity::of(b"abc");
        assert_eq!(
            identity.to_string(),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad (3 bytes)"
        );
        assert_ne!(
            identity,
            Identity::of(b"abd"),
            "同じ長さでも、中身が違えば別"
        );
        let json = serde_json::to_string(&identity).expect("json");
        assert_eq!(
            serde_json::from_str::<Identity>(&json).expect("back"),
            identity
        );
        for bad in [
            r#"{"bytes":3,"sha256":"ba78"}"#,
            &json.replace("ba78", "BA78"),
            &json.replace("ba78", "zz78"),
        ] {
            assert!(serde_json::from_str::<Identity>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_file_has_the_identity_of_its_bytes_and_a_missing_file_has_none() {
        let path = std::env::temp_dir().join(format!("aoto-identity-{}", std::process::id()));
        let content = vec![7_u8; 200_000];
        std::fs::write(&path, &content).expect("write");
        let found = Identity::of_file(&path).expect("read");
        let _ = std::fs::remove_file(&path);
        assert_eq!(found, Some(Identity::of(&content)));
        assert_eq!(Identity::of_file(&path).expect("missing"), None);
        let identity = Identity::of(&content);
        assert_eq!(
            Identity::from_parts(identity.bytes(), &identity.sha256()).expect("parts"),
            identity
        );
        assert!(Identity::from_parts(3, "abc").is_err());
        assert_eq!(
            Identity::of(b"abc").token(),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad:3"
        );
    }
}
