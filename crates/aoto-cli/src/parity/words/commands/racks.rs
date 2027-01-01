//! ラックのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Racks;

pub(crate) fn racks(command: Racks<'_>) -> Line {
    match command {
        Racks::RackGroup { track, first, last } => {
            ("rack-group", vec![s(track), s(first), s(last)])
        }
        Racks::RackUngroup { track, rack } => ("rack-ungroup", vec![s(track), s(rack)]),
        Racks::RackRemove { track, rack } => ("rack-remove", vec![s(track), s(rack)]),
        Racks::RackMove {
            track,
            rack,
            position,
        } => ("rack-move", vec![s(track), s(rack), s(position)]),
        Racks::RackSetBypass {
            track,
            rack,
            bypassed,
        } => ("rack-set-bypass", vec![s(track), s(rack), s(bypassed)]),
        Racks::RackChainAdd { track, rack, name } => {
            let named = name.iter().map(s);
            let words = [s(track), s(rack)].into_iter().chain(named).collect();
            ("rack-chain-add", words)
        }
        Racks::RackChainDuplicate { track, rack, chain } => {
            ("rack-chain-duplicate", vec![s(track), s(rack), s(chain)])
        }
        Racks::RackChainRemove { track, rack, chain } => {
            ("rack-chain-remove", vec![s(track), s(rack), s(chain)])
        }
        Racks::RackChainRename {
            track,
            rack,
            chain,
            name,
        } => (
            "rack-chain-rename",
            vec![s(track), s(rack), s(chain), s(name)],
        ),
        Racks::RackChainSetGain {
            track,
            rack,
            chain,
            gain_db,
        } => (
            "rack-chain-set-gain",
            vec![s(track), s(rack), s(chain), s(gain_db)],
        ),
        Racks::RackChainSetMute {
            track,
            rack,
            chain,
            muted,
        } => (
            "rack-chain-set-mute",
            vec![s(track), s(rack), s(chain), s(muted)],
        ),
    }
}
