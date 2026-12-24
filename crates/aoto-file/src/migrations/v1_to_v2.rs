//! 版 1 → 版 2: トラック・シーン・クリップ・ノートに ID を振り、`Session` に `revision` と `next_id` を足す。
//!
//! 版 1 までは、ものを並び順 (番号) でしか区別できなかった。版 2 では、それぞれが変わらない `id` を持つ。
//!
//! # 振り方
//!
//! 履歴を古い順 (`undo` の先頭 → いまの `project` → `redo` の末尾から先頭) にたどり、
//! 初めて現れたものに 1 から順に ID を振る。1 つの状態の中では、シーン、トラック、そのクリップ、そのノートの順。
//!
//! 履歴の中の同じものには、同じ ID を振りたい (そうでないと、Undo するたびに ID が変わる)。
//! ただし、**1 つ前の状態のものと同じだと証明できるときだけ** ID を引き継ぎ、証明できなければ新しい ID を振る。
//! 別のものに同じ ID を振ると、その ID で指したコマンドが別のものを書き換えてしまう。
//! 同じものに別の ID を振っても、起きるのは「Undo をまたぐと ID が変わる」ことだけ。
//!
//! 証明に使うのは、隣り合う 2 つの状態がコマンド 1 つぶんしか違わないこと (版 1 の aoto が保存した履歴は、必ずそうなっている)。
//!
//! | 並び (シーン、トラック、クリップの中のノート) | 引き継ぐもの |
//! | --- | --- |
//! | 数が同じか、増えた | 同じ位置のもの (コマンドは、その場で書き換えるか、末尾に足すだけ) |
//! | 数が減った | 中身が等しいものの数が前後で同じ組だけを、並び順に対応させる。中身が等しいものの一部だけが消えた組は、どれが残ったか分からないので、残ったものすべてに新しい ID |
//!
//! | スロットのクリップ (同じトラックの同じ位置) | 引き継ぐか |
//! | --- | --- |
//! | 名前が違う | 引き継がない (名前だけを変えるコマンドはない。`clip-set` での置き換え) |
//! | 名前が同じで、ノートがあるか、長さが既定 (4 拍) でない | 引き継ぐ (`clip-set` が作るのは、空で既定の長さのクリップだけ) |
//! | 名前が同じで、空で既定の長さ。前も同じ中身で、プロジェクトのほかの場所が変わっている | 引き継ぐ (コマンドが変えたのは、ほかの場所) |
//! | 名前が同じで、空で既定の長さ。それ以外 | 引き継がない (同じ名前での `clip-set` かもしれない。`notes-clear` や、何も変えないコマンドの結果とも区別できない) |
//!
//! こうして振った ID は、上の「分からない」に当たる遷移がなく、履歴が最初から残っているかぎり、
//! 版 2 の aoto が同じコマンド列を実行して配る ID と一致する。
//!
//! `next_id` は振った ID の次。`revision` は、この履歴を作れる最小のコマンド数
//! (`undo` の数 + `redo` の数 × 2。Redo できる状態 1 つは、編集 1 回と Undo 1 回のあと)。
//!
//! 入力だけで結果が決まるので、同じファイルを何度上げても同じ ID になる。

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::Step;

pub const STEP: Step = Step {
    from: 1,
    check: None,
    run: migrate,
};

/// `clip-set` が作るクリップの長さ (拍)。版 1 のあいだ、ずっとこの値。
const NEW_CLIP_BEATS: f64 = 4.0;

fn migrate(session: &mut Value) {
    let Some(session) = session.as_object_mut() else {
        return;
    };
    // すでに版 2 の形をしているものには触らない (封筒のない裸の Session は、版 0 として全部の手順を通る)。
    if session.contains_key("next_id") || session.contains_key("revision") {
        return;
    }
    let mut ids = Ids { next: 1 };
    let mut previous: Option<State> = None;
    let mut number = |project: &mut Value| {
        let plain = project.clone();
        ids.project(project, previous.as_ref());
        previous = Some(State {
            plain,
            numbered: project.clone(),
        });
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

/// 1 つ前の状態。`plain` は ID を振る前の形、`numbered` は振ったあとの形 (並びは同じ)。
struct State {
    plain: Value,
    numbered: Value,
}

/// 1 つ前の状態の中の、ある 1 つのもの (またはその並び) を、ID を振る前と後の両方の形で指す。
#[derive(Clone, Copy)]
struct Before<'a> {
    plain: &'a Value,
    numbered: &'a Value,
}

impl<'a> Before<'a> {
    /// `key` の項目 (並び)。
    fn list(self, key: &str) -> Vec<Before<'a>> {
        let items = |value: &'a Value| {
            value
                .get(key)
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice)
        };
        items(self.plain)
            .iter()
            .zip(items(self.numbered))
            .map(|(plain, numbered)| Before { plain, numbered })
            .collect()
    }
}

