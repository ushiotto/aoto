//! どの依頼 ([`Request`]) も CLI から実行できること (「GUI でできる操作はすべて CLI でもできる」の CLI 側)。
//!
//! [`arguments`] が、依頼の variant 1 つ 1 つを CLI の書き方にする。`Request` や `Command` に variant を足すと、
//! そこがコンパイルできなくなる。依頼の並びを、その書き方で実際に実行し ([`Rig::step`])、1 つごとに次を確かめる:
//!
//! - CLI が読むと、元の依頼に戻る。
//! - `--live` は、アプリが `App::execute` でその依頼を直に実行したのと同じ状態・同じ答えになる。
//!   保存先は別々のフォルダで、ディスクに書いた中身も同じになる。
//! - ファイルモードは、読むだけ・編集なら起動中のアプリと同じ答えになり、再生と文書の操作なら断る。
//! - ファイルモードが書き換えているファイルは、どの依頼のあとも、起動中のアプリがいま保存したら書く中身と
//!   1 バイトも違わない (途中で中身をそろえ直さないので、履歴の食い違いは次の比較で見つかる)。
//! - 失敗した依頼の前後で、文書もディスクのファイルも変わらない。
//!
//! 実行する並びは 2 通り: variant をすべて 1 度は成功させる決まった表 ([`table`]) と、ランダムな並び。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};

use super::tests::run_with;
use aoto_app::{App, Document};
use aoto_core::{
    ArpStyle, BandSwitch, ChainPlace, ClipId, ClipParam, ClipRef, CommandClass, DeviceKind,
    Distortion, EmptySlots, Filter, FollowDeed, FollowUnit, Generation, Host, HostRef, Instrument,
    LaunchMode, LaunchQuantize, LineHome, MixParam, NotesRef, ParamId, PlacementsRef, QuantizeGrid,
    ResumeScope, SatShape, ScaleRoot, ScaleType, SceneDeed, SceneFollowUnit, Session,
};
use aoto_file::sounds::Query;
use aoto_file::Progress;
use aoto_ipc::strategies::{
    aim, any_request, ANOTHER_DOCUMENT, AUDIO_DEVICES, CURRENT_DOCUMENT, JOURNALS, MIDI_PORTS,
};
use aoto_ipc::{AudioSettings, HandMove, PreviewChange, RequestClass};
use clap::{CommandFactory, ValueEnum};
use proptest::prelude::*;

use super::*;

/// バウンスの行 (`aoto` のあと)。
fn bounce_words(order: &BounceOrder) -> Vec<String> {
    let mut line = vec!["bounce".to_owned(), order.track.to_string()];
    match &order.what {
        BounceWhat::Song => line.push("--song".to_owned()),
        BounceWhat::Clip {
            scene,
            turns,
            settled,
        } => {
            line.extend([scene.to_string(), format!("--turns={turns}")]);
            line.extend(settled.then(|| "--settled".to_owned()));
        }
    }
    line.extend(order.replace.then(|| "--replace".to_owned()));
    let rate = order.sample_rate.map(|hz| format!("--sample-rate={hz}"));
    line.extend(rate);
    line
}

/// クリップを切る行 (`aoto` のあと)。
fn slice_by_words(by: &SliceBy) -> Vec<String> {
    match by {
        SliceBy::Hits => Vec::new(),
        SliceBy::Grid { beats } => vec![format!("--grid={beats}")],
        SliceBy::At { frames } => frames.iter().map(|at| format!("--at={at}")).collect(),
    }
}

fn slice_words(order: &SliceOrder) -> Vec<String> {
    let mut line = vec![
        "clip-slice".to_owned(),
        order.track.to_string(),
        order.scene.to_string(),
    ];
    line.extend(slice_by_words(&order.by));
    line.extend(order.dry_run.then(|| "--dry-run".to_owned()));
    line
}

fn midi_export_words(order: &MidiExportOrder) -> Vec<String> {
    let mut line = words(&["midi-export", &order.out.to_string_lossy()]);
    match &order.what {
        MidiWhat::Clip { track, scene } => line.extend([track.to_string(), scene.to_string()]),
        MidiWhat::Song => line.push("--song".to_owned()),
    }
    line
}

fn several_words(order: &SeveralOrder) -> Vec<String> {
    let mut line = vec!["assets-import".to_owned()];
    match order.into {
        Some(Spread::Slots { track, scene }) => {
            line.extend([format!("--track={track}"), format!("--scene={scene}")]);
        }
        Some(Spread::Pads { track, note }) => {
            line.extend([format!("--drums={track}"), format!("--note={note}")]);
        }
        None => {}
    }
    let files = order.files.iter();
    line.extend(files.map(|path| path.to_string_lossy().into_owned()));
    line
}

fn midi_words(order: &MidiOrder) -> Vec<String> {
    let mut line = vec![
        "midi-import".to_owned(),
        order.path.to_string_lossy().into_owned(),
        order.track.to_string(),
        order.scene.to_string(),
        format!("--from={}", order.from),
    ];
    line.extend(order.channel.map(|own| format!("--channel={own}")));
    line
}

/// 書き出しの行 (`aoto` のあと)。
fn export_words(order: &ExportOrder) -> Vec<String> {
    let mut rest = words(&["render", &order.out.to_string_lossy()]);
    match &order.what {
        ExportWhat::Playing { bars } => rest.push(format!("--bars={bars}")),
        ExportWhat::Launched { scene, clips, bars } => {
            rest.push(format!("--bars={bars}"));
            rest.extend(scene.map(|scene| format!("--scene={scene}")));
            for clip in clips {
                let (track, scene) = (clip.track.to_string(), clip.scene.to_string());
                rest.extend(["--clip".to_owned(), track, scene]);
            }
        }
        ExportWhat::Song { from, to } => {
            rest.push("--song".to_owned());
            rest.extend(from.map(|from| format!("--from={from}")));
            rest.extend(to.map(|to| format!("--to={to}")));
        }
    }
    match order.tail {
        tail if tail.is_none() => {}
        ExportTail::Seconds { seconds } => rest.push(format!("--tail={seconds}")),
        ExportTail::Silent { limit } => {
            rest.extend(["--tail=silent".to_owned(), format!("--tail-limit={limit}")]);
        }
    }
    rest.extend(order.seed.map(|seed| format!("--seed={seed}")));
    rest.extend(order.click.then(|| "--click".to_owned()));
    rest.push(format!("--sample-rate={}", order.sample_rate));
    let format = match order.format {
        ExportFormat::F32 => "f32",
        ExportFormat::I24 => "i24",
        ExportFormat::I16 => "i16",
    };
    rest.push(format!("--format={format}"));
    rest.extend(order.stems.then(|| "--stems".to_owned()));
    let normalize = order.normalize.map(|peak| format!("--normalize={peak}"));
    rest.extend(normalize);
    rest.extend(order.lufs.map(|own| format!("--lufs={own}")));
    rest.extend(order.true_peak.map(|own| format!("--true-peak={own}")));
    rest.extend(order.dither.then(|| "--dither".to_owned()));
    rest
}

/// 番号で指した、ラックのチェーン。
fn within(rack: usize, chain: usize) -> ChainPlace {
    ChainPlace::Within {
        rack: rack.into(),
        chain: chain.into(),
    }
}

/// 置く先のチェーン。書いていなければ、引数ごとない。
fn placed(chain: Option<&ChainPlace>) -> Vec<String> {
    let chain = chain.map(|chain| ["--chain".to_owned(), chain.to_string()]);
    chain.into_iter().flatten().collect()
}

/// 依頼を、それを実行する CLI の引数にする。「それ以外」の腕を書かない:
/// variant を足したら、CLI での書き方をここに足す (CLI に無ければ、`Action` にサブコマンドを足す)。
fn arguments(request: &Request) -> Vec<String> {
    let words = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
    let with = |expected: &Expected, gesture: &Option<String>, rest: Vec<String>| {
        options(*expected, gesture.as_deref()).chain(rest).collect()
    };
    match request {
        Request::Show => words(&["show"]),
        Request::AudioStatus => words(&["audio-status"]),
        Request::AudioDevices => words(&["audio-devices"]),
        Request::Meters => words(&["meters"]),
        Request::AudioRestart { .. } => words(&["audio-restart"]),
        Request::MidiStatus => words(&["midi-status"]),
        Request::MidiSet { inputs, .. } => {
            let words = match inputs {
                MidiInputs::All => vec!["all".to_owned()],
                MidiInputs::Only(ids) if ids.is_empty() => vec!["none".to_owned()],
                MidiInputs::Only(ids) => ids.clone(),
            };
            std::iter::once("midi-set".to_owned())
                .chain(words)
                .collect()
        }
        Request::MidiSend { bytes, .. } => std::iter::once("midi-send".to_owned())
            .chain(bytes.iter().map(|byte| format!("{byte:02X}")))
            .collect(),
        Request::MonitorListen {
            listening,
            turn,
            expected,
        } => {
            let turn = turn.map(|turn| format!("--turn={turn}"));
            let words = ["monitor-listen".to_owned(), listening.to_string()];
            with(expected, &None, words.into_iter().chain(turn).collect())
        }
        Request::ClipHear {
            track,
            scene,
            start,
            end,
            over,
            expected,
        } => {
            let words = ["clip-hear".to_owned(), track.to_string(), scene.to_string()];
            let stretch = [format!("--start={start}"), format!("--end={end}")];
            let over = over.then(|| "--over".to_owned());
            let words = words.into_iter().chain(stretch).chain(over);
            with(expected, &None, words.collect())
        }
        Request::PadPlay {
            track,
            pad,
            velocity,
            expected,
        } => {
            let words = ["pad-play".to_owned(), track.to_string(), pad.to_string()];
            let velocity = format!("--velocity={velocity}");
            with(
                expected,
                &None,
                words.into_iter().chain([velocity]).collect(),
            )
        }
        Request::MidiLearn {
            target,
            only,
            expected,
        } => {
            let target = target.map_or_else(|| "off".to_owned(), |target| target.to_string());
            let only = only.map(|number| ["--only".to_owned(), number.to_string()]);
            let words = ["midi-learn".to_owned(), target].into_iter();
            let words = words.chain(only.into_iter().flatten());
            with(expected, &None, words.collect())
        }
        Request::AudioSet {
            change:
                AudioChange {
                    device,
                    sample_rate,
                    buffer,
                    pair,
                    input,
                },
            ..
        } => {
            let option = |name: &'static str, value: Option<String>| {
                value
                    .into_iter()
                    .flat_map(move |value| [name.to_owned(), value])
            };
            std::iter::once("audio-set".to_owned())
                .chain(option("--device", device.as_ref().map(s)))
                .chain(option("--sample-rate", sample_rate.as_ref().map(s)))
                .chain(option("--buffer", buffer.as_ref().map(s)))
                .chain(option("--channels", pair.as_ref().map(s)))
                .chain(option("--input", input.device.as_ref().map(s)))
                .chain(option("--input-channels", input.channels.as_ref().map(s)))
                .chain(option(
                    "--record-offset",
                    input.offset_frames.as_ref().map(s),
                ))
                .collect()
        }
        Request::Dispatch {
            command,
            expected,
            gesture,
        } => with(expected, gesture, command_arguments(command)),
        Request::Batch {
            commands,
            expected,
            gesture,
        } => with(
            expected,
            gesture,
            vec![
                "batch".to_owned(),
                serde_json::to_string(commands).expect("json"),
            ],
        ),
        Request::Touch {
            gesture,
            grip,
            commands,
            moves,
            expected,
        } => with(
            expected,
            &Some(gesture.clone()),
            vec![
                "touch".to_owned(),
                s(grip),
                serde_json::to_string(commands).expect("json"),
                serde_json::to_string(moves).expect("json"),
            ],
        ),
        Request::New { expected } => with(expected, &None, words(&["new"])),
        Request::Quit {
            discard: false,
            expected,
        } => with(expected, &None, words(&["quit"])),
        Request::Quit {
            discard: true,
            expected,
        } => with(expected, &None, words(&["quit", "--discard"])),
        Request::Open { path, expected } => {
            with(expected, &None, words(&["open", &path.to_string_lossy()]))
        }
        Request::Save {
            path,
            overwrite,
            expected,
        } => {
            let path = path.as_deref().map(Path::to_string_lossy);
            let identity = overwrite.as_ref().map(ToString::to_string);
            let flag = identity
                .iter()
                .flat_map(|identity| ["--overwrite", identity]);
            let words = ["save"].into_iter().chain(flag).chain(path.as_deref());
            with(expected, &None, words.map(str::to_owned).collect())
        }
        Request::Recover {
            journal,
            force,
            expected,
        } => {
            let journal = journal.to_string();
            let words = ["recover"].into_iter().chain(force.then_some("--force"));
            let words = words.chain([journal.as_str()]);
            with(expected, &None, words.map(str::to_owned).collect())
        }
        Request::Bounce { order, expected } => with(expected, &None, bounce_words(order)),
        Request::ClipSlice { order, expected } => with(expected, &None, slice_words(order)),
        Request::MidiRead { path } => words(&["midi-read", &path.to_string_lossy()]),
        Request::MidiExport { order } => midi_export_words(order),
        Request::AssetsImport { order, expected } => with(expected, &None, several_words(order)),
        Request::MidiImport { order, expected } => with(expected, &None, midi_words(order)),
        Request::AssetImport {
            path,
            into,
            seen,
            expected,
        } => {
            let path = path.to_string_lossy();
            let mut line = match into {
                Some(ImportTarget::Sliced { scene, .. }) => {
                    words(&["sound-slice", &path, &scene.to_string()])
                }
                _ => words(&["asset-import", &path]),
            };
            line.extend(match into {
                Some(ImportTarget::Sliced { by, .. }) => slice_by_words(by),
                None => Vec::new(),
                Some(ImportTarget::Slot { track, scene }) => {
                    vec![format!("--track={track}"), format!("--scene={scene}")]
                }
                Some(ImportTarget::Sampler { track }) => vec![format!("--sampler={track}")],
                Some(ImportTarget::NewAudioTrack { scene }) => {
                    vec!["--new-track".to_owned(), format!("--scene={scene}")]
                }
                Some(ImportTarget::Pad { track, pad }) => {
                    vec![format!("--drums={track}"), format!("--pad={pad}")]
                }
                Some(ImportTarget::NewPad { track, note }) => {
                    vec![format!("--drums={track}"), format!("--note={note}")]
                }
            });
            if let Some(seen) = seen {
                line.push(format!("--seen={seen}"));
            }
            with(expected, &None, line)
        }
        Request::AssetLocate {
            asset,
            path,
            replace,
            expected,
        } => {
            let (asset, path) = (asset.to_string(), path.to_string_lossy());
            let words = ["asset-locate"].into_iter();
            let words = words.chain(replace.then_some("--replace"));
            let words = words.chain([asset.as_str(), &*path]);
            with(expected, &None, words.map(str::to_owned).collect())
        }
        Request::JobStatus { job } => words(&["job-status", &job.to_string()]),
        Request::JobCancel { job } => {
            let job = job.map(|job| job.to_string());
            std::iter::once("job-cancel".to_owned())
                .chain(job)
                .collect()
        }
        Request::RecordStart { slot, expected } => {
            let (track, scene) = (slot.track.to_string(), slot.scene.to_string());
            with(expected, &None, words(&["record-start", &track, &scene]))
        }
        Request::RecordStop { take, expected } => {
            let line = std::iter::once("record-stop").chain(take.as_deref());
            with(expected, &None, line.map(str::to_owned).collect())
        }
        Request::SongRecordStart { expected } => {
            with(expected, &None, words(&["song-record-start"]))
        }
        Request::SongRecordStop { turn, expected } => {
            let line = std::iter::once("song-record-stop".to_owned());
            let turn = turn.map(|turn| turn.to_string());
            with(expected, &None, line.chain(turn).collect())
        }
        Request::SongRecordCancel { turn, expected } => {
            let line = std::iter::once("song-record-cancel".to_owned());
            let turn = turn.map(|turn| turn.to_string());
            with(expected, &None, line.chain(turn).collect())
        }
        Request::PresetList => words(&["preset-list"]),
        Request::SoundFolders => words(&["sound-folders"]),
        Request::SoundFolderAdd { path, expected } => {
            let rest = words(&["sound-folder-add", &path.to_string_lossy()]);
            with(expected, &None, rest)
        }
        Request::SoundFolderRemove { path, expected } => {
            let rest = words(&["sound-folder-remove", &path.to_string_lossy()]);
            with(expected, &None, rest)
        }
        Request::SoundScan { expected } => with(expected, &None, words(&["sound-scan"])),
        Request::SoundOutline { path, seen } => {
            let path = path.to_str().expect("a path");
            words(&["sound-outline", path, "--seen", &seen.0])
        }
        Request::Export { order } => export_words(order),
        Request::SoundPlay { path, seen, over } => {
            let mut rest = words(&["sound-play", path.to_str().expect("a path")]);
            rest.extend(seen.iter().map(|seen| format!("--seen={}", seen.0)));
            rest.extend(over.then(|| "--over".to_owned()));
            rest
        }
        Request::SoundStop => words(&["sound-stop"]),
        Request::MeterReset => words(&["meter-reset"]),
        Request::SoundPlaySet { change } => {
            let level = change.level_db.map(|level| format!("--level={level}"));
            let choosing = change.on_choosing.map(|on| format!("--on-choosing={on}"));
            let rest = level.into_iter().chain(choosing);
            std::iter::once("sound-play-set".to_owned())
                .chain(rest)
                .collect()
        }
        Request::SoundSearch {
            query,
            limit,
            after,
        } => {
            let mut line = words(&["sound-search"]);
            let mut say = |name: &str, value: Option<String>| {
                line.extend(value.map(|value| format!("--{name}={value}")));
            };
            say("min-seconds", query.min_seconds.map(|it| it.to_string()));
            say("max-seconds", query.max_seconds.map(|it| it.to_string()));
            say("sample-rate", query.sample_rate.map(|it| it.to_string()));
            say("channels", query.channels.map(|it| it.to_string()));
            say("limit", limit.map(|it| it.to_string()));
            say("after", after.as_ref().map(ToString::to_string));
            if !query.words.is_empty() {
                line.extend(["--".to_owned(), query.words.clone()]);
            }
            line
        }
        Request::PresetSave {
            name,
            track,
            device,
            rack,
            overwrite,
            expected,
        } => {
            let mut rest = vec!["preset-save".to_owned()];
            if let Some(device) = device {
                rest.extend(["--device".to_owned(), device.to_string()]);
            }
            if let Some(rack) = rack {
                rest.extend(["--rack".to_owned(), rack.to_string()]);
            }
            if let Some(seen) = overwrite {
                rest.extend(["--overwrite".to_owned(), seen.to_string()]);
            }
            // `-` で始まる名前もある。
            rest.extend(["--".to_owned(), name.clone(), track.to_string()]);
            with(expected, &None, rest)
        }
        Request::PresetLoad {
            name,
            track,
            position,
            replaces,
            replaces_rack,
            chain,
            expected,
        } => {
            let mut rest = vec!["preset-load".to_owned()];
            if let Some(position) = position {
                rest.extend(["--position".to_owned(), position.to_string()]);
            }
            if let Some(device) = replaces {
                rest.extend(["--replaces".to_owned(), device.to_string()]);
            }
            if let Some(rack) = replaces_rack {
                rest.extend(["--replaces-rack".to_owned(), rack.to_string()]);
            }
            rest.extend(placed(chain.as_ref()));
            rest.extend(["--".to_owned(), name.clone(), track.to_string()]);
            with(expected, &None, rest)
        }
        Request::PresetRename {
            from,
            seen,
            to,
            expected,
        } => {
            let rest = words(&["preset-rename", "--seen", &seen.0, "--", from, to]);
            with(expected, &None, rest)
        }
        Request::PresetDelete {
            name,
            seen,
            expected,
        } => {
            let rest = words(&["preset-delete", "--seen", &seen.0, "--", name]);
            with(expected, &None, rest)
        }
        Request::LibrarySet { folder, expected } => {
            let folder = folder.iter().map(|it| it.to_string_lossy().into_owned());
            let rest = std::iter::once("library-set".to_owned()).chain(folder);
            with(expected, &None, rest.collect())
        }
        Request::TakeStatus { take } => words(&["take-status", take]),
        Request::TakeList => words(&["take-list"]),
        Request::TakeRecover {
            take,
            slot,
            expected,
        } => {
            let (track, scene) = (slot.track.to_string(), slot.scene.to_string());
            with(
                expected,
                &None,
                words(&["take-recover", take, &track, &scene]),
            )
        }
        Request::TakeDiscard { take, expected } => {
            with(expected, &None, words(&["take-discard", take]))
        }
        Request::AssetVerify => words(&["asset-verify"]),
        Request::AssetUnused => words(&["asset-unused"]),
        Request::SampleOutline { asset, part } => {
            let mut line = words(&["sample-outline", &asset.to_string()]);
            if let Some(OutlinePart { start, end, points }) = part {
                line.extend([
                    format!("--start={start}"),
                    format!("--end={end}"),
                    format!("--points={points}"),
                ]);
            }
            line
        }
        Request::ClipDetail { track, scene } => {
            words(&["clip-detail", &track.to_string(), &scene.to_string()])
        }
        Request::LineDetail { track, target } => {
            words(&["line-detail", &track.to_string(), &target.to_string()])
        }
        Request::AssetPurge { expected } => with(expected, &None, words(&["asset-purge"])),
        Request::AssetRestore { folder, expected } => {
            let words = ["asset-restore"].into_iter().chain(folder.as_deref());
            with(expected, &None, words.map(str::to_owned).collect())
        }
        Request::AssetCollect { folder, expected } => with(
            expected,
            &None,
            words(&["asset-collect", &folder.to_string_lossy()]),
        ),
        Request::RecoveryDiscard { journal, expected } => with(
            expected,
            &None,
            words(&["recovery-discard", &journal.to_string()]),
        ),
    }
}

/// サブコマンドの前に置くオプション (`--expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 --gesture drag`)。
fn options(expected: Expected, gesture: Option<&str>) -> impl Iterator<Item = String> + use<'_> {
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
fn value(choice: &impl ValueEnum) -> String {
    choice
        .to_possible_value()
        .expect("no value is skipped")
        .get_name()
        .to_owned()
}

