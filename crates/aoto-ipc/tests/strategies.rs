//! 依頼の生成器 ([`aoto_ipc::strategies`]) が、[`Request`] のすべての variant を作ること。

#![cfg(test)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use aoto_core::CommandClass;
use aoto_ipc::strategies::{
    aim, any_request, batch, dispatch, document, ANOTHER_DOCUMENT, CURRENT_DOCUMENT,
};
use aoto_ipc::{DocumentId, Expected, Request, RequestClass};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

/// variant の数。足すと [`index`] がコンパイルできなくなるので、そこに腕を足し、ここを増やす。
const VARIANTS: usize = 66;

/// どの variant か。「それ以外」の腕を書かない。
fn index(request: &Request) -> usize {
    match request {
        Request::Show => 0,
        Request::Dispatch { .. } => 1,
        Request::New { .. } => 2,
        Request::Open { .. } => 3,
        Request::Save { .. } => 4,
        Request::Batch { .. } => 5,
        Request::Recover { .. } => 6,
        Request::RecoveryDiscard { .. } => 7,
        Request::AudioStatus => 8,
        Request::AudioDevices => 9,
        Request::AudioSet { .. } => 10,
        Request::AudioRestart { .. } => 11,
        Request::Quit { .. } => 12,
        Request::Meters => 13,
        Request::AssetImport { .. } => 14,
        Request::AssetLocate { .. } => 15,
        Request::AssetVerify => 16,
        Request::AssetUnused => 17,
        Request::AssetPurge { .. } => 18,
        Request::AssetRestore { .. } => 19,
        Request::AssetCollect { .. } => 20,
        Request::JobStatus { .. } => 21,
        Request::JobCancel { .. } => 22,
        Request::MidiStatus => 23,
        Request::MidiSet { .. } => 24,
        Request::MidiSend { .. } => 25,
        Request::MidiLearn { .. } => 26,
        Request::SampleOutline { .. } => 27,
        Request::RecordStart { .. } => 28,
        Request::RecordStop { .. } => 29,
        Request::TakeList => 30,
        Request::TakeRecover { .. } => 31,
        Request::TakeDiscard { .. } => 32,
        Request::TakeStatus { .. } => 33,
        Request::PresetSave { .. } => 34,
        Request::PresetList => 35,
        Request::PresetLoad { .. } => 36,
        Request::PresetRename { .. } => 37,
        Request::PresetDelete { .. } => 38,
        Request::LibrarySet { .. } => 39,
        Request::MonitorListen { .. } => 40,
        Request::SoundFolders => 41,
        Request::SoundFolderAdd { .. } => 42,
        Request::SoundFolderRemove { .. } => 43,
        Request::SoundScan { .. } => 44,
        Request::SoundSearch { .. } => 45,
        Request::Touch { .. } => 46,
        Request::SoundOutline { .. } => 47,
        Request::SoundPlay { .. } => 48,
        Request::SoundStop => 49,
        Request::SoundPlaySet { .. } => 50,
        Request::ClipDetail { .. } => 51,
        Request::Export { .. } => 52,
        Request::LineDetail { .. } => 53,
        Request::Bounce { .. } => 54,
        Request::SongRecordStart { .. } => 55,
        Request::SongRecordStop { .. } => 56,
        Request::SongRecordCancel { .. } => 57,
        Request::PadPlay { .. } => 58,
        Request::ClipSlice { .. } => 59,
        Request::ClipHear { .. } => 60,
        Request::MeterReset => 61,
        Request::MidiRead { .. } => 62,
        Request::MidiImport { .. } => 63,
        Request::AssetsImport { .. } => 65,
        Request::MidiExport { .. } => 64,
    }
}

