//! `u64` を、JSON の 10 進の文字列として読み書きする ([`crate::View::sequence`])。

use std::fmt::Display;

use serde::{Deserialize, Deserializer, Serializer};

/// 数を、その 10 進の表記で書く。
pub(crate) fn serialize<T: Display, S: Serializer>(
    value: &T,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    let text = String::deserialize(deserializer)?;
    // 書くときと同じ形 (符号なし・先頭に 0 なし) だけを読む。同じ番号は、同じ文字列。
    let canonical = text == "0" || !text.starts_with(['0', '+']);
    text.parse()
        .ok()
        .filter(|_| canonical)
        .ok_or_else(|| serde::de::Error::custom(format!("not a decimal sequence number: {text:?}")))
}