/// 引数 1 つの、CLI での書き方。
fn s(value: &impl ToString) -> String {
    value.to_string()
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

/// 省ける引数のうち、名前で渡すもの (`--length=4`)。
fn command_flags(command: &Command) -> Vec<String> {
    let flag = |name: &str, value: Option<String>| value.map(|value| format!("--{name}={value}"));
    if let Command::PadAdd { low, high, .. } | Command::PadSetKeys { low, high, .. } = command {
        let name = match command {
            Command::PadAdd { name, .. } => name.clone(),
            _ => None,
        };
        let strengths = [("low", low), ("high", high)];
        let strengths = strengths.map(|(end, own)| flag(end, own.as_ref().map(s)));
        let all = strengths.into_iter().chain([flag("name", name)]);
        return all.flatten().collect();
    }
    let flags = match command {
        Command::DeviceInsert { chain, .. } | Command::DeviceMove { chain, .. } => {
            [flag("chain", chain.as_ref().map(s)), None]
        }
        Command::ArrangeAdd { length, .. } => [flag("length", length.as_ref().map(s)), None],
        Command::ArrangeMove { to_track, .. } => [flag("to-track", to_track.as_ref().map(s)), None],
        Command::ArrangeDuplicate { at, .. } => [flag("at", at.as_ref().map(s)), None],
        Command::ArrangeReturn { now, .. } => [now.then(|| "--now".to_owned()), None],
        Command::ArrangeScene { length, rests, .. } => [
            flag("length", length.as_ref().map(s)),
            rests.then(|| "--rests".to_owned()),
        ],
        Command::NotesMove { beats, pitch, .. } | Command::NotesCopy { beats, pitch, .. } => {
            [flag("beats", Some(s(beats))), flag("pitch", Some(s(pitch)))]
        }
        Command::PlacementsMove { beats, tracks, .. }
        | Command::PlacementsCopy { beats, tracks, .. } => [
            flag("beats", Some(s(beats))),
            flag("tracks", Some(s(tracks))),
        ],
        Command::MacroMap { from, to, .. } => [
            flag("from", from.as_ref().map(s)),
            flag("to", to.as_ref().map(s)),
        ],
        Command::NotesQuantize { amount, ends, .. } => [
            flag("amount", Some(s(amount))),
            ends.then(|| "--ends".to_owned()),
        ],
        _ => [None, None],
    };
    flags.into_iter().flatten().collect()
}

/// コマンドを、サブコマンドと引数にする。引数の順は `crates/aoto-core/src/command.rs` の項目の順。
fn command_arguments(command: &Command) -> Vec<String> {
    let (name, values): (&str, Vec<String>) = match command {
        Command::TrackAdd { name } => ("track-add", vec![name.clone()]),
        Command::ReturnAdd { name } => ("return-add", vec![name.clone()]),
        Command::GroupAdd { name } => ("group-add", vec![name.clone()]),
        Command::TrackSetOutput { track, group } => (
            "track-set-output",
            [s(track)].into_iter().chain(group.iter().map(s)).collect(),
        ),
        Command::SendSet {
            track,
            to,
            level_db,
        } => ("send-set", vec![s(track), s(to), s(level_db)]),
        Command::SendSetPre { track, to, pre } => ("send-set-pre", vec![s(track), s(to), s(pre)]),
        Command::SendRemove { track, to } => ("send-remove", vec![s(track), s(to)]),
        Command::TrackRemove { track } => ("track-remove", vec![s(track)]),
        Command::TrackRename { track, name } => ("track-rename", vec![s(track), name.clone()]),
        Command::TrackMove { track, position } => ("track-move", vec![s(track), s(position)]),
        Command::TrackDuplicate { track } => ("track-duplicate", vec![s(track)]),
        Command::DeviceInsert {
            track,
            position,
            kind,
            chain: _,
        } => ("device-insert", vec![s(track), s(position), value(kind)]),
        Command::DeviceRemove { track, device } => ("device-remove", vec![s(track), s(device)]),
        Command::DeviceMove {
            track,
            device,
            position,
            chain: _,
        } => ("device-move", vec![s(track), s(device), s(position)]),
        Command::DeviceSetBypass {
            track,
            device,
            bypassed,
        } => ("device-set-bypass", vec![s(track), s(device), s(bypassed)]),
        Command::DeviceSetParam {
            track,
            device,
            param,
            value: to,
        } => (
            "device-set-param",
            vec![s(track), s(device), s(param), s(to)],
        ),
        Command::TrackSetMix {
            track,
            param,
            value: to,
        } => ("track-set-mix", vec![s(track), s(param), s(to)]),
        Command::TrackSetMute { track, muted } => ("track-set-mute", vec![s(track), s(muted)]),
        Command::TrackSetSolo { track, soloed } => ("track-set-solo", vec![s(track), s(soloed)]),
        Command::TrackSetArm { track, armed } => ("track-set-arm", vec![s(track), s(armed)]),
        Command::TrackSetMonitor { track, monitor } => {
            ("track-set-monitor", vec![s(track), s(monitor)])
        }
        Command::MasterSetVolume { volume_db } => ("master-set-volume", vec![s(volume_db)]),
        Command::TrackStop { track } => ("track-stop", vec![s(track)]),
        Command::AssetAdd { source } => ("asset-add", source_arguments(source)),
        Command::DeviceSetKey {
            track,
            device,
            source,
        } => (
            "device-set-key",
            [s(track), s(device)]
                .into_iter()
                .chain(source.iter().map(s))
                .collect(),
        ),
        Command::PadAdd {
            track, note, asset, ..
        } => {
            let known = [s(track), s(note)].into_iter();
            ("pad-add", known.chain(asset.iter().map(s)).collect())
        }
        Command::PadRemove { track, pad } => ("pad-remove", vec![s(track), s(pad)]),
        Command::PadsClear { track } => ("pads-clear", vec![s(track)]),
        Command::PadRename { track, pad, name } => {
            ("pad-rename", vec![s(track), s(pad), name.clone()])
        }
        Command::PadSetChain { track, pad, chain } => {
            let known = [s(track), s(pad)].into_iter();
            ("pad-set-chain", known.chain(chain.iter().map(s)).collect())
        }
        Command::PadSetKeys {
            track, pad, note, ..
        } => ("pad-set-keys", vec![s(track), s(pad), s(note)]),
        Command::PadSetSample { track, pad, asset } => {
            let known = [s(track), s(pad)].into_iter();
            ("pad-set-sample", known.chain(asset.iter().map(s)).collect())
        }
        Command::TrackSetSample { track, asset } => ("track-set-sample", vec![s(track), s(asset)]),
        Command::TrackClearSample { track } => ("track-clear-sample", vec![s(track)]),
        Command::AssetRemove { asset } => ("asset-remove", vec![s(asset)]),
        Command::AssetReplace { asset, source } => {
            let mut values = vec![s(asset)];
            values.extend(source_arguments(source));
            ("asset-replace", values)
        }
        Command::TrackStopNow { track } => ("track-stop-now", vec![s(track)]),
        Command::LaunchSetQuantize { quantize } => ("launch-set-quantize", vec![value(quantize)]),
        Command::LaunchSetEmptySlots { empty_slots } => {
            ("launch-set-empty-slots", vec![value(empty_slots)])
        }
        Command::ClipSetLaunchMode { track, scene, mode } => (
            "clip-set-launch-mode",
            vec![s(track), s(scene), value(mode)],
        ),
        Command::ClipSetLaunchQuantize {
            track,
            scene,
            quantize,
        } => (
            "clip-set-launch-quantize",
            [s(track), s(scene)]
                .into_iter()
                .chain(quantize.as_ref().map(value))
                .collect(),
        ),
        Command::ClipSetFollow {
            track,
            scene,
            count,
            unit,
            a,
            chance_a,
            b,
            chance_b,
        } => (
            "clip-set-follow",
            vec![
                s(track),
                s(scene),
                s(count),
                value(unit),
                s(a),
                s(chance_a),
                s(b),
                s(chance_b),
            ],
        ),
        Command::ClipClearFollow { track, scene } => {
            ("clip-clear-follow", vec![s(track), s(scene)])
        }
        Command::AudioTrackAdd { name } => ("audio-track-add", vec![s(name)]),
        Command::ClipSetAudio {
            track,
            scene,
            asset,
            name,
        } => (
            "clip-set-audio",
            [s(track), s(scene), s(asset)]
                .into_iter()
                .chain(name.iter().map(s))
                .collect(),
        ),
        Command::ClipSetRegion {
            track,
            scene,
            start,
            end,
        } => (
            "clip-set-region",
            vec![s(track), s(scene), s(start), s(end)],
        ),
        Command::ClipSetStart {
            track,
            scene,
            frame,
        } => ("clip-set-start", vec![s(track), s(scene), s(frame)]),
        Command::ClipSetLoop {
            track,
            scene,
            start,
            end,
        } => ("clip-set-loop", vec![s(track), s(scene), s(start), s(end)]),
        Command::ClipSetLoopEnabled {
            track,
            scene,
            enabled,
        } => (
            "clip-set-loop-enabled",
            vec![s(track), s(scene), s(enabled)],
        ),
        Command::ClipSetSound {
            track,
            scene,
            param,
            value: to,
        } => ("clip-set-sound", vec![s(track), s(scene), s(param), s(to)]),
        Command::ClipSetWarp {
            track,
            scene,
            enabled,
        } => ("clip-set-warp", vec![s(track), s(scene), s(enabled)]),
        Command::ClipSetWarpTempo { track, scene, bpm } => {
            ("clip-set-warp-tempo", vec![s(track), s(scene), s(bpm)])
        }
        Command::ClipSetWarpBars { track, scene, bars } => {
            ("clip-set-warp-bars", vec![s(track), s(scene), s(bars)])
        }
        Command::ClipScaleWarp { track, scene, by } => {
            ("clip-scale-warp", vec![s(track), s(scene), value(by)])
        }
        Command::WarpMarkerAdd {
            track,
            scene,
            frame,
            beat,
        } => (
            "warp-marker-add",
            [s(track), s(scene), s(frame)]
                .into_iter()
                .chain(beat.iter().map(s))
                .collect(),
        ),
        Command::WarpMarkerMove {
            track,
            scene,
            marker,
            frame,
            beat,
        } => (
            "warp-marker-move",
            vec![s(track), s(scene), s(marker), s(frame), s(beat)],
        ),
        Command::WarpMarkerRemove {
            track,
            scene,
            marker,
        } => ("warp-marker-remove", vec![s(track), s(scene), s(marker)]),
        Command::EnvelopeArm { armed } => ("envelope-arm", vec![s(armed)]),
        Command::EnvelopeResume { scope } => (
            "envelope-resume",
            match scope {
                ResumeScope::All => vec![],
                ResumeScope::Track { track } => vec![s(track)],
                ResumeScope::Value { track, target } => vec![s(track), s(target)],
            },
        ),
        Command::ArrangeAdd {
            track,
            scene,
            start,
            length: _,
        } => ("arrange-add", vec![s(track), s(scene), s(start)]),
        Command::ArrangeRemove { track, placement } => {
            ("arrange-remove", vec![s(track), s(placement)])
        }
        Command::ArrangeMove {
            track,
            placement,
            start,
            to_track: _,
        } => ("arrange-move", vec![s(track), s(placement), s(start)]),
        Command::ArrangeTrim {
            track,
            placement,
            start,
            end,
        } => (
            "arrange-trim",
            vec![s(track), s(placement), s(start), s(end)],
        ),
        Command::ArrangeSplit {
            track,
            placement,
            at,
        } => ("arrange-split", vec![s(track), s(placement), s(at)]),
        Command::ArrangeDuplicate {
            track,
            placement,
            at: _,
        } => ("arrange-duplicate", vec![s(track), s(placement)]),
        Command::ArrangeOffset {
            track,
            placement,
            beats,
        } => ("arrange-offset", vec![s(track), s(placement), s(beats)]),
        Command::ArrangeScene { scene, start, .. } => ("arrange-scene", vec![s(scene), s(start)]),
        Command::PlacementsMove { placements, .. } => ("placements-move", vec![s(placements)]),
        Command::PlacementsCopy { placements, .. } => ("placements-copy", vec![s(placements)]),
        Command::PlacementsRemove { placements } => ("placements-remove", vec![s(placements)]),
        Command::ArrangeReturn { track, .. } => ("arrange-return", track.iter().map(s).collect()),
        Command::FollowSetSeed { seed } => ("follow-set-seed", vec![s(seed)]),
        Command::SceneAdd { name } => ("scene-add", vec![name.clone()]),
        Command::SceneInsert { position, name } => {
            ("scene-insert", vec![s(position), name.clone()])
        }
        Command::SceneRename { scene, name } => ("scene-rename", vec![s(scene), name.clone()]),
        Command::SceneRemove { scene } => ("scene-remove", vec![s(scene)]),
        Command::SceneMove { scene, position } => ("scene-move", vec![s(scene), s(position)]),
        Command::SceneDuplicate { scene } => ("scene-duplicate", vec![s(scene)]),
        Command::SceneSetFollow {
            scene,
            count,
            unit,
            a,
            chance_a,
            b,
            chance_b,
        } => (
            "scene-set-follow",
            vec![
                s(scene),
                s(count),
                value(unit),
                s(a),
                s(chance_a),
                s(b),
                s(chance_b),
            ],
        ),
        Command::SceneClearFollow { scene } => ("scene-clear-follow", vec![s(scene)]),
        Command::SceneLaunch { scene } => ("scene-launch", vec![s(scene)]),
        Command::ClipSet { track, scene, name } => {
            ("clip-set", vec![s(track), s(scene), name.clone()])
        }
        Command::ClipClear { track, scene } => ("clip-clear", vec![s(track), s(scene)]),
        Command::ClipMove {
            track,
            scene,
            to_track,
            to_scene,
        } => (
            "clip-move",
            vec![s(track), s(scene), s(to_track), s(to_scene)],
        ),
        Command::ClipCopy {
            track,
            scene,
            to_track,
            to_scene,
        } => (
            "clip-copy",
            vec![s(track), s(scene), s(to_track), s(to_scene)],
        ),
        Command::ClipDuplicate { track, scene } => ("clip-duplicate", vec![s(track), s(scene)]),
        Command::ClipSetLength {
            track,
            scene,
            beats,
        } => ("clip-set-length", vec![s(track), s(scene), s(beats)]),
        Command::NoteAdd {
            track,
            scene,
            pitch,
            start,
            length,
            velocity,
        } => (
            "note-add",
            vec![
                s(track),
                s(scene),
                s(pitch),
                s(start),
                s(length),
                s(velocity),
            ],
        ),
        Command::NoteRemove { track, scene, note } => {
            ("note-remove", vec![s(track), s(scene), s(note)])
        }
        Command::NoteMove {
            track,
            scene,
            note,
            pitch,
            start,
        } => (
            "note-move",
            vec![s(track), s(scene), s(note), s(pitch), s(start)],
        ),
        Command::NoteSetLength {
            track,
            scene,
            note,
            length,
        } => (
            "note-set-length",
            vec![s(track), s(scene), s(note), s(length)],
        ),
        Command::NoteSetVelocity {
            track,
            scene,
            note,
            velocity,
        } => (
            "note-set-velocity",
            vec![s(track), s(scene), s(note), s(velocity)],
        ),
        Command::NotesClear { track, scene } => ("notes-clear", vec![s(track), s(scene)]),
        Command::NotesMove {
            track,
            scene,
            notes,
            beats: _,
            pitch: _,
        } => ("notes-move", vec![s(track), s(scene), s(notes)]),
        Command::NotesStretch {
            track,
            scene,
            notes,
            beats,
        } => (
            "notes-stretch",
            vec![s(track), s(scene), s(notes), s(beats)],
        ),
        Command::NotesVelocity {
            track,
            scene,
            notes,
            by,
        } => ("notes-velocity", vec![s(track), s(scene), s(notes), s(by)]),
        Command::NotesRemove {
            track,
            scene,
            notes,
        } => ("notes-remove", vec![s(track), s(scene), s(notes)]),
        Command::NotesCopy {
            track,
            scene,
            notes,
            beats: _,
            pitch: _,
        } => ("notes-copy", vec![s(track), s(scene), s(notes)]),
        Command::NotesAdd {
            track,
            scene,
            notes,
        } => (
            "notes-add",
            [s(track), s(scene)]
                .into_iter()
                .chain(notes.iter().map(s))
                .collect(),
        ),
        Command::NotesQuantize {
            track,
            scene,
            notes,
            grid,
            amount: _,
            ends: _,
        } => (
            "notes-quantize",
            vec![s(track), s(scene), s(notes), s(grid)],
        ),
        Command::ClipLaunch { track, scene } => ("clip-launch", vec![s(track), s(scene)]),
        Command::TempoSet { bpm } => ("tempo-set", vec![s(bpm)]),
        Command::TimeSignatureSet {
            numerator,
            denominator,
        } => ("time-signature-set", vec![s(numerator), s(denominator)]),
        Command::LoopSet { start, end } => ("loop-set", vec![s(start), s(end)]),
        Command::LoopSetEnabled { enabled } => ("loop-set-enabled", vec![s(enabled)]),
        Command::PunchSet { start, end } => ("punch-set", vec![s(start), s(end)]),
        Command::PunchSetEnabled { enabled } => ("punch-set-enabled", vec![s(enabled)]),
        Command::MetronomeSetEnabled { enabled } => ("metronome-set-enabled", vec![s(enabled)]),
        Command::MetronomeSetLevel { db } => ("metronome-set-level", vec![s(db)]),
        Command::CountInSet { bars } => ("count-in-set", vec![s(bars)]),
        Command::TransportStart => ("transport-start", vec![]),
        Command::TransportStop => ("transport-stop", vec![]),
        Command::TransportToggle => ("transport-toggle", vec![]),
        Command::TransportSeek { position } => ("transport-seek", vec![s(position)]),
        Command::EnvelopeSet {
            track,
            scene,
            target,
            points,
        } => (
            "envelope-set",
            [s(track), s(scene), s(target)]
                .into_iter()
                .chain(points.iter().map(point_word))
                .collect(),
        ),
        Command::EnvelopeClear {
            track,
            scene,
            target,
        } => ("envelope-clear", vec![s(track), s(scene), s(target)]),
        Command::EnvelopeSetPoint {
            track,
            scene,
            target,
            point,
        } => (
            "envelope-set-point",
            vec![s(track), s(scene), s(target), point_word(point)],
        ),
        Command::EnvelopeMovePoint {
            track,
            scene,
            target,
            point,
            beat,
            value,
        } => (
            "envelope-move-point",
            vec![s(track), s(scene), s(target), s(point), s(beat), s(value)],
        ),
        Command::EnvelopeRemovePoint {
            track,
            scene,
            target,
            point,
        } => (
            "envelope-remove-point",
            vec![s(track), s(scene), s(target), s(point)],
        ),
        Command::RackGroup { track, first, last } => {
            ("rack-group", vec![s(track), s(first), s(last)])
        }
        Command::RackUngroup { track, rack } => ("rack-ungroup", vec![s(track), s(rack)]),
        Command::RackRemove { track, rack } => ("rack-remove", vec![s(track), s(rack)]),
        Command::RackMove {
            track,
            rack,
            position,
        } => ("rack-move", vec![s(track), s(rack), s(position)]),
        Command::RackChainAdd { track, rack, name } => {
            let named = name.iter().map(s);
            let words = [s(track), s(rack)].into_iter().chain(named).collect();
            ("rack-chain-add", words)
        }
        Command::RackChainDuplicate { track, rack, chain } => {
            ("rack-chain-duplicate", vec![s(track), s(rack), s(chain)])
        }
        Command::RackChainRemove { track, rack, chain } => {
            ("rack-chain-remove", vec![s(track), s(rack), s(chain)])
        }
        Command::RackChainRename {
            track,
            rack,
            chain,
            name,
        } => (
            "rack-chain-rename",
            vec![s(track), s(rack), s(chain), s(name)],
        ),
        Command::RackChainSetGain {
            track,
            rack,
            chain,
            gain_db,
        } => (
            "rack-chain-set-gain",
            vec![s(track), s(rack), s(chain), s(gain_db)],
        ),
        Command::RackChainSetMute {
            track,
            rack,
            chain,
            muted,
        } => (
            "rack-chain-set-mute",
            vec![s(track), s(rack), s(chain), s(muted)],
        ),
        Command::MacroAdd { track, rack, name } => {
            let named = name.iter().map(s);
            let words = [s(track), s(rack)].into_iter().chain(named).collect();
            ("macro-add", words)
        }
        Command::MacroRemove { track, r#macro } => ("macro-remove", vec![s(track), s(r#macro)]),
        Command::MacroRename {
            track,
            r#macro,
            name,
        } => ("macro-rename", vec![s(track), s(r#macro), s(name)]),
        Command::MacroMap {
            track,
            r#macro,
            device,
            param,
            from: _,
            to: _,
        } => ("macro-map", vec![s(track), s(r#macro), s(device), s(param)]),
        Command::MacroUnmap {
            track,
            r#macro,
            device,
            param,
        } => (
            "macro-unmap",
            vec![s(track), s(r#macro), s(device), s(param)],
        ),
        Command::MacroSet {
            track,
            r#macro,
            value,
        } => ("macro-set", vec![s(track), s(r#macro), s(value)]),
        Command::LfoAdd { track, shape, rate } => ("lfo-add", vec![s(track), s(shape), s(rate)]),
        Command::LfoRemove { track, lfo } => ("lfo-remove", vec![s(track), s(lfo)]),
        Command::LfoSetShape { track, lfo, shape } => {
            ("lfo-set-shape", vec![s(track), s(lfo), s(shape)])
        }
        Command::LfoSetRate { track, lfo, rate } => {
            ("lfo-set-rate", vec![s(track), s(lfo), s(rate)])
        }
        Command::LfoSetPhase { track, lfo, phase } => {
            ("lfo-set-phase", vec![s(track), s(lfo), s(phase)])
        }
        Command::LfoSetSeed { track, lfo, seed } => {
            ("lfo-set-seed", vec![s(track), s(lfo), s(seed)])
        }
        Command::LfoSetDepth {
            track,
            lfo,
            target,
            depth,
        } => ("lfo-set-depth", vec![s(track), s(lfo), s(target), s(depth)]),
        Command::LfoClearTarget { track, lfo, target } => {
            ("lfo-clear-target", vec![s(track), s(lfo), s(target)])
        }
        Command::MappingAdd { source, target } => ("mapping-add", vec![s(source), s(target)]),
        Command::MappingSetSource { mapping, source } => {
            ("mapping-set-source", vec![s(mapping), s(source)])
        }
        Command::MappingSetRange { mapping, from, to } => {
            ("mapping-set-range", vec![s(mapping), s(from), s(to)])
        }
        Command::MappingRemove { mapping } => ("mapping-remove", vec![s(mapping)]),
        Command::Undo => ("undo", vec![]),
        Command::Redo => ("redo", vec![]),
    };
    // `-` で始まる引数 (負の数) がオプションと読まれないよう、その前に `--` を置く (画面の下に出る行と同じ)。
    let separator = values.iter().any(|value| value.starts_with('-'));
    std::iter::once(name.to_owned())
        .chain(command_flags(command))
        .chain(separator.then(|| "--".to_owned()))
        .chain(values)
        .collect()
}

/// エンベロープの点の書き方。線 (書かなければ、線) も書く。
fn point_word(point: &aoto_core::EnvelopePoint) -> String {
    let shape = match point.shape {
        aoto_core::PointShape::Hold => "hold",
        aoto_core::PointShape::Linear => "linear",
    };
    format!("{}:{}:{shape}", point.beat, point.value)
}

/// 音声デバイスを持つ側の代わり。設定を覚えるだけで、デバイスは開かない (アプリ本体のものは `apps/desktop/src-tauri`)。
/// 知っているデバイスは `AUDIO_DEVICES` の前の 2 つ、レートは 44.1 / 48 / 96 kHz、バッファは 64〜2048 フレーム、出力は 4 チャンネル。
#[derive(Default)]
struct FakeAudio {
    settings: AudioSettings,
    midi: MidiInputs,
    /// 設定を変えた・開き直した回数。
    serial: u32,
    listening: bool,
    preview: aoto_ipc::PreviewSettings,
}

impl aoto_app::Sound for FakeAudio {
    fn publish(&mut self, _document: &Document) {}

    fn audio(
        &mut self,
        ask: aoto_app::AudioAsk<'_>,
        _document: &Document,
    ) -> Result<aoto_ipc::AudioReport, aoto_ipc::AudioRefusal> {
        use aoto_ipc::AudioRefusalReason as Reason;
        let refuse = |reason: Reason, message: &str| {
            Err(aoto_ipc::AudioRefusal {
                reason,
                message: message.to_owned(),
            })
        };
        match ask {
            aoto_app::AudioAsk::Status
            | aoto_app::AudioAsk::Hush
            | aoto_app::AudioAsk::MeterReset
            | aoto_app::AudioAsk::Pad { .. }
            | aoto_app::AudioAsk::Devices
            | aoto_app::AudioAsk::Meters
            | aoto_app::AudioAsk::Midi(
                aoto_app::MidiAsk::Status
                | aoto_app::MidiAsk::Send(_)
                | aoto_app::MidiAsk::Learn { .. },
            ) => {}
            aoto_app::AudioAsk::Midi(aoto_app::MidiAsk::Set(inputs)) => {
                if let MidiInputs::Only(ids) = inputs {
                    if ids.iter().any(|id| !MIDI_PORTS[..2].contains(&id.as_str())) {
                        return refuse(Reason::UnknownMidiInput, "no such input");
                    }
                }
                self.midi = inputs.clone();
            }
            aoto_app::AudioAsk::Restart => self.serial += 1,
            aoto_app::AudioAsk::Listen { .. } => self.listening = true,
            aoto_app::AudioAsk::Quiet => self.listening = false,
            aoto_app::AudioAsk::Preview(change) => {
                self.preview = change.applied_to(self.preview);
            }
            aoto_app::AudioAsk::Set(change) => {
                let wanted = change.applied_to(&self.settings);
                if change.is_empty() {
                    return refuse(Reason::EmptyChange, "nothing to change");
                }
                match &wanted.device {
                    DeviceChoice::Id(id) if !AUDIO_DEVICES[..2].contains(&id.as_str()) => {
                        return refuse(Reason::UnknownDevice, "no such device");
                    }
                    DeviceChoice::Default | DeviceChoice::Id(_) => {}
                }
                match wanted.sample_rate {
                    RateChoice::Hz(hz) if ![44_100, 48_000, 96_000].contains(&hz) => {
                        return refuse(Reason::UnsupportedSampleRate, "unsupported sample rate");
                    }
                    RateChoice::Default | RateChoice::Hz(_) => {}
                }
                match wanted.buffer {
                    BufferChoice::Frames(frames) if !(64..=2048).contains(&frames) => {
                        return refuse(Reason::UnsupportedBuffer, "unsupported buffer size");
                    }
                    BufferChoice::Default | BufferChoice::Frames(_) => {}
                }
                if !wanted.pair.is_on(4) {
                    return refuse(Reason::UnsupportedPair, "no such pair");
                }
                self.settings = wanted;
                self.serial += 1;
            }
        }
        let device = |id: &str| aoto_ipc::AudioDevice {
            id: id.to_owned(),
            name: id.to_uppercase(),
            is_default: id == AUDIO_DEVICES[0],
            channels: 4,
            sample_rate: 48_000,
            sample_rates: vec![44_100, 48_000, 96_000],
            buffer_frames: Some(aoto_ipc::BufferRange { min: 64, max: 2048 }),
        };
        Ok(aoto_ipc::AudioReport {
            outcome: matches!(ask, aoto_app::AudioAsk::Set(_))
                .then_some(aoto_ipc::AudioOutcome::Applied),
            status: aoto_ipc::AudioStatus {
                serial: self.serial,
                state: aoto_ipc::AudioState::Stopped,
                settings: self.settings.clone(),
                stream: None,
                xruns: 0,
                retry: None,
                events: Vec::new(),
                warnings: Vec::new(),
                monitoring: aoto_ipc::Monitoring {
                    state: if self.listening {
                        aoto_ipc::MonitorState::Idle
                    } else {
                        aoto_ipc::MonitorState::Off
                    },
                    ..aoto_ipc::Monitoring::default()
                },
                preview: aoto_ipc::Preview {
                    settings: self.preview,
                    sound: None,
                },
            },
            audible: None,
            devices: matches!(ask, aoto_app::AudioAsk::Devices)
                .then(|| AUDIO_DEVICES[..2].iter().map(|id| device(id)).collect()),
            inputs: None,
            meters: matches!(ask, aoto_app::AudioAsk::Meters).then(aoto_ipc::Meters::default),
            midi: matches!(ask, aoto_app::AudioAsk::Midi(_)).then(|| aoto_ipc::MidiStatus {
                serial: 1,
                inputs: self.midi.clone(),
                ..aoto_ipc::MidiStatus::default()
            }),
        })
    }

    fn play(
        &mut self,
        play: aoto_app::Play,
        _over: bool,
        document: &Document,
    ) -> Result<aoto_ipc::AudioReport, aoto_ipc::AudioRefusal> {
        let mut report = self.audio(aoto_app::AudioAsk::Status, document)?;
        report.audible = Some(true);
        report.status.preview.sound = Some(aoto_ipc::PreviewSound {
            turn: 1,
            path: play.path().to_owned(),
            state: aoto_ipc::PreviewState::Reading,
            peak_db: None,
            samples_over_0db: 0,
            gaps: 0,
        });
        Ok(report)
    }
}

/// 起動中のアプリの代わり。アプリ本体 (`apps/desktop/src-tauri` の `serve_cli`) と同じつなぎ方で、
/// 届いた依頼を `App::execute` に渡す。ウィンドウも音声デバイスも持たない。
pub(super) struct LiveApp {
    pub(super) socket: PathBuf,
    pub(super) app: Arc<Mutex<App>>,
    _server: aoto_ipc::Server,
}

/// 音声の依頼も受け、保存していない編集を `recovery` (フォルダ) に書き留めるアプリ。
fn recovering_app(recovery: &Path) -> App {
    let app = App::with_sound_and_recovery(Session::default(), FakeAudio::default(), Ok(recovery));
    assert_eq!(app.protection(), aoto_ipc::Protection::Protected);
    app
}

/// 仕事を、進めるスレッドに渡す。
struct Channel(std::sync::mpsc::Sender<aoto_app::Work>);

impl aoto_app::Worker for Channel {
    fn start(&mut self, work: aoto_app::Work) -> Result<(), String> {
        self.0.send(work).map_err(|error| error.to_string())
    }
}

/// 書き出しを、進めるスレッドに渡す。
struct Exports(std::sync::mpsc::Sender<aoto_app::Exporting>);

impl aoto_app::Exporter for Exports {
    fn start(&mut self, export: aoto_app::Exporting) -> Result<(), String> {
        self.0.send(export).map_err(|error| error.to_string())
    }
}

impl LiveApp {
    pub(super) fn start(socket: PathBuf) -> Self {
        let app = App::with_sound(Session::default(), FakeAudio::default());
        Self::serving(socket, app)
    }

    fn serving(socket: PathBuf, app: App) -> Self {
        // 仕事を進めるスレッド (アプリ本体と同じ形)。比べる相手 (`direct`) は、依頼の中で続けて行う:
        // 書き出すものもディスクも同じなら、仕事にしたことは、CLI からは見えない。
        let (jobs, works) = std::sync::mpsc::channel();
        let (exports, orders) = std::sync::mpsc::channel();
        let app = app
            .with_worker(Channel(jobs))
            .with_exporter(Exports(exports));
        let live = Self::with_works(socket, app);
        std::thread::spawn({
            let app = Arc::downgrade(&live.app);
            move || {
                for order in orders {
                    let order: aoto_app::Exporting = order;
                    let done = order.run();
                    let Some(app) = app.upgrade() else { return };
                    let _ = app.lock().expect("lock").execute(done);
                }
            }
        });
        std::thread::spawn({
            let app = Arc::downgrade(&live.app);
            move || {
                for work in works {
                    let work: aoto_app::Work = work;
                    let finished = work.run();
                    let Some(app) = app.upgrade() else { return };
                    let _ = app.lock().expect("lock").execute(finished);
                }
            }
        });
        live
    }

    /// 仕事を進めるのは、呼び出し側 (止めておけば、仕事はいつまでも途中)。
    fn with_works(socket: PathBuf, app: App) -> Self {
        let app = Arc::new(Mutex::new(app));
        let server = aoto_ipc::serve(&socket, {
            let app = Arc::clone(&app);
            move |request| {
                let result = app.lock().expect("lock").execute(&request);
                aoto_app::response(&result)
            }
        })
        .expect("serve");
        Self {
            socket,
            app,
            _server: server,
        }
    }

    fn app(&self) -> MutexGuard<'_, App> {
        self.app.lock().expect("lock")
    }

    /// 待ち受けをやめて、同じ場所で始め直す (アプリの状態はそのまま。覚えていた依頼の `id` は、なくなる)。
    fn listening_again(self) -> Self {
        let Self {
            socket,
            app,
            _server: server,
        } = self;
        server.shutdown().expect("shutdown");
        let server = aoto_ipc::serve(&socket, {
            let app = Arc::clone(&app);
            move |request| {
                let result = app.lock().expect("lock").execute(&request);
                aoto_app::response(&result)
            }
        })
        .expect("serve");
        Self {
            socket,
            app,
            _server: server,
        }
    }
}

/// 文書の操作に出てくる場所の名前: 保存できる 2 つ、開けない中身のもの、フォルダがないもの。
/// 実行する側 ([`Side`]) ごとに、別のフォルダの中の場所になる。
const NAMES: [&str; 4] = ["a.aoto", "b.aoto", "garbage.aoto", "no-such-folder/c.aoto"];

/// 取り込める音声ファイル。中身は違う。
const KICK: &str = "kick.wav";
const HAT: &str = "hat.wav";
const TUNE: &str = "tune.mid";
/// 書き出した MIDI ファイル。
const TUNE_OUT: &str = "written.mid";

/// トラックが 1 つで、チャンネル 1 に、四分音符 1 つ (96 tick) の MIDI ファイル。
const TUNE_BYTES: &[u8] =
    b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0c\x00\x90\x3c\x64\x60\x80\x3c\x00\x00\xff\x2f\x00";

/// 48 kHz モノラルの、無音の WAV の中身。
fn wav(frames: usize) -> Vec<u8> {
    let bytes = std::io::Cursor::new(Vec::new());
    let mut writer =
        aoto_audiofile::WavWriter::new(bytes, 1, 48_000, aoto_audiofile::Format::I16).expect("wav");
    writer.write(&vec![0.0; frames]).expect("write");
    writer.finish().expect("finish").into_inner()
}

/// 音のフォルダと、その中の音。
const SOUNDS: &str = "sounds here";
const SOUND: &str = "Deep Hat.wav";

/// ライブラリに選ぶフォルダを置くところ。
const SHELVES: &str = "shelves";

/// どの側も最初に開く、デモのプロジェクト。
const SEED: &str = "seed.aoto";

/// ディスクにあるファイル (側のフォルダから見た名前) と、その中身。
type Files = BTreeMap<PathBuf, Vec<u8>>;

/// 依頼を実行する側 1 つぶんのフォルダ。開く・保存する場所は、側ごとに別のファイルになる
/// (同じファイルを順に使うと、片方が書き損ねても、もう片方が書いた中身で隠れる)。
struct Side {
    dir: PathBuf,
}

impl Side {
    fn new(dir: PathBuf) -> Self {
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("garbage.aoto"), "not json").expect("garbage");
        std::fs::create_dir(dir.join(FOUND)).expect("found");
        std::fs::create_dir(dir.join(SHELVES)).expect("shelves");
        let sounds = dir.join(SOUNDS);
        std::fs::create_dir(&sounds).expect("sounds");
        for (name, frames) in [(SOUND, 30), ("Hat.wav", 40)] {
            std::fs::write(sounds.join(name), wav(frames)).expect("wav");
        }
        let settings = dir.with_extension("settings");
        std::fs::create_dir_all(&settings).expect("settings");
        for (name, frames) in [(KICK, 10), (HAT, 20)] {
            std::fs::write(dir.join(name), wav(frames)).expect("wav");
        }
        std::fs::write(dir.join(TUNE), TUNE_BYTES).expect("midi");
        aoto_file::save(
            &dir.join(SEED),
            &Session::demo(),
            aoto_file::Belief::Unchecked,
        )
        .expect("seed");
        Self { dir }
    }

    /// この側のライブラリ。設定ファイルは、側の場所が書いてあって中身が同じにならないので、外に置く。
    fn library(&self) -> LibraryHome {
        let setting = self.dir.with_extension("settings").join("library.json");
        LibraryHome::chosen_in(&setting, self.dir.join("library"))
    }

    /// この側の、音のフォルダの設定と索引。外に置くのは、ライブラリの設定と同じ理由。
    fn sounds(&self) -> SoundHome {
        SoundHome::at(&self.dir.with_extension("settings").join("sounds"))
    }

    fn homes(&self) -> Homes {
        Homes {
            library: Ok(self.library()),
            sounds: Ok(self.sounds()),
        }
    }

    /// 表の「いま並んでいるもの」([`listed_now`]) を、この側の索引にある音 `path` の、本物のしるしにする。
    fn sound_seen(&self, path: &Path, seen: &SoundSeen) -> SoundSeen {
        if seen.0 != listed_now().0 {
            return seen.clone();
        }
        let page = self
            .sounds()
            .search(&Query::default(), &Progress::default());
        let path = std::fs::canonicalize(self.dir.join(path)).expect("a sound");
        let sounds = page.expect("search").0.sounds;
        let found = sounds.into_iter().find(|sound| sound.path == path);
        SoundSeen(found.map_or_else(String::new, |it| it.seen.as_str().to_owned()))
    }

    /// 表の「1 つめのページの続き」([`listed_now`]) を、この側の本物の印にする。
    fn sound_next(&self, after: &SoundCursor) -> SoundCursor {
        if after.0 != listed_now().0 {
            return after.clone();
        }
        let first = Query {
            limit: Some(1),
            ..Query::default()
        };
        let page = self.sounds().search(&first, &Progress::default());
        SoundCursor(page.expect("search").0.next.unwrap_or_default())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// 依頼の中の場所 (名前) を、この側のフォルダの中の場所にする。
    fn resolve(&self, request: &Request) -> Request {
        match request {
            Request::Open { path, expected } => Request::Open {
                path: self.dir.join(path),
                expected: *expected,
            },
            Request::Save {
                path,
                overwrite,
                expected,
            } => Request::Save {
                path: path.as_deref().map(|path| self.dir.join(path)),
                overwrite: overwrite.as_ref().map(|identity| self.what_is_in(identity)),
                expected: *expected,
            },
            Request::AssetImport {
                path,
                into,
                seen,
                expected,
            } => Request::AssetImport {
                path: self.dir.join(path),
                into: into.clone(),
                seen: seen.as_ref().map(|seen| self.sound_seen(path, seen)),
                expected: *expected,
            },
            Request::SoundFolderAdd { path, expected } => Request::SoundFolderAdd {
                path: self.dir.join(path),
                expected: *expected,
            },
            // 外すのは、並んでいる場所 (リンクをたどり終えたもの)。
            Request::SoundFolderRemove { path, expected } => Request::SoundFolderRemove {
                path: std::fs::canonicalize(&self.dir).expect("dir").join(path),
                expected: *expected,
            },
            Request::SoundSearch {
                query,
                limit,
                after,
            } => Request::SoundSearch {
                query: query.clone(),
                limit: *limit,
                after: after.as_ref().map(|after| self.sound_next(after)),
            },
            Request::SoundOutline { path, seen } => Request::SoundOutline {
                path: self.dir.join(path),
                seen: self.sound_seen(path, seen),
            },
            Request::Export { order } => Request::Export {
                order: ExportOrder {
                    out: self.dir.join(&order.out),
                    ..order.clone()
                },
            },
            Request::SoundPlay { path, seen, over } => Request::SoundPlay {
                path: self.dir.join(path),
                seen: seen.clone(),
                over: *over,
            },
            // どの側にも、まだ何もない場所。
            Request::LibrarySet { folder, expected } => Request::LibrarySet {
                folder: folder
                    .as_ref()
                    .map(|folder| self.dir.join(SHELVES).join(folder)),
                expected: *expected,
            },
            Request::AssetCollect { folder, expected } => Request::AssetCollect {
                folder: self.dir.join(folder),
                expected: *expected,
            },
            Request::AssetLocate {
                asset,
                path,
                replace,
                expected,
            } => Request::AssetLocate {
                asset: *asset,
                path: self.dir.join(path),
                replace: *replace,
                expected: *expected,
            },
            Request::MidiRead { path } => Request::MidiRead {
                path: self.dir.join(path),
            },
            Request::MidiExport { order } => Request::MidiExport {
                order: MidiExportOrder {
                    out: self.dir.join(&order.out),
                    ..order.clone()
                },
            },
            Request::AssetsImport { order, expected } => Request::AssetsImport {
                order: SeveralOrder {
                    files: order.files.iter().map(|path| self.dir.join(path)).collect(),
                    ..order.clone()
                },
                expected: *expected,
            },
            Request::MidiImport { order, expected } => Request::MidiImport {
                order: MidiOrder {
                    path: self.dir.join(&order.path),
                    ..order.clone()
                },
                expected: *expected,
            },
            Request::Show
            | Request::JobStatus { .. }
            | Request::JobCancel { .. }
            | Request::AssetVerify
            | Request::Bounce { .. }
            | Request::ClipSlice { .. }
            | Request::AssetUnused
            | Request::SampleOutline { .. }
            | Request::ClipDetail { .. }
            | Request::LineDetail { .. }
            | Request::AssetPurge { .. }
            | Request::AssetRestore { .. }
            | Request::Dispatch { .. }
            | Request::Batch { .. }
            | Request::Touch { .. }
            | Request::New { .. }
            | Request::Recover { .. }
            | Request::RecoveryDiscard { .. }
            | Request::Quit { .. }
            | Request::AudioStatus
            | Request::AudioDevices
            | Request::Meters
            | Request::AudioSet { .. }
            | Request::AudioRestart { .. }
            | Request::MidiStatus
            | Request::MidiSet { .. }
            | Request::MidiSend { .. }
            | Request::MidiLearn { .. }
            | Request::PadPlay { .. }
            | Request::ClipHear { .. }
            | Request::MonitorListen { .. }
            | Request::SoundStop
            | Request::MeterReset
            | Request::SoundPlaySet { .. }
            | Request::RecordStart { .. }
            | Request::RecordStop { .. }
            | Request::SongRecordStart { .. }
            | Request::SongRecordStop { .. }
            | Request::SongRecordCancel { .. }
            | Request::TakeStatus { .. }
            | Request::TakeList
            | Request::TakeRecover { .. }
            | Request::TakeDiscard { .. }
            | Request::PresetList
            | Request::SoundFolders
            | Request::SoundScan { .. }
            | Request::PresetLoad { .. } => request.clone(),
            Request::PresetSave { .. }
            | Request::PresetRename { .. }
            | Request::PresetDelete { .. } => self.looking_at(request.clone()),
        }
    }

    /// 表の「いま並んでいるもの」([`listed_now`]) を、この側のライブラリに並ぶ、本物のしるしにする。
    fn looking_at(&self, mut request: Request) -> Request {
        let slot = match &mut request {
            Request::PresetSave {
                name, overwrite, ..
            } => overwrite.as_mut().map(|seen| (&*name, seen)),
            Request::PresetRename { from, seen, .. } => Some((&*from, seen)),
            Request::PresetDelete { name, seen, .. } => Some((&*name, seen)),
            _ => None,
        };
        let Some((name, seen)) = slot.filter(|(_, seen)| **seen == listed_now()) else {
            return request;
        };
        let library = self.library().library().expect("a library");
        let listing = library.list(&aoto_file::Progress::default()).expect("list");
        // 並ばない名前には、どれのものでもないしるし。
        let found = listing.entries.into_iter().find(|it| it.name == *name);
        let token = found.and_then(|it| it.seen);
        seen.0 = token.map_or_else(|| "0".to_owned(), |it| it.as_str().to_owned());
        request
    }

    /// 表の「このファイルにいまある版」([`what_is_in`]) を、この側のそのファイルの、本物の指紋にする。
    fn what_is_in(&self, identity: &FileIdentity) -> FileIdentity {
        let Some(name) = identity.sha256.strip_prefix(WHAT_IS_IN) else {
            return identity.clone();
        };
        // ファイルに対する側には、そのファイルがない (保存は、起動中のアプリにしかできない)。
        match aoto_file::identity_at(&self.dir.join(name)).expect("read") {
            Some(found) => FileIdentity {
                bytes: found.bytes(),
                sha256: found.sha256(),
            },
            None => FileIdentity {
                bytes: 0,
                sha256: "0".repeat(64),
            },
        }
    }

    /// エラーの文や文書の場所と、プリセットのしるし (ファイルの実体から決まる) を、どの側でも同じ書き方にする。
    fn neutral(&self, text: &str) -> String {
        let text = text.replace(&*self.dir.to_string_lossy(), "<side>");
        ["\"seen\": \"", "\"next\": \""]
            .iter()
            .fold(text, |text, mark| {
                let mut parts = text.split(mark);
                let head = parts.next().unwrap_or_default().to_owned();
                parts.fold(head, |text, part| {
                    let (_, rest) = part.split_once('"').expect("a closed string");
                    text + mark + "<seen>\"" + rest
                })
            })
    }

    /// この側のフォルダの下にあるファイルすべて (lock ファイルも) と、その中身。
    fn files(&self) -> Files {
        fn walk(root: &Path, dir: &Path, found: &mut Files) {
            for entry in std::fs::read_dir(dir).expect("list").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, found);
                } else {
                    let name = path.strip_prefix(root).expect("inside").to_owned();
                    found.insert(name, std::fs::read(&path).expect("read"));
                }
            }
        }
        let mut found = Files::new();
        walk(&self.dir, &self.dir, &mut found);
        found
    }

    /// いまのファイルすべて。ただし、依頼の前 (`before`) にはなかった、`locked` の排他のためのファイルは数えない
    /// (失敗した依頼がディスクに残してよいのは、それだけ)。
    fn files_but_a_new_lock(&self, before: &Files, locked: &Path) -> Files {
        let name = locked.file_name().expect("file name").to_string_lossy();
        let lock = locked.with_file_name(format!(".{name}.lock"));
        let lock = lock.strip_prefix(&self.dir).expect("inside");
        let mut now = self.files();
        if !before.contains_key(lock) && now.get(lock).is_some_and(Vec::is_empty) {
            now.remove(lock);
        }
        now
    }
}

/// 文書の、どの側でも同じになるはずの中身 (場所は、側のフォルダから見たもの)。
type Snapshot = (Session, Generation, bool, Option<String>);

fn snapshot(side: &Side, document: &Document) -> Snapshot {
    (
        document.session().clone(),
        document.generation(),
        document.dirty(),
        document
            .path()
            .map(|path| side.neutral(&path.to_string_lossy())),
    )
}

/// 保存したら書かれる中身。
fn saved_form(session: &Session) -> Vec<u8> {
    aoto_file::format::encode(session)
        .expect("encode")
        .into_bytes()
}

fn cli(target: &[&str], arguments: &[String]) -> Cli {
    let words = std::iter::once("aoto")
        .chain(target.iter().copied())
        .chain(arguments.iter().map(String::as_str));
    Cli::try_parse_from(words).unwrap_or_else(|error| {
        panic!(
            "CLI が読めない書き方です: {arguments:?}\n{error}\n\
             crates/aoto-cli/src/parity.rs の arguments / command_arguments を、CLI の書き方に合わせてください。"
        )
    })
}

/// CLI の出力から、プロジェクトと revision だけを取り出す (再生の状態と通し番号は、起動中のアプリにしかない。
/// 文書の名前は、アプリとファイルで別のもの)。
fn saved_part(output: &str) -> serde_json::Value {
    let mut json: serde_json::Value = serde_json::from_str(output).expect("json");
    for key in [
        // 探したフォルダは、側ごとに別の場所。
        "asset_help",
        "asset_folder",
        "runtime",
        // クリップのエンベロープが動かしている値は、鳴っているあいだだけある (曲の線は、ファイルでも動かしている)。
        "driven",
        // 再生位置は、再生の状態 (ファイルでは、いつも曲の頭)。
        "playhead",
        "document",
        "sequence",
        "recovery",
        "recovery_bytes",
        "protection",
        "recovered",
        "path",
        "dirty",
        "job",
    ] {
        json[key].take();
    }
    json
}

/// 文書の名前の、出どころの部分 (アプリの起動ごと・ファイルごとに違う)。
fn origin(document: DocumentId) -> String {
    let name = document.to_string();
    name.split('.').next().expect("an origin").to_owned()
}

/// 出どころを、どの側でも同じ書き方にする (世代は残す)。
fn without_origin(text: &str, document: DocumentId) -> String {
    text.replace(&origin(document), "<origin>")
}

/// [`without_origin`] を通した文の中の、文書 `document` の名前を、どの側でも同じ書き方にする (世代も消す)。
fn without_document(text: &str, document: DocumentId) -> String {
    text.replace(
        &without_origin(&document.to_string(), document),
        "<document>",
    )
}

const FIX: &str =
    "状態を変える経路は aoto_app::App::execute だけです。CLI (crates/aoto-cli/src/main.rs) は \
    依頼を作って aoto_app::execute_on_file か起動中のアプリに渡すだけにし、ここで見つかった違いは \
    crates/aoto-app か、CLI の書き方 (parity.rs の arguments) を直してください。";

/// 同じ依頼を 3 通りに実行する台: 起動中のアプリへの `aoto --live`、手本の `App::execute`、
/// プロジェクトファイルへの `aoto --project`。どれも同じ中身 (デモ) から始め、別々のフォルダを使う。
struct Rig {
    live: LiveApp,
    live_side: Side,
    direct: App,
    direct_side: Side,
    file_side: Side,
    /// ファイルモードが書き換えているプロジェクトファイル。アプリが別のプロジェクトに替わるたびに、別のファイルにする。
    file: PathBuf,
    files_used: usize,
    _workspace: Workspace,
}

/// 前の起動が残した記録を `file` に置く: デモから始めて、テンポを 2 度変えたところで落ちた、まだ保存していなかった文書。
fn left_by_a_crash(file: &Path) {
    use aoto_file::recovery::{Entry, Journal, Origin};
    let session = Session::demo();
    let origin = Origin {
        path: None,
        base: None,
        saved: Some(session.position()),
    };
    let mut journal = Journal::create(&aoto_file::Disk, file, &origin, &session).expect("journal");
    for bpm in [101.0, 102.0] {
        let entry = Entry::Dispatch {
            command: Command::TempoSet { bpm },
            gesture: None,
        };
        journal.append(&aoto_file::Disk, &entry).expect("append");
    }
    // 最後に書いた時刻も一覧に出る。どの側の記録も、同じ時刻にそろえる。
    let written = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    std::fs::File::options()
        .write(true)
        .open(file)
        .and_then(|journal| journal.set_modified(written))
        .expect("the time of the last write");
}

/// テスト 1 回ぶんの作業フォルダ。
struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aoto-cli-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self { dir }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn start() -> Self {
        let workspace = Workspace::new();
        let side = |name: &str| Side::new(workspace.dir.join(name));
        let (live_side, direct_side, file_side) = (side("live"), side("direct"), side("file"));
        // どちらのアプリにも、前の起動が残した同じ記録が 2 つある (まだ保存していなかった文書の作業)。
        let recovery = |name: &str| {
            let dir = workspace.dir.join(name);
            // フォルダは、アプリが作るとおりに作る (この利用者だけのフォルダ。aoto のものだという印つき)。
            drop(App::with_recovery(Session::default(), &dir, |_| {}));
            for journal in &JOURNALS[..2] {
                left_by_a_crash(&dir.join(format!("{journal}.journal")));
            }
            dir
        };
        let app = recovering_app(&recovery("live-recovery"))
            .with_library(Ok(live_side.library()))
            .with_sounds(Ok(live_side.sounds()));
        let live = LiveApp::serving(workspace.dir.join("app.sock"), app);
        let direct = recovering_app(&recovery("direct-recovery"));
        let mut direct = direct
            .with_library(Ok(direct_side.library()))
            .with_sounds(Ok(direct_side.sounds()));

        let open = Request::Open {
            path: SEED.into(),
            expected: Expected::NOTHING,
        };
        let on_live = arguments(&live_side.resolve(&open));
        run_with(&cli(&["--live"], &on_live), &live.socket).expect("open");
        direct.execute(&direct_side.resolve(&open)).expect("open");
        let mut rig = Self {
            live,
            live_side,
            direct,
            direct_side,
            file: file_side.path(SEED),
            file_side,
            files_used: 0,
            _workspace: workspace,
        };
        rig.follow(Some(&open));
        rig
    }

    /// アプリが別のプロジェクトに替わったので、ファイルモードも別のファイルで続ける。
    /// 開いたのなら、アプリが開いたファイルの写し。新規なら、まだないファイル (空のプロジェクトとして読まれる)。
    /// アプリのメモリの中身は写さない: そろえ直すと、ファイルモードが書き損ねた履歴が隠れる。
    fn follow(&mut self, opened: Option<&Request>) {
        self.files_used += 1;
        self.file = self
            .file_side
            .path(&format!("project-{}.aoto", self.files_used));
        if let Some(Request::Open { path, .. }) = opened.map(|open| self.live_side.resolve(open)) {
            // 音声ファイルのフォルダも、プロジェクトと一緒に写す。
            let assets = |file: &Path| PathBuf::from(format!("{}.assets", file.display()));
            for entry in std::fs::read_dir(assets(&path))
                .into_iter()
                .flatten()
                .flatten()
            {
                let to = assets(&self.file);
                std::fs::create_dir_all(&to).expect("assets");
                std::fs::copy(entry.path(), to.join(entry.file_name())).expect("copy");
            }
            std::fs::copy(path, &self.file).expect("copy");
        }
    }

    /// ファイルモードのファイルの、いまの中身。まだなければ、空のプロジェクトを保存したときの中身。
    fn file_bytes(&self) -> Vec<u8> {
        std::fs::read(&self.file).unwrap_or_else(|_| saved_form(&Session::default()))
    }

    /// 依頼を 1 つ、3 通りに実行して比べる。返すのは、起動中のアプリで通ったかどうか。
    /// 依頼が「いまの文書」を前提にしていたら、それぞれの側の、いまの文書の名前にして実行する。
    fn step(&mut self, request: &Request) -> Result<bool, TestCaseError> {
        let _alone =
            matches!(request, Request::AssetPurge { .. }).then(super::tests::without_children);
        let live_document = self.live.app().document().id();
        let on_live = aim(&self.live_side.resolve(request), live_document);
        let arguments = arguments(&on_live);
        let on_app = cli(&["--live"], &arguments);

        // CLI が読むと、元の依頼に戻る。
        let read = super::request(&on_app, std::io::empty()).and_then(absolute_paths);
        prop_assert_eq!(
            &read.expect("request"),
            &on_live,
            "{:?}\n{}",
            arguments,
            FIX
        );

        // --live は、App::execute で直に実行したのと同じ。保存先は別々で、書いた中身は同じ。
        // (アプリの鍵は、1 つの文の中で 2 度取らない。)
        let view_before = self.live.app().view();
        let before = (
            self.live.app().document().clone(),
            self.direct.document().clone(),
            self.live_side.files(),
            view_before,
        );
        let neutral =
            |side: &Side, text: &str, document| without_origin(&side.neutral(text), document);
        let from_cli = run_with(&on_app, &self.live.socket)
            .map(|output| neutral(&self.live_side, &output, live_document))
            .map_err(|error| neutral(&self.live_side, &error.to_string(), live_document));
        let direct_document = self.direct.document().id();
        let on_direct = aim(&self.direct_side.resolve(request), direct_document);
        let expected = match aoto_app::response(&self.direct.execute(&on_direct)) {
            // 音声の依頼には、音声の答えだけを書き出す。
            Response::Ok(answer) if answer.audio.is_some() => {
                let output = serde_json::to_string_pretty(&answer.audio).expect("json");
                Ok(neutral(&self.direct_side, &output, direct_document))
            }
            // 書き出しには、その結果だけを書き出す。
            Response::Ok(answer) if answer.files.exported.is_some() => {
                let output = serde_json::to_string_pretty(&answer.files.exported).expect("json");
                Ok(neutral(&self.direct_side, &output, direct_document))
            }
            Response::Ok(answer) => {
                let shown = Answered::of(Shown::from(*answer));
                let output = serde_json::to_string_pretty(&shown).expect("json");
                Ok(neutral(&self.direct_side, &output, direct_document))
            }
            Response::Error(failure) => Err(neutral(
                &self.direct_side,
                &failure.to_string(),
                direct_document,
            )),
        };
        prop_assert_eq!(&from_cli, &expected, "aoto --live {:?}\n{}", arguments, FIX);
        let on_live_now = self.live.app().document().clone();
        prop_assert_eq!(
            snapshot(&self.live_side, &on_live_now),
            snapshot(&self.direct_side, self.direct.document()),
            "aoto --live {:?}\n{}",
            arguments,
            FIX
        );
        let live_files = self.live_side.files();
        prop_assert_eq!(
            &live_files,
            &self.direct_side.files(),
            "aoto --live {:?}: ディスクに書いた中身が違います\n{}",
            arguments,
            FIX
        );
        let live_view = self.live.app().view();
        let is_export = matches!(request, Request::Export { .. });
        let is_audio = matches!(
            request,
            Request::AudioStatus
                | Request::AudioDevices
                | Request::Meters
                | Request::AudioSet { .. }
                | Request::AudioRestart { .. }
                | Request::MidiStatus
                | Request::MidiSet { .. }
                | Request::MidiSend { .. }
                | Request::MidiLearn { .. }
                | Request::PadPlay { .. }
                | Request::ClipHear { .. }
                | Request::MonitorListen { .. }
                | Request::SoundPlay { .. }
                | Request::SoundStop
                | Request::MeterReset
                | Request::SoundPlaySet { .. }
        );
        if is_audio {
            // 音声の依頼は、通っても通らなくても、文書もディスクも変えない (設定は、プロジェクトにも履歴にも入らない)。
            prop_assert_eq!(&on_live_now, &before.0, "aoto --live {:?}", arguments);
            prop_assert_eq!(&live_files, &before.2, "aoto --live {:?}", arguments);
            let counted = from_cli.is_ok() && request.class() != RequestClass::Read;
            prop_assert_eq!(live_view.sequence, before.3.sequence + u64::from(counted));
            if let Ok(output) = &from_cli {
                let json: serde_json::Value = serde_json::from_str(output).expect("json");
                prop_assert!(json.get("status").is_some(), "{}", output);
                prop_assert!(json.get("project").is_none(), "{}", output);
            }
        } else if is_export && from_cli.is_ok() {
            // 書き出しは、文書も通し番号も変えない。
            prop_assert_eq!(&on_live_now, &before.0, "aoto --live {:?}", arguments);
            prop_assert_eq!(&live_view, &before.3, "aoto --live {:?}", arguments);
        } else if let Ok(output) = &from_cli {
            // CLI が書き出す文書の名前と通し番号は、アプリのいまのもの。
            let json: serde_json::Value = serde_json::from_str(output).expect("json");
            let document = without_origin(&live_view.document.to_string(), live_document);
            prop_assert_eq!(&json["document"], &serde_json::json!(document));
            prop_assert_eq!(&json["sequence"], &serde_json::json!(live_view.sequence));
        } else {
            // 失敗した依頼は、文書もディスクも、通し番号も変えない。
            prop_assert_eq!(&on_live_now, &before.0, "aoto --live {:?}", arguments);
            prop_assert_eq!(self.direct.document(), &before.1, "{:?}", arguments);
            // 増えてよいのは、保存しようとした場所の、排他のためのファイルだけ (競合で断られた保存も、排他は取る)。
            let unchanged = match (&on_live, before.0.path()) {
                (Request::AssetPurge { .. }, Some(open)) => {
                    self.live_side.files_but_a_new_lock(&before.2, open)
                }
                (Request::Save { path, .. }, open) => match path.as_deref().or(open) {
                    Some(target) => self.live_side.files_but_a_new_lock(&before.2, target),
                    None => live_files.clone(),
                },
                _ => live_files.clone(),
            };
            prop_assert_eq!(&unchanged, &before.2, "aoto --live {:?}", arguments);
            prop_assert_eq!(&live_view, &before.3, "aoto --live {:?}", arguments);
        }
        // 終える依頼が通ったアプリは、もう変更を受けない。続きの依頼を試すために、終えられなかったことにして戻す。
        self.live.app().resume();
        self.direct.resume();

        // ファイルモード。
        // 文書の名前は、ファイルの場所から決まるもの。前提は、起動中のアプリと同じように効く。
        let file_arg = self.file.to_string_lossy().into_owned();
        let file_document = aoto_app::file_document(&self.file);
        // 取り込むもとのファイルは、起動中のアプリと同じもの (ファイルモードの側には、保存したファイルがそろっていない)。
        let sources = match request {
            Request::AssetImport { .. }
            | Request::AssetsImport { .. }
            | Request::AssetLocate { .. }
            | Request::AssetCollect { .. } => &self.live_side,
            // 保存したファイルを、フォルダとして足そうとしたとき。
            Request::SoundFolderAdd { path, .. } if self.live_side.dir.join(path).is_file() => {
                &self.live_side
            }
            _ => &self.file_side,
        };
        let on_file = cli(
            &["--project", &file_arg],
            &self::arguments(&aim(&sources.resolve(request), file_document)),
        );
        let disk = self.file_side.files();
        let homes = self.file_side.homes();
        let from_file = run_in(&on_file, &self.live.socket, homes).map_err(|error| {
            let error = neutral(&self.file_side, &error.to_string(), file_document);
            let error = neutral(sources, &error, file_document);
            without_document(&error, file_document)
        });
        if is_audio {
            // 音声デバイスを持つのは、起動中のアプリだけ。
            let error = from_file
                .as_ref()
                .expect_err("ファイルに対して実行できてしまいました");
            prop_assert!(error.contains("--live"), "{:?}: {}", arguments, error);
        }
        if is_export {
            // どちらも、同じバイト列を書く。
            let written = |files: &Files| -> Files {
                let folder = Path::new(aoto_ipc::strategies::EXPORT_FOLDER);
                let out = Path::new(aoto_ipc::strategies::EXPORT_OUT);
                let own = files.iter();
                own.filter(|(name, _)| *name == out || name.starts_with(folder))
                    .map(|(name, bytes)| (name.clone(), bytes.clone()))
                    .collect()
            };
            if from_file.is_ok() {
                let from_file = written(&self.file_side.files());
                prop_assert!(!from_file.is_empty(), "{:?}", arguments);
                prop_assert!(from_file == written(&live_files), "{:?}", arguments);
            }
        } else if let Ok(output) = &from_file {
            let json: serde_json::Value = serde_json::from_str(output).expect("json");
            prop_assert_eq!(
                &json["document"],
                &serde_json::json!(file_document.to_string())
            );
            prop_assert!(json.get("sequence").is_none(), "ファイルに通し番号はない");
        }
        let from_cli = from_cli.map_err(|error| without_document(&error, live_document));
        match request.class() {
            // 音声の依頼は、上で確かめた。
            RequestClass::Read | RequestClass::Settings if is_audio => {}
            // どれが使われていないかは、起動中のアプリの、保存していない作業を見ないと決まらない。
            RequestClass::Read | RequestClass::Check
                if matches!(
                    request,
                    Request::AssetUnused
                        | Request::SampleOutline { .. }
                        | Request::JobStatus { .. }
                        | Request::TakeStatus { .. }
                        | Request::TakeList
                        // ファイルでは、何も鳴っていない。
                        | Request::Export {
                            order: ExportOrder {
                                what: ExportWhat::Playing { .. },
                                ..
                            }
                        }
                ) =>
            {
                let error = from_file
                    .as_ref()
                    .expect_err("ファイルに対して実行できてしまいました");
                prop_assert!(error.contains("--live"), "{:?}: {}", arguments, error);
            }
            RequestClass::Read
            | RequestClass::Check
            | RequestClass::Library
            | RequestClass::Command(CommandClass::Edit) => {
                prop_assert_eq!(
                    from_file
                        .as_deref()
                        .map(|output| self.file_side.neutral(&self.live_side.neutral(output)))
                        .map(|output| saved_part(&output)),
                    from_cli.as_deref().map(saved_part),
                    "aoto {:?}: ファイルに対する結果が、起動中のアプリに対する結果と違います\n{}",
                    arguments,
                    FIX
                );
            }
            RequestClass::Command(CommandClass::Runtime)
            | RequestClass::Document
            | RequestClass::Settings => {
                let error = from_file
                    .as_ref()
                    .expect_err("ファイルに対して実行できてしまいました");
                prop_assert!(error.contains("--live"), "{:?}: {}", arguments, error);
            }
        }
        if from_file.is_err() {
            // 失敗した依頼の前後で、ディスクは 1 バイトも変わらない (増えてよいのは、そのファイルの排他のためのファイルだけ)。
            prop_assert_eq!(
                self.file_side.files_but_a_new_lock(&disk, &self.file),
                disk,
                "aoto {:?}: 失敗したのに、ディスクのファイルが変わりました\n{}",
                arguments,
                FIX
            );
        }

        let passed = from_cli.is_ok();
        match request {
            Request::New { .. } if passed => self.follow(None),
            Request::Open { .. } if passed => self.follow(Some(request)),
            Request::Recover { .. } if passed => {
                // 取り戻した文書は、どのファイルにもまだない。ファイルモードは、その状態を保存したファイルから続ける。
                self.follow(None);
                std::fs::write(&self.file, saved_form(on_live_now.session())).expect("write");
            }
            Request::Save { .. } if passed => {
                // 保存は、続いていたジェスチャーを終える (保存した状態の上に、あとの編集をまとめない)。
                // ファイルモードには保存が無いので、比べる相手のファイルでも、同じに終えておく。
                if let Ok(mut session) = aoto_file::load(&self.file) {
                    session
                        .end_gesture_with(|sealed| {
                            aoto_file::save(&self.file, sealed, aoto_file::Belief::Unchecked)
                        })
                        .expect("save");
                }
                // 起動中のアプリが実際に書いたファイルも、ファイルモードのファイルと同じ中身。
                let saved = on_live_now.path().expect("saved somewhere");
                prop_assert_eq!(
                    std::fs::read(saved).expect("read"),
                    self.file_bytes(),
                    "aoto --live {:?}: 保存した中身が、ファイルモードで書いた中身と違います\n{}",
                    arguments,
                    FIX
                );
            }
            Request::Show
            | Request::AssetImport { .. }
            | Request::AssetsImport { .. }
            | Request::MidiRead { .. }
            | Request::MidiExport { .. }
            | Request::MidiImport { .. }
            | Request::Bounce { .. }
            | Request::ClipSlice { .. }
            | Request::AssetLocate { .. }
            | Request::AssetCollect { .. }
            | Request::JobStatus { .. }
            | Request::JobCancel { .. }
            | Request::AssetVerify
            | Request::AssetUnused
            | Request::SampleOutline { .. }
            | Request::ClipDetail { .. }
            | Request::LineDetail { .. }
            | Request::AssetPurge { .. }
            | Request::AssetRestore { .. }
            | Request::Dispatch { .. }
            | Request::Batch { .. }
            | Request::Touch { .. }
            | Request::New { .. }
            | Request::Open { .. }
            | Request::Save { .. }
            | Request::Recover { .. }
            | Request::RecoveryDiscard { .. }
            | Request::Quit { .. }
            | Request::AudioStatus
            | Request::AudioDevices
            | Request::Meters
            | Request::AudioSet { .. }
            | Request::AudioRestart { .. }
            | Request::MidiStatus
            | Request::MidiSet { .. }
            | Request::MidiSend { .. }
            | Request::MidiLearn { .. }
            | Request::PadPlay { .. }
            | Request::ClipHear { .. }
            | Request::MonitorListen { .. }
            | Request::SoundPlay { .. }
            | Request::SoundStop
            | Request::MeterReset
            | Request::SoundPlaySet { .. }
            | Request::RecordStart { .. }
            | Request::RecordStop { .. }
            | Request::SongRecordStart { .. }
            | Request::SongRecordStop { .. }
            | Request::SongRecordCancel { .. }
            | Request::TakeStatus { .. }
            | Request::TakeList
            | Request::TakeRecover { .. }
            | Request::TakeDiscard { .. }
            | Request::PresetSave { .. }
            | Request::PresetList
            | Request::SoundFolders
            | Request::SoundSearch { .. }
            | Request::SoundOutline { .. }
            | Request::Export { .. }
            | Request::PresetLoad { .. }
            | Request::PresetRename { .. }
            | Request::PresetDelete { .. }
            | Request::LibrarySet { .. }
            | Request::SoundFolderAdd { .. }
            | Request::SoundFolderRemove { .. }
            | Request::SoundScan { .. } => {}
        }
        // どの依頼のあとも (編集の直後も、失敗した依頼のあとも)、ファイルモードのファイルは、
        // 起動中のアプリがいま保存したら書く中身と 1 バイトも違わない。
        prop_assert_eq!(
            String::from_utf8_lossy(&self.file_bytes()).into_owned(),
            String::from_utf8_lossy(&saved_form(on_live_now.session())).into_owned(),
            "aoto {:?}: ファイルモードが書いた中身 (履歴を含む) が、起動中のアプリの中身と違います\n{}",
            arguments,
            FIX
        );
        Ok(passed)
    }
}

/// 依頼の variant (CLI のサブコマンドの名前)。保存は、場所を言うかどうかで分ける。
/// 名前は「それ以外」の腕がない `match` ([`command_arguments`]) から来るので、variant を足すと名前も増える。
fn variant(request: &Request) -> String {
    match request {
        Request::Show => "show".to_owned(),
        Request::Dispatch { command, .. } => command_arguments(command).remove(0),
        Request::Batch { .. } => "batch".to_owned(),
        Request::Touch { .. } => "touch".to_owned(),
        Request::New { .. } => "new".to_owned(),
        Request::Open { .. } => "open".to_owned(),
        Request::Save { path: None, .. } => "save".to_owned(),
        Request::Save { path: Some(_), .. } => "save <path>".to_owned(),
        Request::Recover { .. } => "recover".to_owned(),
        Request::AssetImport {
            into: Some(ImportTarget::Sliced { .. }),
            ..
        } => "sound-slice".to_owned(),
        Request::AssetImport { .. } => "asset-import".to_owned(),
        Request::AssetsImport { .. } => "assets-import".to_owned(),
        Request::Bounce { .. } => "bounce".to_owned(),
        Request::ClipSlice { .. } => "clip-slice".to_owned(),
        Request::MidiRead { .. } => "midi-read".to_owned(),
        Request::MidiExport { .. } => "midi-export".to_owned(),
        Request::MidiImport { .. } => "midi-import".to_owned(),
        Request::AssetLocate { replace: false, .. } => "asset-locate".to_owned(),
        Request::AssetLocate { replace: true, .. } => "asset-locate --replace".to_owned(),
        Request::JobStatus { .. } => "job-status".to_owned(),
        Request::JobCancel { .. } => "job-cancel".to_owned(),
        Request::RecordStart { .. } => "record-start".to_owned(),
        Request::RecordStop { .. } => "record-stop".to_owned(),
        Request::SongRecordStart { .. } => "song-record-start".to_owned(),
        Request::SongRecordStop { .. } => "song-record-stop".to_owned(),
        Request::SongRecordCancel { .. } => "song-record-cancel".to_owned(),
        Request::TakeStatus { .. } => "take-status".to_owned(),
        Request::TakeList => "take-list".to_owned(),
        Request::TakeRecover { .. } => "take-recover".to_owned(),
        Request::TakeDiscard { .. } => "take-discard".to_owned(),
        Request::PresetSave { .. } => "preset-save".to_owned(),
        Request::PresetList => "preset-list".to_owned(),
        Request::SoundFolders => "sound-folders".to_owned(),
        Request::SoundFolderAdd { .. } => "sound-folder-add".to_owned(),
        Request::SoundFolderRemove { .. } => "sound-folder-remove".to_owned(),
        Request::SoundScan { .. } => "sound-scan".to_owned(),
        Request::SoundSearch { .. } => "sound-search".to_owned(),
        Request::SoundOutline { .. } => "sound-outline".to_owned(),
        Request::Export { .. } => "render".to_owned(),
        Request::PresetLoad { .. } => "preset-load".to_owned(),
        Request::PresetRename { .. } => "preset-rename".to_owned(),
        Request::PresetDelete { .. } => "preset-delete".to_owned(),
        Request::LibrarySet { .. } => "library-set".to_owned(),
        Request::AssetVerify => "asset-verify".to_owned(),
        Request::AssetUnused => "asset-unused".to_owned(),
        Request::SampleOutline { .. } => "sample-outline".to_owned(),
        Request::ClipDetail { .. } => "clip-detail".to_owned(),
        Request::LineDetail { .. } => "line-detail".to_owned(),
        Request::AssetPurge { .. } => "asset-purge".to_owned(),
        Request::AssetRestore { .. } => "asset-restore".to_owned(),
        Request::AssetCollect { .. } => "asset-collect".to_owned(),
        Request::RecoveryDiscard { .. } => "recovery-discard".to_owned(),
        Request::Quit { discard: false, .. } => "quit".to_owned(),
        Request::Quit { discard: true, .. } => "quit --discard".to_owned(),
        Request::AudioStatus => "audio-status".to_owned(),
        Request::AudioDevices => "audio-devices".to_owned(),
        Request::Meters => "meters".to_owned(),
        Request::AudioSet { .. } => "audio-set".to_owned(),
        Request::AudioRestart { .. } => "audio-restart".to_owned(),
        Request::MidiStatus => "midi-status".to_owned(),
        Request::MidiSet { .. } => "midi-set".to_owned(),
        Request::MidiSend { .. } => "midi-send".to_owned(),
        Request::MidiLearn { .. } => "midi-learn".to_owned(),
        Request::PadPlay { .. } => "pad-play".to_owned(),
        Request::ClipHear { .. } => "clip-hear".to_owned(),
        Request::MonitorListen { .. } => "monitor-listen".to_owned(),
        Request::SoundPlay { .. } => "sound-play".to_owned(),
        Request::SoundStop => "sound-stop".to_owned(),
        Request::MeterReset => "meter-reset".to_owned(),
        Request::SoundPlaySet { .. } => "sound-play-set".to_owned(),
    }
}

/// 表に書く「`name` にいまある版を、確かめたうえで置き換える」の印。実行するときに、それぞれの側が、
/// 自分のフォルダのそのファイルの本物の指紋に置き換える ([`Side::what_is_in`])。
const WHAT_IS_IN: &str = "what is in ";

fn what_is_in(name: &str) -> FileIdentity {
    FileIdentity {
        bytes: 0,
        sha256: format!("{WHAT_IS_IN}{name}"),
    }
}

/// 依頼の名前の、いま並んでいるプリセットのしるし (側ごとに違うので、送る直前に本物にする)。
fn listed_now() -> PresetSeen {
    PresetSeen("listed-now".to_owned())
}

/// どのファイルのものでもない指紋。
fn another_version() -> FileIdentity {
    FileIdentity {
        bytes: 1,
        sha256: "0".repeat(64),
    }
}

/// 決まった依頼の並びと、それぞれが通るかどうか。どの variant も 1 度は通り、失敗する依頼も挟まる。
/// 空のプロジェクトから始めて、トラック 1・シーン 1・そのクリップとノートを作りながら進む。
fn table() -> Vec<(Request, bool)> {
    fn last<T: ValueEnum>(values: &[T]) -> T {
        values.last().cloned().expect("a value")
    }
    let here = Expected {
        document: Some(CURRENT_DOCUMENT),
        revision: None,
    };
    let elsewhere = Expected {
        document: Some(ANOTHER_DOCUMENT),
        revision: None,
    };
    let ok = |command| (dispatch(command), true);
    let no = |command| (dispatch(command), false);
    let (track, scene, clip, note) = (1.into(), 1.into(), 1.into(), 1.into());
    let (loops, at) = (4.into(), ClipRef::from(1));
    let save_with = |name: Option<&str>, overwrite| Request::Save {
        path: name.map(PathBuf::from),
        overwrite,
        expected: Expected::NOTHING,
    };
    let save = |name: Option<&str>| save_with(name, None);
    let [untitled, spare, missing] = JOURNALS;
    let recover = |journal, force| Request::Recover {
        journal,
        force,
        expected: Expected::NOTHING,
    };
    let discard = |journal| Request::RecoveryDiscard {
        journal,
        expected: Expected::NOTHING,
    };
    let open = |name: &str| Request::Open {
        path: name.into(),
        expected: Expected::NOTHING,
    };
    let bass = || Command::TrackAdd {
        name: "Bass".to_owned(),
    };
    let note_add = || Command::NoteAdd {
        track,
        scene: clip,
        pitch: 60,
        start: 0.0,
        length: 1.0,
        velocity: 100,
    };
    let scene_add = || Command::SceneAdd {
        name: "S".to_owned(),
    };
    let clip_set = || Command::ClipSet {
        track,
        scene: 1.into(),
        name: "C".to_owned(),
    };
    let audio_set = |change| Request::audio_set(change);
    vec![
        (new(), true),
        (save(None), false),
        (Request::Show, true),
        // トラックの音を新しいトラックにする。曲には何もないので、曲は断られる。
        (Request::dispatch(scene_add()), true),
        (Request::dispatch(bass()), true),
        (Request::dispatch(clip_set()), true),
        (Request::dispatch(note_add()), true),
        (bounce(BounceWhat::Song), false),
        (bounce(BOUNCED), true),
        // 切れるのは、オーディオクリップだけ。
        (slice(SliceBy::Grid { beats: 1.0 }, false), false),
        (new(), true),
        // オーディオクリップを切る。音は読み込んでいないので、打音の頭では切れない。
        (Request::dispatch(scene_add()), true),
        (
            Request::dispatch(Command::AssetAdd {
                source: Box::new(nowhere()),
            }),
            true,
        ),
        (
            Request::dispatch(Command::AudioTrackAdd {
                name: "Loops".to_owned(),
            }),
            true,
        ),
        (
            Request::dispatch(Command::ClipSetAudio {
                track,
                scene: 1.into(),
                asset: 1.into(),
                name: None,
            }),
            true,
        ),
        (slice(SliceBy::Hits, false), false),
        (slice(SliceBy::Grid { beats: 0.5 }, true), true),
        (hear_part(1, 90), true),
        (hear_part(90, 90), false),
        (slice(SliceBy::Grid { beats: 0.5 }, false), true),
        (slice(SliceBy::At { frames: vec![5, 3] }, false), true),
        (new(), true),
        // 音声の依頼。設定は、書いた項目だけが変わる。受け付けない組み合わせと、空の変更は断られる。
        (Request::AudioStatus, true),
        (Request::AudioDevices, true),
        (Request::Meters, true),
        (audio_set(AudioChange::default()), false),
        (
            audio_set(AudioChange {
                device: Some(DeviceChoice::Id(AUDIO_DEVICES[1].to_owned())),
                sample_rate: Some(RateChoice::Hz(96_000)),
                buffer: Some(BufferChoice::Frames(256)),
                pair: Some("3/4".parse().expect("pair")),
                input: aoto_ipc::InputChange {
                    device: Some(DeviceChoice::Id("mock:mic".to_owned())),
                    channels: Some("1/2".parse().expect("input")),
                    offset_frames: Some(-32),
                },
            }),
            true,
        ),
        (
            audio_set(AudioChange {
                pair: Some("5/6".parse().expect("pair")),
                ..AudioChange::default()
            }),
            false,
        ),
        (
            audio_set(AudioChange {
                device: Some(DeviceChoice::Id(AUDIO_DEVICES[2].to_owned())),
                ..AudioChange::default()
            }),
            false,
        ),
        (
            audio_set(AudioChange {
                sample_rate: Some(RateChoice::Hz(7)),
                ..AudioChange::default()
            }),
            false,
        ),
        (
            audio_set(AudioChange {
                device: Some(DeviceChoice::Default),
                sample_rate: Some(RateChoice::Default),
                buffer: Some(BufferChoice::Default),
                pair: Some(aoto_ipc::ChannelPair::FIRST),
                input: aoto_ipc::InputChange::default(),
            }),
            true,
        ),
        (Request::audio_restart(), true),
        (Request::AudioStatus, true),
        // MIDI の依頼。つながっていない入力と、読めないバイト列は断られる。
        (Request::MidiStatus, true),
        (
            Request::midi_set(MidiInputs::Only(vec![MIDI_PORTS[1].to_owned()])),
            true,
        ),
        (
            Request::midi_set(MidiInputs::Only(vec![MIDI_PORTS[2].to_owned()])),
            false,
        ),
        (Request::midi_set(MidiInputs::Only(Vec::new())), true),
        (Request::midi_set(MidiInputs::All), true),
        (Request::midi_send(vec![0x90, 60, 100, 0x80, 60, 0]), true),
        (Request::midi_send(vec![0x90, 60]), false),
        (Request::midi_learn(Some(MapTargetRef::MasterVolume)), true),
        (
            Request::midi_learn(Some(MapTargetRef::TrackMute { track: 99.into() })),
            false,
        ),
        (Request::midi_learn(None), true),
        (
            Request::MonitorListen {
                listening: false,
                turn: None,
                expected: Expected::NOTHING,
            },
            true,
        ),
        (
            Request::SoundPlay {
                path: KICK.into(),
                seen: None,
                over: true,
            },
            true,
        ),
        (Request::SoundStop, true),
        (Request::MeterReset, true),
        (
            Request::SoundPlaySet {
                change: PreviewChange {
                    level_db: Some(-20),
                    on_choosing: Some(true),
                },
            },
            true,
        ),
        // 何を見て頼んだかのない「聞き始める」は、通さない。
        (
            Request::MonitorListen {
                listening: true,
                turn: Some(0),
                expected: Expected::NOTHING,
            },
            false,
        ),
        (
            Request::MidiLearn {
                target: None,
                only: Some(7),
                expected: Expected::NOTHING,
            },
            true,
        ),
        // 割り当て。同じ組と、値へのノートは断られる。
        (map("1/cc/7", "master_volume"), true),
        (map("1/cc/7", "master_volume"), false),
        (map("10/note/36", "master_volume"), false),
        (map("10/note/36/101", "play_stop"), true),
        (
            dispatch(Command::MappingSetSource {
                mapping: 2.into(),
                source: "10/note/37".parse().expect("source"),
            }),
            true,
        ),
        (
            dispatch(Command::MappingSetRange {
                mapping: 1.into(),
                from: 0.0,
                to: -12.0,
            }),
            true,
        ),
        (dispatch(Command::MappingRemove { mapping: 2.into() }), true),
        // 音声ファイル。まだ保存していないので、復旧用の記録の隣に置かれる。
        (import(KICK), true),
        (import("garbage.aoto"), false),
        (import("no-such-folder/c.wav"), false),
        (locate(1, KICK, false), true),
        (locate(1, HAT, false), false),
        (locate(1, HAT, true), true),
        (locate(2, HAT, true), false),
        (Request::AssetVerify, true),
        (Request::AssetUnused, true),
        // この側は、音を読み込まない (読み込んだ音の絵は `the_outline_of_a_loaded_sound_is_printed`)。
        (
            Request::SampleOutline {
                asset: 1.into(),
                part: None,
            },
            false,
        ),
        (
            Request::ClipDetail {
                track: 1.into(),
                scene: 99.into(),
            },
            false,
        ),
        // 仕事は、始めたコマンドが終わりまで待つ。だから、次のコマンドのときには、進んでいるものはない。
        (Request::JobCancel { job: None }, false),
        (Request::JobStatus { job: some_job() }, false),
        ok(Command::AssetRemove { asset: 1.into() }),
        no(Command::AssetRemove { asset: 1.into() }),
        ok(Command::AssetAdd {
            source: Box::new(nowhere()),
        }),
        ok(Command::AssetReplace {
            asset: 1.into(),
            source: Box::new(nowhere()),
        }),
        no(Command::AssetReplace {
            asset: 2.into(),
            source: Box::new(nowhere()),
        }),
        ok(Command::AssetRemove { asset: 1.into() }),
        (purge(), true),
        (expecting(purge(), elsewhere), false),
        (restore(None), true),
        (restore(Some("quarantine-2000-01-01")), false),
        (collect(FOUND), true),
        (collect("no-such-folder"), false),
        ok(bass()),
        // サンプラーの音。
        ok(Command::AssetAdd {
            source: Box::new(nowhere()),
        }),
        ok(Command::TrackSetSample {
            track,
            asset: 1.into(),
        }),
        no(Command::TrackSetSample {
            track,
            asset: 2.into(),
        }),
        // 使っている音声ファイルは、外すまで消せない。
        no(Command::AssetRemove { asset: 1.into() }),
        ok(Command::TrackClearSample { track }),
        // ドラムのパッド。
        ok(Command::PadAdd {
            track,
            note: 38,
            asset: Some(1.into()),
            low: None,
            high: None,
            name: None,
        }),
        ok(Command::PadAdd {
            track,
            note: 36,
            asset: None,
            low: Some(1),
            high: Some(80),
            name: Some("-soft kick".to_owned()),
        }),
        no(Command::PadAdd {
            track,
            note: 36,
            asset: None,
            low: Some(80),
            high: None,
            name: None,
        }),
        ok(Command::PadSetKeys {
            track,
            pad: 1.into(),
            note: 40,
            low: None,
            high: Some(127),
        }),
        ok(Command::PadSetKeys {
            track,
            pad: 1.into(),
            note: 41,
            low: None,
            high: None,
        }),
        ok(Command::PadRename {
            track,
            pad: 2.into(),
            name: "kick".to_owned(),
        }),
        // やめるだけなら、ラックがなくても通る。
        ok(Command::PadSetChain {
            track,
            pad: 2.into(),
            chain: None,
        }),
        no(Command::PadSetChain {
            track,
            pad: 2.into(),
            chain: Some(9.into()),
        }),
        ok(Command::PadSetSample {
            track,
            pad: 2.into(),
            asset: Some(1.into()),
        }),
        (pad_play(track, 2, 100), true),
        (pad_play(track, 2, 128), false),
        ok(Command::PadSetSample {
            track,
            pad: 2.into(),
            asset: None,
        }),
        // 音のないパッド。
        (pad_play(track, 2, 100), false),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: aoto_core::PadRef::Position(2).into(),
            param: ParamId::PadPan,
            value: (-0.5).into(),
        }),
        no(Command::DeviceSetParam {
            track: track.into(),
            device: aoto_core::PadRef::Position(3).into(),
            param: ParamId::PadPan,
            value: (-0.5).into(),
        }),
        ok(Command::PadRemove {
            track,
            pad: 2.into(),
        }),
        ok(Command::PadsClear { track }),
        no(Command::PadRemove {
            track,
            pad: 1.into(),
        }),
        ok(Command::AssetRemove { asset: 1.into() }),
        no(Command::Redo),
        ok(Command::TrackRename {
            track,
            name: "Sub".to_owned(),
        }),
        ok(Command::tune(track, ParamId::GainDb, -3.0)),
        ok(Command::tune(track, ParamId::DriveDb, 6.0)),
        ok(Command::tune(
            track,
            ParamId::Instrument,
            last(Instrument::value_variants()),
        )),
        ok(Command::tune(
            track,
            ParamId::Distortion,
            last(Distortion::value_variants()),
        )),
        ok(Command::tune(track, ParamId::CrushBits, 8)),
        ok(Command::tune(track, ParamId::CrushRateHz, 8000.0)),
        ok(Command::tune(
            track,
            ParamId::Filter,
            last(Filter::value_variants()),
        )),
        ok(Command::tune(track, ParamId::CutoffHz, 800.0)),
        ok(Command::tune(track, ParamId::Resonance, 0.5)),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Filter,
            chain: None,
        }),
        ok(Command::DeviceMove {
            track: track.into(),
            device: 2.into(),
            position: 6,
            chain: None,
        }),
        ok(Command::DeviceSetBypass {
            track: track.into(),
            device: 6.into(),
            bypassed: true,
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 6.into(),
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Eq,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 2.into(),
            param: ParamId::EqLowCut,
            value: BandSwitch::Enabled.into(),
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 2.into(),
            param: ParamId::EqBell1Db,
            value: (-7.5).into(),
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Saturator,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 2.into(),
            param: ParamId::SatShape,
            value: SatShape::Diode.into(),
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        }),
        no(Command::DeviceRemove {
            track: track.into(),
            device: 1.into(),
        }),
        // 音源の前だけに入る、ノートのデバイス。
        no(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Chord,
            chain: None,
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 1,
            kind: DeviceKind::Arpeggiator,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 1.into(),
            param: ParamId::ArpStyle,
            value: ArpStyle::Random.into(),
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 1,
            kind: DeviceKind::Scale,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 1.into(),
            param: ParamId::ScaleRoot,
            value: ScaleRoot::FSharp.into(),
        }),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: 1.into(),
            param: ParamId::ScaleType,
            value: ScaleType::WholeTone.into(),
        }),
        ok(Command::DeviceMove {
            track: track.into(),
            device: 1.into(),
            position: 2,
            chain: None,
        }),
        no(Command::DeviceMove {
            track: track.into(),
            device: 1.into(),
            position: 3,
            chain: None,
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 1.into(),
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 1.into(),
        }),
        no(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Scale,
            chain: None,
        }),
        ok(Command::TrackSetMix {
            track,
            param: MixParam::VolumeDb,
            value: -6.0,
        }),
        ok(Command::TrackSetMix {
            track,
            param: MixParam::Pan,
            value: -0.5,
        }),
        no(Command::TrackSetMix {
            track,
            param: MixParam::Pan,
            value: 1.5,
        }),
        ok(Command::TrackSetMute { track, muted: true }),
        ok(Command::TrackSetSolo {
            track,
            soloed: true,
        }),
        ok(Command::TrackSetArm { track, armed: true }),
        no(Command::TrackSetMonitor {
            track,
            monitor: aoto_core::Monitor::In,
        }),
        ok(Command::ReturnAdd {
            name: "Room".to_owned(),
        }),
        ok(Command::GroupAdd {
            name: "Drums".to_owned(),
        }),
        ok(Command::TrackSetOutput {
            track,
            group: Some(3.into()),
        }),
        no(Command::TrackSetOutput {
            track: 3.into(),
            group: Some(3.into()),
        }),
        ok(Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Compressor,
            chain: None,
        }),
        no(Command::DeviceSetKey {
            track: track.into(),
            device: 2.into(),
            source: Some(track),
        }),
        ok(Command::DeviceSetKey {
            track: track.into(),
            device: 2.into(),
            source: Some(2.into()),
        }),
        ok(Command::DeviceSetKey {
            track: track.into(),
            device: 2.into(),
            source: None,
        }),
        ok(Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        }),
        ok(Command::SendSet {
            track,
            to: 2.into(),
            level_db: -6.0,
        }),
        ok(Command::SendSetPre {
            track,
            to: 2.into(),
            pre: true,
        }),
        no(Command::SendSet {
            track,
            to: 3.into(),
            level_db: 0.0,
        }),
        ok(Command::SendRemove {
            track,
            to: 2.into(),
        }),
        ok(Command::TrackSetOutput { track, group: None }),
        ok(Command::MasterSetVolume { volume_db: -3.0 }),
        no(Command::MasterSetVolume { volume_db: 7.0 }),
        ok(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Limiter,
            chain: None,
        }),
        ok(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Compressor,
            chain: None,
        }),
        no(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Instrument,
            chain: None,
        }),
        ok(Command::DeviceSetParam {
            track: Host::Master,
            device: 2.into(),
            param: ParamId::LimCeilingDb,
            value: (-1.0).into(),
        }),
        ok(Command::DeviceSetKey {
            track: Host::Master,
            device: 1.into(),
            source: Some(track),
        }),
        ok(Command::DeviceMove {
            track: Host::Master,
            device: 1.into(),
            position: 2,
            chain: None,
        }),
        ok(Command::DeviceSetBypass {
            track: Host::Master,
            device: 2.into(),
            bypassed: true,
        }),
        ok(Command::DeviceRemove {
            track: Host::Master,
            device: 2.into(),
        }),
        no(Command::DeviceRemove {
            track: Host::Master,
            device: 2.into(),
        }),
        ok(Command::SceneAdd {
            name: "Intro".to_owned(),
        }),
        ok(Command::ClipSet {
            track,
            scene,
            name: "A".to_owned(),
        }),
        (
            Request::ClipDetail {
                track: 1.into(),
                scene: 1.into(),
            },
            true,
        ),
        ok(Command::ClipSetLength {
            track,
            scene: clip,
            beats: 8.0,
        }),
        ok(note_add()),
        ok(Command::NoteMove {
            track,
            scene: clip,
            note,
            pitch: 62,
            start: 1.0,
        }),
        ok(Command::NoteSetLength {
            track,
            scene: clip,
            note,
            length: 2.0,
        }),
        ok(Command::NoteSetVelocity {
            track,
            scene: clip,
            note,
            velocity: 90,
        }),
        ok(Command::NoteRemove {
            track,
            scene: clip,
            note,
        }),
        ok(note_add()),
        // いくつものノートをまとめて。番号と ID を混ぜても、すべてでも。
        ok(note_add()),
        ok(Command::NotesMove {
            track,
            scene: clip,
            notes: "1,2".parse().expect("notes"),
            beats: 1.5,
            pitch: -12,
        }),
        no(Command::NotesMove {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: -2.0,
            pitch: 0,
        }),
        ok(Command::NotesStretch {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: -0.25,
        }),
        no(Command::NotesStretch {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: -1.0,
        }),
        ok(Command::NotesVelocity {
            track,
            scene: clip,
            notes: NotesRef::All,
            by: -20,
        }),
        no(Command::NotesVelocity {
            track,
            scene: clip,
            notes: NotesRef::All,
            by: 100,
        }),
        no(Command::NotesRemove {
            track,
            scene: clip,
            notes: "1,1".parse().expect("notes"),
        }),
        ok(Command::NotesRemove {
            track,
            scene: clip,
            notes: "2".parse().expect("notes"),
        }),
        // 残りは 1 つ。隣に写し、2 つ足し、寄せる。
        ok(Command::NotesCopy {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: 1.0,
            pitch: 7,
        }),
        no(Command::NotesCopy {
            track,
            scene: clip,
            notes: NotesRef::All,
            beats: 99.0,
            pitch: 0,
        }),
        ok(Command::NotesAdd {
            track,
            scene: clip,
            notes: ["60:0.1:0.5", "62:0.6:0.5:90"]
                .map(|own| own.parse().expect("note"))
                .into(),
        }),
        no(Command::NotesAdd {
            track,
            scene: clip,
            notes: Vec::new(),
        }),
        ok(Command::NotesQuantize {
            track,
            scene: clip,
            notes: NotesRef::All,
            grid: QuantizeGrid::EighthTriplet,
            amount: 0.5,
            ends: true,
        }),
        no(Command::NotesQuantize {
            track,
            scene: clip,
            notes: NotesRef::All,
            grid: QuantizeGrid::Sixteenth,
            amount: 1.5,
            ends: false,
        }),
        ok(Command::NotesClear { track, scene: clip }),
        no(Command::NotesRemove {
            track,
            scene: clip,
            notes: NotesRef::All,
        }),
        // MIDI ファイル。足したトラックごと戻す。
        (
            Request::MidiRead {
                path: PathBuf::from(TUNE),
            },
            true,
        ),
        ok(Command::TrackAdd {
            name: "Tune".to_owned(),
        }),
        (midi_import(1, Some(2)), false),
        (midi_import(2, None), false),
        (midi_import(1, Some(1)), true),
        (midi_import(1, None), false),
        (
            midi_export(MidiWhat::Clip {
                track: 4.into(),
                scene: aoto_core::ClipRef::from(1),
            }),
            true,
        ),
        (
            midi_export(MidiWhat::Clip {
                track: 4.into(),
                scene: aoto_core::ClipRef::from(2),
            }),
            false,
        ),
        ok(Command::Undo),
        (midi_import(1, None), true),
        ok(Command::Undo),
        ok(Command::Undo),
        // オーディオクリップ。足したトラックごと消して、はじめに戻す。
        ok(Command::AssetAdd {
            source: Box::new(nowhere()),
        }),
        ok(Command::AudioTrackAdd {
            name: "Loops".to_owned(),
        }),
        // 行き先つき。Undo 1 回で、どれも元に戻る。
        (import_into(HAT, new_track(1)), true),
        ok(Command::Undo),
        (import_into(HAT, new_track(99)), false),
        (
            import_into(HAT, sliced(1, SliceBy::At { frames: vec![10] })),
            true,
        ),
        ok(Command::Undo),
        (
            import_into(HAT, sliced(1, SliceBy::Grid { beats: 0.0 })),
            false,
        ),
        // 打音のない音。
        (import_into(HAT, sliced(1, SliceBy::Hits)), false),
        (import_into(HAT, sampler(1)), true),
        ok(Command::Undo),
        (import_into(HAT, sampler(99)), false),
        // まとめて。Undo 1 回で、どれも元に戻る。
        (together(&[HAT, HAT], None), true),
        ok(Command::Undo),
        (together(&[HAT], Some(down(loops))), true),
        ok(Command::Undo),
        (together(&[HAT, HAT], Some(up(36))), true),
        ok(Command::Undo),
        (together(&[HAT, TUNE], None), false),
        (together(&[HAT, HAT], Some(up(127))), false),
        ok(Command::TrackSetMonitor {
            track: loops,
            monitor: aoto_core::Monitor::Auto,
        }),
        ok(Command::ClipSetAudio {
            track: loops,
            scene: 1.into(),
            asset: 1.into(),
            name: Some("Break".to_owned()),
        }),
        no(Command::ClipSetAudio {
            track: loops,
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        }),
        ok(Command::ClipSetRegion {
            track: loops,
            scene: at,
            start: 1,
            end: 3,
        }),
        no(Command::ClipSetRegion {
            track: loops,
            scene: at,
            start: 1,
            end: 1_000_000,
        }),
        ok(Command::ClipSetStart {
            track: loops,
            scene: at,
            frame: 2,
        }),
        no(Command::ClipSetStart {
            track: loops,
            scene: at,
            frame: 1_000_000,
        }),
        ok(Command::ClipSetLoop {
            track: loops,
            scene: at,
            start: 0,
            end: 2,
        }),
        no(Command::ClipSetLoop {
            track: loops,
            scene: at,
            start: 2,
            end: 2,
        }),
        ok(Command::ClipSetLoopEnabled {
            track: loops,
            scene: at,
            enabled: true,
        }),
        ok(Command::ClipSetSound {
            track: loops,
            scene: at,
            param: ClipParam::Transpose,
            value: -12.0,
        }),
        no(Command::ClipSetSound {
            track: loops,
            scene: at,
            param: ClipParam::Transpose,
            value: 49.0,
        }),
        no(Command::ClipSetWarp {
            track: loops,
            scene: at,
            enabled: true,
        }),
        // 鳴らす区間は 2 フレームしかない。
        ok(Command::ClipSetWarpBars {
            track: loops,
            scene: at,
            bars: 0.000_02,
        }),
        ok(Command::ClipSetWarpTempo {
            track: loops,
            scene: at,
            bpm: 100.0,
        }),
        ok(Command::ClipScaleWarp {
            track: loops,
            scene: at,
            by: aoto_core::WarpScale::Double,
        }),
        ok(Command::WarpMarkerAdd {
            track: loops,
            scene: at,
            frame: 2,
            beat: None,
        }),
        ok(Command::WarpMarkerMove {
            track: loops,
            scene: at,
            marker: 1,
            frame: 0,
            beat: -0.000_1,
        }),
        no(Command::WarpMarkerMove {
            track: loops,
            scene: at,
            marker: 1,
            frame: 2,
            beat: -0.000_1,
        }),
        ok(Command::WarpMarkerRemove {
            track: loops,
            scene: at,
            marker: 2,
        }),
        no(Command::WarpMarkerRemove {
            track: loops,
            scene: at,
            marker: 1,
        }),
        ok(Command::ClipSetWarp {
            track: loops,
            scene: at,
            enabled: false,
        }),
        no(Command::NotesClear {
            track: loops,
            scene: at,
        }),
        no(Command::AssetRemove { asset: 1.into() }),
        ok(Command::TrackRemove { track: loops }),
        ok(Command::AssetRemove { asset: 1.into() }),
        ok(Command::ClipLaunch { track, scene: clip }),
        (export(ExportWhat::Playing { bars: 0.02 }), true),
        ok(Command::SceneLaunch { scene }),
        ok(Command::TrackStop { track }),
        ok(Command::TrackStopNow { track }),
        ok(Command::ArrangeReturn {
            track: Some(track),
            now: false,
        }),
        ok(Command::ArrangeReturn {
            track: None,
            now: true,
        }),
        ok(Command::LaunchSetQuantize {
            quantize: LaunchQuantize::Quarter,
        }),
        ok(Command::LaunchSetEmptySlots {
            empty_slots: EmptySlots::Leave,
        }),
        ok(Command::ClipSetLaunchMode {
            track,
            scene: clip,
            mode: LaunchMode::Toggle,
        }),
        ok(Command::ClipSetLaunchQuantize {
            track,
            scene: clip,
            quantize: Some(LaunchQuantize::EightBars),
        }),
        ok(Command::ClipSetLaunchQuantize {
            track,
            scene: clip,
            quantize: None,
        }),
        ok(Command::ClipSetFollow {
            track,
            scene: clip,
            count: 4,
            unit: FollowUnit::Bars,
            a: FollowDeed::Clip { clip },
            chance_a: 70,
            b: FollowDeed::Previous,
            chance_b: 30,
        }),
        no(Command::ClipSetFollow {
            track,
            scene: clip,
            count: 0,
            unit: FollowUnit::Loops,
            a: FollowDeed::Next,
            chance_a: 100,
            b: FollowDeed::Nothing,
            chance_b: 0,
        }),
        ok(Command::ClipClearFollow { track, scene: clip }),
        ok(envelope_set("track_mix/volume_db", "0:-12 2:0:hold 9:-3")),
        no(envelope_set("track_mix/volume_db", "2:0 1:0")),
        no(envelope_set("device_param/1/instrument", "0:kick:hold")),
        ok(song_line(1.into(), "0:-12 2000:0:hold")),
        no(song_line(1.into(), "")),
        ok(song_line(HostRef::Master, "0:0 64:-60")),
        (
            Request::LineDetail {
                track: HostRef::Master,
                target: "track_mix/volume_db".parse().expect("target"),
            },
            true,
        ),
        no(Command::EnvelopeSet {
            track: HostRef::Master,
            scene: LineHome::Song,
            target: "track_mix/pan".parse().expect("target"),
            points: vec!["0:0".parse().expect("point")],
        }),
        ok(Command::EnvelopeSetPoint {
            track: track.into(),
            scene: LineHome::Song,
            target: "track_mix/volume_db".parse().expect("target"),
            point: "1:-3".parse().expect("point"),
        }),
        ok(Command::EnvelopeMovePoint {
            track: track.into(),
            scene: LineHome::Song,
            target: "track_mix/volume_db".parse().expect("target"),
            point: 1,
            beat: 3.0,
            value: aoto_core::ParamValue::Number(-6.0),
        }),
        (line_detail("track_mix/volume_db"), true),
        (line_detail("track_mix/pan"), false),
        ok(Command::EnvelopeRemovePoint {
            track: track.into(),
            scene: LineHome::Song,
            target: "track_mix/volume_db".parse().expect("target"),
            point: 1,
        }),
        ok(Command::EnvelopeClear {
            track: track.into(),
            scene: LineHome::Song,
            target: "track_mix/volume_db".parse().expect("target"),
        }),
        ok(Command::EnvelopeSetPoint {
            track: track.into(),
            scene: clip.into(),
            target: "track_mix/pan".parse().expect("target"),
            point: "1:-0.5".parse().expect("point"),
        }),
        ok(Command::EnvelopeMovePoint {
            track: track.into(),
            scene: clip.into(),
            target: "track_mix/volume_db".parse().expect("target"),
            point: 1,
            beat: 3.0,
            value: aoto_core::ParamValue::Number(-6.0),
        }),
        ok(Command::EnvelopeRemovePoint {
            track: track.into(),
            scene: clip.into(),
            target: "track_mix/volume_db".parse().expect("target"),
            point: 1,
        }),
        ok(Command::EnvelopeClear {
            track: track.into(),
            scene: clip.into(),
            target: "track_mix/volume_db".parse().expect("target"),
        }),
        ok(Command::LfoAdd {
            track,
            shape: aoto_core::LfoShape::SawDown,
            rate: aoto_core::LfoRate::Beats(0.25),
        }),
        no(Command::LfoAdd {
            track,
            shape: aoto_core::LfoShape::Sine,
            rate: aoto_core::LfoRate::Hz(200.0),
        }),
        // ラック: 作り、チェーンを足し、混ぜ方を変え、ほどけないうちは断り、ほどく。もう 1 度作って、デバイスごと消す。
        ok(Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Gain,
            chain: None,
        }),
        ok(Command::RackGroup {
            track: Host::Master,
            first: 1.into(),
            last: 1.into(),
        }),
        ok(Command::RackChainAdd {
            track: Host::Master,
            rack: 1.into(),
            name: Some("Wet side".to_owned()),
        }),
        ok(Command::RackChainAdd {
            track: Host::Master,
            rack: 1.into(),
            name: None,
        }),
        ok(Command::RackChainRename {
            track: Host::Master,
            rack: 1.into(),
            chain: 3.into(),
            name: "Dry".to_owned(),
        }),
        ok(Command::RackChainSetGain {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
            gain_db: -6.5,
        }),
        ok(Command::RackChainSetMute {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
            muted: false,
        }),
        // マクロ: 足し、名前を変え、先を足し、範囲を替え、外し、消す。
        ok(Command::MacroAdd {
            track: Host::Master,
            rack: 1.into(),
            name: Some("Wet side".to_owned()),
        }),
        ok(Command::MacroAdd {
            track: Host::Master,
            rack: 1.into(),
            name: None,
        }),
        ok(Command::MacroRename {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            name: "Push".to_owned(),
        }),
        ok(Command::MacroMap {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
            from: Some(-12.5),
            to: Some(6.0),
        }),
        ok(Command::MacroMap {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
            from: None,
            to: Some(-20.0),
        }),
        no(Command::MacroMap {
            track: Host::Master,
            r#macro: "1.2".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
            from: None,
            to: None,
        }),
        no(Command::MacroMap {
            track: Host::Master,
            r#macro: "id:1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
            from: None,
            to: None,
        }),
        ok(Command::MacroSet {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            value: 0.25,
        }),
        no(Command::MacroSet {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            value: -0.5,
        }),
        ok(Command::MacroUnmap {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
        }),
        no(Command::MacroUnmap {
            track: Host::Master,
            r#macro: "1.1".parse().expect("macro"),
            device: 1.into(),
            param: ParamId::GainDb,
        }),
        ok(Command::MacroRemove {
            track: Host::Master,
            r#macro: "1.2".parse().expect("macro"),
        }),
        no(Command::RackUngroup {
            track: Host::Master,
            rack: 1.into(),
        }),
        // まるごと動かす。
        ok(Command::RackMove {
            track: Host::Master,
            rack: 1.into(),
            position: 1,
        }),
        no(Command::RackMove {
            track: Host::Master,
            rack: 1.into(),
            position: 20,
        }),
        // 挿す、チェーンをまたぐ、外へ出す。最後の 1 つは出せない。書かなければ、いまのチェーンから出ない。
        ok(Command::DeviceInsert {
            track: Host::Master,
            position: 2,
            kind: DeviceKind::Gain,
            chain: Some(within(1, 2)),
        }),
        ok(Command::DeviceMove {
            track: Host::Master,
            device: 2.into(),
            position: 2,
            chain: Some(within(1, 3)),
        }),
        no(Command::DeviceMove {
            track: Host::Master,
            device: 2.into(),
            position: 1,
            chain: None,
        }),
        ok(Command::DeviceMove {
            track: Host::Master,
            device: 2.into(),
            position: 2,
            chain: Some(ChainPlace::OUTSIDE),
        }),
        no(Command::DeviceMove {
            track: Host::Master,
            device: 1.into(),
            position: 1,
            chain: Some(ChainPlace::OUTSIDE),
        }),
        ok(Command::DeviceRemove {
            track: Host::Master,
            device: 2.into(),
        }),
        ok(Command::RackChainDuplicate {
            track: Host::Master,
            rack: 1.into(),
            chain: 1.into(),
        }),
        no(Command::RackChainDuplicate {
            track: Host::Master,
            rack: 1.into(),
            chain: 9.into(),
        }),
        ok(Command::RackChainRemove {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
        }),
        ok(Command::RackChainRemove {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
        }),
        no(Command::RackChainRemove {
            track: Host::Master,
            rack: 1.into(),
            chain: 1.into(),
        }),
        ok(Command::RackChainRemove {
            track: Host::Master,
            rack: 1.into(),
            chain: 2.into(),
        }),
        ok(Command::RackUngroup {
            track: Host::Master,
            rack: 1.into(),
        }),
        ok(Command::RackGroup {
            track: Host::Master,
            first: 1.into(),
            last: 1.into(),
        }),
        ok(Command::RackRemove {
            track: Host::Master,
            rack: 1.into(),
        }),
        ok(Command::Undo),
        ok(Command::Undo),
        ok(Command::LfoSetShape {
            track,
            lfo: 1.into(),
            shape: aoto_core::LfoShape::SampleHold,
        }),
        ok(Command::LfoSetRate {
            track,
            lfo: 1.into(),
            rate: aoto_core::LfoRate::Hz(0.5),
        }),
        ok(Command::LfoSetPhase {
            track,
            lfo: 1.into(),
            phase: 0.25,
        }),
        ok(Command::LfoSetSeed {
            track,
            lfo: 1.into(),
            seed: 7,
        }),
        ok(Command::LfoSetDepth {
            track,
            lfo: 1.into(),
            target: "track_mix/pan".parse().expect("target"),
            depth: -0.5,
        }),
        no(Command::LfoSetDepth {
            track,
            lfo: 1.into(),
            target: "device_param/1/instrument".parse().expect("target"),
            depth: 0.5,
        }),
        ok(Command::LfoClearTarget {
            track,
            lfo: 1.into(),
            target: "track_mix/pan".parse().expect("target"),
        }),
        ok(Command::LfoRemove {
            track,
            lfo: 1.into(),
        }),
        // 下のスロットへ写し、移し、もとへ戻す。下にシーンが無ければ、複製できない。
        no(Command::ClipDuplicate { track, scene: clip }),
        ok(Command::SceneAdd {
            name: "Below".to_owned(),
        }),
        ok(Command::ClipDuplicate { track, scene: clip }),
        no(Command::ClipCopy {
            track,
            scene: clip,
            to_track: track,
            to_scene: 2.into(),
        }),
        ok(Command::ClipClear {
            track,
            scene: 2.into(),
        }),
        ok(Command::ClipCopy {
            track,
            scene: clip,
            to_track: track,
            to_scene: 2.into(),
        }),
        no(Command::ClipMove {
            track,
            scene: clip,
            to_track: track,
            to_scene: 2.into(),
        }),
        ok(Command::ClipClear {
            track,
            scene: 2.into(),
        }),
        ok(Command::ClipMove {
            track,
            scene: clip,
            to_track: track,
            to_scene: 2.into(),
        }),
        ok(Command::ClipMove {
            track,
            scene: 2.into(),
            to_track: track,
            to_scene: 1.into(),
        }),
        // シーンを挿し、名前を変え、動かして戻し、複製し、写しと挿したものを消す。並びの外には置けない。
        ok(Command::SceneInsert {
            position: 2,
            name: "Between".to_owned(),
        }),
        no(Command::SceneInsert {
            position: 9,
            name: "Nowhere".to_owned(),
        }),
        ok(Command::SceneRename {
            scene: 2.into(),
            name: "Bridge".to_owned(),
        }),
        ok(Command::SceneMove {
            scene: 2.into(),
            position: 1,
        }),
        ok(Command::SceneMove {
            scene: 1.into(),
            position: 2,
        }),
        no(Command::SceneMove {
            scene: 1.into(),
            position: 0,
        }),
        ok(Command::SceneSetFollow {
            scene: 1.into(),
            count: 8,
            unit: SceneFollowUnit::Bars,
            a: SceneDeed::Scene { scene: 2.into() },
            chance_a: 70,
            b: SceneDeed::Next,
            chance_b: 30,
        }),
        no(Command::SceneSetFollow {
            scene: 1.into(),
            count: 8,
            unit: SceneFollowUnit::Beats,
            a: SceneDeed::Scene { scene: 9.into() },
            chance_a: 100,
            b: SceneDeed::Nothing,
            chance_b: 0,
        }),
        ok(Command::SceneClearFollow { scene: 1.into() }),
        ok(Command::SceneDuplicate { scene: 1.into() }),
        ok(Command::SceneRemove { scene: 2.into() }),
        ok(Command::SceneRemove { scene: 2.into() }),
        no(Command::SceneRemove { scene: 9.into() }),
        // トラックを複製し、写しを先頭へ動かして戻し、写しを消す。並びの外には置けない。
        ok(Command::TrackDuplicate { track: 1.into() }),
        ok(Command::TrackMove {
            track: 2.into(),
            position: 1,
        }),
        ok(Command::TrackMove {
            track: 1.into(),
            position: 2,
        }),
        no(Command::TrackMove {
            track: 1.into(),
            position: 0,
        }),
        ok(Command::TrackRemove { track: 2.into() }),
        no(Command::TrackDuplicate { track: 60.into() }),
        // 曲に置き、上書きで分け、動かし、縮め、分け、消す。
        ok(Command::ArrangeAdd {
            track,
            scene: clip,
            start: 0.0.into(),
            length: Some(16.0),
        }),
        ok(Command::ArrangeAdd {
            track,
            scene: clip,
            start: aoto_core::SongPosition::Bar {
                bar: 2,
                beat: 1,
                tick: 0,
            },
            length: None,
        }),
        no(Command::ArrangeAdd {
            track,
            scene: clip,
            start: 0.0.into(),
            length: Some(0.01),
        }),
        ok(Command::ArrangeMove {
            track,
            placement: 3.into(),
            start: 20.0.into(),
            to_track: None,
        }),
        no(Command::ArrangeMove {
            track,
            placement: 3.into(),
            start: 20.0.into(),
            to_track: Some(99.into()),
        }),
        ok(Command::ArrangeTrim {
            track,
            placement: 3.into(),
            start: 18.5.into(),
            end: 24.0.into(),
        }),
        no(Command::ArrangeTrim {
            track,
            placement: 9.into(),
            start: 0.0.into(),
            end: 1.0.into(),
        }),
        ok(Command::ArrangeSplit {
            track,
            placement: 3.into(),
            at: 20.0.into(),
        }),
        no(Command::ArrangeSplit {
            track,
            placement: 1.into(),
            at: 9.0.into(),
        }),
        ok(Command::ArrangeDuplicate {
            track,
            placement: 1.into(),
            at: None,
        }),
        ok(Command::ArrangeDuplicate {
            track,
            placement: 1.into(),
            at: Some(aoto_core::SongPosition::Bar {
                bar: 20,
                beat: 1,
                tick: 0,
            }),
        }),
        no(Command::ArrangeDuplicate {
            track,
            placement: 99.into(),
            at: None,
        }),
        ok(Command::ArrangeOffset {
            track,
            placement: 1.into(),
            beats: 1.5,
        }),
        no(Command::ArrangeOffset {
            track,
            placement: 1.into(),
            beats: -1.0,
        }),
        ok(Command::ArrangeScene {
            scene: 1.into(),
            start: 100.0.into(),
            length: None,
            rests: false,
        }),
        ok(Command::ArrangeScene {
            scene: 1.into(),
            start: 104.0.into(),
            length: Some(2.5),
            rests: true,
        }),
        no(Command::ArrangeScene {
            scene: 99.into(),
            start: 0.0.into(),
            length: Some(4.0),
            rests: true,
        }),
        ok(Command::ArrangeRemove {
            track,
            placement: 1.into(),
        }),
        ok(Command::PlacementsMove {
            placements: PlacementsRef::All,
            beats: 1.5,
            tracks: 0,
        }),
        no(Command::PlacementsMove {
            placements: PlacementsRef::All,
            beats: -1000.0,
            tracks: 0,
        }),
        ok(Command::PlacementsCopy {
            placements: PlacementsRef::All,
            beats: 200.0,
            tracks: 0,
        }),
        no(Command::PlacementsCopy {
            placements: PlacementsRef::These(vec![ClipId::from_number(9_999)]),
            beats: 0.0,
            tracks: -1,
        }),
        no(Command::PlacementsRemove {
            placements: PlacementsRef::These(Vec::new()),
        }),
        ok(Command::PlacementsRemove {
            placements: PlacementsRef::All,
        }),
        no(Command::ArrangeRemove {
            track,
            placement: 99.into(),
        }),
        ok(Command::FollowSetSeed { seed: 7 }),
        ok(Command::EnvelopeArm { armed: true }),
        ok(Command::EnvelopeArm { armed: false }),
        ok(Command::EnvelopeResume {
            scope: ResumeScope::All,
        }),
        ok(Command::EnvelopeResume {
            scope: ResumeScope::Track {
                track: Host::Track(track),
            },
        }),
        ok(Command::EnvelopeResume {
            scope: ResumeScope::Track {
                track: Host::Master,
            },
        }),
        ok(Command::EnvelopeResume {
            scope: ResumeScope::Value {
                track: Host::Track(track),
                target: "track_mix/pan".parse().expect("target"),
            },
        }),
        no(Command::EnvelopeResume {
            scope: ResumeScope::Track { track: 99.into() },
        }),
        no(Command::SceneLaunch { scene: 99.into() }),
        ok(Command::TransportStop),
        ok(Command::TransportToggle),
        ok(Command::TransportToggle),
        ok(Command::TransportSeek {
            position: aoto_core::SongPosition::Bar {
                bar: 3,
                beat: 2,
                tick: 240,
            },
        }),
        ok(Command::TransportStart),
        ok(Command::TransportSeek {
            position: 6.5.into(),
        }),
        no(Command::TransportSeek {
            position: (-1.0).into(),
        }),
        ok(Command::TimeSignatureSet {
            numerator: 7,
            denominator: 8,
        }),
        no(Command::TimeSignatureSet {
            numerator: 4,
            denominator: 3,
        }),
        ok(Command::LoopSet {
            start: aoto_core::SongPosition::Bar {
                bar: 2,
                beat: 1,
                tick: 0,
            },
            end: 12.0.into(),
        }),
        no(Command::LoopSet {
            start: 4.0.into(),
            end: 4.0.into(),
        }),
        ok(Command::LoopSetEnabled { enabled: true }),
        ok(Command::PunchSet {
            start: 1.0.into(),
            end: 2.5.into(),
        }),
        ok(Command::PunchSetEnabled { enabled: true }),
        ok(Command::MetronomeSetEnabled { enabled: true }),
        ok(Command::MetronomeSetLevel { db: -6.0 }),
        no(Command::MetronomeSetLevel { db: 7.0 }),
        ok(Command::CountInSet { bars: 2 }),
        no(Command::CountInSet { bars: 9 }),
        ok(Command::TempoSet { bpm: 140.0 }),
        (
            Request::Dispatch {
                command: Command::TempoSet { bpm: 150.0 },
                expected: Expected::revision(0.into()),
                gesture: None,
            },
            false,
        ),
        // いまの文書を前提にした編集は通り、別の文書を前提にしたものは通らない。
        (
            expecting(dispatch(Command::TempoSet { bpm: 139.0 }), here),
            true,
        ),
        (
            expecting(dispatch(Command::TempoSet { bpm: 138.0 }), elsewhere),
            false,
        ),
        (
            expecting(batch(vec![Command::TempoSet { bpm: 137.0 }]), here),
            true,
        ),
        (
            expecting(batch(vec![Command::TempoSet { bpm: 136.0 }]), elsewhere),
            false,
        ),
        (
            expecting(dispatch(Command::SceneLaunch { scene }), here),
            true,
        ),
        (
            expecting(dispatch(Command::SceneLaunch { scene }), elsewhere),
            false,
        ),
        ok(Command::TempoSet { bpm: 140.0 }),
        ok(Command::Undo),
        ok(Command::Redo),
        // 同じ合言葉で続けた書き換えは 1 段にまとまり、Undo 1 回で両方戻る。
        (gesture(Command::TempoSet { bpm: 141.0 }, "tempo"), true),
        (gesture(Command::TempoSet { bpm: 142.0 }, "tempo"), true),
        ok(Command::Undo),
        (gesture(Command::Undo, "tempo"), false),
        (gesture(Command::TempoSet { bpm: 143.0 }, ""), false),
        // まとめて実行する。途中で通らないコマンドがあれば、何も変わらない。
        (
            batch(vec![
                Command::TempoSet { bpm: 144.0 },
                note_add(),
                Command::tune(track, ParamId::GainDb, -9.5),
            ]),
            true,
        ),
        (
            batch(vec![
                Command::TempoSet { bpm: 145.0 },
                Command::TrackRemove { track: 99.into() },
            ]),
            false,
        ),
        (batch(vec![Command::Undo]), false),
        // 手で動かせるのは、つまみだけ。同じつまみは 1 度だけ。
        (
            touch(HandGrip::Held, vec![Command::TempoSet { bpm: 135.0 }], 0),
            false,
        ),
        (touch(HandGrip::Held, vec![pan(0.5), pan(-0.5)], 0), false),
        (touch(HandGrip::Held, vec![pan(-0.25)], 0), true),
        (
            touch(HandGrip::Released { at: 5 }, vec![pan(0.25)], 1),
            true,
        ),
        (touch(HandGrip::Loose, vec![pan(0.0)], 2), false),
        (touch(HandGrip::Released { at: 5 }, Vec::new(), 0), true),
        (batch(Vec::new()), false),
        ok(Command::Undo),
        ok(Command::ClipClear { track, scene: clip }),
        ok(bass()),
        ok(Command::TrackRemove { track: 2.into() }),
        no(Command::TrackRemove { track: 99.into() }),
        (expecting(save(Some("a.aoto")), elsewhere), false),
        (save(Some("a.aoto")), true),
        ok(Command::TempoSet { bpm: 150.0 }),
        (expecting(save(None), elsewhere), false),
        (expecting(save(None), here), true),
        (save(None), true),
        (save(Some("no-such-folder/c.aoto")), false),
        (open("missing.aoto"), false),
        (open("garbage.aoto"), false),
        // 見ていない文書は、捨てない。
        (expecting(open("a.aoto"), elsewhere), false),
        (expecting(new(), elsewhere), false),
        (expecting(new(), Expected::revision(0.into())), false),
        (expecting(open("a.aoto"), here), true),
        (open("a.aoto"), true),
        // 開き直しても、履歴は続いている。
        ok(Command::Undo),
        // プリセット。ライブラリはどの側にもあり、はじめは空。
        (Request::PresetList, true),
        ok(Command::DeviceInsert {
            track: 2.into(),
            position: 1,
            kind: DeviceKind::Gain,
            chain: None,
        }),
        (preset_save("Bass", 2.into(), None, false), true),
        (preset_save("Bass", 1.into(), None, false), false),
        (preset_save("bass", 1.into(), None, true), false),
        (preset_save("Bass", 2.into(), Some(1), true), true),
        (preset_save("../out", 2.into(), None, false), false),
        (preset_save("-dash", HostRef::Master, None, false), true),
        (preset_load("Bass", 1.into(), None), true),
        (
            preset_load("factory:Deep Kick", HostRef::Master, None),
            false,
        ),
        (
            preset_load("factory:Wide Room", HostRef::Master, Some(1)),
            true,
        ),
        (preset_load("factory:Wide Room", 1.into(), Some(1)), false),
        (preset_load("nothing", 1.into(), None), false),
        ok(Command::Undo),
        ok(Command::Undo),
        // ラック 1 つ。保存し、足し、足したものと入れ替える。
        ok(Command::RackGroup {
            track: 2.into(),
            first: 1.into(),
            last: 1.into(),
        }),
        (rack_save("Rack", 1), true),
        (rack_save("Rack 2", 2), false),
        (rack_load(None, None), true),
        (rack_load(Some(2), None), true),
        (rack_load(None, Some(2)), true),
        (rack_load(None, Some(4)), false),
        ok(Command::Undo),
        ok(Command::Undo),
        ok(Command::Undo),
        ok(Command::Undo),
        (preset_delete("Rack"), true),
        (
            Request::PresetRename {
                from: "Bass".to_owned(),
                seen: listed_now(),
                to: "Low".to_owned(),
                expected: here,
            },
            true,
        ),
        (preset_delete("low"), false),
        (preset_delete("Low"), true),
        (preset_delete("factory:Wide Room"), false),
        (Request::PresetList, true),
        (library_set(Some("a")), true),
        (library_set(Some("no/where")), false),
        (library_set(None), true),
        // 音のフォルダ。はじめは何もなく、足しただけでは調べない。
        (Request::SoundFolders, true),
        (sound_search("", None), true),
        (sound_folder(true, SOUNDS), true),
        (sound_folder(true, SOUNDS), false),
        (sound_folder(true, "no-such-folder"), false),
        (sound_folder(true, KICK), false),
        (sound_search("", None), true),
        (sound_scan(), true),
        (expecting(sound_scan(), elsewhere), false),
        (Request::SoundFolders, true),
        (sound_search("", None), true),
        (sound_search("DEEP hat", None), true),
        (sound_search("", Some("listed-now")), true),
        (sound_search("hat", Some("listed-now")), false),
        (sound_search("", Some("0")), false),
        (sound_outline("0"), false),
        (export(ExportWhat::SONG), false),
        (export(launched(9)), false),
        (export(launched(1)), true),
        (sound_outline("listed-now"), true),
        // 2 度めは、控えてあるもの。
        (sound_outline("listed-now"), true),
        (sound_import("listed-now"), true),
        (sound_import("0"), false),
        ok(Command::Undo),
        (sound_folder(false, KICK), false),
        (sound_folder(false, SOUNDS), true),
        (sound_folder(false, SOUNDS), false),
        (sound_search("", Some("listed-now")), false),
        // 終える: 保存していない変更があれば、捨てると書いたときだけ。見ていない文書の変更は、書いてあっても捨てない。
        (quit(false), false),
        // 録音とテイク。このアプリに入力はないので、録音は断られ、テイクもない (通る録音は、デスクトップのテスト)。
        (record_start(1, 1), false),
        // 音を鳴らしていないこのアプリでは、演奏も録れない (通るのは、デスクトップのテスト)。
        (
            Request::SongRecordStart {
                expected: Expected::NOTHING,
            },
            false,
        ),
        (
            Request::SongRecordStop {
                turn: None,
                expected: Expected::NOTHING,
            },
            false,
        ),
        (
            Request::SongRecordCancel {
                turn: None,
                expected: Expected::NOTHING,
            },
            false,
        ),
        (record_stop(None), false),
        (record_stop(Some("0123456789abcdef.1")), false),
        (Request::TakeList, true),
        (take_status("0123456789abcdef.1"), false),
        (take_recover("0123456789abcdef.1", 1, 1), false),
        (take_discard("0123456789abcdef.1"), false),
        (take_discard("../elsewhere"), false),
        (expecting(quit(true), elsewhere), false),
        (expecting(quit(true), here), true),
        (expecting(new(), here), true),
        (new(), true),
        (quit(false), true),
        // 別の文書のファイルへの保存は、黙っては上書きしない。置き換えるのは、確かめた版の指紋を添えたときだけ
        // (別の版の指紋では、通らない)。
        ok(Command::TempoSet { bpm: 151.0 }),
        (save(Some("a.aoto")), false),
        (save_with(Some("a.aoto"), Some(another_version())), false),
        (save_with(Some("a.aoto"), Some(what_is_in("a.aoto"))), true),
        (save_with(None, Some(what_is_in("a.aoto"))), true),
        // 前の起動が残した、保存していない作業。ない名前は断る。捨てたものは、もうない。
        (recover(missing, true), false),
        (discard(missing), false),
        (expecting(recover(untitled, false), elsewhere), false),
        (recover(untitled, false), true),
        (recover(untitled, false), false),
        ok(Command::Undo),
        (expecting(discard(spare), elsewhere), false),
        (discard(spare), true),
        (discard(spare), false),
    ]
}

