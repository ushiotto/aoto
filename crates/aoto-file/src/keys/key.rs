//! キー 1 つの書き方。設定ファイル・CLI・重なりの検査・一覧が、どれもこの形を使う。
//!
//! 名指すのは、場所ではなく文字: 刻印のとおりに押せば、JIS でも US でも当たる。記号と数字には `shift` を書かない。どの記号に ⇧ が要るかは
//! キーボードで違い、文字がもう決まっているから、⇧ があってもなくても当てる。

use std::fmt;

/// 文字でないキーの名前。画面 (`apps/desktop/src/logic/keyText.ts`) も、同じ名前を使う。
const NAMED: [&str; 26] = [
    "left",
    "right",
    "up",
    "down",
    "pageup",
    "pagedown",
    "home",
    "end",
    "backspace",
    "delete",
    "space",
    "enter",
    "escape",
    "tab",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
];

/// いつも、その部品か、ダイアログか、ボタンのもの。どの修飾キーと組にしても。
const KEPT: [&str; 4] = ["enter", "escape", "tab", "space"];

/// ⌘ だけと組で、メニューか macOS が先に取る文字。`#` から `&` は、⇧⌘3 から ⇧⌘6 (画面を撮る) で届く文字。
const WITH_COMMAND: [&str; 14] = [
    "z", "x", "c", "v", "a", "q", "w", "h", "m", "`", "#", "$", "%", "&",
];

/// ⇧⌘ と組で、メニュー (やり直す) か macOS (ログアウト) が先に取る文字。
const WITH_SHIFT_COMMAND: [&str; 2] = ["z", "q"];

/// キーと、一緒に押すもの。作れるのは [`Key::parse`] だけで、同じ押し方は、いつも同じ値になる。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    command: bool,
    option: bool,
    shift: bool,
    name: String,
}

/// キーとして読めない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyFault {
    #[error("it names no key that aoto knows (a letter, a digit or a sign of ASCII, or left, right, up, down, pageup, pagedown, home, end, backspace, delete, f1 to f12)")]
    Unknown,
    #[error("the Control key is left to macOS: it edits text and switches the input source")]
    Control,
    #[error("Option with a letter or a sign types another character, so it works only with keys such as the arrows and f1 to f12")]
    OptionWithCharacter,
    #[error("a sign or a digit is written without shift: which ones need it differs between keyboards. Write the character itself, such as ? for shift and /")]
    ShiftWithSign,
}

impl Key {
    /// `cmd+shift+s` の形を読む。修飾キーの順と、大文字か小文字かは問わない。
    ///
    /// # Errors
    ///
    /// キーとして読めないとき、割り当てに使えない組のとき。
    pub fn parse(text: &str) -> Result<Self, KeyFault> {
        let text = text.trim().to_ascii_lowercase();
        // 「+」そのものは、いちばん後ろの「+」。
        let (before, name) = match text.strip_suffix('+') {
            Some("") => (None, "+"),
            Some(before) => (
                Some(before.strip_suffix('+').ok_or(KeyFault::Unknown)?),
                "+",
            ),
            None => match text.rsplit_once('+') {
                Some((before, name)) => (Some(before), name),
                None => (None, text.as_str()),
            },
        };
        let mut key = Self {
            command: false,
            option: false,
            shift: false,
            name: name_of(name).ok_or(KeyFault::Unknown)?,
        };
        for held in before.into_iter().flat_map(|before| before.split('+')) {
            let held = match held {
                "cmd" | "command" => &mut key.command,
                "alt" | "option" | "opt" => &mut key.option,
                "shift" => &mut key.shift,
                "ctrl" | "control" => return Err(KeyFault::Control),
                _ => return Err(KeyFault::Unknown),
            };
            if std::mem::replace(held, true) {
                return Err(KeyFault::Unknown);
            }
        }
        let character = key.name.len() == 1;
        if character && key.option {
            return Err(KeyFault::OptionWithCharacter);
        }
        let letter = key
            .name
            .starts_with(|first: char| first.is_ascii_lowercase());
        if character && key.shift && !letter {
            return Err(KeyFault::ShiftWithSign);
        }
        Ok(key)
    }

