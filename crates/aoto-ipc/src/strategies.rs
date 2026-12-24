//! テスト用: ランダムな [`Request`] を作る proptest の strategy。
//!
//! `proptest` feature を有効にしたときだけ存在する。`aoto-app` の性質テスト (失敗した依頼は何も変えない) と、
//! `aoto-cli` の性質テスト (どの依頼も CLI から実行できる) が同じ生成器を使うためのもの。

use std::path::PathBuf;

use aoto_core::strategies::{any_command, batch as commands, gesture};
use aoto_core::Revision;
use proptest::prelude::*;

use crate::Request;

/// 前提にする revision。たいていは付けない。付けるなら、当たることも外れることもある小さな数。
fn expected() -> impl Strategy<Value = Option<Revision>> {
    prop_oneof![
        4 => Just(None),
        1 => (0u64..40).prop_map(|revision| Some(Revision::from(revision))),
    ]
}

/// [`aoto_core::Command`] を実行する依頼。通るものも通らないものも、古い revision を前提にしたものも、
/// ジェスチャーの合言葉つきのものも含む。
pub fn dispatch() -> impl Strategy<Value = Request> {
    (any_command(), expected(), gesture()).prop_map(|(command, expected_revision, gesture)| {
        Request::Dispatch {
            command,
            expected_revision,
            gesture,
        }
    })
}

/// 編集をまとめて実行する依頼。通るものも、途中のコマンドが通らないものも、空のものも含む。
pub fn batch() -> impl Strategy<Value = Request> {
    (commands(), expected(), gesture()).prop_map(|(commands, expected_revision, gesture)| {
        Request::Batch {
            commands,
            expected_revision,
            gesture,
        }
    })
}

/// 文書の操作 (新規・開く・保存)。場所は `paths` から選ぶ。
/// 読めないファイル・書けない場所を `paths` に混ぜておけば、失敗する依頼も出る。
///
/// # Panics
///
/// `paths` が空のとき。
pub fn document(paths: Vec<PathBuf>) -> impl Strategy<Value = Request> {
    let path = prop::sample::select(paths);
    prop_oneof![
        1 => Just(Request::New),
        3 => path.clone().prop_map(|path| Request::Open { path }),
        2 => Just(Request::Save { path: None }),
        3 => path.prop_map(|path| Request::Save { path: Some(path) }),
    ]
}

/// すべての依頼。[`Request`] に variant を足したら、ここにも足す
/// (足し忘れは `aoto-ipc/tests/strategies.rs` が失敗して教えてくれる)。
///
/// # Panics
///
/// `paths` が空のとき。
pub fn any_request(paths: Vec<PathBuf>) -> impl Strategy<Value = Request> {
    prop_oneof![
        1 => Just(Request::Show),
        6 => dispatch(),
        2 => batch(),
        3 => document(paths),
    ]
}