fn sound_folder(add: bool, path: &str) -> Request {
    let (path, expected) = (path.into(), Expected::NOTHING);
    if add {
        Request::SoundFolderAdd { path, expected }
    } else {
        Request::SoundFolderRemove { path, expected }
    }
}

fn sound_scan() -> Request {
    Request::SoundScan {
        expected: Expected::NOTHING,
    }
}

fn sound_search(words: &str, after: Option<&str>) -> Request {
    Request::SoundSearch {
        query: SoundQuery {
            words: words.to_owned(),
            ..SoundQuery::default()
        },
        limit: Some(1),
        after: after.map(|after| SoundCursor(after.to_owned())),
    }
}

const BOUNCED: BounceWhat = BounceWhat::Clip {
    scene: aoto_core::Ref::Position(1),
    turns: 2,
    settled: true,
};

fn bounce(what: BounceWhat) -> Request {
    Request::Bounce {
        order: BounceOrder {
            track: 1.into(),
            what,
            replace: false,
            sample_rate: Some(8_000),
        },
        expected: Expected::NOTHING,
    }
}

fn slice(by: SliceBy, dry_run: bool) -> Request {
    Request::ClipSlice {
        order: SliceOrder {
            track: 1.into(),
            scene: 1.into(),
            by,
            dry_run,
        },
        expected: Expected::NOTHING,
    }
}

