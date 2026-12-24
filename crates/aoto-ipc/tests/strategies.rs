//! 依頼の生成器 ([`aoto_ipc::strategies`]) が、[`Request`] のすべての variant を作ること。

#![cfg(test)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use aoto_core::CommandClass;
use aoto_ipc::strategies::{any_request, batch, dispatch, document};
use aoto_ipc::{Request, RequestClass};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

/// variant の数。足すと [`index`] がコンパイルできなくなるので、そこに腕を足し、ここを増やす。
const VARIANTS: usize = 6;

/// どの variant か。「それ以外」の腕を書かない。
fn index(request: &Request) -> usize {
    match request {
        Request::Show => 0,
        Request::Dispatch { .. } => 1,
        Request::New => 2,
        Request::Open { .. } => 3,
        Request::Save { .. } => 4,
        Request::Batch { .. } => 5,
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
    let all = samples(any_request(paths()), 2000);
    let generated: BTreeSet<usize> = all.iter().map(index).collect();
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
            expected_revision: Some(_),
            ..
        }
    )));
    assert!(all
        .iter()
        .any(|request| matches!(request, Request::Save { path: None })));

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
}