/// 依頼の前提 (`show` と音声の依頼には、ない)。
fn expected_of(request: &Request) -> Expected {
    match request {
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
        | Request::MidiSend { .. } => Expected::NOTHING,
        Request::Dispatch { expected, .. }
        | Request::Batch { expected, .. }
        | Request::Touch { expected, .. }
        | Request::New { expected }
        | Request::Open { expected, .. }
        | Request::Save { expected, .. }
        | Request::Recover { expected, .. }
        | Request::AssetImport { expected, .. }
        | Request::AssetsImport { expected, .. }
        | Request::Bounce { expected, .. }
        | Request::ClipSlice { expected, .. }
        | Request::MidiImport { expected, .. }
        | Request::AssetLocate { expected, .. }
        | Request::AssetPurge { expected }
        | Request::RecordStart { expected, .. }
        | Request::RecordStop { expected, .. }
        | Request::SongRecordStart { expected }
        | Request::SongRecordStop { expected, .. }
        | Request::SongRecordCancel { expected, .. }
        | Request::TakeRecover { expected, .. }
        | Request::TakeDiscard { expected, .. }
        | Request::PresetSave { expected, .. }
        | Request::PresetLoad { expected, .. }
        | Request::PresetRename { expected, .. }
        | Request::PresetDelete { expected, .. }
        | Request::LibrarySet { expected, .. }
        | Request::SoundFolderAdd { expected, .. }
        | Request::SoundFolderRemove { expected, .. }
        | Request::SoundScan { expected, .. }
        | Request::MidiLearn { expected, .. }
        | Request::PadPlay { expected, .. }
        | Request::ClipHear { expected, .. }
        | Request::MonitorListen { expected, .. }
        | Request::AssetRestore { expected, .. }
        | Request::AssetCollect { expected, .. }
        | Request::RecoveryDiscard { expected, .. }
        | Request::Quit { expected, .. } => *expected,
    }
}