fn launched(scene: usize) -> ExportWhat {
    ExportWhat::Launched {
        scene: Some(scene.into()),
        clips: Vec::new(),
        bars: 0.02,
    }
}

fn export(what: ExportWhat) -> Request {
    Request::Export {
        order: ExportOrder {
            out: aoto_ipc::strategies::EXPORT_OUT.into(),
            what,
            tail: ExportTail::NONE,
            click: false,
            seed: None,
            sample_rate: 8_000,
            format: ExportFormat::I24,
            stems: false,
            normalize: None,
            lufs: None,
            true_peak: None,
            dither: false,
        },
    }
}

fn sound_outline(seen: &str) -> Request {
    Request::SoundOutline {
        path: Path::new(SOUNDS).join(SOUND),
        seen: SoundSeen(seen.to_owned()),
    }
}

fn sound_import(seen: &str) -> Request {
    Request::AssetImport {
        path: Path::new(SOUNDS).join(SOUND),
        into: None,
        seen: Some(SoundSeen(seen.to_owned())),
        expected: Expected::NOTHING,
    }
}

fn some_job() -> aoto_ipc::JobId {
    "0000000000000001.0".parse().expect("a job id")
}

fn quit(discard: bool) -> Request {
    Request::Quit {
        discard,
        expected: Expected::NOTHING,
    }
}

