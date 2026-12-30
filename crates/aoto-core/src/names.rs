//! 名前の決まり。
//!
//! トラック・シーン・クリップの名前は、[`MAX_NAME_BYTES`] バイトまで。パッド・ラックのチェーン・マクロの名前にも、同じ長さの上限が
//! それぞれの検査にある。どの名前にも、見えないのに行や並びを変える字 (制御文字、行を分ける字、文字の向きを変える字) は入れられない。
//! 空の名前は使える。
//!
//! 確かめるのは、名前を**付けるとき**だけ ([`check`])。決まりができる前の名前は、ファイルを開くときも、復旧用の記録を当て直すときも、
//! 写すときも、そのまま通す。aoto がほかの名前 (ファイル、トラック) から作る名前は、断らずに直す ([`tidy_name`])。

use crate::command::{Command, CommandError};

/// トラック・シーン・クリップの名前の長さの上限 (バイト)。履歴の 1 段には、クリップの名前が何千個も写る。
pub const MAX_NAME_BYTES: usize = 255;

/// 見えないのに、行や、うしろの文字の並びを変える字。絵文字をつなぐ字 (U+200D) などは、名前の中で使われるので入れない。
fn unfit(letter: char) -> bool {
    letter.is_control()
        || matches!(letter,
            '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// `command` が名前を付けるなら、その名前と、長さもここで見るか (ほかのものは、それぞれの検査が見る)。
fn named(command: &Command) -> Option<(&str, bool)> {
    match command {
        Command::TrackAdd { name }
        | Command::AudioTrackAdd { name }
        | Command::ReturnAdd { name }
        | Command::GroupAdd { name }
        | Command::TrackRename { name, .. }
        | Command::SceneAdd { name }
        | Command::SceneInsert { name, .. }
        | Command::SceneRename { name, .. }
        | Command::ClipSet { name, .. } => Some((name, true)),
        Command::ClipSetAudio { name, .. } => Some((name.as_deref()?, true)),
        Command::PadRename { name, .. }
        | Command::RackChainRename { name, .. }
        | Command::MacroRename { name, .. } => Some((name, false)),
        Command::PadAdd { name, .. }
        | Command::RackChainAdd { name, .. }
        | Command::MacroAdd { name, .. } => Some((name.as_deref()?, false)),
        _ => None,
    }
}

/// `command` が付ける名前を確かめる。
///
/// # Errors
///
/// 決まりに合わない名前なら、その理由 ([`CommandError::InvalidValue`])。
pub(crate) fn check(command: &Command) -> Result<(), CommandError> {
    let Some((name, measured)) = named(command) else {
        return Ok(());
    };
    let problem = if measured && name.len() > MAX_NAME_BYTES {
        let found = name.len();
        format!("a name can be at most {MAX_NAME_BYTES} bytes long, not {found}")
    } else if let Some(letter) = name.chars().find(|letter| unfit(*letter)) {
        let code = u32::from(letter);
        format!(
            "a name cannot contain control characters, line breaks or characters that turn the \
             direction of the text (found U+{code:04X})"
        )
    } else {
        return Ok(());
    };
    Err(CommandError::InvalidValue(problem))
}

/// ほかの名前から作る名前を、決まりに合わせる: 使えない字は空白にし、前後の空白を落とし、うしろに `tail` を付けても
/// [`MAX_NAME_BYTES`] に収まるよう、文字の境目で切る。`tail` は決まりに合っていること。
#[must_use]
pub fn tidy_name(name: &str, tail: &str) -> String {
    let mut own = name.replace(unfit, " ").trim().to_owned();
    while own.len().saturating_add(tail.len()) > MAX_NAME_BYTES && own.pop().is_some() {}
    own.truncate(own.trim_end().len());
    own.push_str(tail);
    own
}
