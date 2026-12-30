//! プロジェクトファイルの見本 (`crates/aoto-file/tests/fixtures/`) を読む、テストの道具。
//!
//! 置いてあるのは、名前ごとに、いちばん古い版のものと、前の版のものから中身が変わった版のものだけ。版 [`WHOLE`] までは、置いていない版の
//! 中身は、番号のほかは、その前に置いてあるものと同じ: 版 [`WHOLE`] までは、どの版でも全部を保存していて、番号しか違わない 597 個だけを
//! 外した。だから、番号を書き換えれば、外したものと 1 バイトも違わないものが作れる。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// どの名前も、版ごとに保存して比べていた、最後の版。これよりあとの版で、置いていないものの中身は、番号だけの違いとは限らない。
pub const WHOLE: u64 = 43;

/// 見本 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stored {
    pub version: u64,
    pub name: String,
    pub text: String,
}

impl Stored {
    /// `version` と番号を書き換えたもの。
    #[must_use]
    pub fn labelled(&self, version: u64) -> Self {
        let [from, to] = [self.version, version].map(|own| format!("\"version\":{own}"));
        Self {
            version,
            name: self.name.clone(),
            text: self.text.replacen(&from, &to, 1),
        }
    }

    /// ファイルの名前。
    #[must_use]
    pub fn file(&self) -> String {
        format!("v{}-{}.aoto", self.version, self.name)
    }
}

/// 見本の置き場所。
#[must_use]
pub fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../aoto-file/tests/fixtures")
}

/// 置いてある見本。古い版から、名前の順。
///
/// # Panics
///
/// 読めないときと、名前が `v<版>-<名前>.aoto` でないとき。
#[must_use]
pub fn stored() -> Vec<Stored> {
    let read = || -> std::io::Result<Vec<Stored>> {
        let mut all = Vec::new();
        for entry in std::fs::read_dir(folder())? {
            let path = entry?.path();
            if path.extension().is_none_or(|own| own != "aoto") {
                continue;
            }
            let file = path.file_stem().unwrap_or_default().to_string_lossy();
            let parts = file.strip_prefix('v').and_then(|own| own.split_once('-'));
            let parts = parts.and_then(|(version, name)| Some((version.parse().ok()?, name)));
            let Some((version, name)) = parts else {
                let wrong = format!("{file}: 見本の名前は v<版>-<名前>.aoto にしてください");
                return Err(std::io::Error::other(wrong));
            };
            let name = name.to_owned();
            let text = std::fs::read_to_string(&path)?;
            all.push(Stored {
                version,
                name,
                text,
            });
        }
        all.sort();
        Ok(all)
    };
    #[expect(clippy::expect_used, reason = "見本が読めなければ、そのテストを落とす")]
    read().expect("the stored project files")
}

/// 置いてある見本と、版 [`WHOLE`] までの、置いていない版のもの (番号を書き換えて作る)。古い版から、名前の順。
#[must_use]
pub fn every() -> Vec<Stored> {
    let mut by_name: BTreeMap<String, BTreeMap<u64, Stored>> = BTreeMap::new();
    for own in stored() {
        let versions = by_name.entry(own.name.clone()).or_default();
        versions.insert(own.version, own);
    }
    let mut all = Vec::new();
    for versions in by_name.into_values() {
        let first = versions.keys().next().copied().unwrap_or(WHOLE);
        let rebuilt = (first..=WHOLE).filter(|version| !versions.contains_key(version));
        let rebuilt = rebuilt.filter_map(|version| {
            let (_, before) = versions.range(..version).next_back()?;
            Some(before.labelled(version))
        });
        all.extend(rebuilt.collect::<Vec<_>>());
        all.extend(versions.into_values());
    }
    all.sort();
    all
}

/// [`every`] のファイルの名前。
#[must_use]
pub fn files() -> Vec<String> {
    every().iter().map(Stored::file).collect()
}

/// `v<版>-<名前>.aoto` の中身。置いていなければ、作る ([`every`])。
///
/// # Panics
///
/// その名前の見本が、その版になかったとき。
#[must_use]
pub fn fixture(file: &str) -> String {
    if let Ok(text) = std::fs::read_to_string(folder().join(file)) {
        return text;
    }
    let found = every().into_iter().find(|own| own.file() == file);
    #[expect(clippy::panic, reason = "見本の名前の間違いは、そのテストを落とす")]
    found.map_or_else(
        || panic!("{file}: そういう見本はありません"),
        |own| own.text,
    )
}