fn slot(track: usize, scene: usize) -> SlotRef {
    SlotRef {
        track: track.into(),
        scene: scene.into(),
    }
}

fn preset_save(name: &str, track: HostRef, device: Option<usize>, overwrite: bool) -> Request {
    Request::PresetSave {
        name: name.to_owned(),
        track,
        device: device.map(Into::into),
        rack: None,
        overwrite: overwrite.then(listed_now),
        expected: Expected::NOTHING,
    }
}

fn preset_load(name: &str, track: HostRef, position: Option<usize>) -> Request {
    Request::PresetLoad {
        name: name.to_owned(),
        track,
        position,
        replaces: None,
        expected: Expected::NOTHING,
        chain: None,
        replaces_rack: None,
    }
}

/// トラック 2 の `rack` 番めのラックを保存する。
fn rack_save(name: &str, rack: usize) -> Request {
    let mut request = preset_save(name, 2.into(), None, false);
    if let Request::PresetSave { rack: own, .. } = &mut request {
        *own = Some(rack.into());
    }
    request
}

/// 保存したラックを、トラック 2 の `position` に入れるか、`replaces` 番めのラックと入れ替える。
fn rack_load(position: Option<usize>, replaces: Option<usize>) -> Request {
    let mut request = preset_load("Rack", 2.into(), position);
    if let Request::PresetLoad { replaces_rack, .. } = &mut request {
        *replaces_rack = replaces.map(Into::into);
    }
    request
}

