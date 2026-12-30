//! 音声ファイルとテンポのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Assets;

pub(crate) fn assets(command: Assets<'_>) -> Line {
    match command {
        Assets::AssetAdd { source } => ("asset-add", source_arguments(source)),
        Assets::AssetRemove { asset } => ("asset-remove", vec![s(asset)]),
        Assets::AssetReplace { asset, source } => {
            let mut values = vec![s(asset)];
            values.extend(source_arguments(source));
            ("asset-replace", values)
        }
        Assets::TempoSet { bpm } => ("tempo-set", vec![s(bpm)]),
    }
}

/// 音声ファイルの中身 ([`aoto_core::AssetSource`]) の引数。
fn source_arguments(source: &aoto_core::AssetSource) -> Vec<String> {
    let aoto_core::AssetSource {
        name,
        content,
        channels,
        sample_rate,
        frames,
    } = source;
    vec![
        name.clone(),
        content.token(),
        s(channels),
        s(sample_rate),
        s(frames),
    ]
}
