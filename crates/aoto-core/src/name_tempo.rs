//! 音のファイルの名前に書いてあるテンポ。
//!
//! 数だけでは、番号・機種 (808)・ビット数・レートと見分けられないので、読むのは、すぐ隣に `bpm` があるものだけ。
//! 迷うものは読まない: 違うテンポを言うより、言わない。

use crate::Bpm;

const WORD: &str = "bpm";
/// 数と `bpm` のあいだに、1 つだけあってよい字。
const BETWEEN: [char; 3] = [' ', '_', '-'];

impl Bpm {
    /// 音のファイルの名前 (フォルダは含めない) に書いてあるテンポ。
    ///
    /// 読むのは `174bpm`・`174 BPM`・`bpm_174`・`172.5bpm` のように、`bpm` と隣り合う数。大文字と小文字は区別しない。
    /// 範囲の外の数は数えない。違うテンポが 2 つ以上あれば、どれとも言わない。
    #[must_use]
    pub fn in_file_name(name: &str) -> Option<Self> {
        // ASCII だけを小文字にするので、位置は変わらない。
        let name = name.to_ascii_lowercase();
        let mut found = name.match_indices(WORD).flat_map(|(at, word)| {
            let before = name.get(..at).unwrap_or_default();
            let after = name.get(at + word.len()..).unwrap_or_default();
            beside(before, after)
        });
        let first = found.next()?;
        found.all(|other| other == first).then_some(first)
    }
}

/// `bpm` の前と後ろにある、テンポとして読める数。
fn beside(before: &str, after: &str) -> Vec<Bpm> {
    if before.ends_with(char::is_alphabetic) || after.starts_with(char::is_alphabetic) {
        return Vec::new();
    }
    let touching = [last_number(before), first_number(after)];
    // くっついた数があれば、離れた数は別のもの (`174bpm_02`)。
    let numbers = if touching.iter().any(Option::is_some) {
        touching
    } else {
        // 離れた数に字がくっついていれば、別のもの (`bpm 24bit`、`kick808 bpm`)。
        [
            before.strip_suffix(BETWEEN).and_then(last_number),
            after.strip_prefix(BETWEEN).and_then(first_number),
        ]
        .map(|number| number.filter(|number| !number.lettered))
    };
    let tempos = numbers.into_iter().flatten().filter_map(|number| {
        // 小数点が 2 つあるもの (版の番号) と、コンマのあるものは、数として読めない。
        Bpm::new(number.text.parse().ok()?).ok()
    });
    tempos.collect()
}

/// 名前の中の数。
struct Number<'a> {
    text: &'a str,
    /// `bpm` と反対の側に、字がくっついている。
    lettered: bool,
}

fn in_number(letter: char) -> bool {
    letter.is_ascii_digit() || is_point(letter)
}

fn is_point(letter: char) -> bool {
    matches!(letter, '.' | ',')
}

/// `text` の終わりにある数。
fn last_number(text: &str) -> Option<Number<'_>> {
    let rest = text.trim_end_matches(in_number);
    let number = text.strip_prefix(rest)?.trim_start_matches(is_point);
    (!number.is_empty()).then(|| Number {
        text: number,
        lettered: text
            .strip_suffix(number)
            .is_some_and(|rest| rest.ends_with(char::is_alphabetic)),
    })
}

/// `text` の頭にある数。拡張子の前の点は、数に入れない。
fn first_number(text: &str) -> Option<Number<'_>> {
    let rest = text.trim_start_matches(in_number);
    let number = text.strip_suffix(rest)?.trim_end_matches(is_point);
    (!number.is_empty()).then(|| Number {
        text: number,
        lettered: text
            .strip_prefix(number)
            .is_some_and(|rest| rest.starts_with(char::is_alphabetic)),
    })
}