fn preset_delete(name: &str) -> Request {
    Request::PresetDelete {
        name: name.to_owned(),
        seen: listed_now(),
        expected: Expected::NOTHING,
    }
}

fn library_set(folder: Option<&str>) -> Request {
    Request::LibrarySet {
        folder: folder.map(Into::into),
        expected: Expected::NOTHING,
    }
}

fn record_start(track: usize, scene: usize) -> Request {
    Request::RecordStart {
        slot: slot(track, scene),
        expected: Expected::NOTHING,
    }
}

fn record_stop(take: Option<&str>) -> Request {
    Request::RecordStop {
        take: take.map(str::to_owned),
        expected: Expected::NOTHING,
    }
}

fn take_status(take: &str) -> Request {
    Request::TakeStatus {
        take: take.to_owned(),
    }
}

fn take_recover(take: &str, track: usize, scene: usize) -> Request {
    Request::TakeRecover {
        take: take.to_owned(),
        slot: slot(track, scene),
        expected: Expected::NOTHING,
    }
}

fn take_discard(take: &str) -> Request {
    Request::TakeDiscard {
        take: take.to_owned(),
        expected: Expected::NOTHING,
    }
}

fn midi_export(what: MidiWhat) -> Request {
    Request::MidiExport {
        order: MidiExportOrder {
            out: PathBuf::from(TUNE_OUT),
            what,
        },
    }
}

/// [`TUNE`] を、足したトラック (4) のシーン 1 に置く。
fn midi_import(from: usize, channel: Option<u8>) -> Request {
    Request::MidiImport {
        order: MidiOrder {
            path: PathBuf::from(TUNE),
            from,
            channel,
            track: 4.into(),
            scene: 1.into(),
        },
        expected: Expected::NOTHING,
    }
}

/// [`slice`] と同じクリップの音の、一部を聞く。
fn hear_part(start: u64, end: u64) -> Request {
    let Request::ClipSlice { order, .. } = slice(SliceBy::Hits, false) else {
        panic!("slice は、clip_slice を作る");
    };
    Request::ClipHear {
        track: order.track,
        scene: order.scene,
        start,
        end,
        over: false,
        expected: Expected::NOTHING,
    }
}

fn pad_play(track: aoto_core::TrackRef, pad: usize, velocity: u8) -> Request {
    Request::PadPlay {
        track,
        pad: pad.into(),
        velocity,
        expected: Expected::NOTHING,
    }
}

fn import(name: &str) -> Request {
    Request::AssetImport {
        path: name.into(),
        into: None,
        seen: None,
        expected: Expected::NOTHING,
    }
}

fn import_into(name: &str, into: ImportTarget) -> Request {
    Request::AssetImport {
        path: name.into(),
        into: Some(into),
        seen: None,
        expected: Expected::NOTHING,
    }
}

fn together(names: &[&str], into: Option<Spread>) -> Request {
    Request::AssetsImport {
        order: SeveralOrder {
            files: names.iter().map(PathBuf::from).collect(),
            into,
        },
        expected: Expected::NOTHING,
    }
}

const fn down(track: TrackRef) -> Spread {
    Spread::Slots {
        track,
        scene: aoto_core::Ref::Position(1),
    }
}

const fn up(note: u8) -> Spread {
    Spread::Pads {
        track: aoto_core::Ref::Position(1),
        note,
    }
}

fn new_track(scene: usize) -> ImportTarget {
    ImportTarget::NewAudioTrack {
        scene: scene.into(),
    }
}

fn sliced(scene: usize, by: SliceBy) -> ImportTarget {
    ImportTarget::Sliced {
        scene: scene.into(),
        by,
    }
}

fn sampler(track: usize) -> ImportTarget {
    ImportTarget::Sampler {
        track: track.into(),
    }
}

fn locate(asset: usize, name: &str, replace: bool) -> Request {
    Request::AssetLocate {
        asset: asset.into(),
        path: name.into(),
        replace,
        expected: Expected::NOTHING,
    }
}

/// 見つかったアセットのフォルダ (中は空)。
const FOUND: &str = "found.assets";

fn collect(folder: &str) -> Request {
    Request::AssetCollect {
        folder: folder.into(),
        expected: Expected::NOTHING,
    }
}

fn restore(folder: Option<&str>) -> Request {
    Request::AssetRestore {
        folder: folder.map(str::to_owned),
        expected: Expected::NOTHING,
    }
}

fn purge() -> Request {
    Request::AssetPurge {
        expected: Expected::NOTHING,
    }
}

/// どのファイルの中身でもない、音声ファイルへの参照。
fn nowhere() -> aoto_core::AssetSource {
    aoto_core::AssetSource {
        name: "- gone.wav".to_owned(),
        content: aoto_core::Identity::from_digest(100, [9; 32]),
        channels: 2,
        sample_rate: 44_100,
        frames: 14,
    }
}

/// トラック 1 の最初のクリップの、エンベロープを置く。
fn envelope_set(target: &str, points: &str) -> Command {
    let points = points.split(' ').map(|own| own.parse().expect("point"));
    Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: target.parse().expect("target"),
        points: points.collect(),
    }
}

fn line_detail(target: &str) -> Request {
    Request::LineDetail {
        track: 1.into(),
        target: target.parse().expect("target"),
    }
}

/// 曲の時間の、音量の線を置く。
fn song_line(track: HostRef, points: &str) -> Command {
    let points = points.split_whitespace();
    Command::EnvelopeSet {
        track,
        scene: LineHome::Song,
        target: "track_mix/volume_db".parse().expect("target"),
        points: points.map(|own| own.parse().expect("point")).collect(),
    }
}

/// 割り当てを足す。
fn map(source: &str, target: &str) -> Request {
    dispatch(Command::MappingAdd {
        source: source.parse().expect("source"),
        target: target.parse().expect("target"),
    })
}

fn new() -> Request {
    Request::New {
        expected: Expected::NOTHING,
    }
}

/// 同じ依頼に、前提を付ける。
fn expecting(mut request: Request, expected: Expected) -> Request {
    match &mut request {
        Request::Show
        | Request::JobStatus { .. }
        | Request::JobCancel { .. }
        | Request::AssetVerify
        | Request::AssetUnused
        | Request::SampleOutline { .. }
        | Request::ClipDetail { .. }
        | Request::LineDetail { .. }
        | Request::AudioStatus
        | Request::AudioDevices
        | Request::Meters
        | Request::AudioSet { .. }
        | Request::AudioRestart { .. }
        | Request::MidiStatus
        | Request::MidiSet { .. }
        | Request::TakeStatus { .. }
        | Request::TakeList
        | Request::MidiRead { .. }
        | Request::MidiExport { .. }
        | Request::PresetList
        | Request::SoundFolders
        | Request::SoundSearch { .. }
        | Request::SoundOutline { .. }
        | Request::Export { .. }
        | Request::SoundPlay { .. }
        | Request::SoundStop
        | Request::MeterReset
        | Request::SoundPlaySet { .. }
        | Request::MidiSend { .. } => panic!("show と音声の依頼に前提は付かない"),
        Request::Dispatch { expected: slot, .. }
        | Request::Batch { expected: slot, .. }
        | Request::Touch { expected: slot, .. }
        | Request::MidiLearn { expected: slot, .. }
        | Request::PadPlay { expected: slot, .. }
        | Request::ClipHear { expected: slot, .. }
        | Request::MonitorListen { expected: slot, .. }
        | Request::New { expected: slot }
        | Request::Open { expected: slot, .. }
        | Request::Save { expected: slot, .. }
        | Request::Recover { expected: slot, .. }
        | Request::AssetImport { expected: slot, .. }
        | Request::Bounce { expected: slot, .. }
        | Request::ClipSlice { expected: slot, .. }
        | Request::AssetsImport { expected: slot, .. }
        | Request::MidiImport { expected: slot, .. }
        | Request::AssetLocate { expected: slot, .. }
        | Request::AssetPurge { expected: slot }
        | Request::RecordStart { expected: slot, .. }
        | Request::RecordStop { expected: slot, .. }
        | Request::SongRecordStart { expected: slot }
        | Request::SongRecordStop { expected: slot, .. }
        | Request::SongRecordCancel { expected: slot, .. }
        | Request::TakeRecover { expected: slot, .. }
        | Request::TakeDiscard { expected: slot, .. }
        | Request::PresetSave { expected: slot, .. }
        | Request::PresetLoad { expected: slot, .. }
        | Request::PresetRename { expected: slot, .. }
        | Request::PresetDelete { expected: slot, .. }
        | Request::LibrarySet { expected: slot, .. }
        | Request::SoundFolderAdd { expected: slot, .. }
        | Request::SoundFolderRemove { expected: slot, .. }
        | Request::SoundScan { expected: slot, .. }
        | Request::AssetRestore { expected: slot, .. }
        | Request::AssetCollect { expected: slot, .. }
        | Request::RecoveryDiscard { expected: slot, .. }
        | Request::Quit { expected: slot, .. } => *slot = expected,
    }
    request
}

fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: None,
    }
}

fn gesture(command: Command, key: &str) -> Request {
    Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: Some(key.to_owned()),
    }
}

/// トラック 1 のパンを動かす。
fn pan(value: f32) -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::Pan,
        value,
    }
}

