//! ファイルの中身の指紋の計算。値の型は [`aoto_core::Identity`] (コアは I/O もハッシュの計算も持たない)。

use std::fs::Metadata;
use std::io::Read;
use std::os::unix::fs::MetadataExt;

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

    /// [`Stamp::of`] と同じものを、開かずに見た結果から。
    pub(crate) fn of_stat(found: &rustix::fs::Stat) -> Self {
        Self {
            file: (
                signed(found.st_dev).cast_unsigned(),
                signed(found.st_ino).cast_unsigned(),
            ),
            bytes: signed(found.st_size).cast_unsigned(),
            modified: (signed(found.st_mtime), signed(found.st_mtime_nsec)),
            changed: (signed(found.st_ctime), signed(found.st_ctime_nsec)),
        }
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// どのファイルか (デバイスと i ノード)。
    pub(crate) fn file(&self) -> (u64, u64) {
        self.file
    }

    /// 更新時刻と、状態の変更時刻 (秒とナノ秒)。
    pub(crate) fn times(&self) -> [(i64, i64); 2] {
        [self.modified, self.changed]
    }

    /// 同じファイルで、中身も書き換えられていないか。名前を付け替えただけの違い (状態の変更時刻) は見ない。
    pub(crate) fn is_untouched_since(&self, before: &Self) -> bool {
        (self.file, self.bytes, self.modified) == (before.file, before.bytes, before.modified)
    }
}

/// OS ごとに幅と符号の違う数を、std の `MetadataExt` と同じ値にそろえる (負の装置番号は、符号を伸ばす)。
fn signed(value: impl TryInto<i64>) -> i64 {
    value.try_into().unwrap_or(i64::MAX)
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
}

impl Identify for Identity {
    fn of(content: &[u8]) -> Self {
        let mut hashing = Hashing::default();
        hashing.update(content);
        hashing.finish()
    }
}

/// 長さが `length` のはずのファイルの、読んだバイトをそのまま渡しながら、その指紋を作る読み手。
///
/// 受け取った側が使ったバイト列と、[`Fingerprinting::finish`] の言う指紋は、同じ 1 回の読み取りのもの: あいだに書き換えられる
/// すきまがない。読むのは `length` + 1 バイトまで: 書き足され続けているファイルでも、そこで終わる。
pub(crate) struct Fingerprinting<R> {
    file: std::io::Take<R>,
    length: u64,
    hashing: Hashing,
}

impl<R: Read> Fingerprinting<R> {
    pub(crate) fn new(file: R, length: u64) -> Self {
        Self {
            file: file.take(length.saturating_add(1)),
            length,
            hashing: Hashing::default(),
        }
    }

    /// 残りを終わりまで読んだ指紋。長さが違えば `None`。
    pub(crate) fn finish(mut self) -> std::io::Result<Option<Identity>> {
        let mut buffer = vec![0_u8; 64 * 1024];
        while read_some(&mut self, &mut buffer)?.is_some() {}
        Ok((self.hashing.bytes() == self.length).then(|| self.hashing.finish()))
    }
}

impl<R: Read> Read for Fingerprinting<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.file.read(buffer)?;
        self.hashing.update(buffer.get(..read).unwrap_or_default());
        Ok(read)
    }
}

/// 長さが `length` のはずの `file` を読んだ指紋。長さが違えば `None`。
pub(crate) fn exactly(file: impl Read, length: u64) -> std::io::Result<Option<Identity>> {
    Fingerprinting::new(file, length).finish()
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

    /// 開いて見ても、開かずに見ても、同じ見た目になる。
    #[test]
    fn the_stamp_is_the_same_through_a_handle_and_through_a_name() {
        let dir = std::env::temp_dir();
        let name = format!("aoto-stamp-{}", std::process::id());
        std::fs::write(dir.join(&name), "seven b").expect("write");
        let open = std::fs::File::open(dir.join(&name)).expect("open");
        let open = Stamp::of(&open.metadata().expect("metadata"));
        let looked = crate::Dir::open(&dir).expect("dir").look(name.as_ref());
        let _ = std::fs::remove_file(dir.join(&name));
        assert_eq!(looked.expect("look"), crate::dir::Look::File(open));
        assert_eq!(open.bytes(), 7);
    }
}
