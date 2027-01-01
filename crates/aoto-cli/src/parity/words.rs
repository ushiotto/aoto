//! 依頼の、CLI での書き方 ([`arguments`])。

use super::*;

mod commands;
mod requests;

pub(crate) use commands::command_arguments;
use requests::*;

/// 依頼の表。1 行が 1 つの依頼。`with` を書いた行には、文書の前提 (`--expected-…`) を先に付ける。
macro_rules! lines {
    ($request:ident, { $( $variant:ident { $($field:tt)* } $(with $expected:ident)? => $line:expr, )* }) => {
        match $request {
            $( Request::$variant { $($field)* } => {
                let line: Vec<String> = $line;
                $( let line = options(*$expected, None).chain(line).collect(); )?
                line
            } )*
        }
    };
}

/// 依頼を、それを実行する CLI の引数にする。「それ以外」の行を書かない:
/// variant を足したら、CLI での書き方をここに足す (CLI に無ければ、`Action` にサブコマンドを足す)。
pub(crate) fn arguments(request: &Request) -> Vec<String> {
    lines!(request, {
        Show {} => words(&["show"]),
        AudioStatus {} => words(&["audio-status"]),
        AudioDevices {} => words(&["audio-devices"]),
        Meters {} => words(&["meters"]),
        AudioRestart { .. } => words(&["audio-restart"]),
        MidiStatus {} => words(&["midi-status"]),
        MidiSet { inputs, .. } => midi_set_words(inputs),
        MidiSend { bytes, .. } => line("midi-send", bytes.iter().map(|byte| format!("{byte:02X}"))),
        MonitorListen { listening, turn, expected } with expected => {
            line("monitor-listen", [listening.to_string()].into_iter().chain(turn.map(|turn| format!("--turn={turn}"))))
        },
        ClipHear { track, scene, start, end, over, expected } with expected => clip_hear_words([s(track), s(scene)], (*start, *end), *over),
        PadPlay { track, pad, velocity, expected } with expected => line("pad-play", [s(track), s(pad), format!("--velocity={velocity}")]),
        MidiLearn { target, only, expected } with expected => midi_learn_words(target.as_ref(), *only),
        AudioSet { change, .. } => audio_set_words(change),
        Dispatch { command, expected, gesture } => options(*expected, gesture.as_deref()).chain(command_arguments(command)).collect(),
        Batch { commands, expected, gesture } => {
            options(*expected, gesture.as_deref()).chain(line("batch", [json(commands)])).collect()
        },
        Touch { gesture, grip, commands, moves, expected } => {
            options(*expected, Some(gesture)).chain(line("touch", [s(grip), json(commands), json(moves)])).collect()
        },
        New { expected } with expected => words(&["new"]),
        Quit { discard, expected } with expected => line("quit", discard.then(|| "--discard".to_owned())),
        Open { path, expected } with expected => words(&["open", &path.to_string_lossy()]),
        Save { path, overwrite, expected } with expected => save_words(path.as_deref(), overwrite.as_ref()),
        Recover { journal, force, expected } with expected => line("recover", force.then(|| "--force".to_owned()).into_iter().chain([s(journal)])),
        Bounce { order, expected } with expected => bounce_words(order),
        ClipSlice { order, expected } with expected => slice_words(order),
        TableCut { order, expected } with expected => table_cut_words(order),
        MidiRead { path } => words(&["midi-read", &path.to_string_lossy()]),
        MidiExport { order } => midi_export_words(order),
        AssetsImport { order, expected } with expected => several_words(order),
        MidiImport { order, expected } with expected => midi_words(order),
        AssetImport { path, into, seen, expected } with expected => asset_import_words(path, into.as_ref(), seen.as_ref()),
        AssetLocate { asset, path, replace, expected } with expected => {
            let known = [s(asset), path.to_string_lossy().into_owned()];
            line("asset-locate", replace.then(|| "--replace".to_owned()).into_iter().chain(known))
        },
        JobStatus { job } => line("job-status", [s(job)]),
        JobCancel { job } => line("job-cancel", job.map(|job| job.to_string())),
        RecordStart { slot, quantize, expected } with expected => {
            let mut own = line("record-start", [s(&slot.track), s(&slot.scene)]);
            own.extend(quantize.map(|grid| format!("--quantize={grid}")));
            own
        },
        RecordStop { take, expected } with expected => line("record-stop", take.clone()),
        SongRecordStart { expected } with expected => words(&["song-record-start"]),
        SongRecordStop { turn, expected } with expected => line("song-record-stop", turn.map(|turn| turn.to_string())),
        SongRecordCancel { turn, expected } with expected => line("song-record-cancel", turn.map(|turn| turn.to_string())),
        PresetList {} => words(&["preset-list"]),
        SoundFolders {} => words(&["sound-folders"]),
        SoundFolderAdd { path, expected } with expected => words(&["sound-folder-add", &path.to_string_lossy()]),
        SoundFolderRemove { path, expected } with expected => words(&["sound-folder-remove", &path.to_string_lossy()]),
        SoundScan { expected } with expected => words(&["sound-scan"]),
        SoundTempo { path, seen } => words(&["sound-tempo", path.to_str().expect("a path"), "--seen", &seen.0]),
        SoundOutline { path, seen } => words(&["sound-outline", path.to_str().expect("a path"), "--seen", &seen.0]),
        Export { order } => export_words(order),
        SoundPlay { path, seen, over } => {
            let seen = seen.iter().map(|seen| format!("--seen={}", seen.0));
            line("sound-play", [path.to_str().expect("a path").to_owned()].into_iter().chain(seen).chain(over.then(|| "--over".to_owned())))
        },
        SoundStop {} => words(&["sound-stop"]),
        MeterReset {} => words(&["meter-reset"]),
        SoundPlaySet { change } => {
            let level = change.level_db.map(|level| format!("--level={level}"));
            let choosing = change.on_choosing.map(|on| format!("--on-choosing={on}"));
            let follow = change.follow_tempo.map(|on| format!("--follow-tempo={on}"));
            line("sound-play-set", level.into_iter().chain(choosing).chain(follow))
        },
        SoundSearch { query, limit, after } => sound_search_words(query, *limit, after.as_ref()),
        PresetSave { name, track, device, rack, overwrite, expected } with expected => {
            let flags = [("--device", device.as_ref().map(s)), ("--rack", rack.as_ref().map(s)), ("--overwrite", overwrite.as_ref().map(s))];
            // `-` で始まる名前もある。
            line("preset-save", named(flags).chain(["--".to_owned(), name.clone(), s(track)]))
        },
        PresetLoad { name, track, position, replaces, replaces_rack, chain, expected } with expected => {
            let flags = [("--position", position.as_ref().map(s)), ("--replaces", replaces.as_ref().map(s)), ("--replaces-rack", replaces_rack.as_ref().map(s))];
            line("preset-load", named(flags).chain(placed(chain.as_ref())).chain(["--".to_owned(), name.clone(), s(track)]))
        },
        PresetRename { from, seen, to, expected } with expected => words(&["preset-rename", "--seen", &seen.0, "--", from, to]),
        PresetDelete { name, seen, expected } with expected => words(&["preset-delete", "--seen", &seen.0, "--", name]),
        LibrarySet { folder, expected } with expected => line("library-set", folder.iter().map(|it| it.to_string_lossy().into_owned())),
        Keys {} => words(&["keys"]),
        KeysSet { operation, keys, take, expected } with expected => match keys.as_slice() {
            [] => words(&["keys-clear", operation]),
            keys => line("keys-set", take.then(|| "--take".to_owned()).into_iter().chain([operation.clone()]).chain(keys.iter().cloned())),
        },
        KeysReset { operation, take, expected } with expected => line("keys-reset", take.then(|| "--take".to_owned()).into_iter().chain(operation.clone())),
        TakeStatus { take } => words(&["take-status", take]),
        TakeList {} => words(&["take-list"]),
        TakeRecover { take, slot, lap, expected } with expected => line("take-recover", named([("--lap", lap.as_ref().map(s))]).chain([take.clone(), s(&slot.track), s(&slot.scene)])),
        TakeDiscard { take, expected } with expected => words(&["take-discard", take]),
        AssetVerify {} => words(&["asset-verify"]),
        AssetUnused {} => words(&["asset-unused"]),
        SampleOutline { asset, part } => sample_outline_words(asset, part.as_ref()),
        TableOutline { asset } => words(&["table-outline", &s(asset)]),
        ClipTempo { track, scene } => line("clip-tempo", [s(track), s(scene)]),
        ClipDetail { track, scene } => line("clip-detail", [s(track), s(scene)]),
        LineDetail { track, target } => line("line-detail", [s(track), s(target)]),
        AssetPurge { expected } with expected => words(&["asset-purge"]),
        AssetRestore { folder, expected } with expected => line("asset-restore", folder.clone()),
        AssetCollect { folder, expected } with expected => words(&["asset-collect", &folder.to_string_lossy()]),
        RecoveryDiscard { journal, expected } with expected => line("recovery-discard", [s(journal)]),
    })
}

