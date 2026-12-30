//! 再生の状態は、保存される文書の外にある (ロードマップ R06 / #21)。
//!
//! 監査 (#15) の A3 と「停止状態を Undo が復活」: 再生の状態がプロジェクトと Undo の履歴に入っていたので、
//! 再生中にテンポを変えて保存し、開いて Undo すると、履歴の中の再生状態が戻って鳴り出していた。
//! ここでは、アプリの実行の入口 (`aoto-app`) とエンジン (`aoto-engine`) を通して、鳴らないことを音で確かめる。

#![cfg(test)]

use std::path::PathBuf;

use aoto_app::{App, Document};
use aoto_core::strategies::any_command;
use aoto_core::{Command, CommandClass, Runtime, Session};
use aoto_engine::{analyze, Engine};
use aoto_ipc::{Expected, Request};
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
    engine.render_project(
        doc.generation(),
        doc.session().project(),
        doc.session().runtime(),
        &mut out,
    );
    analyze(&out, SAMPLE_RATE).peak_db
}

fn dispatch(command: &Command) -> Request {
    Request::Dispatch {
        command: command.clone(),
        expected: Expected::NOTHING,
        gesture: None,
    }
}

fn save(path: Option<&PathBuf>) -> Request {
    Request::Save {
        path: path.cloned(),
        overwrite: None,
        expected: Expected::NOTHING,
    }
}

/// 開いた直後から、Undo / Redo を端から端までたどっても、1 サンプルも鳴らないこと。
fn assert_silent_through_the_whole_history(engine: &mut Engine, app: &mut App) {
    let silent = |engine: &mut Engine, doc: &Document, after: &str| {
        assert_eq!(doc.session().runtime().playing(), [], "{after}");
        assert_eq!(
            peak_db(engine, doc),
            None,
            "{after}: 何も起動していないのに音が出ました"
        );
    };
    silent(engine, app.document(), "open");
    while app.execute(&dispatch(&Command::Undo)).is_ok() {
        silent(engine, app.document(), "undo");
    }
    while app.execute(&dispatch(&Command::Redo)).is_ok() {
        silent(engine, app.document(), "redo");
    }
    while app.execute(&dispatch(&Command::Undo)).is_ok() {
        silent(engine, app.document(), "undo again");
    }
}

/// 監査の再現手順そのまま: 再生 → テンポを編集 → 保存 → 開く → Undo。
#[test]
fn play_edit_save_open_undo_is_silent() {
    let path = temp("audit");
    let mut engine = Engine::new(SAMPLE_RATE);
    let mut app = App::new(Session::demo(), |_| {});
    let launch = dispatch(&Command::SceneLaunch { scene: 3.into() });
    app.execute(&launch).expect("launch");
    assert!(
        peak_db(&mut engine, app.document()).is_some(),
        "起動したら鳴る"
    );
    app.execute(&dispatch(&Command::TempoSet { bpm: 140.0 }))
        .expect("tempo");
    assert!(
        peak_db(&mut engine, app.document()).is_some(),
        "編集しても鳴り続ける"
    );
    app.execute(&save(Some(&path))).expect("save");
    assert!(
        peak_db(&mut engine, app.document()).is_some(),
        "保存しても鳴り続ける"
    );
    let text = std::fs::read_to_string(&path).expect("read");
    assert!(
        !text.contains("playing") && !text.contains("runtime"),
        "{text}"
    );

    // 同じアプリで開き直す (エンジンは鳴らしていたときのまま)。
    app.execute(&Request::Open {
        path: path.clone(),
        expected: Expected::NOTHING,
    })
    .expect("open");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        peak_db(&mut engine, app.document()),
        None,
        "開いた直後は鳴らない"
    );
    app.execute(&dispatch(&Command::Undo)).expect("undo");
    assert_eq!(app.document().session().project().tempo, 174.0);
    assert_eq!(app.document().session().runtime(), &Runtime::default());
    assert_eq!(
        peak_db(&mut engine, app.document()),
        None,
        "Undo しても鳴らない"
    );
    assert!(
        app.execute(&dispatch(&Command::Undo)).is_err(),
        "起動は Undo の履歴に残っていない"
    );
    assert_silent_through_the_whole_history(&mut engine, &mut app);

    // 開いたあとで起動すれば、鳴る。
    app.execute(&launch).expect("launch");
    assert!(peak_db(&mut engine, app.document()).is_some());
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn playback_never_dirties_the_document_and_nothing_plays_after_open(
        cmds in prop::collection::vec(any_command(), 0..60),
        new in any::<bool>(),
    ) {
        let path = temp("property");
        let mut engine = Engine::new(SAMPLE_RATE);
        let mut app = App::new(Session::demo(), |_| {});
        app.execute(&save(Some(&path))).expect("save");
        let saved = app.document().session().position();
        for c in &cmds {
            let before = app.document().clone();
            let result = app.execute(&dispatch(c));
            let doc = app.document();
            if result.is_err() {
                prop_assert_eq!(doc, &before);
                continue;
            }
            match c.class() {
                // 起動・停止は、保存していない変更にも、Undo の履歴にも、プロジェクトの revision にも現れない。
                CommandClass::Runtime => {
                    prop_assert_eq!(doc.dirty(), before.dirty(), "{:?}", c);
                    prop_assert_eq!(doc.session().undo_depth(), before.session().undo_depth());
                    prop_assert_eq!(doc.session().revision(), before.session().revision());
                    prop_assert_eq!(doc.generation(), before.generation());
                    prop_assert_eq!(
                        aoto_file::format::encode(doc.session()).expect("encode"),
                        aoto_file::format::encode(before.session()).expect("encode"),
                        "{:?} が、保存される中身を変えました", c
                    );
                }
                // 編集は、保存したときの状態から動かす。Undo / Redo でそこへ戻ったときだけ、変更なしに戻る。
                CommandClass::Edit => {
                    let back_at_the_save = doc.session().position() == saved;
                    prop_assert_eq!(doc.dirty(), !back_at_the_save, "{:?}", c);
                    prop_assert!(
                        !back_at_the_save
                            || matches!(c, Command::Undo | Command::Redo)
                            // 何も変えなかった。
                            || doc.session().project() == before.session().project(),
                        "{:?} が、保存したときの状態に戻りました", c
                    );
                }
            }
        }

        // 保存して開く (または新規) と、世代が進み、何も鳴っていない。履歴をどうたどっても鳴り出さない。
        let generation = app.document().generation();
        app.execute(&save(None)).expect("save");
        let _ = peak_db(&mut engine, app.document());
        let replace = if new {
            Request::New {
            expected: Expected::NOTHING,
        }
        } else {
            Request::Open {
            path: path.clone(),
            expected: Expected::NOTHING,
        }
        };
        app.execute(&replace).expect("replace");
        let _ = std::fs::remove_file(&path);
        prop_assert_ne!(app.document().generation(), generation);
        prop_assert_eq!(app.document().session().runtime(), &Runtime::default());
        assert_silent_through_the_whole_history(&mut engine, &mut app);
    }
}
