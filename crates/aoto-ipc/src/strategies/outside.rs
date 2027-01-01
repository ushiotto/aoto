//! 文書の外にあるもの (プリセットのライブラリ、音のフォルダ、キーの割り当て) の依頼。

use std::path::PathBuf;

use proptest::prelude::*;

use super::{expected, PRESETS};
use crate::{Request, SoundQuery};

/// プリセットの依頼。ライブラリを持たない実行先では、どれも断られる (通るものは `aoto-app/tests/presets.rs`)。
/// `paths` は、文書の操作と同じ場所。
pub fn presets(paths: Vec<PathBuf>) -> impl Strategy<Value = Request> {
    let name = || prop::sample::select(PRESETS.to_vec()).prop_map(str::to_owned);
    let track = || (0_usize..9).prop_map(aoto_core::HostRef::from);
    let device = || prop::option::of((0_usize..6).prop_map(aoto_core::DeviceRef::from));
    let rack = || prop::option::of((0_usize..5).prop_map(aoto_core::RackRef::from));
    let folder = prop::option::of(prop::sample::select(paths));
    // 前提も、どの腕もヒープに置く ([`any_request`] と同じわけ)。
    let expected = expected().boxed();
    let seen = || "[0-9a-f]{32}".prop_map(crate::PresetSeen);
    let overwrite = prop::option::of(seen());
    let save = (
        name(),
        track(),
        device(),
        rack(),
        overwrite,
        expected.clone(),
    )
        .prop_map(
            |(name, track, device, rack, overwrite, expected)| Request::PresetSave {
                name,
                track,
                device,
                rack,
                overwrite,
                expected,
            },
        );
    let position = prop::option::of(0_usize..6);
    let chain = prop::option::of(aoto_core::strategies::chain_place());
    let load = (
        name(),
        track(),
        position,
        device(),
        rack(),
        chain,
        expected.clone(),
    )
        .prop_map(
            |(name, track, position, replaces, replaces_rack, chain, expected)| {
                Request::PresetLoad {
                    name,
                    track,
                    position,
                    replaces,
                    replaces_rack,
                    expected,
                    chain,
                }
            },
        );
    let rename =
        (name(), seen(), name(), expected.clone()).prop_map(|(from, seen, to, expected)| {
            Request::PresetRename {
                from,
                seen,
                to,
                expected,
            }
        });
    let delete = (name(), seen(), expected.clone()).prop_map(|(name, seen, expected)| {
        Request::PresetDelete {
            name,
            seen,
            expected,
        }
    });
    let choose =
        (folder, expected).prop_map(|(folder, expected)| Request::LibrarySet { folder, expected });
    prop_oneof![
        1 => Just(Request::PresetList),
        2 => save.boxed(),
        2 => load.boxed(),
        1 => rename.boxed(),
        1 => delete.boxed(),
        1 => choose.boxed(),
    ]
}

/// 音のフォルダの依頼。音のフォルダのない実行先では、どれも断られる。
pub(super) fn sounds(paths: Vec<PathBuf>) -> impl Strategy<Value = Request> {
    let path = || prop::sample::select(paths.clone());
    let add = (path(), expected())
        .prop_map(|(path, expected)| Request::SoundFolderAdd { path, expected });
    let remove = (path(), expected())
        .prop_map(|(path, expected)| Request::SoundFolderRemove { path, expected });
    let seconds = || prop::option::of(prop::sample::select(vec![-1.0, 0.0, 0.25, 1.5, 600.0]));
    let query = (
        prop::sample::select(vec!["", "kick", "Deep  KICK", "-x", "ガラス"]),
        seconds(),
        seconds(),
        prop::option::of(prop::sample::select(vec![0_u32, 44_100, 48_000])),
        prop::option::of(0..3_u16),
    );
    let query =
        query.prop_map(
            |(words, min_seconds, max_seconds, sample_rate, channels)| SoundQuery {
                words: words.to_owned(),
                min_seconds,
                max_seconds,
                sample_rate,
                channels,
            },
        );
    let after = prop::option::of(prop::sample::select(vec!["0", "7-00", "-"]));
    let limit = prop::option::of(prop::sample::select(vec![0_u32, 1, 500, 501]));
    let search = (query, limit, after).prop_map(|(query, limit, after)| Request::SoundSearch {
        query,
        limit,
        after: after.map(|after| after.to_owned().into()),
    });
    let outline = (
        prop::sample::select(vec!["a.wav", "/x/é.wav"]),
        "[0-9a-f]{0,4}",
    )
        .prop_map(|(path, seen)| Request::SoundOutline {
            path: path.into(),
            seen: seen.into(),
        });
    let tempo = (
        prop::sample::select(vec!["a.wav", "/x/é.wav"]),
        "[0-9a-f]{0,4}",
    )
        .prop_map(|(path, seen)| Request::SoundTempo {
            path: path.into(),
            seen: seen.into(),
        });
    prop_oneof![
        1 => Just(Request::SoundFolders),
        1 => add.boxed(),
        1 => remove.boxed(),
        1 => expected().prop_map(|expected| Request::SoundScan { expected }).boxed(),
        1 => outline.boxed(),
        1 => tempo.boxed(),
        2 => search.boxed(),
    ]
}

/// キーの割り当ての依頼。割り当てのファイルのない実行先では、どれも断られる。
pub(super) fn keys() -> impl Strategy<Value = Request> {
    let operation = || prop::sample::select(vec!["save", "undo", "slot_select", "gone"]);
    let operation = move || operation().prop_map(ToOwned::to_owned);
    let key = prop::sample::select(vec!["cmd+s", "cmd+b", "cmd+d", "ctrl+x", "-"]);
    let keys = prop::collection::vec(key.prop_map(ToOwned::to_owned), 0..3);
    let set = (operation(), keys, any::<bool>(), expected()).prop_map(
        |(operation, keys, take, expected)| Request::KeysSet {
            operation,
            // CLI は、キーなしにするときは `take` を書けない。
            take: take && !keys.is_empty(),
            keys,
            expected,
        },
    );
    let reset = (prop::option::of(operation()), any::<bool>(), expected()).prop_map(
        |(operation, take, expected)| Request::KeysReset {
            take: take && operation.is_some(),
            operation,
            expected,
        },
    );
    prop_oneof![1 => Just(Request::Keys), 3 => set, 1 => reset]
}
