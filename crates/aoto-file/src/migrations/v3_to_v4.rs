//! 版 3 → 版 4: Undo / Redo の履歴を、プロジェクトの写しの並びから、変更の並びに書き直す。
//!
//! 版 3 までは、履歴がコマンドごとにプロジェクトを丸ごと持っていた (`undo` と `redo` がプロジェクトの配列)。
//! ファイルの大きさが「履歴の長さ × プロジェクトの大きさ」で増えるので、版 4 では変更だけを持つ
//! (`history`。中身は `aoto_core` の履歴: いちばん古い状態の位置 `base`、取り消せる変更 `undo`、
//! やり直せる変更 `redo`、次に付ける位置 `next_position`)。
//!
//! # 手順
//!
//! 1. 状態を古い順に並べる: `undo` の先頭 → いまの `project` → `redo` の末尾から先頭。
//! 2. 隣り合う 2 つの状態の違いを、変更の並びにする ([`diff`])。これが履歴の 1 段になる。
//! 3. 位置の番号を振る: いちばん古い状態が 0、そこから 1 ずつ。`next_position` は、いちばん新しい状態の次。
//!    いまの `project` より前の段が `undo` (古い順)、あとの段が `redo` (すぐやり直すものが末尾)。
//! 4. `undo` と `redo` を消して `history` を置く。`project`・`revision`・`next_id` は変えない。
//!
//! # 違いの取り方
//!
//! 版 3 の aoto が保存した履歴は、隣どうしがコマンド 1 つぶんしか違わない。その違いは、版 4 の aoto が
//! 同じコマンドを実行して残す変更と同じ並びになる (ノートを 1 つだけ残したクリップの `notes-clear` と、
//! 何も変えなかったコマンドを除く。どちらも、取り消し・やり直しの結果は同じ)。
//!
//! 手で書き換えたファイルのように、コマンドでは起きない違いも、変更の並びで表せるかぎり表す:
//! ものの対応は ID で取り、消えたもの・現れたもの・値が変わったものを、それぞれの変更にする。
//! 残ったものの並び順が前後で違う、シーンの名前が変わった、などは、トラックとシーンを丸ごと入れ替える変更にする
//! (クリップの中なら、スロットを丸ごと入れ替える)。値や ID が正しいかどうかは見ない (あとの検査が、段の番号つきで断る)。
//!
//! 形が合わない (配列やオブジェクトのはずのところが違う) ときは、何もせずに残す
//! (あとの型つきの読み取りが、場所つきで断る)。`history` がすでにあれば、版 4 の形なので触らない
//! (封筒のない裸の `Session` は、版 0 としてすべての手順を通る)。入力だけで結果が決まり、もう一度通しても変わらない。

use serde_json::{json, Map, Value};

use super::Step;

pub const STEP: Step = Step {
    from: 3,
    run: migrate,
};

fn migrate(session: &mut Value) {
    let Some(session) = session.as_object_mut() else {
        return;
    };
    if session.contains_key("history") {
        return;
    }
    let Some(history) = history_of(session) else {
        return;
    };
    session.remove("undo");
    session.remove("redo");
    session.insert("history".to_owned(), history);
}

/// 版 3 のペイロードから、版 4 の `history` を作る。形が合わなければ `None`。
fn history_of(session: &Map<String, Value>) -> Option<Value> {
    let undo = session.get("undo")?.as_array()?;
    let redo = session.get("redo")?.as_array()?;
    let project = session.get("project")?;
    let states: Vec<&Value> = undo
        .iter()
        .chain(std::iter::once(project))
        .chain(redo.iter().rev())
        .collect();
    let mut entries = Vec::new();
    for (index, (older, newer)) in states.iter().zip(states.iter().skip(1)).enumerate() {
        entries.push(json!({ "position": index + 1, "changes": diff(older, newer)? }));
    }
    let next_position = entries.len() + 1;
    let mut redo = entries.split_off(undo.len());
    redo.reverse();
    Some(json!({
        "base": 0,
        "undo": entries,
        "redo": redo,
        "next_position": next_position,
    }))
}

