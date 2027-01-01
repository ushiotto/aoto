//! キーの付いている操作の一覧。もとは画面の登録簿 (`apps/desktop/src/logic/keymap.ts`) で、`register.json` はそこから作る
//! (`apps/desktop/src/test/keyRegister.test.ts`)。

use std::sync::LazyLock;

use serde::Deserialize;

use super::key::Key;

/// キーを替えられない操作の、その理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Fixed {
    #[error("its arrow keys also say which way to go")]
    Direction,
    #[error("the menu of macOS has the same keys")]
    Menu,
    #[error("dialogs and text fields need it")]
    Dialog,
}

/// 操作 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub id: String,
    /// 日本語の呼び名。
    pub label: String,
    /// 既定のキー。
    #[serde(deserialize_with = "keys")]
    pub keys: Vec<Key>,
    /// 効く場所。`global` は、ダイアログのほかのどこでも。
    pub areas: Vec<String>,
    #[serde(default)]
    pub fixed: Option<Fixed>,
}

fn keys<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<Key>, D::Error> {
    let texts = Vec::<String>::deserialize(from)?;
    let keys = texts.iter().map(|text| Key::parse(text));
    keys.collect::<Result<_, _>>()
        .map_err(serde::de::Error::custom)
}

const ANYWHERE: &str = "global";
const DIALOG: &str = "dialog";

impl Row {
    /// 2 つの操作が、どちらも効く場所。あれば、同じキーは持てない。
    #[must_use]
    pub fn meets<'a>(&'a self, other: &'a Self) -> Option<&'a str> {
        let reaches = |row: &Self, area: &str| {
            row.areas
                .iter()
                .any(|own| own == area || (own == ANYWHERE && area != DIALOG))
        };
        let shared = |area: &&String| reaches(self, area) && reaches(other, area);
        let areas = || self.areas.iter().chain(&other.areas).filter(shared);
        // 狭いほうを言う。
        let narrow = areas().find(|area| *area != ANYWHERE);
        narrow.or_else(|| areas().next()).map(String::as_str)
    }
}

/// aoto の操作の一覧。表の順。
#[must_use]
pub fn built_in() -> &'static [Row] {
    static ROWS: LazyLock<Vec<Row>> =
        LazyLock::new(|| read(include_str!("register.json")).unwrap_or_default());
    &ROWS
}

/// 一覧の中身を読む。
pub(crate) fn read(text: &str) -> Result<Vec<Row>, serde_json::Error> {
    serde_json::from_str(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 読めなければ [`built_in`] は空になり、どの操作のキーも替えられない。
    #[test]
    fn the_list_from_the_window_can_be_read_and_no_two_rows_share_a_key() {
        let rows = read(include_str!("register.json")).expect("register.json");
        assert!(rows.len() > 100);
        assert_eq!(built_in(), rows);
        for (at, row) in rows.iter().enumerate() {
            for other in rows.iter().skip(at + 1) {
                assert_ne!(row.id, other.id);
                let shared = row.keys.iter().any(|key| other.keys.contains(key));
                assert!(
                    !shared || row.meets(other).is_none(),
                    "{} and {}",
                    row.id,
                    other.id
                );
            }
        }
    }
}
