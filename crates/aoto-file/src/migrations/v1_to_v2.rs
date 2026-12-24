//! 版 1 → 版 2: トラック・シーン・クリップ・ノートに ID を振り、`Session` に `revision` と `next_id` を足す。
//!
//! 版 1 までは、ものを並び順 (番号) でしか区別できなかった。版 2 では、それぞれが変わらない `id` を持つ。
//!
//! # 振り方
//!
//! 履歴を古い順 (`undo` の先頭 → いまの `project` → `redo` の末尾から先頭) にたどり、
//! 初めて現れたものに 1 から順に ID を振る。同じものは、どの履歴の中でも同じ ID になる
//! (そうでないと、Undo するたびに ID が変わる)。隣り合う 2 つの状態はコマンド 1 つぶんしか違わないので、
//! 「同じもの」は次のように決まる。
//!
//! - 数が同じか増えたとき: 同じ位置のものが同じもの (コマンドは末尾にしか足さない)。
//! - 数が減ったとき: 残ったものは中身が変わっていないので、中身が同じものを前から順に対応させる。
//! - スロットのクリップ: 名前が同じなら同じクリップ (名前だけを変えるコマンドはなく、違う名前は `clip-set` での置き換え)。
//!
//! 1 つの状態の中では、シーン、トラック、そのクリップ、そのノートの順に振る。
//! こうして振った ID は、履歴が最初から残っているかぎり、版 2 の aoto が同じコマンド列を実行して配る ID と一致する。
//!
//! `next_id` は振った ID の次。`revision` は、この履歴を作れる最小のコマンド数
//! (`undo` の数 + `redo` の数 × 2。Redo できる状態 1 つは、編集 1 回と Undo 1 回のあと)。
//!
//! 入力だけで結果が決まるので、同じファイルを何度上げても同じ ID になる。

use serde_json::{Map, Value};

use super::Step;

pub const STEP: Step = Step {
    from: 1,
    run: migrate,
};

fn migrate(session: &mut Value) {
    let Some(session) = session.as_object_mut() else {
        return;
    };
    // すでに版 2 の形をしているものには触らない (封筒のない裸の Session は、版 0 として全部の手順を通る)。
    if session.contains_key("next_id") || session.contains_key("revision") {
        return;
    }
    let mut ids = Ids { next: 1 };
    let mut previous: Option<Value> = None;
    let mut number = |state: &mut Value| {
        ids.project(state, previous.as_ref());
        previous = Some(state.clone());
    };
    if let Some(Value::Array(undo)) = session.get_mut("undo") {
        undo.iter_mut().for_each(&mut number);
    }
    if let Some(project) = session.get_mut("project") {
        number(project);
    }
    if let Some(Value::Array(redo)) = session.get_mut("redo") {
        redo.iter_mut().rev().for_each(&mut number);
    }

    let count = |key: &str| {
        session
            .get(key)
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };
    let revision = count("undo") + 2 * count("redo");
    session.insert("revision".to_owned(), Value::from(revision));
    session.insert("next_id".to_owned(), Value::from(ids.next));
}

/// ID を配るカウンタ。
struct Ids {
    next: u64,
}

impl Ids {
    /// `before` (1 つ前の状態で同じもの) があればその ID を、なければ新しい ID を `entity` に書く。
    fn assign(&mut self, entity: &mut Map<String, Value>, before: Option<&Value>) {
        let id = before
            .and_then(|b| b.get("id"))
            .cloned()
            .unwrap_or_else(|| {
                let id = Value::from(self.next);
                self.next += 1;
                id
            });
        entity.insert("id".to_owned(), id);
    }

    /// `project` のすべてのものに ID を書く。`before` は 1 つ前の状態 (ID つき)。
    fn project(&mut self, project: &mut Value, before: Option<&Value>) {
        let old = |key: &str| {
            before
                .and_then(|b| b.get(key))
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice)
        };
        if let Some(Value::Array(scenes)) = project.get_mut("scenes") {
            let same = same_entities(old("scenes"), scenes);
            for (scene, before) in scenes.iter_mut().zip(same) {
                if let Some(scene) = scene.as_object_mut() {
                    self.assign(scene, before);
                }
            }
        }
        if let Some(Value::Array(tracks)) = project.get_mut("tracks") {
            let same = same_entities(old("tracks"), tracks);
            for (track, before) in tracks.iter_mut().zip(same) {
                if let Some(track) = track.as_object_mut() {
                    self.assign(track, before);
                    self.clips(track, before);
                }
            }
        }
    }

    fn clips(&mut self, track: &mut Map<String, Value>, before: Option<&Value>) {
        let Some(Value::Array(clips)) = track.get_mut("clips") else {
            return;
        };
        let old = before
            .and_then(|b| b.get("clips"))
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        for (index, clip) in clips.iter_mut().enumerate() {
            let Some(clip) = clip.as_object_mut() else {
                continue;
            };
            let before = old
                .get(index)
                .filter(|b| b.is_object() && b.get("name") == clip.get("name"));
            self.assign(clip, before);
            let old = before
                .and_then(|b| b.get("notes"))
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            if let Some(Value::Array(notes)) = clip.get_mut("notes") {
                let same = same_entities(old, notes);
                for (note, before) in notes.iter_mut().zip(same) {
                    if let Some(note) = note.as_object_mut() {
                        self.assign(note, before);
                    }
                }
            }
        }
    }
}

/// `new` のそれぞれについて、1 つ前の状態 (`old`、ID つき) で同じものだったもの。
fn same_entities<'a>(old: &'a [Value], new: &[Value]) -> Vec<Option<&'a Value>> {
    if new.len() >= old.len() {
        return (0..new.len()).map(|index| old.get(index)).collect();
    }
    let mut rest = old.iter();
    new.iter()
        .map(|entity| rest.find(|before| same_but_ids(before, entity)))
        .collect()
}

/// `id` の項目を除いて、同じ中身か。
fn same_but_ids(with_ids: &Value, plain: &Value) -> bool {
    match (with_ids, plain) {
        (Value::Object(a), Value::Object(b)) => {
            let fields = |map: &Map<String, Value>| map.keys().filter(|key| *key != "id").count();
            fields(a) == fields(b)
                && a.iter()
                    .filter(|(key, _)| *key != "id")
                    .all(|(key, value)| b.get(key).is_some_and(|other| same_but_ids(value, other)))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_but_ids(a, b))
        }
        _ => with_ids == plain,
    }
}
