//! パッドのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Pads;

pub(crate) fn pads(command: Pads<'_>) -> Line {
    match command {
        Pads::PadAdd {
            track, note, asset, ..
        } => {
            let known = [s(track), s(note)].into_iter();
            ("pad-add", known.chain(asset.iter().map(s)).collect())
        }
        Pads::PadRemove { track, pad } => ("pad-remove", vec![s(track), s(pad)]),
        Pads::PadsClear { track } => ("pads-clear", vec![s(track)]),
        Pads::PadRename { track, pad, name } => {
            ("pad-rename", vec![s(track), s(pad), name.clone()])
        }
        Pads::PadSetChain { track, pad, chain } => {
            let known = [s(track), s(pad)].into_iter();
            ("pad-set-chain", known.chain(chain.iter().map(s)).collect())
        }
        Pads::PadSetKeys {
            track, pad, note, ..
        } => ("pad-set-keys", vec![s(track), s(pad), s(note)]),
        Pads::PadSetSample { track, pad, asset } => {
            let known = [s(track), s(pad)].into_iter();
            ("pad-set-sample", known.chain(asset.iter().map(s)).collect())
        }
    }
}
