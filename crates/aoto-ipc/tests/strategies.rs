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

/// 依頼の前提 (`show` と音声の依頼には、ない)。
fn expected_of(request: &Request) -> Expected {
    request.expected().copied().unwrap_or(Expected::NOTHING)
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
    let generated: BTreeSet<&str> = all.iter().map(Request::name).collect();
    let every = Request::NAMES.iter().copied();
    let missing: Vec<&str> = every.filter(|name| !generated.contains(name)).collect();
    assert!(
        missing.is_empty(),
        "性質テストが作らない Request があります ({missing:?})。\n\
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
    for name in [
        "Dispatch",
        "New",
        "Open",
        "Save",
        "Batch",
        "Recover",
        "RecoveryDiscard",
        "Quit",
    ] {
        for document in [CURRENT_DOCUMENT, ANOTHER_DOCUMENT] {
            assert!(
                all.iter().any(|request| request.name() == name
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
