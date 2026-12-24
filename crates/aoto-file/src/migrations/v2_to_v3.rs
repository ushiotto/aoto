//! 版 2 → 版 3: トラックの `playing` (再生中のシーン番号) を、プロジェクトと履歴から取り除く。
//!
//! 版 2 までは、何が鳴っているかがプロジェクトの一部で、ファイルにも Undo の履歴にも入っていた。
//! 版 3 では、再生の状態はプロジェクトの外 (`aoto_core::Runtime`) にあり、保存しない。
//!
//! # 手順
//!
//! 1. いまの `project` と、`undo` / `redo` のすべてのプロジェクトのトラックから `playing` を消す。値は見ない
//!    (版 2 でも、開いた直後は何も鳴らさなかった)。
//! 2. 隣り合う 2 つの状態が同じ中身になったら、1 つにまとめる。版 2 では、起動・停止も履歴に 1 つずつ残っていた。
//!    `playing` を消すと、それは「何も変えない Undo」になるので、履歴から外す。
//!    履歴は古い順に `undo` の先頭 → いまの `project` → `redo` の末尾から先頭、と並んでいる。
//!    いまの `project` は動かさず、それと同じ中身の隣 (`undo` の末尾、`redo` の末尾) を外す。
//!    同じ値を設定し直しただけの編集も、起動・停止と区別できないので、同じように外れる。
//!
//! `revision` と `next_id` は変えない (revision は減らさない。版 2 が数えた起動・停止のぶん、大きいままになる)。
//!
//! `playing` を持つトラックが 1 つもなければ、何もしない (すでに版 3 の形。封筒のない裸の `Session` は、
//! 版 0 としてすべての手順を通るので、ここにも来る)。入力だけで結果が決まり、もう一度通しても変わらない。

use serde_json::Value;

use super::Step;

pub const STEP: Step = Step {
    from: 2,
    check: None,
    run: migrate,
};

fn migrate(session: &mut Value) {
    let Some(session) = session.as_object_mut() else {
        return;
    };
    let mut dropped = false;
    for (key, value) in session.iter_mut() {
        match (key.as_str(), value) {
            ("project", project) => dropped |= drop_playing(project),
            ("undo" | "redo", Value::Array(history)) => {
                for project in history {
                    dropped |= drop_playing(project);
                }
            }
            _ => {}
        }
    }
    if !dropped {
        return;
    }
    let current = session.get("project").cloned();
    for key in ["undo", "redo"] {
        if let Some(Value::Array(history)) = session.get_mut(key) {
            // どちらの並びも、末尾がいまの状態の隣。
            history.dedup();
            if history.last() == current.as_ref() {
                history.pop();
            }
        }
    }
}

/// プロジェクト 1 つのトラックから `playing` を消す。消したものがあったか。
fn drop_playing(project: &mut Value) -> bool {
    let Some(Value::Array(tracks)) = project.get_mut("tracks") else {
        return false;
    };
    let mut dropped = false;
    for track in tracks.iter_mut().filter_map(Value::as_object_mut) {
        dropped |= track.remove("playing").is_some();
    }
    dropped
}