/// `moves` 個の動きのある、手の依頼。どれも、指すのは並びの番号そのまま。
fn touch(grip: HandGrip, commands: Vec<Command>, moves: usize) -> Request {
    Request::Touch {
        gesture: "sweep".to_owned(),
        grip,
        commands,
        moves: (1..=moves)
            .map(|command| HandMove {
                command,
                at: 1_800_000_000_000,
                value: 0.5.into(),
            })
            .collect(),
        expected: Expected::NOTHING,
    }
}

fn batch(commands: Vec<Command>) -> Request {
    Request::Batch {
        commands,
        expected: Expected::NOTHING,
        gesture: None,
    }
}

#[test]
fn every_variant_runs_at_least_once_from_the_cli_with_the_same_bytes_on_disk() {
    let mut rig = Rig::start();
    let mut passed = BTreeSet::new();
    for (request, passes) in table() {
        let result = rig.step(&request);
        let outcome = result.unwrap_or_else(|error| panic!("{request:?}: {error}"));
        assert_eq!(
            outcome, passes,
            "{request:?}: 表 (parity.rs の table) の、通る・通らないと違います"
        );
        if outcome {
            passed.insert(variant(&request));
        }
    }
    let every: BTreeSet<String> = Cli::command()
        .get_subcommands()
        .map(|sub| sub.get_name().to_owned())
        // 通るのは仕事が進んでいるあいだだけ: `a_job_can_be_seen_and_cancelled_from_another_command`。
        .filter(|name| !name.starts_with("job-"))
        // 音を読み込んだアプリにだけある: `the_outline_of_a_loaded_sound_is_printed`。
        .filter(|name| name != "sample-outline")
        // 録れるアプリにだけある: `a_take_is_recorded_put_back_and_discarded_from_the_command_line`。
        .filter(|name| {
            ![
                "record-start",
                "record-stop",
                "take-status",
                "take-recover",
                "take-discard",
            ]
            .contains(&&**name)
        })
        // 音を鳴らしているアプリにだけある: `a_performance_is_laid_in_the_song_from_the_command_line`。
        .filter(|name| !name.starts_with("song-record-"))
        .chain(["save <path>", "quit --discard", "asset-locate --replace"].map(str::to_owned))
        .collect();
    let missing: Vec<&String> = every.difference(&passed).collect();
    assert!(
        missing.is_empty(),
        "決まった表に、通る行がない variant があります: {missing:?}\n\
         crates/aoto-cli/src/parity.rs の table に、その依頼が通る行を足してください \
         (通るための準備の行も。表は上から順に実行されます)。"
    );
    assert_eq!(passed, every, "サブコマンドにない名前の行があります");
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    #[test]
    fn every_request_runs_from_the_cli_like_the_executor_and_file_mode_agrees_with_the_running_app(
        requests in prop::collection::vec(
            any_request(NAMES.iter().map(PathBuf::from).collect()), 0..24
        ),
    ) {
        let mut rig = Rig::start();
        for request in &requests {
            rig.step(request)?;
        }
    }
}

// ---- 版・送り直し・前提を、CLI から本物のアプリ (`App`) まで通して確かめる ----

use std::io::{BufRead, BufReader};
use std::os::unix::net::{UnixListener, UnixStream};

/// 起動中のアプリの代わり ([`LiveApp`]) を、保存済みのプロジェクトを開いた状態で始める。返すのは、そのファイルも。
fn live_app_with_a_saved_project(workspace: &Workspace) -> (LiveApp, PathBuf) {
    let live = LiveApp::start(workspace.dir.join("app.sock"));
    let file = workspace.dir.join("song.aoto");
    aoto_file::save(&file, &Session::demo(), aoto_file::Belief::Unchecked).expect("save");
    let open = ["open".to_owned(), file.to_string_lossy().into_owned()];
    run_with(&cli(&["--live"], &open), &live.socket).expect("open");
    let edit = ["tempo-set".to_owned(), "99".to_owned()];
    run_with(&cli(&["--live"], &edit), &live.socket).expect("edit");
    (live, file)
}

/// アプリの状態のうち、依頼が変えうるものすべて: 保存したら書かれる中身、revision、表示 (通し番号と文書の名前を含む)。
fn state(live: &LiveApp) -> (Vec<u8>, Revision, aoto_ipc::View) {
    let app = live.app();
    let session = app.document().session();
    (saved_form(session), session.revision(), app.view())
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

/// 版の違うクライアントも、版を交わさないクライアント (版 3 までの CLI) も、アプリの何も変えられない。
#[test]
fn a_client_of_another_version_or_without_a_handshake_changes_nothing_in_the_app() {
    use aoto_ipc::{Failure, PROTOCOL_MADE, PROTOCOL_VERSION};
    let workspace = Workspace::new();
    let (live, file) = live_app_with_a_saved_project(&workspace);
    let before = (state(&live), std::fs::read(&file).expect("read"));
    // どれも、版 3 の CLI なら通っていた依頼。
    let requests = [
        r#"{"op":"dispatch","command":{"type":"tempo_set","bpm":61.0}}"#.to_owned(),
        r#"{"op":"dispatch","command":{"type":"tempo_set","bpm":62.0},"expected_revision":1}"#
            .to_owned(),
        r#"{"op":"new"}"#.to_owned(),
        r#"{"op":"save","path":null}"#.to_owned(),
        format!(r#"{{"id":"a","request":{{"op":"save","path":{file:?}}}}}"#),
    ];
    let hellos = [None, Some(105), Some(PROTOCOL_VERSION ^ 1), Some(1)];
    for request in &requests {
        for hello in hellos {
            let stream = UnixStream::connect(&live.socket).expect("connect");
            let mut reader = BufReader::new(&stream);
            let mut sent = hello.map_or_else(String::new, |protocol| {
                format!("{{\"hello\":{{\"protocol\":{protocol}}}}}\n")
            });
            sent.push_str(request);
            sent.push('\n');
            // アプリが先に閉じると、書き込みは途中で失敗してよい。
            let _ = (&stream).write_all(sent.as_bytes());
            let mut reply = String::new();
            reader.read_line(&mut reply).expect("a reply");
            assert_eq!(
                serde_json::from_str::<Response>(&reply).expect("json"),
                Response::Error(Failure::ProtocolMismatch {
                    server: PROTOCOL_VERSION,
                    client: hello,
                    server_made: PROTOCOL_MADE,
                    client_made: None,
                }),
                "{hello:?} {request}"
            );
            reply.clear();
            assert_eq!(reader.read_line(&mut reply).unwrap_or(0), 0, "閉じるはず");
            assert_eq!(
                (state(&live), std::fs::read(&file).expect("read")),
                before,
                "{hello:?} {request}: 版の合わない依頼が、アプリを変えました"
            );
        }
    }
}

/// 最初の 1 行に `greeting` と答えるだけの相手に対して、CLI を実行する。返すのは、CLI の結果と、そのあとに相手へ届いた行。
fn against_an_app_that_greets(
    greeting: &str,
    arguments: &[&str],
) -> (Result<String, String>, String) {
    let workspace = Workspace::new();
    let socket = workspace.dir.join("other.sock");
    let listener = UnixListener::bind(&socket).expect("bind");
    std::thread::scope(|scope| {
        let app = scope.spawn(|| {
            let (stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).expect("hello");
            (&stream)
                .write_all(format!("{greeting}\n").as_bytes())
                .expect("write");
            line.clear();
            reader.read_line(&mut line).expect("a line, or the end");
            line
        });
        let result = run_with(&cli(&["--live"], &words(arguments)), &socket)
            .map_err(|error| error.to_string());
        (result, app.join().expect("app"))
    })
}

/// 版が合わないとき、CLI は依頼を送らず、どちらが古いかを言う。
#[test]
fn the_cli_sends_nothing_to_an_app_of_another_version_and_says_which_side_is_older() {
    use aoto_ipc::PROTOCOL_VERSION as OURS;
    // 相手は、別の形を話すビルド: 日時の新しいもの・古いもの・分からないもの。
    let other = OURS ^ 1;
    let refused = |server: u32, made: &str| {
        format!(
            r#"{{"error":{{"kind":"protocol_mismatch","server":{server},"client":{OURS}{made}}}}}"#
        )
    };
    let app_is_newer = "the aoto command line is older than the app";
    let app_is_older = "the app is older than the aoto command line";
    let cases = [
        (refused(other, r#","server_made":2,"client_made":1"#), app_is_newer),
        (refused(other, r#","server_made":1,"client_made":2"#), app_is_older),
        (refused(other, ""), "which one is older cannot be told"),
        // 手で番号を上げていたころのアプリ (日時を言わない)。
        (refused(105, ""), app_is_older),
        (r#"{"hello":{"protocol":105}}"#.to_owned(), app_is_older),
        // 版を交わさないアプリ (版 3 まで) は、版の 1 行を依頼として読もうとして、こう答える。
        (
            r#"{"error":{"kind":"bad_request","message":"missing field `op` at line 1 column 24"}}"#.to_owned(),
            "it is older than this aoto command line",
        ),
    ];
    let ours = aoto_ipc::protocol_name(OURS);
    for (greeting, older) in cases {
        for arguments in [&["tempo-set", "61"][..], &["new"], &["show"]] {
            let (result, sent) = against_an_app_that_greets(&greeting, arguments);
            let error = result.expect_err("版が合わないのに通った");
            assert!(error.contains(older), "{greeting}: {error}");
            assert!(
                error.contains(&format!("IPC protocol {ours}"))
                    || error.contains(&format!("speaks {ours}")),
                "{greeting}: {error}"
            );
            assert_eq!(sent, "", "{greeting}: 依頼を送った");
        }
    }
}

/// 自分の版の場所に誰もいなくても、同じフォルダで別の版のアプリが動いていれば、その全部と、どちらが古いかを言う。
/// そのアプリには、版を名乗るだけで、依頼は送らない。
#[test]
fn the_cli_names_every_app_of_another_version_and_sends_it_no_request() {
    use aoto_ipc::{default_socket_name, PROTOCOL_VERSION as OURS};
    let workspace = Workspace::new();
    let others = [(105, ""), (OURS ^ 1, r#","server_made":1,"client_made":2"#)];
    let listeners = others.map(|(version, _)| {
        UnixListener::bind(workspace.dir.join(default_socket_name(version))).expect("bind")
    });
    let own = workspace.dir.join(default_socket_name(OURS));
    std::thread::scope(|scope| {
        let apps: Vec<_> = others.iter().zip(&listeners).map(|((version, made), listener)| {
            scope.spawn(move || {
                let (stream, _) = listener.accept().expect("accept");
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).expect("hello");
                writeln!(&stream, r#"{{"error":{{"kind":"protocol_mismatch","server":{version},"client":{OURS}{made}}}}}"#)
                    .expect("write");
                line.clear();
                reader.read_line(&mut line).expect("the end");
                line
            })
        }).collect();
        let error = run_with(&cli(&["--live"], &words(&["new"])), &own)
            .expect_err("no app of this version")
            .to_string();
        for app in apps {
            assert_eq!(app.join().expect("app"), "", "依頼を送った");
        }
        for (version, _) in others {
            assert!(error.contains(&default_socket_name(version)), "{error}");
        }
        let older = error
            .matches("the app is older than the aoto command line")
            .count();
        assert_eq!(older, 2, "{error}");
    });
}

/// 手放すと、`socket` で接続を待っているスレッドに、やめるよう知らせる。
struct StopOnDrop<'a> {
    stop: &'a std::sync::atomic::AtomicBool,
    socket: &'a Path,
}

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = UnixStream::connect(self.socket);
    }
}

/// アプリの手前で中継する。ただし、最初の `lost` 本の接続では、依頼への応答を CLI に渡さずに切る
/// (アプリは実行し終えている)。`exchange` には、中継のソケットの場所を渡す。
fn through_a_relay_that_loses_responses(
    upstream: &Path,
    lost: usize,
    exchange: impl FnOnce(&Path),
) {
    through_a_relay_that_loses_responses_and_then(upstream, lost, &|| {}, exchange);
}

/// [`through_a_relay_that_loses_responses`] と同じ。応答を捨てるたびに、CLI の側を切る前に `then` を呼ぶ。
fn through_a_relay_that_loses_responses_and_then(
    upstream: &Path,
    lost: usize,
    then: &(dyn Fn() + Sync),
    exchange: impl FnOnce(&Path),
) {
    let workspace = Workspace::new();
    let socket = workspace.dir.join("relay.sock");
    let listener = UnixListener::bind(&socket).expect("bind");
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for (index, client) in listener.incoming().enumerate() {
                if stop.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let client = client.expect("accept");
                let app = UnixStream::connect(upstream).expect("connect");
                let (mut from_client, mut from_app) =
                    (BufReader::new(&client), BufReader::new(&app));
                // 1 行めは版、2 行めが依頼。
                for line_number in 0.. {
                    let mut line = String::new();
                    if from_client.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    (&app).write_all(line.as_bytes()).expect("forward");
                    let mut reply = String::new();
                    from_app.read_line(&mut reply).expect("reply");
                    if index < lost && line_number == 1 {
                        then();
                        break;
                    }
                    let _ = (&client).write_all(reply.as_bytes());
                }
            }
        });
        // `exchange` の中で落ちても、中継を止める (止めないと、テストが落ちずに待ち続ける)。
        let stopping = StopOnDrop {
            stop: &stop,
            socket: &socket,
        };
        exchange(&socket);
        drop(stopping);
    });
}

/// レビュー (#79): アプリは実行してから応答を書くので、その前に接続が切れると、CLI には通ったかどうかが分からない。
/// CLI は同じ id で送り直し、アプリは 2 度めを実行せずに、最初の応答を返す。
#[test]
fn a_command_whose_response_was_lost_is_resent_and_runs_once() {
    let workspace = Workspace::new();
    let (live, _file) = live_app_with_a_saved_project(&workspace);
    for arguments in [
        // 2 度実行されると結果が変わるもの。
        &["track-add", "Lead"][..],
        &["scene-add", "Break"],
        &["undo"],
        &["scene-launch", "1"],
        &["batch", r#"[{"type":"track_add","name":"Pad"}]"#],
        &["new"],
        // 通らないものも、同じ断りが 1 度だけ。
        &["track-remove", "99"],
    ] {
        let (_, revision, before) = state(&live);
        let mut output = None;
        through_a_relay_that_loses_responses(&live.socket, 1, |relay| {
            output = Some(run_with(&cli(&["--live"], &words(arguments)), relay));
        });
        let (_, revision_now, after) = state(&live);
        match output.expect("ran") {
            Ok(output) => {
                // 実行は 1 度だけ。返ってきたのは、その 1 度の結果。
                assert_eq!(after.sequence, before.sequence + 1, "{arguments:?}");
                let json: serde_json::Value = serde_json::from_str(&output).expect("json");
                assert_eq!(json["sequence"], after.sequence, "{arguments:?}");
                assert_eq!(json["revision"], revision_now.get(), "{arguments:?}");
                assert_eq!(
                    json["document"],
                    after.document.to_string(),
                    "{arguments:?}"
                );
                assert!(revision_now.get() <= revision.get() + 1 || arguments == ["new"]);
            }
            Err(error) => {
                assert_eq!(arguments, ["track-remove", "99"], "{error}");
                assert_eq!(error.to_string(), "track 99 does not exist");
                assert_eq!(after, before);
            }
        }
    }
    // 尋ね直すのは 1 度だけ。2 度切れたら「結果は分からない」で終わる (実行は 1 度)。
    let (_, _, before) = state(&live);
    through_a_relay_that_loses_responses(&live.socket, 2, |relay| {
        let error = run_with(&cli(&["--live"], &words(&["track-add", "Sub"])), relay)
            .expect_err("2 度切れた");
        let (text, code) = failure_report(&error);
        assert_eq!(code, 3, "{text}");
        let report: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(report["kind"], "outcome_unknown", "{text}");
        let message = report["error"].as_str().expect("error");
        assert!(
            message.contains("whether it was carried out is unknown")
                && message.contains("aoto --live show"),
            "{message}"
        );
    });
    assert_eq!(state(&live).2.sequence, before.sequence + 1);
}

/// レビュー (#84) の 1: 最初の 1 通が通ったあと、応答が届く前にアプリが待ち受けを始め直すと、覚えていた id はなくなる。
/// CLI は、始め直したアプリに送り直しを送らず (送れば、もう 1 度実行される)、「結果は分からない」を種類つきで言って、
/// 終了コード 3 で終わる。
#[test]
fn when_the_app_started_listening_again_the_cli_says_the_outcome_is_unknown_and_nothing_runs_twice()
{
    let workspace = Workspace::new();
    let (live, _file) = live_app_with_a_saved_project(&workspace);
    let socket = live.socket.clone();
    let app = Arc::clone(&live.app);
    let live = Mutex::new(Some(live));
    let view = || app.lock().expect("lock").view();
    for arguments in [&["track-add", "Sub"][..], &["new"], &["track-remove", "99"]] {
        let before = view();
        let again = || {
            let mut live = live.lock().expect("lock");
            *live = live.take().map(LiveApp::listening_again);
        };
        let mut output = None;
        through_a_relay_that_loses_responses_and_then(&socket, 1, &again, |relay| {
            output = Some(run_with(&cli(&["--live"], &words(arguments)), relay));
        });
        let error = output.expect("ran").expect_err("結果は分からないはず");
        let (text, code) = failure_report(&error);
        assert_eq!(code, 3, "{arguments:?}: {text}");
        let report: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(report["kind"], "outcome_unknown", "{text}");
        assert!(
            report["error"]
                .as_str()
                .is_some_and(|error| error.contains("is not the one the request was sent to")),
            "{text}"
        );
        // 実行は、最初の 1 通の 1 度だけ (通らない依頼は、0 度)。
        let ran = u64::from(arguments != ["track-remove", "99"]);
        assert_eq!(view().sequence, before.sequence + ran, "{arguments:?}");
    }
}

/// 最初の 1 通が通ったあと、応答が届く前に文書が替わると (画面の「新規」)、アプリは応答の中身を捨てていて、
/// 結果だけを覚えている。CLI は、種類 (`already_done`) と分かっていること (通ったか、文書、revision、通し番号) を
/// 標準エラーに書いて、終了コード 4 で終わる。
#[test]
fn a_result_that_is_no_longer_kept_is_reported_with_its_kind_and_what_is_known() {
    let workspace = Workspace::new();
    let (live, _file) = live_app_with_a_saved_project(&workspace);
    let (_, _, before) = state(&live);
    let replace = || {
        let new = Request::New {
            expected: Expected::NOTHING,
        };
        live.app().execute(&new).expect("new");
    };
    let mut output = None;
    through_a_relay_that_loses_responses_and_then(&live.socket, 1, &replace, |relay| {
        output = Some(run_with(
            &cli(&["--live"], &words(&["track-add", "Sub"])),
            relay,
        ));
    });
    let error = output.expect("ran").expect_err("中身は残っていないはず");
    let (text, code) = failure_report(&error);
    assert_eq!(code, 4, "{text}");
    let report: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(
        report,
        serde_json::json!({
            "error": error.to_string(),
            "kind": "already_done",
            "succeeded": true,
            "document": before.document.to_string(),
            "revision": before.revision.get() + 1,
            "sequence": before.sequence + 1,
        }),
        "{text}"
    );
    assert!(
        error.to_string().contains("nothing was done again"),
        "{error}"
    );
    // 実行は、最初の 1 通と、画面の「新規」だけ。
    assert_eq!(state(&live).2.sequence, before.sequence + 2);

    // ほかの失敗は、終了コード 1。アプリが返した断りには、種類が付く。
    let stale = run_with(
        &cli(&["--live", "--expected-revision", "999"], &words(&["undo"])),
        &live.socket,
    )
    .expect_err("stale");
    let (text, code) = failure_report(&stale);
    let report: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(
        (code, &report["kind"]),
        (1, &serde_json::json!("stale")),
        "{text}"
    );
    assert_eq!(
        report.as_object().map(serde_json::Map::len),
        Some(2),
        "{text}"
    );
    let usage = run_with(&cli(&[], &words(&["new"])), &live.socket).expect_err("needs --live");
    let (text, code) = failure_report(&usage);
    assert_eq!(
        (code, text),
        (
            1,
            serde_json::json!({ "error": usage.to_string() }).to_string()
        )
    );
}

/// `aoto --help` が、終了コードと、ファイルの文書の名前が場所だけを表すことを言う。
#[test]
fn the_help_states_the_exit_codes_and_what_a_file_document_id_identifies() {
    use clap::CommandFactory;
    let help = Cli::command().render_long_help().to_string();
    for said in [
        "終了コード",
        "3  (--live) 結果が分からない (\"kind\":\"outcome_unknown\")",
        "4  (--live) もう実行してある (\"kind\":\"already_done\")",
        "5  競合 (\"kind\":\"conflict\")",
        "6  待ちきれなかった (\"kind\":\"locked\")",
        // 待つ長さは、実際に待つ長さ (aoto_file::LOCK_WAIT) と同じことを言う。
        &format!("{} 秒待っても", aoto_file::LOCK_WAIT.as_secs()),
        "save --overwrite sha256:<found の sha256>:<found の bytes>",
        "recover --force",
        "7  実行されたが、ディスクへの書き出しを確かめられなかった (\"kind\":\"not_durable\")",
        "8  (--live) 仕事をやめた (\"kind\":\"cancelled\")",
        "9  (--live) 別の仕事が進んでいるので、始めなかった (\"kind\":\"job_running\")",
        "同じコマンドをもう 1 度実行しない",
        "名前が表すのは、ファイルの場所だけ",
    ] {
        assert!(help.contains(said), "{said}\n{help}");
    }
}

/// 起動中のアプリが開いているファイルを、ファイルモードの `aoto` が書き換えたあとの `--live save` は、
/// 終了コード 5 (`"kind":"conflict"`) で断られ、何も変えない。断りにある指紋 (`found`) を `--overwrite` に書けば通る。
#[test]
fn a_live_save_over_a_file_edited_in_between_exits_with_the_conflict_code_until_told_to_overwrite()
{
    let workspace = Workspace::new();
    let (live, file) = live_app_with_a_saved_project(&workspace);
    let file_arg = file.to_string_lossy().into_owned();
    let run = |target: &[&str], arguments: &[&str]| {
        run_with(&cli(target, &words(arguments)), &live.socket)
    };
    run(&["--project", &file_arg], &["tempo-set", "130"]).expect("the other writer");
    run(&["--live"], &["tempo-set", "140"]).expect("the app");
    let (before, on_disk) = (state(&live), std::fs::read(&file).expect("read"));

    let refused = run(&["--live"], &["save"]).expect_err("conflict");
    let (text, code) = failure_report(&refused);
    let report: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(
        (code, &report["kind"]),
        (5, &serde_json::json!("conflict")),
        "{text}"
    );
    assert_eq!(state(&live), before, "断られた保存は、アプリの何も変えない");
    assert_eq!(std::fs::read(&file).expect("read"), on_disk);

    // 断りの JSON の `found` が、そのときディスクにあった版。エラーの文には、そのまま書ける形で出ている。
    let found: FileIdentity = serde_json::from_value(report["found"].clone()).expect("found");
    let token = found.to_string();
    assert!(
        report["error"]
            .as_str()
            .expect("error")
            .contains(&format!("--overwrite {token}")),
        "{text}"
    );
    // 別の版の指紋では、置き換えない。
    let another = format!("sha256:{}:{}", "0".repeat(64), found.bytes);
    let refused = run(&["--live"], &["save", "--overwrite", &another]).expect_err("conflict");
    assert_eq!(failure_report(&refused).1, 5);
    assert_eq!(std::fs::read(&file).expect("read"), on_disk);
    run(&["--live"], &["save", "--overwrite", &token]).expect("on purpose");
    let saved = aoto_file::load(&file).expect("load");
    assert!((saved.project().tempo - 140.0).abs() < f64::EPSILON);
    // 置き換えは済んだが、書き出しを確かめられなかった依頼は、起動中のアプリのものも、ファイルに対するものも、
    // 終了コード 7 (`"kind":"not_durable"`): 「通らなかった」(1) と、機械が見分けられる。
    let on_file = CliError::OnFile(aoto_app::Error::File(aoto_file::FileError::NotDurable {
        path: file.clone(),
        written: aoto_file::identity_at(&file)
            .expect("read")
            .expect("a file"),
        source: std::io::ErrorKind::StorageFull.into(),
    }));
    let live_one = CliError::App(aoto_ipc::Failure::NotDurable {
        message: "replaced".to_owned(),
    });
    for not_durable in [on_file, live_one] {
        let (text, code) = failure_report(&not_durable);
        let report: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(
            (code, &report["kind"]),
            (7, &serde_json::json!("not_durable")),
            "{text}"
        );
    }
    // 待ちきれなかった依頼は、ファイルに対しても、終了コード 6 (`"kind":"locked"`)。
    let locked = CliError::OnFile(aoto_app::Error::File(aoto_file::FileError::Locked {
        path: file.clone(),
        waited: aoto_file::LOCK_WAIT,
    }));
    let (text, code) = failure_report(&locked);
    let report: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(
        (code, &report["kind"]),
        (6, &serde_json::json!("locked")),
        "{text}"
    );
}

/// `show` が書き出す "document" と "revision" を、そのまま前提に書ける。起動中のアプリでも、プロジェクトファイルでも。
#[test]
fn what_show_prints_can_be_expected_by_the_next_command_on_the_app_and_on_a_file() {
    let workspace = Workspace::new();
    let (live, file) = live_app_with_a_saved_project(&workspace);
    let other = workspace.dir.join("other.aoto");
    std::fs::copy(&file, &other).expect("copy");
    let file_arg = file.to_string_lossy().into_owned();
    let other_arg = other.to_string_lossy().into_owned();
    let targets: [&[&str]; 2] = [&["--live"], &["--project", &file_arg]];
    for target in targets {
        let run = |arguments: &[&str]| {
            run_with(&cli(target, &words(arguments)), &live.socket).map_err(|e| e.to_string())
        };
        let shown =
            |output: String| -> serde_json::Value { serde_json::from_str(&output).expect("json") };
        let seen = shown(run(&["show"]).expect("show"));
        let document = seen["document"].as_str().expect("a document").to_owned();
        let revision = seen["revision"].to_string();
        let on_what_i_saw = |rest: &[&str]| -> Vec<String> {
            let seen = [
                "--expected-document",
                &document,
                "--expected-revision",
                &revision,
            ];
            words(&[&seen[..], rest].concat())
        };
        let run_seen = |rest: &[&str]| {
            run_with(&cli(target, &on_what_i_saw(rest)), &live.socket).map_err(|e| e.to_string())
        };
        // 見たままなら通る。答えにも、同じ文書の名前が入っている。
        let edited = shown(run_seen(&["tempo-set", "101"]).expect("edit"));
        assert_eq!(edited["document"], seen["document"], "{target:?}");
        // 見たあとに変わっていれば、通らない。何も変わらない。
        let before = (state(&live), workspace_files(&workspace));
        let error = run_seen(&["tempo-set", "102"]).expect_err("stale revision");
        assert!(error.contains("expected revision"), "{error}");
        // 別の文書を見ていたのなら、revision が合っていても通らない。
        let elsewhere = aoto_app::file_document(&other).to_string();
        let now = edited["revision"].to_string();
        for stale in [
            &["--expected-document", &elsewhere, "tempo-set", "103"][..],
            &[
                "--expected-document",
                &elsewhere,
                "--expected-revision",
                &now,
                "tempo-set",
                "103",
            ],
            &[
                "--expected-document",
                &elsewhere,
                "batch",
                r#"[{"type":"tempo_set","bpm":103}]"#,
            ],
            &["--expected-document", &elsewhere, "undo"],
        ] {
            let error = run(stale).expect_err("stale document");
            assert!(
                error.contains(&format!("expected document {elsewhere}"))
                    && error.contains(&format!("this is document {document}")),
                "{target:?} {stale:?}: {error}"
            );
        }
        assert_eq!(
            (state(&live), workspace_files(&workspace)),
            before,
            "{target:?}"
        );
        // 読むだけの操作には付けられない。文書の名前として読めないものは、形を言って断る。
        for reads in [&["show"][..], &["render", "out.wav", "--scene", "1"]] {
            let error = run(&[&["--expected-document", &document][..], reads].concat())
                .expect_err("nothing to expect");
            assert!(error.contains("--expected-document"), "{error}");
        }
        let unreadable = Cli::try_parse_from(["aoto", "--expected-document", "mine", "undo"])
            .expect_err("not a document id")
            .to_string();
        assert!(
            unreadable.contains("copy the \"document\" that show prints"),
            "{unreadable}"
        );
    }

    // 起動中のアプリ: 見たあとに「新規」が挟まると、別の文書も revision 0 から始まる (レビュー #79 で再現したもの)。
    let run = |arguments: &[&str]| {
        run_with(&cli(&["--live"], &words(arguments)), &live.socket).map_err(|e| e.to_string())
    };
    run(&["new"]).expect("new");
    let seen: serde_json::Value =
        serde_json::from_str(&run(&["show"]).expect("show")).expect("json");
    assert_eq!(seen["revision"], 0);
    let document = seen["document"].as_str().expect("a document").to_owned();
    run(&["new"]).expect("new");
    let before = state(&live);
    for refused in [
        &["tempo-set", "61"][..],
        &["batch", r#"[{"type":"tempo_set","bpm":61}]"#],
        // 見ていない文書は、捨てないし、保存もしない。
        &["new"],
        &["open", &other_arg],
        &["save", &other_arg],
    ] {
        let expecting = ["--expected-document", &document, "--expected-revision", "0"];
        let error = run(&[&expecting[..], refused].concat()).expect_err("another document");
        assert!(
            error.contains(&format!("expected document {document}")),
            "{refused:?}: {error}"
        );
        assert_eq!(state(&live), before, "{refused:?}");
    }
    // revision だけを前提にすると、通ってしまう。
    run(&["--expected-revision", "0", "tempo-set", "61"])
        .expect("the revision alone is not enough");
    // 文書を前提にした新規・開く・保存は、見たままなら通る。ファイルに対しては、--live が要ると言って断る。
    let now: serde_json::Value =
        serde_json::from_str(&run(&["show"]).expect("show")).expect("json");
    let document = now["document"].as_str().expect("a document").to_owned();
    // 保存先には、もうファイルがある。置き換えるのは、いまそこにある版。
    let there = aoto_file::identity_at(&other)
        .expect("read")
        .expect("a file")
        .token();
    run(&[
        "--expected-document",
        &document,
        "--expected-revision",
        "1",
        "save",
        "--overwrite",
        &there,
        &other_arg,
    ])
    .expect("save");
    run(&[
        "--expected-document",
        &document,
        "--expected-revision",
        "1",
        "new",
    ])
    .expect("new");
    for needs_the_app in [&["new"][..], &["open", &other_arg], &["save"]] {
        let arguments = [&["--expected-document", &document][..], needs_the_app].concat();
        let error = run_with(
            &cli(&["--project", &file_arg], &words(&arguments)),
            &live.socket,
        )
        .expect_err("needs --live")
        .to_string();
        assert!(error.contains("--live"), "{error}");
    }
}

/// 作業フォルダの下の、プロジェクトファイル (.aoto) とその中身。
fn workspace_files(workspace: &Workspace) -> Files {
    std::fs::read_dir(&workspace.dir)
        .expect("list")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "aoto")
        })
        .map(|path| (path.clone(), std::fs::read(&path).expect("read")))
        .collect()
}

/// 仕事が進んでいるあいだ、ほかのコマンドは答えを得られる。様子を見て、やめられる。始めたコマンドは終わりまで待ち、
/// 始めたコマンドと `job-status` は、同じ結果と同じ終了コードになる。
#[test]
fn a_job_can_be_seen_and_cancelled_from_another_command() {
    let workspace = Workspace::new();
    let sound = workspace.dir.join(KICK);
    std::fs::write(&sound, wav(100)).expect("wav");
    let (jobs, works) = std::sync::mpsc::channel();
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {});
    let app = app.with_worker(Channel(jobs));
    let live = LiveApp::with_works(workspace.dir.join("app.sock"), app);
    let socket = live.socket.clone();
    let run = move |arguments: &[&str]| {
        run_with(&cli(&["--live"], &words(arguments)), &socket)
            .map(|output| serde_json::from_str::<serde_json::Value>(&output).expect("json"))
            .map_err(|error| super::failure_report(&error).1)
    };
    let import = ["asset-import", &*sound.to_string_lossy()].map(str::to_owned);
    let start = || {
        let (run, import) = (run.clone(), import.clone());
        let waiting = std::thread::spawn(move || run(&import.each_ref().map(String::as_str)));
        let work: aoto_app::Work = works
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the import starts a job");
        (waiting, work)
    };

    // やめる。
    let (waiting, work) = start();
    let job = work.job().to_string();
    assert_eq!(run(&["show"]).expect("show")["job"]["id"], job.as_str());
    let now = run(&["job-status", &job]).expect("status");
    assert_eq!(now["job"]["kind"], "import");
    assert_eq!(now["job"]["state"], "running");
    assert_eq!(run(&["asset-verify"]), Err(super::EXIT_JOB_RUNNING));
    run(&["track-add", "T"]).expect("an edit during the job");
    let other = some_job().to_string();
    assert_eq!(run(&["job-cancel", &other]), Err(super::EXIT_FAILED));
    let now = run(&["job-cancel"]).expect("cancel");
    assert_eq!(now["job"]["state"], "cancelling");
    assert!(!waiting.is_finished(), "終わる前に答えが返りました");
    let _ = live.app().execute(work.run());
    assert_eq!(waiting.join().expect("join"), Err(super::EXIT_CANCELLED));
    assert_eq!(run(&["job-status", &job]), Err(super::EXIT_CANCELLED));
    let shown = run(&["show"]).expect("show");
    assert!(shown["job"].is_null(), "{shown}");
    assert!(shown["assets"].is_null(), "{shown}");

    // 終わりまで進める。
    let (waiting, work) = start();
    let job = work.job().to_string();
    live.app().execute(work.run()).expect("import");
    let imported = waiting.join().expect("join").expect("import");
    assert!(imported["job"].is_null(), "{imported}");
    assert_eq!(imported["assets"].as_array().map(Vec::len), Some(1));
    let shown = run(&["job-status", &job]).expect("status");
    assert_eq!(shown["assets"], imported["assets"]);
    assert_eq!(shown["revision"], imported["revision"]);
}