fn id(item: &Value) -> Option<u64> {
    item.get("id")?.as_u64()
}

fn ids(items: &[Value]) -> Option<Vec<u64>> {
    items.iter().map(id).collect()
}

/// `older` のうち `newer` にも残っているものが、`newer` でも同じ順に並んでいるか。
fn keeps_order(older: &[u64], newer: &[u64]) -> bool {
    let kept = older.iter().filter(|id| newer.contains(id));
    let kept_in_newer = newer.iter().filter(|id| older.contains(id));
    kept.eq(kept_in_newer)
}

/// トラックの設定値: `id` と `clips` 以外のすべて。
fn settings(track: &Value) -> Option<Value> {
    let mut settings = track.as_object()?.clone();
    settings.remove("id");
    settings.remove("clips");
    Some(Value::Object(settings))
}

fn clips_mut(track: &mut Value) -> Option<&mut Vec<Value>> {
    track.get_mut("clips")?.as_array_mut()
}

/// 状態 `older` を `newer` にする変更の並び。形が合わなければ `None`。
fn diff(older: &Value, newer: &Value) -> Option<Vec<Value>> {
    let mut changes = Vec::new();
    let (tempo, new_tempo) = (older.get("tempo")?, newer.get("tempo")?);
    if tempo != new_tempo {
        changes.push(json!({ "type": "tempo", "before": tempo, "after": new_tempo }));
    }
    // ここから下は、`tracks` と `scenes` を、変更を 1 つ出すたびに同じように書き換えながら進む。
    let mut tracks = older.get("tracks")?.as_array()?.clone();
    let mut scenes = older.get("scenes")?.as_array()?.clone();
    let new_tracks = newer.get("tracks")?.as_array()?;
    let new_scenes = newer.get("scenes")?.as_array()?;
    let (track_ids, scene_ids) = (ids(&tracks)?, ids(&scenes)?);
    let (new_track_ids, new_scene_ids) = (ids(new_tracks)?, ids(new_scenes)?);

    let same_scene = |scene: &Value| {
        !new_scenes
            .iter()
            .any(|new| id(new) == id(scene) && new != scene)
    };
    let in_place = keeps_order(&track_ids, &new_track_ids)
        && keeps_order(&scene_ids, &new_scene_ids)
        && scenes.iter().all(same_scene);
    let stays =
        |ids: &[u64], item: &Value| in_place && id(item).is_some_and(|id| ids.contains(&id));

    // なくなるトラックを、後ろから消す。
    for index in (0..tracks.len()).rev() {
        if !stays(&new_track_ids, tracks.get(index)?) {
            let value = tracks.remove(index);
            changes.push(json!({ "type": "track_removed", "track": index + 1, "value": value }));
        }
    }
    // なくなるシーンを、後ろから消す。その行に残っているクリップは、先にスロットを空にする。
    for index in (0..scenes.len()).rev() {
        if stays(&new_scene_ids, scenes.get(index)?) {
            continue;
        }
        for (track_index, track) in tracks.iter_mut().enumerate() {
            let clips = clips_mut(track)?;
            if index >= clips.len() {
                return None;
            }
            let clip = clips.remove(index);
            if !clip.is_null() {
                changes.push(json!({
                    "type": "slot", "track": track_index + 1, "scene": index + 1,
                    "before": clip, "after": null,
                }));
            }
        }
        let value = scenes.remove(index);
        changes.push(json!({ "type": "scene_removed", "scene": index + 1, "value": value }));
    }
    // 現れるシーンを、前から足す。残っているトラックには、その位置に空のスロットが入る。
    for (index, scene) in new_scenes.iter().enumerate() {
        if scenes.get(index).and_then(id) == id(scene) {
            continue;
        }
        scenes.insert(index, scene.clone());
        for track in &mut tracks {
            let clips = clips_mut(track)?;
            if index > clips.len() {
                return None;
            }
            clips.insert(index, Value::Null);
        }
        changes.push(json!({ "type": "scene_added", "scene": index + 1, "value": scene }));
    }
    // 現れるトラックを、前から足す。残っているトラックは、中身の違いを変更にする。
    for (index, new_track) in new_tracks.iter().enumerate() {
        let number = index + 1;
        if tracks.get(index).and_then(id) != id(new_track) {
            tracks.insert(index, new_track.clone());
            changes.push(json!({ "type": "track_added", "track": number, "value": new_track }));
            continue;
        }
        let track = tracks.get(index)?;
        let (before, after) = (settings(track)?, settings(new_track)?);
        if before != after {
            changes.push(json!({
                "type": "track_settings", "track": number, "before": before, "after": after,
            }));
        }
        let clips = track.get("clips")?.as_array()?;
        let new_clips = new_track.get("clips")?.as_array()?;
        if clips.len() != new_clips.len() {
            return None;
        }
        for (scene_index, (clip, new_clip)) in clips.iter().zip(new_clips).enumerate() {
            diff_slot((number, scene_index + 1), clip, new_clip, &mut changes)?;
        }
    }
    Some(changes)
}

