//! ファイルの中身の指紋の計算。値の型は [`aoto_core::Identity`] (コアは I/O もハッシュの計算も持たない)。

use std::io::Read;
use std::path::Path;

use aoto_core::Identity;
use sha2::{Digest, Sha256};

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

    /// `file` を終わりまで読んだ中身の指紋。
    ///
    /// # Errors
    ///
    /// 読めないとき。
    fn of_reader(file: impl Read) -> std::io::Result<Self>;

    /// `path` にいまあるファイルの指紋。ファイルがなければ `None`。
    ///
    /// # Errors
    ///
    /// ファイルはあるのに読めないとき。
    fn of_file(path: &Path) -> std::io::Result<Option<Self>> {
        match std::fs::File::open(path) {
            Ok(file) => Self::of_reader(file).map(Some),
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

    fn of_reader(mut file: impl Read) -> std::io::Result<Self> {
        let mut hashing = Hashing::default();
        let mut buffer = vec![0_u8; 64 * 1024];
        while let Some(read) = read_some(&mut file, &mut buffer)? {
            hashing.update(read);
        }
        Ok(hashing.finish())
    }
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
