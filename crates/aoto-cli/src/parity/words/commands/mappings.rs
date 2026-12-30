//! 割り当てのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Mappings;

pub(crate) fn mappings(command: Mappings<'_>) -> Line {
    match command {
        Mappings::MappingAdd { source, target } => ("mapping-add", vec![s(source), s(target)]),
        Mappings::MappingSetSource { mapping, source } => {
            ("mapping-set-source", vec![s(mapping), s(source)])
        }
        Mappings::MappingSetRange { mapping, from, to } => {
            ("mapping-set-range", vec![s(mapping), s(from), s(to)])
        }
        Mappings::MappingRemove { mapping } => ("mapping-remove", vec![s(mapping)]),
    }
}