/// スロット 1 つの違いを変更にする。`at` は (トラックの番号, シーンの番号)。
fn diff_slot(
    (track, scene): (usize, usize),
    clip: &Value,
    new_clip: &Value,
    changes: &mut Vec<Value>,
) -> Option<()> {
    if clip == new_clip {
        return Some(());
    }
    let replace = || json!({ "type": "slot", "track": track, "scene": scene, "before": clip, "after": new_clip });
    if clip.is_null() || new_clip.is_null() {
        changes.push(replace());
        return Some(());
    }
    let mut notes = clip.get("notes")?.as_array()?.clone();
    let new_notes = new_clip.get("notes")?.as_array()?;
    let (note_ids, new_note_ids) = (ids(&notes)?, ids(new_notes)?);
    let (length, new_length) = (clip.get("length_beats")?, new_clip.get("length_beats")?);
    let same_clip = id(clip)? == id(new_clip)? && clip.get("name")? == new_clip.get("name")?;
    // `notes-clear` は、スロットの入れ替えとして残る (ノートが 1 つだけなら、`note-remove` と区別できない)。
    let cleared = notes.len() >= 2 && new_notes.is_empty() && length == new_length;
    if !same_clip || cleared || !keeps_order(&note_ids, &new_note_ids) {
        changes.push(replace());
        return Some(());
    }
    let resize = || json!({ "type": "clip_length", "track": track, "scene": scene, "before": length, "after": new_length });
    let grows = length.as_f64()? < new_length.as_f64()?;
    // はみ出しうる順を避ける: 消す → (伸ばす) → 書き換える → 足す → (縮める)。
    for index in (0..notes.len()).rev() {
        if !new_note_ids.contains(note_ids.get(index)?) {
            let value = notes.remove(index);
            changes.push(json!({
                "type": "note_removed", "track": track, "scene": scene, "note": index + 1, "value": value,
            }));
        }
    }
    if grows {
        changes.push(resize());
    }
    let kept = new_notes
        .iter()
        .filter(|note| id(note).is_some_and(|id| note_ids.contains(&id)));
    for (index, (note, new_note)) in notes.iter().zip(kept).enumerate() {
        if note != new_note {
            changes.push(json!({
                "type": "note", "track": track, "scene": scene, "note": index + 1,
                "before": note, "after": new_note,
            }));
        }
    }
    for (index, new_note) in new_notes.iter().enumerate() {
        if !note_ids.contains(new_note_ids.get(index)?) {
            changes.push(json!({
                "type": "note_added", "track": track, "scene": scene, "note": index + 1, "value": new_note,
            }));
        }
    }
    if !grows && length != new_length {
        changes.push(resize());
    }
    Some(())
}