/// ID を配るカウンタ。
struct Ids {
    next: u64,
}

impl Ids {
    /// `same` (1 つ前の状態で同じものだったと証明できたもの) があればその ID を、なければ新しい ID を `entity` に書く。
    fn assign(&mut self, entity: &mut Map<String, Value>, same: Option<Before<'_>>) {
        let inherited = same.and_then(|before| before.numbered.get("id")).cloned();
        let id = inherited.unwrap_or_else(|| {
            let id = Value::from(self.next);
            self.next += 1;
            id
        });
        entity.insert("id".to_owned(), id);
    }

    /// `project` のすべてのものに ID を書く。
    fn project(&mut self, project: &mut Value, previous: Option<&State>) {
        // 1 つ前の状態と何も違わない: どこも変えないコマンドのあと。
        let nothing_changed = previous.is_some_and(|state| state.plain == *project);
        let before = previous.map(|state| Before {
            plain: &state.plain,
            numbered: &state.numbered,
        });
        let old = |key: &str| before.map_or_default(|b| b.list(key));
        if let Some(Value::Array(scenes)) = project.get_mut("scenes") {
            let same = same_entities(&old("scenes"), scenes);
            for (scene, same) in scenes.iter_mut().zip(same) {
                if let Some(scene) = scene.as_object_mut() {
                    self.assign(scene, same);
                }
            }
        }
        if let Some(Value::Array(tracks)) = project.get_mut("tracks") {
            let same = same_entities(&old("tracks"), tracks);
            for (track, same) in tracks.iter_mut().zip(same) {
                if let Some(track) = track.as_object_mut() {
                    self.assign(track, same);
                    self.clips(track, same, nothing_changed);
                }
            }
        }
    }

    /// `track` のクリップとノートに ID を書く。`same` は、1 つ前の状態の同じトラック。
    fn clips(
        &mut self,
        track: &mut Map<String, Value>,
        same: Option<Before<'_>>,
        nothing_changed: bool,
    ) {
        let Some(Value::Array(clips)) = track.get_mut("clips") else {
            return;
        };
        let old = same.map_or_default(|track| track.list("clips"));
        for (index, clip) in clips.iter_mut().enumerate() {
            let same = old
                .get(index)
                .copied()
                .filter(|before| is_the_same_clip(*before, clip, nothing_changed));
            let Some(clip) = clip.as_object_mut() else {
                continue;
            };
            self.assign(clip, same);
            let old = same.map_or_default(|clip| clip.list("notes"));
            if let Some(Value::Array(notes)) = clip.get_mut("notes") {
                let same = same_entities(&old, notes);
                for (note, same) in notes.iter_mut().zip(same) {
                    if let Some(note) = note.as_object_mut() {
                        self.assign(note, same);
                    }
                }
            }
        }
    }
}

/// 同じスロットの `before` と `clip` が、同じクリップだと証明できるか (モジュール先頭の表)。
fn is_the_same_clip(before: Before<'_>, clip: &Value, nothing_changed: bool) -> bool {
    if !before.plain.is_object() || before.plain.get("name") != clip.get("name") {
        return false;
    }
    let empty = clip
        .get("notes")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty);
    let new_length = clip.get("length_beats").and_then(Value::as_f64) == Some(NEW_CLIP_BEATS);
    if empty && new_length {
        // `clip-set` が作る形。このクリップに触れていないと言えるのは、ほかの場所が変わったときだけ。
        return before.plain == clip && !nothing_changed;
    }
    true
}

/// `new` のそれぞれについて、1 つ前の状態 (`old`) で同じものだったと証明できるもの (モジュール先頭の表)。
fn same_entities<'a>(old: &[Before<'a>], new: &[Value]) -> Vec<Option<Before<'a>>> {
    if new.len() >= old.len() {
        return (0..new.len())
            .map(|index| old.get(index).copied())
            .collect();
    }
    // 中身が等しいものの組ごとに、前にいたものと、いま残っている数。
    let mut groups: BTreeMap<String, (Vec<Before<'a>>, usize)> = BTreeMap::new();
    for before in old {
        groups
            .entry(before.plain.to_string())
            .or_default()
            .0
            .push(*before);
    }
    for entity in new {
        groups.entry(entity.to_string()).or_default().1 += 1;
    }
    let mut taken: BTreeMap<String, usize> = BTreeMap::new();
    new.iter()
        .map(|entity| {
            let key = entity.to_string();
            let (before, remaining) = groups.get(&key)?;
            if before.len() != *remaining {
                return None;
            }
            let position = taken.entry(key).or_default();
            let same = before.get(*position).copied();
            *position += 1;
            same
        })
        .collect()
}
