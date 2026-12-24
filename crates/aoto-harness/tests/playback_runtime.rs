//! 再生の状態は、保存される文書の外にある (ロードマップ R06 / #21)。
//!
//! 監査 (#15) の A3 と「停止状態を Undo が復活」: 再生の状態がプロジェクトと Undo の履歴に入っていたので、
//! 再生中にテンポを変えて保存し、開いて Undo すると、履歴の中の再生状態が戻って鳴り出していた。
//! ここでは、ファイル (`aoto-file`) とエンジン (`aoto-engine`) を通して、鳴らないことを音で確かめる。

#![cfg(test)]

use std::path::PathBuf;

use aoto_core::strategies::any_command;
use aoto_core::{Command, CommandClass, Runtime, Session};
use aoto_engine::{analyze, Engine};
use aoto_file::Document;
use proptest::prelude::*;

const SAMPLE_RATE: u32 = 48_000;

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "aoto-harness-runtime-{name}-{}.aoto",
        std::process::id()
    ))
}

/// アプリの音声スレッドと同じ入力 (世代・プロジェクト・再生の状態) で、次の 1 ブロックを書いたときのピーク (dBFS)。
fn peak_db(engine: &mut Engine, doc: &Document) -> Option<f64> {
    let mut out = vec![0.0f32; 4096];
    engine.render(
        doc.generation(),
        doc.session.project(),
        doc.session.runtime(),
        &mut out,
    );
    analyze(&out, SAMPLE_RATE).peak_db
}

/// 開いた直後から、Undo / Redo を端から端までたどっても、1 サンプルも鳴らないこと。
fn assert_silent_through_the_whole_history(engine: &mut Engine, doc: &mut Document) {
    let silent = |engine: &mut Engine, doc: &Document, after: &str| {
        assert_eq!(doc.session.runtime().playing(), [], "{after}");
        assert_eq!(
            peak_db(engine, doc),
            None,
            "{after}: 何も起動していないのに音が出ました"
        );
    };
    silent(engine, doc, "open");
    while doc.dispatch(&Command::Undo).is_ok() {
        silent(engine, doc, "undo");
    }
    while doc.dispatch(&Command::Redo).is_ok() {
        silent(engine, doc, "redo");
    }
    while doc.dispatch(&Command::Undo).is_ok() {
        silent(engine, doc, "undo again");
    }
}

/// 監査の再現手順そのまま: 再生 → テンポを編集 → 保存 → 開く → Undo。
#[test]
fn play_edit_save_open_undo_is_silent() {
    let path = temp("audit");
    let mut engine = Engine::new(SAMPLE_RATE);
    let mut doc = Document::unsaved(Session::demo());
    doc.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    assert!(peak_db(&mut engine, &doc).is_some(), "起動したら鳴る");
    doc.dispatch(&Command::TempoSet { bpm: 140.0 })
        .expect("tempo");
    assert!(peak_db(&mut engine, &doc).is_some(), "編集しても鳴り続ける");
    doc.save(Some(&path)).expect("save");
    assert!(peak_db(&mut engine, &doc).is_some(), "保存しても鳴り続ける");
    let text = std::fs::read_to_string(&path).expect("read");
    assert!(
        !text.contains("playing") && !text.contains("runtime"),
        "{text}"
    );

    // 同じアプリで開き直す (エンジンは鳴らしていたときのまま)。
    doc.open(&path).expect("open");
    let _ = std::fs::remove_file(&path);
    assert_eq!(peak_db(&mut engine, &doc), None, "開いた直後は鳴らない");
    doc.dispatch(&Command::Undo).expect("undo");
    assert_eq!(doc.session.project().tempo, 174.0);
    assert_eq!(doc.session.runtime(), &Runtime::default());
    assert_eq!(peak_db(&mut engine, &doc), None, "Undo しても鳴らない");
    assert!(
        doc.dispatch(&Command::Undo).is_err(),
        "起動は Undo の履歴に残っていない"
    );
    assert_silent_through_the_whole_history(&mut engine, &mut doc);

    // 開いたあとで起動すれば、鳴る。
    doc.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    assert!(peak_db(&mut engine, &doc).is_some());
}

proptest! {
    #[test]
    fn playback_never_dirties_the_document_and_nothing_plays_after_open(
        cmds in prop::collection::vec(any_command(), 0..60),
        new in any::<bool>(),
    ) {
        let path = temp("property");
        let mut engine = Engine::new(SAMPLE_RATE);
        let mut doc = Document::unsaved(Session::demo());
        doc.save(Some(&path)).expect("save");
        for c in &cmds {
            let before = doc.clone();
            let result = doc.dispatch(c);
            if result.is_err() {
                prop_assert_eq!(&doc, &before);
                continue;
            }
            match c.class() {
                // 起動・停止は、保存していない変更にも、Undo の履歴にも、プロジェクトの revision にも現れない。
                CommandClass::Runtime => {
                    prop_assert_eq!(doc.dirty, before.dirty, "{:?}", c);
                    prop_assert_eq!(doc.session.undo_depth(), before.session.undo_depth());
                    prop_assert_eq!(doc.session.revision(), before.session.revision());
                    prop_assert_eq!(doc.generation(), before.generation());
                    prop_assert_eq!(
                        aoto_file::format::encode(&doc.session).expect("encode"),
                        aoto_file::format::encode(&before.session).expect("encode"),
                        "{:?} が、保存される中身を変えました", c
                    );
                }
                CommandClass::Edit => prop_assert!(doc.dirty, "{:?}", c),
            }
        }

        // 保存して開く (または新規) と、世代が進み、何も鳴っていない。履歴をどうたどっても鳴り出さない。
        let generation = doc.generation();
        doc.save(None).expect("save");
        let _ = peak_db(&mut engine, &doc);
        if new {
            doc.reset();
        } else {
            doc.open(&path).expect("open");
        }
        let _ = std::fs::remove_file(&path);
        prop_assert_ne!(doc.generation(), generation);
        prop_assert_eq!(doc.session.runtime(), &Runtime::default());
        assert_silent_through_the_whole_history(&mut engine, &mut doc);
    }
}
