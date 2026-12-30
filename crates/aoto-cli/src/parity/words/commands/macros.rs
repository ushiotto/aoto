//! マクロのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Macros;

pub(crate) fn macros(command: Macros<'_>) -> Line {
    match command {
        Macros::MacroAdd { track, rack, name } => {
            let named = name.iter().map(s);
            let words = [s(track), s(rack)].into_iter().chain(named).collect();
            ("macro-add", words)
        }
        Macros::MacroRemove { track, r#macro } => ("macro-remove", vec![s(track), s(r#macro)]),
        Macros::MacroRename {
            track,
            r#macro,
            name,
        } => ("macro-rename", vec![s(track), s(r#macro), s(name)]),
        Macros::MacroMap {
            track,
            r#macro,
            device,
            param,
            from: _,
            to: _,
        } => ("macro-map", vec![s(track), s(r#macro), s(device), s(param)]),
        Macros::MacroUnmap {
            track,
            r#macro,
            device,
            param,
        } => (
            "macro-unmap",
            vec![s(track), s(r#macro), s(device), s(param)],
        ),
        Macros::MacroSet {
            track,
            r#macro,
            value,
        } => ("macro-set", vec![s(track), s(r#macro), s(value)]),
    }
}