    /// 人が別の操作に付けられないキーか。はじめから付いている操作だけが持てる。
    #[must_use]
    pub fn is_reserved(&self) -> bool {
        let name = self.name.as_str();
        let taken: &[&str] = match (self.command, self.shift) {
            (true, false) => &WITH_COMMAND,
            (true, true) => &WITH_SHIFT_COMMAND,
            (false, _) => &[],
        };
        KEPT.contains(&name) || taken.contains(&name)
    }
}

fn name_of(name: &str) -> Option<String> {
    let name = match name {
        "esc" => "escape",
        "return" => "enter",
        name => name,
    };
    let mut characters = name.chars();
    let sign = matches!((characters.next(), characters.next()), (Some(only), None) if only.is_ascii_graphic());
    (sign || NAMED.contains(&name)).then(|| name.to_owned())
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let held = [
            (self.command, "cmd+"),
            (self.option, "alt+"),
            (self.shift, "shift+"),
        ];
        for (_, text) in held.iter().filter(|(held, _)| *held) {
            f.write_str(text)?;
        }
        f.write_str(&self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(text: &str) -> Result<String, KeyFault> {
        Key::parse(text).map(|key| key.to_string())
    }

    #[test]
    fn every_way_to_write_a_press_becomes_one_form() {
        for (text, form) in [
            ("cmd+shift+s", "cmd+shift+s"),
            ("Shift+Command+S", "cmd+shift+s"),
            ("shift+option+cmd+Left", "cmd+alt+shift+left"),
            (" opt+f2 ", "alt+f2"),
            ("+", "+"),
            ("cmd++", "cmd++"),
            ("-", "-"),
            ("cmd+?", "cmd+?"),
            ("esc", "escape"),
            ("0", "0"),
        ] {
            assert_eq!(written(text).as_deref(), Ok(form), "{text}");
            assert_eq!(written(form).as_deref(), Ok(form), "{form}");
        }
    }

    #[test]
    fn what_cannot_be_pressed_on_every_keyboard_is_refused_with_the_reason() {
        for (text, fault) in [
            ("", KeyFault::Unknown),
            ("cmd+", KeyFault::Unknown),
            ("cmd", KeyFault::Unknown),
            ("s+cmd", KeyFault::Unknown),
            ("cmd+cmd+s", KeyFault::Unknown),
            ("++", KeyFault::Unknown),
            ("+s", KeyFault::Unknown),
            ("f13", KeyFault::Unknown),
            ("す", KeyFault::Unknown),
            ("ctrl+s", KeyFault::Control),
            ("alt+s", KeyFault::OptionWithCharacter),
            ("cmd+alt+/", KeyFault::OptionWithCharacter),
            ("shift+/", KeyFault::ShiftWithSign),
            ("cmd+shift+3", KeyFault::ShiftWithSign),
        ] {
            assert_eq!(written(text), Err(fault), "{text}");
        }
    }

    #[test]
    fn the_keys_of_the_menu_the_system_and_the_fields_are_reserved() {
        let is = |text: &str| Key::parse(text).expect("a key").is_reserved();
        for text in [
            "enter",
            "alt+enter",
            "escape",
            "shift+tab",
            "space",
            "cmd+space",
            "cmd+z",
            "cmd+shift+z",
            "cmd+q",
            "cmd+h",
            "cmd+m",
            "cmd+shift+q",
            "cmd+#",
            "cmd+`",
        ] {
            assert!(is(text), "{text}");
        }
        for text in [
            "z",
            "shift+z",
            "cmd+s",
            "cmd+b",
            "#",
            "f2",
            "left",
            "cmd+backspace",
            "cmd+shift+m",
        ] {
            assert!(!is(text), "{text}");
        }
    }
}