/// サブコマンドの名前と、そのあとの引数。
pub(crate) fn line(name: &str, rest: impl IntoIterator<Item = String>) -> Vec<String> {
    std::iter::once(name.to_owned()).chain(rest).collect()
}

/// 書いてある値だけの、名前と値 (`--device 2`)。
pub(crate) fn named<const N: usize>(
    flags: [(&'static str, Option<String>); N],
) -> impl Iterator<Item = String> {
    let own = flags.into_iter();
    own.filter_map(|(name, value)| Some([name.to_owned(), value?]))
        .flatten()
}

fn json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).expect("json")
}

/// サブコマンドの前に置くオプション (`--expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 --gesture drag`)。
pub(crate) fn options(
    expected: Expected,
    gesture: Option<&str>,
) -> impl Iterator<Item = String> + use<'_> {
    let document = expected
        .document
        .into_iter()
        .flat_map(|document| ["--expected-document".to_owned(), document.to_string()]);
    let revision = expected
        .revision
        .into_iter()
        .flat_map(|revision| ["--expected-revision".to_owned(), revision.to_string()]);
    let gesture = gesture
        .into_iter()
        .flat_map(|key| ["--gesture".to_owned(), key.to_owned()]);
    document.chain(revision).chain(gesture)
}

/// enum の値の、CLI での名前。
pub(crate) fn value(choice: &impl ValueEnum) -> String {
    choice
        .to_possible_value()
        .expect("no value is skipped")
        .get_name()
        .to_owned()
}

/// 引数 1 つの、CLI での書き方。
pub(crate) fn s(value: &impl ToString) -> String {
    value.to_string()
}

/// 番号で指した、ラックのチェーン。
pub(crate) fn within(rack: usize, chain: usize) -> ChainPlace {
    ChainPlace::Within {
        rack: rack.into(),
        chain: chain.into(),
    }
}

/// 置く先のチェーン。書いていなければ、引数ごとない。
pub(crate) fn placed(chain: Option<&ChainPlace>) -> Vec<String> {
    let chain = chain.map(|chain| ["--chain".to_owned(), chain.to_string()]);
    chain.into_iter().flatten().collect()
}

pub(crate) fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}
