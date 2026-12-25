//! ファイルの中身の指紋の計算。値の型は [`aoto_core::Identity`] (コアは I/O もハッシュの計算も持たない)。

use std::fs::{File, Metadata};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use aoto_core::Identity;
use sha2::{Digest, Sha256};

/// ファイルの見た目: どのファイルか (デバイスと i ノード)、長さ、更新時刻、状態の変更時刻。
///
/// 中身まで読んで確かめたあとで、短く「あのときのままか」を見るためのもの。変わっていれば、中身も変わったとみなす
/// (名前を替えただけでも変わる。逆に、長さと時刻まで元どおりに書き換えられたことは、分からない)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    file: (u64, u64),
    bytes: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    pub(crate) fn of(found: &Metadata) -> Self {
        Self {
            file: (found.dev(), found.ino()),
            bytes: found.len(),
            modified: (found.mtime(), found.mtime_nsec()),
            changed: (found.ctime(), found.ctime_nsec()),
        }
    }
}

/// 読みながら指紋を作る。
#[derive(Default)]
pub(crate) struct Hashing {
    hasher: Sha256,
    bytes: u64,
}

impl Hashing {
    pub(crate) fn update(&mut self, bytes: &[u8]) {
        self.hasher.update(bytes);
        self.bytes = self.bytes.saturating_add(bytes.len() as u64);
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    pub(crate) fn finish(self) -> Identity {
        Identity::from_digest(self.bytes, self.hasher.finalize().into())
    }
}

/// 中身から [`Identity`] を作る。
pub trait Identify: Sized {
    /// `content` の指紋。
    #[must_use]
    fn of(content: &[u8]) -> Self;

    /// 開いてあるファイルの、いまの長さぶんの指紋。
    ///
    /// # Errors
    ///
    /// 読めないとき、読んでいるあいだに長さが変わったとき。
    fn of_open_file(file: &File) -> std::io::Result<Self>;

    /// `path` にいまあるファイルの指紋。ファイルがなければ `None`。
    ///
    /// # Errors
    ///
    /// ファイルはあるのに読めないとき。
    fn of_file(path: &Path) -> std::io::Result<Option<Self>> {
        match std::fs::File::open(path) {
            Ok(file) => Self::of_open_file(&file).map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl Identify for Identity {
    fn of(content: &[u8]) -> Self {
        let mut hashing = Hashing::default();
        hashing.update(content);
        hashing.finish()
    }

    fn of_open_file(file: &File) -> std::io::Result<Self> {
        of_open(file)
    }
}

/// 長さが `length` のはずの `file` を読んだ指紋。長さが違えば `None`。
///
/// 読むのは `length` + 1 バイトまで: 書き足され続けているファイルでも、そこで終わる。
pub(crate) fn exactly(file: impl Read, length: u64) -> std::io::Result<Option<Identity>> {
    let mut file = file.take(length.saturating_add(1));
    let mut hashing = Hashing::default();
    let mut buffer = vec![0_u8; 64 * 1024];
    while let Some(read) = read_some(&mut file, &mut buffer)? {
        hashing.update(read);
    }
    Ok((hashing.bytes() == length).then(|| hashing.finish()))
}

/// 開いてあるファイルの、いまの長さぶんの指紋。
///
/// # Errors
///
/// 読めないとき、読んでいるあいだに長さが変わったとき。
pub(crate) fn of_open(file: &File) -> std::io::Result<Identity> {
    exactly(file, file.metadata()?.len())?
        .ok_or_else(|| std::io::Error::other("the file changed while it was being read"))
}

/// `file` から、`buffer` に入るだけ読む。終わりなら `None`。
pub(crate) fn read_some<'a>(
    file: &mut impl Read,
    buffer: &'a mut [u8],
) -> std::io::Result<Option<&'a [u8]>> {
    loop {
        match file.read(buffer) {
            Ok(0) => return Ok(None),
            Ok(read) => return Ok(buffer.get(..read)),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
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
        assert_eq!(
            identity.token(),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad:3"
        );
    }

    /// 指摘 6 (#101): 終わりのない読み込みを、期待した長さの 1 つ先で止める。
    #[test]
    fn a_read_stops_one_byte_after_the_expected_length() {
        struct Endless(u64);
        impl Read for Endless {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                assert!(self.0 < 10_000, "期待した長さを超えて読み続けています");
                self.0 += buffer.len() as u64;
                buffer.fill(7);
                Ok(buffer.len())
            }
        }
        let mut endless = Endless(0);
        assert_eq!(exactly(&mut endless, 1000).expect("read"), None);
        assert_eq!(endless.0, 1001);
        let same = exactly(&[7_u8; 1000][..], 1000).expect("read");
        assert_eq!(same, Some(Identity::of(&[7; 1000])));
        assert_eq!(exactly(&[7_u8; 999][..], 1000).expect("read"), None);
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
    }
}