fn samples(strategy: impl Strategy<Value = Request>, count: usize) -> Vec<Request> {
    let mut runner = TestRunner::deterministic();
    (0..count)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn paths() -> Vec<PathBuf> {
    vec![PathBuf::from("a.aoto")]
}

#[test]
fn the_strategies_generate_every_request_in_every_class() {
    let all = samples(any_request(paths()), 4000);
    let generated: BTreeSet<usize> = all.iter().map(index).collect();
    assert!(
        generated.iter().all(|index| *index < VARIANTS),
        "VARIANTS が、index の数より少ない (足りないぶんの variant が作られなくても、下の検査が気づきません)。\
         VARIANTS を、index のいちばん大きい番号 + 1 にしてください。"
    );
    let missing: Vec<usize> = (0..VARIANTS).filter(|i| !generated.contains(i)).collect();
    assert!(
        missing.is_empty(),
        "性質テストが作らない Request があります (index {missing:?})。\n\
         crates/aoto-ipc/src/strategies.rs の any_request に、その variant を作る行を足してください。\n\
         そうすると「失敗した依頼は何も変えない」(aoto-app) と「どの依頼も CLI から実行できる」(aoto-cli) が\
         新しい Request にも検査されます。"
    );
    assert!(all.iter().any(|request| matches!(
        request,
        Request::Dispatch {
            expected: Expected {
                revision: Some(_),
                ..
            },
            ..
        }
    )));
    // 文書を前提にした依頼は、どの種類にも、当たるものと外れるものがある。
    for (name, of_kind) in [
        ("dispatch", index(&Request::Show) + 1),
        ("new", 2),
        ("open", 3),
        ("save", 4),
        ("batch", 5),
        ("recover", 6),
        ("recovery-discard", 7),
        ("quit", 12),
    ] {
        for document in [CURRENT_DOCUMENT, ANOTHER_DOCUMENT] {
            assert!(
                all.iter().any(|request| index(request) == of_kind
                    && expected_of(request).document == Some(document)),
                "{name}: {document} を前提にした依頼がありません"
            );
        }
    }
    // 置き換えるのは「いまの文書」だけ。
    let here = DocumentId::fresh();
    for request in &all {
        let aimed = expected_of(&aim(request, here));
        let was = expected_of(request);
        assert_eq!(aimed.revision, was.revision);
        assert_eq!(
            aimed.document,
            was.document
                .map(|document| if document == CURRENT_DOCUMENT {
                    here
                } else {
                    document
                })
        );
    }
    assert!(all
        .iter()
        .any(|request| matches!(request, Request::Save { path: None, .. })));

    // 生成器の分け方は、型の分類 (Request::class) と同じ。
    for request in samples(document(paths()), 500) {
        assert_eq!(request.class(), RequestClass::Document, "{request:?}");
    }
    let classes: Vec<RequestClass> = samples(dispatch(), 2000)
        .iter()
        .map(Request::class)
        .collect();
    for class in [CommandClass::Edit, CommandClass::Runtime] {
        assert!(classes.contains(&RequestClass::Command(class)), "{class:?}");
    }
    assert!(classes
        .iter()
        .all(|class| matches!(class, RequestClass::Command(_))));
    // バッチは編集。合言葉つきの依頼も、空のバッチも作る。
    let batches = samples(batch(), 500);
    for request in &batches {
        assert_eq!(
            request.class(),
            RequestClass::Command(CommandClass::Edit),
            "{request:?}"
        );
    }
    assert!(batches
        .iter()
        .any(|request| matches!(request, Request::Batch { commands, .. } if commands.is_empty())));
    assert!(batches
        .iter()
        .any(|request| matches!(request, Request::Batch { commands, .. } if commands.len() > 1)));
    assert!(all.iter().any(|request| matches!(
        request,
        Request::Dispatch {
            gesture: Some(_),
            ..
        } | Request::Batch {
            gesture: Some(_),
            ..
        }
    )));
    assert_eq!(Request::Show.class(), RequestClass::Read);
    // 音声の依頼: 状態と一覧は読むだけ、設定と開き直しはアプリの設定。空の変更も、知らないデバイスも作る。
    let audio = samples(aoto_ipc::strategies::audio(), 500);
    for request in &audio {
        let reads = matches!(
            request,
            Request::AudioStatus | Request::AudioDevices | Request::Meters | Request::MidiStatus
        );
        let class = if reads {
            RequestClass::Read
        } else {
            RequestClass::Settings
        };
        assert_eq!(request.class(), class, "{request:?}");
    }
    assert!(audio
        .iter()
        .any(|request| matches!(request, Request::AudioSet { change, .. } if change.is_empty())));
    assert!(audio.iter().any(|request| matches!(
        request,
        Request::AudioSet { change, .. }
            if change.device == Some(aoto_ipc::DeviceChoice::Id("mock:gone".to_owned()))
    )));
    // MIDI のバイト列は、読めるものと、断られるものの両方。
    for reads in [true, false] {
        assert!(audio.iter().any(|request| matches!(
            request,
            Request::MidiSend { bytes, .. } if aoto_ipc::midi_messages(bytes).is_ok() == reads
        )));
    }
    // 出力チャンネルの組は、4 チャンネルのデバイスにあるものと、無いものの両方。
    for fits in [true, false] {
        assert!(audio.iter().any(|request| matches!(
            request,
            Request::AudioSet { change, .. }
                if change.pair.is_some_and(|pair| pair.is_on(4) == fits)
        )));
    }
}

/// テストのスレッドのスタックは 2 MiB。その半分で作れれば、依頼の種類が増えても、使う側のテストは溢れない。
/// (溢れると、このテストの名前を添えてプロセスごと止まる。`any_request` の `boxed` を見る。)
#[test]
fn requests_are_generated_in_a_small_stack() {
    let generate = || {
        let steps = prop::collection::vec((0usize..3, any_request(paths())), 24);
        let mut runner = TestRunner::deterministic();
        steps
            .new_tree(&mut runner)
            .expect("generate")
            .current()
            .len()
    };
    let thread = std::thread::Builder::new()
        .name("requests_are_generated_in_a_small_stack".to_owned())
        .stack_size(1 << 20);
    let made = thread.spawn(generate).expect("spawn").join();
    assert_eq!(made.expect("generated"), 24);
}