/// 端末に残る 1 行に書いてあるコマンドで、終わったあとの結果を読める (#120)。
#[test]
fn the_line_a_started_job_leaves_on_the_terminal_reads_its_result_later() {
    let workspace = Workspace::new();
    let sound = workspace.dir.join(KICK);
    std::fs::write(&sound, wav(100)).expect("wav");
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {});
    let live = LiveApp::serving(workspace.dir.join("app.sock"), app);
    let mut written = String::new();
    let import = Request::AssetImport {
        path: sound,
        into: None,
        seen: None,
        expected: Expected::NOTHING,
    };
    let answer = super::run_live(&live.socket, &import, &mut |progress| {
        written.push_str(&progress.text());
    })
    .expect("import");
    let (note, rest) = written.split_once('\n').expect("a line of its own");
    assert!(!note.contains('\r') && !rest.contains('\n'), "{written:?}");
    let (_, command) = note.split_once("aoto --live ").expect("the command");
    let arguments: Vec<&str> = command.split(' ').collect();
    assert_eq!(arguments[0], "job-status");
    let later = run_with(&cli(&["--live"], &words(&arguments)), &live.socket).expect("status");
    let later: serde_json::Value = serde_json::from_str(&later).expect("json");
    assert_eq!(
        later["assets"],
        serde_json::to_value(&answer.view.project.assets).expect("json")
    );
}

/// 読む仕事を、受け取ったまま進めない。
struct Held(std::sync::mpsc::Sender<aoto_app::Read>);

impl aoto_app::Reader for Held {
    fn start(&mut self, read: aoto_app::Read) -> Result<(), String> {
        self.0.send(read).map_err(|error| error.to_string())
    }
}

/// 次に尋ねるまでに続いた頼みが 16 個までなら「代わられた」、それより多ければ「分からない」。ヘルプの言うとおり (#206)。
#[test]
fn an_outline_replaced_too_many_times_ends_as_unknown_as_its_help_says() {
    use clap::CommandFactory;
    let workspace = Workspace::new();
    let sounds = workspace.dir.join("found");
    std::fs::create_dir(&sounds).expect("dir");
    std::fs::write(sounds.join(KICK), wav(100)).expect("wav");
    let (reads, _held) = std::sync::mpsc::channel();
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {})
        .with_sounds(Ok(SoundHome::at(&workspace.dir.join("index"))))
        .with_reader(Held(reads));
    let live = LiveApp::with_works(workspace.dir.join("app.sock"), app);
    let expected = Expected::NOTHING;
    let add = Request::SoundFolderAdd {
        path: sounds,
        expected,
    };
    live.app().execute(&add).expect("add");
    live.app()
        .execute(&Request::SoundScan { expected })
        .expect("scan");
    let search = Request::SoundSearch {
        query: aoto_ipc::SoundQuery::default(),
        limit: None,
        after: None,
    };
    let found = live.app().execute(&search).expect("search");
    let page = found.sounds.and_then(|sounds| sounds.page).expect("a page");
    let outline = Request::SoundOutline {
        path: page.sounds[0].path.clone().into(),
        seen: page.sounds[0].seen.clone(),
    };
    let after = |newer: usize| {
        let ended = super::run_live(&live.socket, &outline, &mut |progress| {
            if matches!(progress, super::Progress::Begun(_)) {
                for _ in 0..newer {
                    live.app().execute(&outline).expect("a newer one");
                }
            }
        });
        let (text, code) = failure_report(&ended.expect_err("it never gets its turn"));
        let report: serde_json::Value = serde_json::from_str(&text).expect("json");
        (report["kind"].as_str().expect("a kind").to_owned(), code)
    };
    assert_eq!(after(16), ("replaced".to_owned(), super::EXIT_FAILED));
    assert_eq!(after(17), ("outcome_unknown".to_owned(), 3));

    let mut command = Cli::command();
    let help = command.find_subcommand_mut("sound-outline").expect("it");
    let help = help.render_long_help().to_string();
    for said in ["最後の 16 個", "outcome_unknown", "終了コード 3"] {
        assert!(help.contains(said), "{said}\n{help}");
    }
}

/// 読み込みを、進める側に渡す。
struct Loads(std::sync::mpsc::Sender<aoto_app::Load>);

impl aoto_app::SampleLoader for Loads {
    fn load(&mut self, load: aoto_app::Load) -> Result<(), String> {
        self.0.send(load).map_err(|error| error.to_string())
    }
}

#[test]
fn the_outline_of_a_loaded_sound_is_printed() {
    let workspace = Workspace::new();
    let sound = workspace.dir.join(KICK);
    std::fs::write(&sound, wav(3)).expect("wav");
    let (asked, loads) = std::sync::mpsc::channel();
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {});
    let app = app.with_loader(Loads(asked), aoto_app::SAMPLE_BUDGET_BYTES);
    let live = LiveApp::with_works(workspace.dir.join("app.sock"), app);
    let run = |arguments: &[&str]| {
        run_with(&cli(&["--live"], &words(arguments)), &live.socket)
            .map(|output| serde_json::from_str::<serde_json::Value>(&output).expect("json"))
            .map_err(|error| super::failure_report(&error).1)
    };
    run(&["asset-import", &sound.to_string_lossy()]).expect("import");
    run(&["track-add", "T"]).expect("track");
    assert_eq!(run(&["sample-outline", "1"]), Err(super::EXIT_FAILED));
    run(&["track-set-sample", "1", "1"]).expect("choose");
    let load = loads.try_recv().expect("a load");
    live.app().execute(load.run()).expect("loaded");
    let shown = run(&["sample-outline", "1"]).expect("outline");
    let outline = &shown["sample_outline"];
    assert_eq!(
        outline["points"],
        serde_json::json!([[0, 0], [0, 0], [0, 0]])
    );
    assert_eq!(outline["asset"], shown["assets"][0]["id"]);
    // 無音には、打音がない。
    assert_eq!(outline["onsets"], serde_json::json!([]));
    assert_eq!(outline["onsets_left_out"], 0);
    let without = run(&["show"]).expect("show");
    assert!(without["sample_outline"].is_null(), "{without}");
}

/// 出力と入力の流れの代わり。録音が始まると、スレッドが両方のコールバックを、本当の時間の 10 倍の速さで呼ぶ。
#[derive(Default)]
struct Studio {
    stopping: Arc<std::sync::atomic::AtomicBool>,
    closed: Arc<std::sync::atomic::AtomicBool>,
    /// 呼ばれた録音の回数 (前提で断られた依頼が、入力を開いていないこと)。
    opened: Arc<std::sync::atomic::AtomicUsize>,
    /// 始まる境が、いつまでも来ない。
    held: bool,
    /// まだ読まれていない、演奏の印。
    marks: Vec<aoto_engine::marks::PlayedMark>,
}

/// `beat` 拍で起きたことの印。
fn played(beat: u32, what: aoto_engine::marks::Marked) -> aoto_engine::marks::PlayedMark {
    aoto_engine::marks::PlayedMark {
        frame: aoto_core::SampleFrame::ZERO,
        beat: aoto_core::Beats::from_f64(f64::from(beat)).expect("beats"),
        what,
    }
}

impl aoto_app::Sound for Studio {
    fn publish(&mut self, _: &aoto_app::Document) {}

    fn audio(
        &mut self,
        _: aoto_app::AudioAsk<'_>,
        _: &aoto_app::Document,
    ) -> Result<aoto_ipc::AudioReport, aoto_ipc::AudioRefusal> {
        Err(aoto_ipc::AudioRefusal::needs_app())
    }

    fn start_recording(
        &mut self,
        _: &aoto_app::Document,
    ) -> Result<aoto_recording::Reel, aoto_ipc::AudioRefusal> {
        use aoto_core::{Beats, RecordEdge, SampleFrame, TakeEnd};
        use aoto_recording::{Format, Microphone, Pick, Speaker};
        let (mut input, mut output, reel) = aoto_recording::record(Format {
            channels: 1,
            pick: Pick { first: 0, count: 1 },
            input_rate: 48_000,
            output_rate: 48_000,
            offset: 0,
        });
        self.opened.fetch_add(1, Ordering::SeqCst);
        self.stopping = Arc::default();
        self.closed = Arc::default();
        let (stopping, closed) = (Arc::clone(&self.stopping), Arc::clone(&self.closed));
        let held = self.held;
        std::thread::spawn(move || {
            let mut ended = false;
            for block in 0.. {
                if closed.load(Ordering::SeqCst) {
                    return;
                }
                let at = 1_000_000_000 + block * 10_000_000;
                output.clock(block * 480, Speaker::leaves_at(at), Beats::ZERO);
                let end = !ended && block > 5 && stopping.load(Ordering::SeqCst);
                if !held && (block == 5 || end) {
                    output.edge(RecordEdge {
                        frame: SampleFrame::new(block * 480),
                        latency: 0,
                        closed: end.then_some(Beats::ZERO),
                        complete: false,
                        opened: (!end).then_some(Beats::ZERO),
                        end: end.then_some(TakeEnd::Asked),
                    });
                    ended = end;
                }
                input.fill(&[0.25; 480], Microphone::reached_at(at));
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        });
        Ok(reel)
    }

    fn stop_recording(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    /// トラック 1 のはじめのクリップを、0 拍から鳴らす。
    fn start_performance(
        &mut self,
        document: &aoto_app::Document,
    ) -> Result<(), aoto_ipc::AudioRefusal> {
        use aoto_engine::marks::{Marked, Played};
        let track = &document.session().project().tracks[0];
        let now = Played::Clip {
            clip: track.clips[0].as_ref().expect("a clip").id,
            origin: aoto_core::ClipOrigin::at(aoto_core::Beats::ZERO),
            launch: 1,
        };
        let track = track.id;
        self.marks = vec![
            played(0, Marked::Began),
            played(0, Marked::Source { track, now }),
        ];
        Ok(())
    }

    fn end_performance(&mut self, why: aoto_core::TakeEnd) -> Vec<aoto_engine::marks::PlayedMark> {
        let mut left = std::mem::take(&mut self.marks);
        left.push(played(4, aoto_engine::marks::Marked::Ended(why)));
        left
    }

    fn performed(&mut self) -> Vec<aoto_engine::marks::PlayedMark> {
        std::mem::take(&mut self.marks)
    }

    fn end_recording(&mut self, husk: aoto_recording::Husk) -> aoto_app::InputEnd {
        self.closed.store(true, Ordering::SeqCst);
        drop(husk);
        aoto_app::InputEnd::default()
    }
}

struct Pen(std::sync::mpsc::Sender<aoto_app::Scribing>);

impl aoto_app::Scribe for Pen {
    fn start(&mut self, scribing: aoto_app::Scribing) -> Result<(), Box<aoto_app::Scribing>> {
        self.0
            .send(scribing)
            .map_err(|std::sync::mpsc::SendError(scribing)| Box::new(scribing))
    }
}

/// `studio` で録音できる、起動中のアプリ。書くスレッドも、本物と同じに回る。
///
/// 一緒に返すものを持っているあいだ、ほかのテストは子プロセスを作らない: 書き終えたテイクを、すぐに押さえ直せる。
fn recording_app(
    workspace: &Workspace,
    studio: Studio,
) -> (LiveApp, std::sync::MutexGuard<'static, ()>) {
    let alone = super::tests::without_children();
    let recovery = workspace.dir.join("recovery");
    let app = App::with_sound_and_recovery(Session::default(), studio, Ok(&recovery));
    let (scribings, received) = std::sync::mpsc::channel::<aoto_app::Scribing>();
    let live = LiveApp::serving(
        workspace.dir.join("app.sock"),
        app.with_scribe(Pen(scribings)),
    );
    std::thread::spawn({
        let app = Arc::downgrade(&live.app);
        move || {
            for mut scribing in received {
                let started = std::time::Instant::now();
                while !scribing.step(started.elapsed()) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                let recorded = scribing.finish();
                let Some(app) = app.upgrade() else { return };
                let _ = app.lock().expect("lock").execute(recorded);
            }
        }
    });
    (live, alone)
}

/// 起動中のアプリに `asked` を送った答え。
fn say(live: &LiveApp, asked: &[&str]) -> Result<serde_json::Value, String> {
    let output = run_with(&cli(&["--live"], &words(asked)), &live.socket);
    let output = output.map_err(|error| error.to_string())?;
    Ok(serde_json::from_str(&output).expect("json"))
}

/// スロット (1, `scene`) に録り始め、音が録れているところまで待って、テイクの名前を返す。
///
/// `record-start` は、始まる境を待っているところで返る。そこで止めれば、何も録れずに終わるのが正しい
/// ([`a_recording_stopped_before_it_begins_leaves_nothing`]) ので、テイクの要るテストは、時間ではなく、いまの段階を見て待つ。
fn start_a_take(live: &LiveApp, scene: &str) -> String {
    let ok = |line: &[&str]| say(live, line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    let mut shown = ok(&["record-start", "1", scene]);
    let take = shown["recording"]["take"].as_str().expect("a take");
    let take = take.to_owned();
    while shown["recording"]["state"] != "recording" {
        assert_eq!(shown["recording"]["take"], take.as_str(), "{shown}");
        std::thread::sleep(std::time::Duration::from_millis(1));
        shown = ok(&["take-status", &take]);
    }
    take
}

/// 始まる境の前に止めた録音は、何も残さずに終わる: 答えは `nothing` で、クリップもテイクも Undo の段も増えない。次の録音は始められる。
#[test]
fn a_recording_stopped_before_it_begins_leaves_nothing() {
    let workspace = Workspace::new();
    let studio = Studio {
        held: true,
        ..Studio::default()
    };
    let (live, _alone) = recording_app(&workspace, studio);
    let ok = |line: &[&str]| say(&live, line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    ok(&["audio-track-add", "Voice"]);
    ok(&["scene-add", "A"]);
    let before = ok(&["track-set-arm", "1", "true"]);
    for _ in 0..2 {
        let started = ok(&["record-start", "1", "1"]);
        assert_eq!(started["recording"]["state"], "waiting");
        let stopped = ok(&["record-stop"]);
        assert_eq!(stopped["take"]["take"], started["recording"]["take"]);
        assert_eq!(stopped["take"]["fate"]["state"], "nothing");
        assert_eq!(stopped["take"]["frames"], 0);
        assert_eq!(stopped["recording"], serde_json::Value::Null);
        for same in ["tracks", "revision", "undo_depth"] {
            assert_eq!(stopped[same], before[same], "{same}");
        }
        let listed = ok(&["take-list"]);
        assert_eq!(listed["takes"]["takes"], serde_json::json!([]));
    }
}

/// CLI だけで: アームして、録って、クリップにし、取り消し、テイクから戻し、捨てる。どの行も、結果が出てから返る。
#[test]
fn a_take_is_recorded_put_back_and_discarded_from_the_command_line() {
    let workspace = Workspace::new();
    let studio = Studio::default();
    let opened = Arc::clone(&studio.opened);
    let (live, _alone) = recording_app(&workspace, studio);
    let run = |line: &[&str]| say(&live, line);
    let ok = |line: &[&str]| run(line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    ok(&["audio-track-add", "Voice"]);
    ok(&["scene-add", "A"]);
    let refused = run(&["record-start", "1", "1"]).expect_err("not armed");
    assert!(refused.contains("track-set-arm 1 true"), "{refused}");
    ok(&["track-set-arm", "1", "true"]);
    let take = start_a_take(&live, "1");
    assert!(run(&["record-start", "1", "1"]).is_err(), "2 度めは断る");
    let stopped = ok(&["record-stop"]);
    assert_eq!(
        stopped["take"]["fate"]["state"], "placed",
        "{}",
        stopped["take"]
    );
    assert_eq!(stopped["recording"], serde_json::Value::Null);
    assert!(!stopped["tracks"][0]["clips"][0].is_null());
    assert_eq!(opened.load(Ordering::SeqCst), 1);

    // 次の録音が始まっても、名前で尋ねれば、前の録音の結果。
    ok(&["scene-add", "B"]);
    let second = start_a_take(&live, "2");
    let known = ok(&["take-status", &take]);
    assert_eq!(known["take"], stopped["take"]);
    // 前の録音の名前では、いまの録音は止まらない。
    let refused = run(&["record-stop", &take]).expect_err("another take");
    assert!(refused.contains("no longer being recorded"), "{refused}");
    let stopped = ok(&["record-stop"]);
    assert_eq!(
        stopped["take"]["fate"]["state"], "placed",
        "{}",
        stopped["take"]
    );
    ok(&["undo"]);
    let listed = ok(&["take-list"]);
    assert_eq!(listed["takes"]["takes"][1]["take"], second.as_str());
    ok(&["take-discard", &second]);

    ok(&["undo"]);
    ok(&["undo"]);
    let listed = ok(&["take-list"]);
    assert_eq!(listed["takes"]["takes"][0]["take"], take.as_str());
    let back = ok(&["take-recover", &take, "1", "1"]);
    assert!(!back["tracks"][0]["clips"][0].is_null());
    ok(&["take-discard", &take]);
    let listed = ok(&["take-list"]);
    assert_eq!(listed["takes"]["takes"], serde_json::json!([]));
}

/// CLI だけで: 演奏を録って、曲に並べ、取り消し、もう 1 度録って、捨てる。
#[test]
fn a_performance_is_laid_in_the_song_from_the_command_line() {
    let workspace = Workspace::new();
    let (live, _alone) = recording_app(&workspace, Studio::default());
    let run = |line: &[&str]| say(&live, line);
    let ok = |line: &[&str]| run(line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    ok(&["track-add", "Lead"]);
    ok(&["scene-add", "A"]);
    ok(&["clip-set", "1", "1", "Loop"]);
    let song =
        |shown: &serde_json::Value| shown["tracks"][0]["song"].as_array().map_or(0, Vec::len);
    let started = ok(&["song-record-start"]);
    assert!(started["song_recording"].is_object(), "{started}");
    let refused = run(&["song-record-start"]).expect_err("a second one");
    assert!(refused.contains("song-record-stop"), "{refused}");
    let refused = run(&["song-record-stop", "7"]).expect_err("another one");
    assert!(refused.contains("performance 7"), "{refused}");
    let stopped = ok(&["song-record-stop", "1"]);
    assert_eq!(stopped["song_recorded"]["placed"], 1);
    assert_eq!(stopped["song_recorded"]["end"], "asked");
    assert_eq!(stopped["song_recording"], serde_json::Value::Null);
    assert_eq!(song(&stopped), 1);
    assert_eq!(song(&ok(&["undo"])), 0);
    ok(&["song-record-start"]);
    let dropped = ok(&["song-record-cancel"]);
    assert_eq!(dropped["song_recording"], serde_json::Value::Null);
    assert_eq!(song(&dropped), 0);
    assert!(run(&["song-record-cancel"]).is_err());
}

/// キットは、起動中のアプリにも、同じ行で保存して当てられる。当てるのは Undo 1 回ぶん。
#[test]
fn a_kit_is_saved_and_loaded_in_the_running_app() {
    let workspace = Workspace::new();
    let side = Side::new(workspace.dir.join("side"));
    let app = recovering_app(&workspace.dir.join("recovery")).with_library(Ok(side.library()));
    let live = LiveApp::serving(workspace.dir.join("app.sock"), app);
    let ok = |line: &[&str]| say(&live, line).unwrap_or_else(|error| panic!("{line:?}: {error}"));
    let kit = |shown: &serde_json::Value, track: usize| -> Vec<serde_json::Value> {
        let pads = shown["tracks"][track]["pads"].as_array();
        let pads = pads.into_iter().flatten();
        pads.map(|pad| serde_json::json!([pad["name"], pad["note"], pad["pad_pan"]]))
            .collect()
    };
    ok(&["track-add", "Kit"]);
    ok(&["track-add", "Other"]);
    ok(&["pad-add", "1", "36", "--name", "Kick.wav"]);
    ok(&["pad-add", "1", "38", "--name", "Snare"]);
    ok(&["pad-add", "2", "50", "--name", "Old"]);
    let before = ok(&["show"]);
    ok(&["preset-save", "Kit", "1"]);
    let listed = ok(&["preset-list"]);
    let presets = listed["presets"]["presets"].as_array().expect("a list");
    let own = presets.iter().find(|own| own["name"] == "Kit");
    assert_eq!(own.expect("the kit")["pads"], 2);
    ok(&["preset-load", "Kit", "2"]);
    let loaded = ok(&["show"]);
    assert_eq!(kit(&loaded, 1).len(), 2);
    assert_eq!(kit(&loaded, 1), kit(&before, 0));
    let back = ok(&["undo"]);
    assert_eq!(back["tracks"], before["tracks"]);
}
