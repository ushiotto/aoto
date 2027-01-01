//! ID・selector・revision の性質。
//!
//! - ID はプロジェクトの中で一意で、Undo / Redo を挟んでも 2 度配られない。
//! - ID は、ほかのものを足したり消したりしても同じものを指し続け、消えたあとはエラーになる (別のものを指さない)。
//! - 同じものを指す番号と ID は、同じ結果になる。
//! - 古い revision を前提にしたコマンドは断られ、何も変えない。
//!
//! ID の種類を取り違えるとコンパイルが通らないことは、`src/ids.rs` の先頭の `compile_fail` が確かめる。

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};

use aoto_core::strategies::{any_command, direct, edit};
use aoto_core::{
    rack_behind_the_source, ClipRef, Command, CommandClass, CommandError, NoteRef, Project,
    ProjectView, Ref, Revision, SceneRef, Session, TrackRef,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;
use serde_json::{json, Value};

/// ID を持つもの 1 つ。`own` は、それ自身の項目 (子と再生状態は入れない)。
#[derive(Debug, Clone, PartialEq)]
struct Entity {
    kind: &'static str,
    own: Value,
    /// 親をたどるための ID (トラック、クリップ)。
    track: Option<u64>,
    clip: Option<u64>,
}

/// プロジェクトの中のすべての ID と、その持ち主。同じ ID が 2 度出てきたら失敗する。
fn entities(project: &Project) -> BTreeMap<u64, Entity> {
    let mut all = BTreeMap::new();
    let mut add = |id: u64, entity: Entity| {
        assert!(
            all.insert(id, entity).is_none(),
            "id {id} が 2 度使われています"
        );
    };
    for scene in &project.scenes {
        let own = json!({ "name": scene.name });
        add(
            scene.id.get(),
            Entity {
                kind: "scene",
                own,
                track: None,
                clip: None,
            },
        );
    }
    for mapping in &project.mappings {
        let mut own = serde_json::to_value(mapping).expect("mapping");
        own.as_object_mut().expect("object").remove("id");
        add(
            mapping.id.get(),
            Entity {
                kind: "mapping",
                own,
                track: None,
                clip: None,
            },
        );
    }
    // マスターのデバイスには、親のトラックがない。
    let masters = project.master.devices.iter().map(|device| (None, device));
    let on_tracks = project.tracks.iter().flat_map(|track| {
        let own = Some(track.id.get());
        track.devices.iter().map(move |device| (own, device))
    });
    for (track, device) in masters.chain(on_tracks) {
        let mut own = serde_json::to_value(device).expect("device");
        own.as_object_mut().expect("object").remove("id");
        add(
            device.id.get(),
            Entity {
                kind: "device",
                own,
                track,
                clip: None,
            },
        );
    }
    let masters = project.master.lfos.iter().map(|lfo| (None, lfo));
    let on_tracks = project.tracks.iter().flat_map(|track| {
        let own = Some(track.id.get());
        track.lfos.iter().map(move |lfo| (own, lfo))
    });
    for (track, lfo) in masters.chain(on_tracks) {
        // 先は、先のもの (デバイス、センド) と一緒に消える: LFO 自身の中身には数えない。
        let mut own = serde_json::to_value(lfo).expect("lfo");
        for child in ["id", "targets"] {
            own.as_object_mut().expect("object").remove(child);
        }
        add(
            lfo.id.get(),
            Entity {
                kind: "lfo",
                own,
                track,
                clip: None,
            },
        );
    }
    for (host, racks) in project.racks() {
        let track = host
            .track()
            .map(|number| project.tracks[number - 1].id.get());
        let place = |kind, own| Entity {
            kind,
            own,
            track,
            clip: None,
        };
        for rack in racks {
            // ラック自身の中身は、ない (チェーンの並びは、チェーンの側で見る)。
            add(rack.id.get(), place("rack", json!({})));
            for chain in &rack.chains {
                // デバイスは、デバイス自身と一緒に消える: チェーンの中身には数えない。どのラックにいるかは、変わらない。
                let own = json!({
                    "rack": rack.id, "name": chain.name, "gain": chain.gain_db, "muted": chain.muted,
                });
                add(chain.id.get(), place("chain", own));
            }
            for turned in &rack.macros {
                // 先は、先のデバイスと一緒に消える: マクロ自身の中身には数えない。
                let own = json!({ "rack": rack.id, "name": turned.name, "value": turned.value });
                add(turned.id.get(), place("macro", own));
            }
        }
    }
    for track in &project.tracks {
        let mut own = serde_json::to_value(track).expect("track");
        for child in ["id", "clips", "devices", "racks", "lfos", "song", "pads"] {
            own.as_object_mut().expect("object").remove(child);
        }
        for pad in &track.pads {
            let mut own = serde_json::to_value(pad).expect("pad");
            own.as_object_mut().expect("object").remove("id");
            add(
                pad.id.get(),
                Entity {
                    kind: "pad",
                    own,
                    track: Some(track.id.get()),
                    clip: None,
                },
            );
        }
        add(
            track.id.get(),
            Entity {
                kind: "track",
                own,
                track: None,
                clip: None,
            },
        );
        for clip in track.every_clip() {
            let own = json!({ "name": clip.name, "length_beats": clip.length_beats });
            add(
                clip.id.get(),
                Entity {
                    kind: "clip",
                    own,
                    track: Some(track.id.get()),
                    clip: None,
                },
            );
            for note in clip.notes() {
                let mut own = serde_json::to_value(note).expect("note");
                own.as_object_mut().expect("object").remove("id");
                add(
                    note.id.get(),
                    Entity {
                        kind: "note",
                        own,
                        track: Some(track.id.get()),
                        clip: Some(clip.id.get()),
                    },
                );
            }
        }
    }
    all
}

fn ids(project: &Project) -> BTreeSet<u64> {
    entities(project).into_keys().collect()
}

/// JSON から作った selector つきのコマンド。
fn command(json: Value) -> Command {
    serde_json::from_value(json.clone()).unwrap_or_else(|e| panic!("{json}: {e}"))
}

fn by_id(id: u64) -> Value {
    json!({ "id": id })
}

/// `strategy` から決まった乱数で `count` 個取り出す。
fn samples<T>(strategy: impl Strategy<Value = T>, count: usize) -> Vec<T> {
    let mut runner = TestRunner::deterministic();
    (0..count)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

/// 違うのは、もうある曲の時間の線の点だけか (線の先も、トラックのほかの項目も同じ)。
fn only_its_lines_moved(was: &Entity, now: &Entity) -> bool {
    let split = |entity: &Entity| {
        let mut own = entity.own.clone();
        let lines = own.as_object_mut()?.remove("lines")?;
        let targets = lines.as_array()?.iter().map(|line| line["target"].clone());
        Some((own, targets.collect::<Vec<_>>()))
    };
    was.kind == "track" && split(was).is_some() && split(was) == split(now)
}

/// デモに、コマンドで作ったもの (デモの続きの ID を持つ) を足したセッション。
fn busy_session() -> Session {
    let mut s = Session::demo();
    for c in [
        json!({"type": "track_add", "name": "New"}),
        json!({"type": "scene_add", "name": "Late"}),
        json!({"type": "clip_set", "track": 7, "scene": 7, "name": "Fresh"}),
        json!({"type": "mapping_add", "source": {"input": null, "channel": 1, "control": {"cc": 7}},
               "target": {"type": "track_mix", "track": 1, "param": "pan"}}),
        json!({"type": "mapping_add", "source": {"input": "101", "channel": 1, "control": {"note": 36}},
               "target": {"type": "clip_launch", "track": 7, "scene": 7}}),
        json!({"type": "note_add", "track": 7, "scene": 7, "pitch": 60, "start": 0.0, "length": 1.0}),
        json!({"type": "note_add", "track": 7, "scene": 7, "pitch": 62, "start": 1.0, "length": 1.0}),
        json!({"type": "note_add", "track": 7, "scene": 7, "pitch": 64, "start": 2.0, "length": 1.0}),
        json!({"type": "lfo_add", "track": 1, "shape": "sine", "rate": {"beats": 4.0}}),
        json!({"type": "lfo_add", "track": 2, "shape": "square", "rate": {"hz": 2.0}}),
        json!({"type": "device_insert", "track": "master", "position": 1, "kind": "filter"}),
        json!({"type": "lfo_add", "track": "master", "shape": "triangle", "rate": {"beats": 8.0}}),
        json!({"type": "arrange_add", "track": 1, "scene": 1, "start": 0.0, "length": 6.0}),
        json!({"type": "arrange_add", "track": 1, "scene": 1, "start": 7.0, "length": 3.0}),
        json!({"type": "arrange_add", "track": 2, "scene": 3, "start": 1.0, "length": 9.0}),
        json!({"type": "rack_group", "track": 1, "first": 2, "last": 3}),
        json!({"type": "rack_chain_add", "track": 1, "rack": 1, "name": "Dry"}),
        json!({"type": "macro_add", "track": 1, "rack": 1, "name": "Push"}),
        json!({"type": "macro_add", "track": 1, "rack": 1, "name": null}),
        json!({"type": "macro_map", "track": 1, "macro": {"rack": 1, "macro": 1}, "device": 2, "param": "drive_db",
               "from": null, "to": 12.0}),
        json!({"type": "pad_add", "track": 1, "note": 38}),
        json!({"type": "pad_add", "track": 1, "note": 37, "high": 80}),
    ] {
        s.dispatch(&command(c)).expect("build");
    }
    s
}

/// 番号で指しているところを、いまの状態で同じものを指す ID に書き換える。書き換えた数も返す。
/// `clip_ids` のときは、クリップのあるスロットを (シーンの ID ではなく) クリップの ID で指す。
#[expect(
    clippy::too_many_lines,
    reason = "コマンド 1 つに 1 つの場合。組ごとのファイルに分けるまで (#392)"
)]
fn with_ids(original: &Command, project: &Project, clip_ids: bool) -> (Command, usize) {
    let mut json = serde_json::to_value(original).expect("serialize");
    let mut replaced = 0;
    let number = |value: &Value| value.as_u64().and_then(|n| usize::try_from(n).ok());
    // MIDI の割り当てと、割り当ての先 (先は、対象の項目を入れ子で持つ)。
    let mapping = number(&json["mapping"])
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| project.mappings.get(i));
    if let Some(mapping) = mapping {
        json["mapping"] = by_id(mapping.id.get());
        replaced += 1;
    }
    if let Command::MappingAdd { target, .. } = original {
        // 通らない先は、ID でも通らない: そのまま返す。
        if let Ok(target) = project.map_target(*target) {
            // もともと ID で指していた先は、書き換えたことにならない。
            let by_id = serde_json::to_value(target.by_id()).expect("target");
            replaced += usize::from(json["target"] != by_id);
            json["target"] = by_id;
        }
    }
    let track = number(&json["track"])
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| project.tracks.get(i));
    let scene_index = number(&json["scene"])
        .and_then(|n| n.checked_sub(1))
        .filter(|i| *i < project.scenes.len());
    let clip = track
        .zip(scene_index)
        .and_then(|(t, i)| t.clips.get(i)?.as_ref());
    let addresses_a_slot = !matches!(
        original,
        Command::SceneLaunch { .. } | Command::ClipSet { .. } | Command::ClipSetAudio { .. }
    );
    // 音の行き先 (センドの宛先と、入るグループ) と、鍵の出どころと、クリップの移る先。
    for field in ["to", "group", "source", "to_track"] {
        let target = number(&json[field])
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| project.tracks.get(i));
        if let Some(target) = target {
            json[field] = by_id(target.id.get());
            replaced += 1;
        }
    }
    let row = number(&json["to_scene"])
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| project.scenes.get(i));
    if let Some(row) = row {
        json["to_scene"] = by_id(row.id.get());
        replaced += 1;
    }
    // ドラムのパッド。デバイスの欄に書くとき (パラメータ) は、入れ子。その `note` は、ノート番号。
    let pad = |value: &Value| Some(track?.pads.get(number(value)?.checked_sub(1)?)?.id.get());
    if let Some(id) = pad(&json["pad"]) {
        json["pad"] = by_id(id);
        replaced += 1;
    }
    if let Some(id) = pad(&json["device"]["pad"]) {
        json["device"]["pad"] = by_id(id);
        replaced += 1;
    }
    let keyed = matches!(
        original,
        Command::PadAdd { .. } | Command::PadSetKeys { .. }
    );
    let note = number(&json["note"])
        .filter(|_| !keyed)
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| clip?.notes().get(i));
    if let Some(note) = note {
        json["note"] = by_id(note.id.get());
        replaced += 1;
    }
    // まとめて直すノートの並び。1 つでもいまの状態にある番号なら、書き換えたことになる。
    if matches!(original, Command::NotesAdd { .. }) {
        // 足すノートは、まだどれも指していない。
    } else if let Some(notes) = json["notes"].as_array_mut() {
        let own = |value: &Value| Some(clip?.notes().get(number(value)?.checked_sub(1)?)?.id.get());
        for value in notes {
            if let Some(id) = own(value) {
                *value = by_id(id);
                replaced += 1;
            }
        }
    }
    if let Some(index) = scene_index {
        json["scene"] = match clip {
            Some(clip) if clip_ids && addresses_a_slot => json!({ "clip": clip.id.get() }),
            _ => by_id(project.scenes[index].id.get()),
        };
        replaced += 1;
    }
    let chain = if json["track"] == "master" {
        Some(&project.master.devices)
    } else {
        track.map(|track| &track.devices)
    };
    let device = number(&json["device"])
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| chain?.get(i));
    if let Some(device) = device {
        json["device"] = by_id(device.id.get());
        replaced += 1;
    }
    for field in ["first", "last"] {
        let device = number(&json[field])
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| chain?.get(i));
        if let Some(device) = device {
            json[field] = by_id(device.id.get());
            replaced += 1;
        }
    }
    let racks = if json["track"] == "master" {
        Some(&project.master.racks)
    } else {
        track.map(|track| &track.racks)
    };
    let rack = number(&json["rack"])
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| racks?.get(i));
    if let Some(rack) = rack {
        json["rack"] = by_id(rack.id.get());
        replaced += 1;
    }
    let lane = number(&json["chain"])
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| {
            // パッドが名指しするのは、いつも、音源のすぐうしろのラックのもの。
            let named = json["type"] == "pad_set_chain";
            let behind = track.filter(|_| named);
            let behind = behind.and_then(|own| rack_behind_the_source(&own.devices, &own.racks));
            behind.or(rack)?.chains.get(i)
        });
    if let Some(lane) = lane {
        json["chain"] = by_id(lane.id.get());
        replaced += 1;
    }
    // マクロは、番号ならラックとの組で、ID ならそれだけで指す。
    let index = |field: &str| number(&json["macro"][field])?.checked_sub(1);
    let turned = index("rack").and_then(|i| racks?.get(i));
    let turned = turned.zip(index("macro"));
    if let Some(turned) = turned.and_then(|(rack, i)| rack.macros.get(i)) {
        json["macro"] = by_id(turned.id.get());
        replaced += 1;
    }
    // エンベロープの先 (入れ子で持つ) のデバイスと、センドの宛先。
    if !matches!(original, Command::MappingAdd { .. }) {
        let index = |field: &str| number(&json["target"][field])?.checked_sub(1);
        let device = index("device").and_then(|i| Some(chain?.get(i)?.id.get()));
        let to = index("to").and_then(|i| Some(project.tracks.get(i)?.id.get()));
        for (field, id) in [("device", device), ("to", to)] {
            if let Some(id) = id {
                json["target"][field] = by_id(id);
                replaced += 1;
            }
        }
    }
    let lfos = if json["track"] == "master" {
        Some(&project.master.lfos)
    } else {
        track.map(|track| &track.lfos)
    };
    let lfo = number(&json["lfo"])
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| lfos?.get(i));
    if let Some(lfo) = lfo {
        json["lfo"] = by_id(lfo.id.get());
        replaced += 1;
    }
    let placement = number(&json["placement"])
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| track?.song.get(i));
    if let Some(placement) = placement {
        json["placement"] = json!({ "clip": placement.clip.id.get() });
        replaced += 1;
    }
    if let Some(track) = track {
        json["track"] = by_id(track.id.get());
        replaced += 1;
    }
    (command(json), replaced)
}

/// `value` の中の `id` という欄の数すべて。ほかのものを指すところ (`stem`、`output`、割り当ての `target` の中など) は、持ち主ではない。
fn written_ids(value: &Value, all: &mut Vec<u64>) {
    match value {
        Value::Object(fields) => {
            all.extend(fields.get("id").and_then(Value::as_u64));
            let own = fields.iter().filter(|(key, _)| *key != "target");
            own.for_each(|(_, own)| written_ids(own, all));
        }
        Value::Array(items) => items.iter().for_each(|own| written_ids(own, all)),
        _ => {}
    }
}

/// [`entities`] が、プロジェクトに書かれる ID の持ち主を、1 つも落とさない。新しい持ち主を足して忘れれば、運によらず、ここで落ちる。
#[test]
fn every_id_in_the_project_has_an_entity_here() {
    let s = busy_session();
    let mut written = Vec::new();
    written_ids(&json!(s.project()), &mut written);
    written.sort_unstable();
    let known: Vec<u64> = ids(s.project()).into_iter().collect();
    assert_eq!(written, known);
    // どの種類も、見本に 1 つはある。マスターのものも。
    let all = entities(s.project());
    let kinds: BTreeSet<&str> = all.values().map(|own| own.kind).collect();
    let expected = [
        "chain", "clip", "device", "lfo", "macro", "mapping", "note", "pad", "rack", "scene",
        "track",
    ];
    assert_eq!(kinds, BTreeSet::from(expected));
    for kind in ["device", "lfo"] {
        let of_master = |own: &Entity| own.kind == kind && own.track.is_none();
        assert!(all.values().any(of_master), "{kind}");
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn ids_are_unique_and_never_handed_out_twice(
        cmds in prop::collection::vec(any_command(), 0..80)
    ) {
        let mut s = busy_session();
        // これまでに見たすべての ID と、その種類。
        let mut ever: BTreeMap<u64, &'static str> = BTreeMap::new();
        let remember = |ever: &mut BTreeMap<u64, &'static str>, project: &Project| {
            for (id, entity) in entities(project) {
                let kind = *ever.entry(id).or_insert(entity.kind);
                assert_eq!(kind, entity.kind, "id {id} が別の種類のものに使われました");
            }
        };
        remember(&mut ever, s.project());
        for c in &cmds {
            let before = ids(s.project());
            let notes = s.project().tracks.iter().flat_map(aoto_core::Track::every_clip);
            let notes = notes.map(|clip| clip.notes().len()).max().unwrap_or(0);
            let placements = s.project().placements();
            let racks = s.project().racks().flat_map(|(_, racks)| racks);
            let held = racks.flat_map(|own| &own.chains).map(|own| own.devices.len());
            let held = held.max().unwrap_or(0);
            let newest = ever.keys().next_back().copied().unwrap_or(0);
            if s.dispatch(c).is_err() {
                continue;
            }
            let created: Vec<u64> = ids(s.project()).difference(&before).copied().collect();
            if !matches!(c, Command::Undo | Command::Redo) {
                // 編集で現れた ID は、Undo で消えたものも含め、これまでのどの ID よりも新しい。
                for id in &created {
                    prop_assert!(*id > newest, "{c:?}: id {id} は前に使われています (最新は {newest})");
                }
                // トラックは、チェーンのデバイス 5 つと一緒に現れる。写したクリップは、ノートと一緒に現れる。ほかは 1 つずつ。
                let most = match c {
                    Command::TrackAdd { .. } => 6,
                    // ラックは、はじめのチェーンと一緒に現れる。
                    Command::RackGroup { .. } => 2,
                    // 写したチェーンは、中のデバイスと一緒に現れる。
                    Command::RackChainDuplicate { .. } => 1 + held,
                    // 曲では、下にあったものが割れれば、その右も新しい写しになる。
                    Command::ArrangeAdd { .. } | Command::ArrangeDuplicate { .. } => {
                        2 * (1 + notes)
                    }
                    // 写したものと、割れた右。
                    Command::PlacementsMove { .. } | Command::PlacementsCopy { .. } => {
                        2 * (1 + notes) * placements
                    }
                    Command::ArrangeScene { .. } => 2 * (1 + notes) * s.project().tracks.len(),
                    // トラックごとに、継ぎ目で割れた右。
                    Command::ArrangeInsertTime { .. } | Command::ArrangeDeleteTime { .. } => {
                        (1 + notes) * s.project().tracks.len()
                    }
                    Command::ClipCopy { .. }
                    | Command::ClipDuplicate { .. }
                    | Command::ArrangeMove { .. }
                    | Command::ArrangeTrim { .. }
                    | Command::ArrangeSplit { .. } => 1 + notes,
                    // シーンと、その行のクリップの写し。
                    Command::SceneDuplicate { .. } => 1 + (1 + notes) * s.project().tracks.len(),
                    // トラック (グループなら中身も) の写し: どの種類のものも、多くても 1 つずつ。
                    Command::TrackDuplicate { .. } => before.len(),
                    Command::NotesCopy { .. } => notes,
                    Command::NotesAdd { notes, .. } => notes.len(),
                    _ => 1,
                };
                prop_assert!(created.len() <= most, "{c:?}: {created:?}");
            }
            remember(&mut ever, s.project());
        }
    }

    #[test]
    fn an_edit_never_moves_an_id_to_another_entity(
        cmds in prop::collection::vec(direct(), 0..60)
    ) {
        let mut s = busy_session();
        for c in &cmds {
            let project = s.project().clone();
            let before = entities(&project);
            if s.dispatch(c).is_err() {
                continue;
            }
            let after = entities(s.project());
            // 残ったものは、同じ ID・同じ種類・同じ親のまま。中身が変わるのは、コマンドが指した 1 つまで。
            // クリップを移したときだけ、そのクリップ 1 つと中のノートの、トラックが変わる (ノートは、同じクリップの中に残る)。
            let moving = matches!(c, Command::ClipMove { .. } | Command::ArrangeMove { .. });
            let moving_many = matches!(c, Command::PlacementsMove { .. });
            let mut moved = BTreeSet::new();
            // まとめて直すコマンドが変えるのは、1 つのクリップの中の、いくつかのノート。
            let several = matches!(
                c,
                Command::NotesMove { .. }
                    | Command::NotesStretch { .. }
                    | Command::NotesVelocity { .. }
                    | Command::NotesQuantize { .. }
                    | Command::NotesTransform { .. }
            );
            let mut changed = BTreeSet::new();
            for (id, was) in &before {
                let Some(now) = after.get(id) else { continue };
                prop_assert_eq!((was.kind, was.clip), (now.kind, now.clip), "{:?}: id {}", c, id);
                if was.track != now.track {
                    prop_assert!(moving || moving_many, "{:?}: id {}", c, id);
                    moved.insert(was.clip.unwrap_or(*id));
                }
                if was.own != now.own {
                    prop_assert!(!several || was.kind == "note", "{:?}: id {}", c, id);
                    changed.insert(if several { was.clip } else { Some(*id) });
                }
            }
            prop_assert!(moving_many || moved.len() <= 1, "{c:?} が {moved:?} を移しました");
            // パッドを足すと、音源がドラムになる。ほかのパッドは変わらない。
            if matches!(c, Command::PadAdd { .. }) {
                prop_assert!(changed.iter().flatten().all(|id| before[id].kind == "device"), "{:?}", c);
            }
            // リターンを消すと、そこへのセンドも、どのトラックからも消える。
            if let Command::MacroSet { .. } = c {
                // マクロ 1 つと、その先のデバイスだけ。
                let mut macros = project.racks().flat_map(|(_, racks)| racks).flat_map(|own| &own.macros);
                let turned = |id: &Option<u64>| id.is_some_and(|id| before[&id].kind == "macro");
                let own = changed.iter().find(|id| turned(id));
                let own = own.and_then(|id| macros.find(|own| Some(own.id.get()) == *id));
                if let Some(own) = own {
                    changed.remove(&Some(own.id.get()));
                    for target in &own.targets {
                        changed.remove(&Some(target.device.get()));
                    }
                    prop_assert!(changed.is_empty(), "{:?} が {:?} の中身も変えました", c, changed);
                }
                // 位置が同じなら、先だけが動く (直に回して、ずれていたとき)。
                prop_assert!(changed.iter().flatten().all(|id| before[id].kind == "device"), "{:?}", c);
            } else if matches!(c, Command::RackChainDuplicate { .. }) {
                // 複製を先に加えたマクロと、ラックだけ。もとのデバイスもチェーンも、変わらない。
                let kinds = |id: &u64| ["macro", "rack"].contains(&before[id].kind);
                prop_assert!(changed.iter().flatten().all(kinds), "{:?}: {:?}", c, changed);
            } else if matches!(c, Command::SceneRemove { .. }) {
                // 消えたクリップを名指していたクリップだけ。どのトラックにもありうる。
                prop_assert!(changed.iter().flatten().all(|id| before[id].kind == "clip"), "{:?}: {:?}", c, changed);
            } else if matches!(c, Command::ArrangeInsertTime { .. } | Command::ArrangeDeleteTime { .. }) {
                // 曲の時間は、どのトラックにも共通: 線のあるトラックは、いくつでも変わる。変わるのは、線の点だけ。
                let lines = |id: &u64| only_its_lines_moved(&before[id], &after[id]);
                prop_assert!(changed.iter().flatten().all(lines), "{:?}: {:?}", c, changed);
            } else if !matches!(c, Command::TrackRemove { .. }) {
                prop_assert!(changed.len() <= 1, "{c:?} が {changed:?} の中身を変えました");
            }

            // 消すコマンドは、指したものとその中身だけを消す。
            let gone: BTreeSet<u64> = before.keys().filter(|id| !after.contains_key(id)).copied().collect();
            // 割り当てが消えるのは、指す先が一緒に消えたときと、割り当てを消すコマンドだけ。
            let (unmapped, gone): (BTreeSet<u64>, BTreeSet<u64>) =
                gone.into_iter().partition(|id| before[id].kind == "mapping");
            if matches!(c, Command::MappingRemove { .. }) {
                prop_assert_eq!(unmapped.len(), 1, "{:?}", c);
            } else {
                let lost: BTreeSet<u64> = project
                    .mappings
                    .iter()
                    .filter(|mapping| s.project().map_target(mapping.target.by_id()).is_err())
                    .map(|mapping| mapping.id.get())
                    .collect();
                prop_assert_eq!(unmapped, lost, "{:?}", c);
            }
            match c {
                Command::TrackRemove { track } => {
                    let target = match *track {
                        Ref::Position(number) => project.tracks[number - 1].id.get(),
                        Ref::Id { id } => id.get(),
                    };
                    // グループは、入れ子の中身ごと消える。
                    let inside = |mut id: u64| loop {
                        if id == target {
                            break true;
                        }
                        let track = project.tracks.iter().find(|track| track.id.get() == id);
                        match track.and_then(|track| track.output) {
                            Some(group) => id = group.get(),
                            None => break false,
                        }
                    };
                    let expected: BTreeSet<u64> = before
                        .iter()
                        .filter(|(_, entity)| entity.kind != "mapping")
                        .filter(|(id, entity)| inside(entity.track.unwrap_or(**id)))
                        .map(|(id, _)| *id)
                        .collect();
                    prop_assert_eq!(gone, expected, "{:?}", c);
                }
                Command::NoteRemove { .. } => {
                    prop_assert_eq!(gone.len(), 1, "{:?}", c);
                    prop_assert!(gone.iter().all(|id| before[id].kind == "note"));
                }
                Command::DeviceRemove { .. } => {
                    let devices = gone.iter().filter(|id| before[id].kind == "device").count();
                    prop_assert_eq!(devices, 1, "{:?}", c);
                    // ラックの最後の 1 つなら、ラックごと。
                    let racks = gone.iter().filter(|id| before[id].kind == "rack").count();
                    let whole = gone.iter().all(|id| ["device", "rack", "chain", "macro"].contains(&before[id].kind));
                    prop_assert!(whole && racks <= 1 && (racks == 1 || gone.len() == 1), "{:?}", c);
                }
                Command::RackUngroup { .. } | Command::RackRemove { .. } | Command::RackChainRemove { .. } => {
                    // 指したラックかチェーンと、(ほどくのでなければ) 中のデバイスだけ。
                    let chains: BTreeSet<u64> =
                        gone.iter().filter(|id| before[id].kind == "chain").copied().collect();
                    let racks: BTreeSet<u64> =
                        gone.iter().filter(|id| before[id].kind == "rack").copied().collect();
                    let own = project.racks().flat_map(|(_, racks)| racks);
                    let own = own.flat_map(|own| own.chains.iter().map(move |chain| (own.id.get(), chain)));
                    let own: Vec<_> = own.filter(|(_, chain)| chains.contains(&chain.id.get())).collect();
                    let held = own.iter().flat_map(|(_, chain)| &chain.devices).map(|id| id.get());
                    let mut expected: BTreeSet<u64> = held.collect();
                    match c {
                        Command::RackUngroup { .. } => expected.clear(),
                        Command::RackRemove { .. } => {}
                        _ => prop_assert_eq!((chains.len(), racks.len()), (1, 0), "{:?}", c),
                    }
                    if !matches!(c, Command::RackChainRemove { .. }) {
                        prop_assert_eq!(racks.len(), 1, "{:?}", c);
                        prop_assert!(own.iter().all(|(rack, _)| racks.contains(rack)), "{:?}", c);
                    }
                    expected.extend(chains.iter().chain(&racks));
                    // ラックごと消えたなら、そのマクロも。チェーンだけなら、マクロは残る。
                    let rack = |own: &&aoto_core::Rack| racks.contains(&own.id.get());
                    let held = project.racks().flat_map(|(_, racks)| racks).filter(rack);
                    expected.extend(held.flat_map(|own| &own.macros).map(|own| own.id.get()));
                    prop_assert_eq!(gone, expected, "{:?}", c);
                }
                Command::PadRemove { .. } => {
                    prop_assert_eq!(gone.len(), 1, "{:?}", c);
                    prop_assert!(gone.iter().all(|id| before[id].kind == "pad"));
                }
                Command::PadsClear { track } => {
                    // 指したトラックのパッドを、すべて。
                    let own = match *track {
                        Ref::Position(number) => &project.tracks[number - 1],
                        Ref::Id { id } => project.tracks.iter().find(|own| own.id == id).expect("track"),
                    };
                    let expected: BTreeSet<u64> = own.pads.iter().map(|own| own.id.get()).collect();
                    prop_assert_eq!(gone, expected, "{:?}", c);
                }
                Command::MacroRemove { .. } => {
                    prop_assert_eq!(gone.len(), 1, "{:?}", c);
                    prop_assert!(gone.iter().all(|id| before[id].kind == "macro"));
                }
                Command::LfoRemove { .. } => {
                    prop_assert_eq!(gone.len(), 1, "{:?}", c);
                    prop_assert!(gone.iter().all(|id| before[id].kind == "lfo"));
                }
                Command::SceneRemove { scene } => {
                    // 指したシーンと、その行のクリップとノートを、すべて。
                    let at = match *scene {
                        Ref::Position(number) => number - 1,
                        Ref::Id { id } => project.scenes.iter().position(|own| own.id == id).expect("scene"),
                    };
                    let row = project.tracks.iter().filter_map(|track| track.clips.get(at)?.as_ref());
                    let clips: BTreeSet<u64> = row.map(|clip| clip.id.get()).collect();
                    let mut expected: BTreeSet<u64> =
                        before.keys().filter(|id| before[id].clip.is_some_and(|own| clips.contains(&own))).copied().collect();
                    expected.extend(&clips);
                    expected.insert(project.scenes[at].id.get());
                    prop_assert_eq!(gone, expected, "{:?}", c);
                }
                Command::ClipClear { .. } | Command::ClipSet { .. } => {
                    // スロットのクリップ 1 つと、そのノート。
                    let clips: Vec<u64> = gone.iter().filter(|id| before[id].kind == "clip").copied().collect();
                    prop_assert!(clips.len() <= 1, "{:?}", c);
                    prop_assert!(gone.iter().all(|id| clips.contains(id) || before[id].clip == clips.first().copied()));
                }
                Command::ArrangeAdd { .. }
                | Command::ArrangeRemove { .. }
                | Command::ArrangeMove { .. }
                | Command::ArrangeTrim { .. }
                | Command::ArrangeDuplicate { .. }
                | Command::ArrangeScene { .. }
                | Command::ArrangeInsertTime { .. }
                | Command::ArrangeDeleteTime { .. }
                | Command::PlacementsMove { .. }
                | Command::PlacementsCopy { .. }
                | Command::PlacementsRemove { .. } => {
                    // 曲のクリップ (下にあって覆われたものなら、いくつでも) と、そのノートだけ。スロットのものは消えない。
                    let songs = project.tracks.iter().flat_map(|track| &track.song);
                    let songs: BTreeSet<u64> = songs.map(|own| own.clip.id.get()).collect();
                    for id in &gone {
                        let clip = before[id].clip.unwrap_or(*id);
                        prop_assert!(songs.contains(&clip) && gone.contains(&clip), "{:?}: {}", c, id);
                    }
                }
                Command::ClipSetLength { .. } | Command::NotesClear { .. } | Command::NotesRemove { .. } => {
                    prop_assert!(gone.iter().all(|id| before[id].kind == "note"), "{:?}", c);
                }
                _ => prop_assert!(gone.is_empty(), "{c:?} が {gone:?} を消しました"),
            }
        }
    }

    #[test]
    fn an_id_denotes_its_entity_until_that_is_removed_and_then_fails(
        setup in prop::collection::vec(edit(), 0..20),
        pick in any::<prop::sample::Index>(),
        cmds in prop::collection::vec(edit(), 0..40),
    ) {
        let mut s = busy_session();
        for c in &setup {
            let _ = s.dispatch(c);
        }
        // シーンは消せないので、消えうるもの (トラック・デバイス・ラックのチェーン・マクロ・LFO・クリップ・ノート・割り当て) から選ぶ。
        // ラックには、変えられる中身がない (チェーンを指すコマンドが、ラックも指す)。
        let candidates: Vec<(u64, Entity)> = entities(s.project())
            .into_iter()
            .filter(|(_, entity)| !["scene", "rack"].contains(&entity.kind))
            .collect();
        let (target, picked) = pick.get(&candidates).clone();
        let probe = |project: &Project| {
            // その ID のものだけを変える、ID で指したコマンド。
            let now = entities(project).remove(&target);
            // クリップは別のトラックへ移りうるので、トラックは、いまの場所で指す (もうなければ、はじめの場所)。
            let track = now.as_ref().map_or(picked.track, |now| now.track);
            command(match picked.kind {
                "track" => json!({"type": "track_rename", "track": by_id(target), "name": "probe!"}),
                "device" => {
                    // 音源は選び直し、エフェクトはバイパスを反転する (どちらも、そのデバイスだけが変わる)。
                    let own = now.map_or(Value::Null, |e| e.own);
                    let track = picked.track.map_or(json!("master"), by_id);
                    if picked.own["kind"] == "instrument" {
                        let value = if own["instrument"] == "kick" { "saw" } else { "kick" };
                        json!({
                            "type": "device_set_param", "track": track, "device": by_id(target),
                            "param": "instrument", "value": value,
                        })
                    } else {
                        let bypassed = own["bypassed"].as_bool().unwrap_or(false);
                        json!({
                            "type": "device_set_bypass", "track": track, "device": by_id(target),
                            "bypassed": !bypassed,
                        })
                    }
                }
                "mapping" => {
                    // ほかの割り当てと重ならない入力に替える。
                    let own = now.map_or(Value::Null, |e| e.own);
                    let mut source = picked.own["source"].clone();
                    let input = if own["source"]["input"] == "probe" { "again" } else { "probe" };
                    source["input"] = json!(input);
                    json!({"type": "mapping_set_source", "mapping": by_id(target), "source": source})
                }
                "chain" => {
                    let own = now.map_or(Value::Null, |e| e.own);
                    json!({
                        "type": "rack_chain_rename",
                        "track": picked.track.map_or(json!("master"), by_id),
                        "rack": by_id(picked.own["rack"].as_u64().expect("rack")),
                        "chain": by_id(target),
                        "name": if own["name"] == "probe" { "again" } else { "probe" },
                    })
                }
                "pad" => {
                    let own = now.map_or(Value::Null, |e| e.own);
                    json!({
                        "type": "pad_rename",
                        "track": by_id(track.expect("track")),
                        "pad": by_id(target),
                        "name": if own["name"] == "probe" { "again" } else { "probe" },
                    })
                }
                "macro" => {
                    let own = now.map_or(Value::Null, |e| e.own);
                    json!({
                        "type": "macro_rename",
                        "track": picked.track.map_or(json!("master"), by_id),
                        "macro": by_id(target),
                        "name": if own["name"] == "probe" { "again" } else { "probe" },
                    })
                }
                "lfo" => {
                    let seed = now.map_or(1, |e| e.own["seed"].as_u64().expect("seed"));
                    json!({
                        "type": "lfo_set_seed",
                        "track": track.map_or(json!("master"), by_id),
                        "lfo": by_id(target),
                        "seed": seed ^ 1,
                    })
                }
                "clip" => {
                    let beats = now.map_or(4.0, |e| e.own["length_beats"].as_f64().expect("beats"));
                    json!({
                        "type": "clip_set_length",
                        "track": by_id(track.expect("track")),
                        "scene": {"clip": target},
                        "beats": if beats == 8.0 { 4.0 } else { 8.0 },
                    })
                }
                _ => {
                    let velocity = now.map_or(1, |e| e.own["velocity"].as_u64().expect("velocity"));
                    json!({
                        "type": "note_set_velocity",
                        "track": by_id(track.expect("track")),
                        "scene": {"clip": picked.clip.expect("clip")},
                        "note": by_id(target),
                        "velocity": velocity % 127 + 1,
                    })
                }
            })
        };
        for c in std::iter::once(None).chain(cmds.iter().map(Some)) {
            if let Some(c) = c {
                let _ = s.dispatch(c);
            }
            let before = entities(s.project());
            let mut probed = s.clone();
            let result = probed.dispatch(&probe(s.project()));
            if before.contains_key(&target) {
                prop_assert_eq!(&result, &Ok(()), "id {} はまだあるのに指せません", target);
                let after = entities(probed.project());
                for (id, was) in &before {
                    let Some(now) = after.get(id) else { continue };
                    prop_assert_eq!(
                        was.own != now.own,
                        *id == target,
                        "id {} を指したコマンドが id {} を変えました (または何も変えませんでした)", target, id
                    );
                }
            } else {
                // 消えたあとは、いつまでもエラー。別のものを指すことはない。
                prop_assert!(
                    matches!(
                        result,
                        Err(CommandError::NoSuchTrack(_)
                            | CommandError::NoSuchDevice { .. }
                            | CommandError::NoSuchClip { .. }
                            | CommandError::NoSuchNote(_)
                            | CommandError::NoSuchMapping(_)
                            | CommandError::NoSuchPad { .. }
                            | CommandError::NoSuchLfo { .. }
                            | CommandError::NoSuchRack { .. }
                            | CommandError::NoSuchRackChain { .. }
                            | CommandError::NoSuchMacro { .. })
                    ),
                    "消えた id {} を指したコマンドの結果: {:?}", target, result
                );
                prop_assert_eq!(&probed, &s);
            }
        }
    }

    #[test]
    fn a_position_and_an_id_that_denote_the_same_entity_do_the_same(
        setup in prop::collection::vec(any_command(), 0..30),
        c in direct(),
        clip_ids in any::<bool>(),
    ) {
        let mut s = busy_session();
        for c in &setup {
            let _ = s.dispatch(c);
        }
        let (same, _) = with_ids(&c, s.project(), clip_ids);
        let (mut by_position, mut by_id) = (s.clone(), s.clone());
        let (first, second) = (by_position.dispatch(&c), by_id.dispatch(&same));
        prop_assert_eq!(first.is_ok(), second.is_ok(), "{:?} / {:?}: {:?} / {:?}", c, same, first, second);
        prop_assert_eq!(by_position, by_id, "{:?} / {:?}", c, same);
    }

    #[test]
    fn the_revision_counts_successes_and_a_stale_expectation_changes_nothing(
        cmds in prop::collection::vec((any_command(), 1u64..4, any::<bool>()), 0..60)
    ) {
        let mut s = busy_session();
        for (c, off_by, older) in &cmds {
            let before = s.clone();
            let current = s.revision();
            let stale = if *older {
                current.get().saturating_sub(*off_by)
            } else {
                current.get() + off_by
            };
            if stale != current.get() {
                let stale = Revision::from(stale);
                prop_assert_eq!(
                    s.dispatch_expecting(c, Some(stale)),
                    Err(CommandError::StaleRevision { expected: stale, actual: current })
                );
                prop_assert_eq!(&s, &before);
            }

            // いまの revision を前提にすれば、前提なしと同じ結果。
            let mut expecting = s.clone();
            let expected = expecting.dispatch_expecting(c, Some(current));
            let result = s.dispatch(c);
            prop_assert_eq!(&expected, &result);
            prop_assert_eq!(&expecting, &s);

            // 編集が成功すれば 1 増え (Undo / Redo でも戻らない)、失敗すれば変わらない。
            // 再生のコマンドは、プロジェクトの revision ではなく、再生の revision を 1 増やす。
            let grown = u64::from(result.is_ok());
            let (edit, runtime) = match c.class() {
                CommandClass::Edit => (grown, 0),
                CommandClass::Runtime => (0, grown),
            };
            prop_assert_eq!(s.revision().get(), current.get() + edit);
            prop_assert_eq!(
                s.runtime().revision().get(),
                before.runtime().revision().get() + runtime
            );
        }
    }
}

/// もともと ID で指している割り当ての先は、書き換えない。書き換えた数にも入れない。
#[test]
fn the_id_translation_counts_only_what_it_rewrites() {
    let s = busy_session();
    let first = s.project().tracks[0].id.get();
    let mapping_at = |track: Value| {
        command(json!({
            "type": "mapping_add",
            "source": {"input": null, "channel": 16, "control": {"note": 127}},
            "target": {"type": "track_mix", "track": track, "param": "volume_db"},
        }))
    };
    let (by_position, by_id) = (mapping_at(json!(1)), mapping_at(by_id(first)));
    assert_eq!(
        with_ids(&by_position, s.project(), false),
        (by_id.clone(), 1)
    );
    assert_eq!(with_ids(&by_id, s.project(), false), (by_id, 0));
}

#[test]
fn the_id_translation_used_by_the_equivalence_test_covers_every_selector() {
    let s = busy_session();
    let mut kinds = BTreeSet::new();
    for c in samples(direct(), 40_000) {
        for clip_ids in [false, true] {
            let (same, replaced) = with_ids(&c, s.project(), clip_ids);
            if replaced == 0 {
                continue;
            }
            assert_ne!(same, c);
            let json = serde_json::to_value(&same).expect("serialize");
            for field in [
                "track",
                "scene",
                "note",
                "device",
                "pad",
                "to",
                "group",
                "source",
                "mapping",
                "to_track",
                "to_scene",
                "lfo",
                "placement",
                "rack",
                "chain",
                "macro",
                "first",
                "last",
            ] {
                for key in ["id", "clip"] {
                    if json[field].get(key).is_some() {
                        kinds.insert((json["type"].as_str().expect("type").to_owned(), field, key));
                    }
                }
            }
            if json["device"]["pad"].get("id").is_some() {
                let name = json["type"].as_str().expect("type").to_owned();
                kinds.insert((name, "device.pad", "id"));
            }
            let notes = json["notes"].as_array();
            if notes.is_some_and(|notes| notes.iter().any(|own| own.get("id").is_some())) {
                kinds.insert((
                    json["type"].as_str().expect("type").to_owned(),
                    "notes",
                    "id",
                ));
            }
            if !matches!(same, Command::MappingAdd { .. }) {
                for (field, nested) in [("target.device", "device"), ("target.to", "to")] {
                    if json["target"][nested].get("id").is_some() {
                        kinds.insert((
                            json["type"].as_str().expect("type").to_owned(),
                            field,
                            "id",
                        ));
                    }
                }
            }
        }
    }
    // 109 個のコマンドが track を、52 個が scene を、3 個が to_track を、2 個が to_scene を、7 個が placement を、4 個が note を、7 個が notes を、7 個が device を、5 個が pad を (1 個は device の中に)、3 個が to を、1 個が group を、1 個が source を、3 個が mapping を、7 個が lfo を取る。クリップの ID で指せるのは 42 個。
    // ラックは、10 個が rack を、6 個が chain を、5 個が macro を、1 個が first と last (デバイス) を取る。
    // エンベロープの 5 個と LFO の 2 個は、先の中でも、デバイスとセンドの宛先を取る。
    let count = |field: &str, key: &str| {
        kinds
            .iter()
            .filter(|(_, f, k)| *f == field && *k == key)
            .count()
    };
    assert_eq!(
        (
            count("track", "id"),
            count("scene", "id"),
            count("scene", "clip"),
            (count("note", "id"), count("notes", "id")),
            (
                count("device", "id"),
                [count("pad", "id"), count("device.pad", "id")]
            ),
            count("to", "id"),
            count("group", "id"),
            count("source", "id"),
            count("mapping", "id"),
            count("to_track", "id"),
            (
                count("to_scene", "id"),
                count("lfo", "id"),
                count("placement", "clip")
            ),
            (
                count("target.device", "id") + count("target.to", "id"),
                [
                    count("rack", "id"),
                    count("chain", "id"),
                    count("macro", "id"),
                    count("first", "id"),
                    count("last", "id")
                ],
            )
        ),
        (
            109,
            52,
            42,
            (4, 7),
            (7, [5, 1]),
            3,
            1,
            1,
            3,
            3,
            (2, 7, 7),
            (14, [10, 6, 5, 1, 1])
        ),
        "{kinds:?}"
    );
}

/// 曲の時間を入れる・抜くと、線のあるトラックのどれもで、線の点だけが動く。
#[test]
fn song_time_moves_the_lines_of_several_tracks_and_nothing_else() {
    for edit in [
        json!({"type": "arrange_delete_time", "start": 1.0 / 3.0, "end": 0.5}),
        json!({"type": "arrange_insert_time", "at": 1.0 / 3.0, "length": 2.0}),
    ] {
        let mut s = busy_session();
        for c in [
            json!({"type": "envelope_set_point", "track": 4, "scene": "song",
                   "target": {"type": "device_param", "device": 1, "param": "fm_ratio"},
                   "point": {"beat": 0.5, "value": 3.8, "shape": "hold"}}),
            json!({"type": "track_duplicate", "track": 4}),
        ] {
            s.dispatch(&command(c)).expect("build");
        }
        let before = entities(s.project());
        s.dispatch(&command(edit.clone())).expect("the time moves");
        let after = entities(s.project());
        let kept = before
            .iter()
            .filter_map(|(id, was)| Some((was, after.get(id)?)));
        let changed: Vec<_> = kept.filter(|(was, now)| was.own != now.own).collect();
        assert_eq!(changed.len(), 2, "{edit}");
        assert!(
            changed
                .iter()
                .all(|(was, now)| only_its_lines_moved(was, now)),
            "{edit}"
        );
        // ほかの項目や、線の先まで変わっていれば、見逃さない。
        let (was, now) = changed[0];
        for (place, other) in [
            ("/name", json!("other")),
            ("/lines/0/target/param", json!("gain")),
        ] {
            let mut wrong = now.clone();
            *wrong.own.pointer_mut(place).expect(place) = other;
            assert!(!only_its_lines_moved(was, &wrong), "{place}");
        }
    }
}

/// 監査 (#15) の「競合で別 note を編集」: 番号を持ったまま、先に別のノートが消されると、別のノートを動かしていた。
#[test]
fn a_note_held_by_id_survives_the_removal_of_an_earlier_note() {
    let mut s = Session::demo();
    // Bass / Drop (2, 3) のノートは、0.5 拍ごとに 8 個。
    let clip = s.project().tracks[1].clips[2].clone().expect("clip");
    let held = clip.notes()[2].id;
    let (track, scene): (TrackRef, ClipRef) = (s.project().tracks[1].id.into(), clip.id.into());

    // ほかの誰か (CLI) が、先頭のノートを番号で消す。
    s.dispatch(&Command::NoteRemove {
        track: 2.into(),
        scene: 3.into(),
        note: 1.into(),
    })
    .expect("remove the first note");
    s.dispatch(&Command::NoteMove {
        track,
        scene,
        note: held.into(),
        pitch: 72,
        start: 3.75,
    })
    .expect("move the held note");
    let notes = &s.project().tracks[1].clips[2]
        .as_ref()
        .expect("clip")
        .notes();
    let moved: Vec<_> = notes.iter().filter(|n| n.pitch == 72).collect();
    assert_eq!(moved.len(), 1);
    assert_eq!((moved[0].id, moved[0].start), (held, 3.75));
    // 持っていた番号 (3) は、いまは隣のノートを指している。
    assert_eq!(notes[1].id, held);
    assert_ne!(notes[2].id, held);

    // そのノート自体が消されたあとは、エラーになり、何も変わらない。
    s.dispatch(&Command::NoteRemove {
        track,
        scene,
        note: held.into(),
    })
    .expect("remove the held note");
    let before = s.clone();
    let gone = Command::NoteSetVelocity {
        track,
        scene,
        note: held.into(),
        velocity: 1,
    };
    assert_eq!(
        s.dispatch(&gone),
        Err(CommandError::NoSuchNote(NoteRef::from(held)))
    );
    assert_eq!(s, before);
}

#[test]
fn a_removed_track_keeps_its_id_through_undo_and_never_lends_it_out() {
    let mut s = Session::demo();
    let (kick, bass) = (s.project().tracks[0].id, s.project().tracks[1].id);
    let rename = |track: TrackRef| Command::TrackRename {
        track,
        name: "X".to_owned(),
    };
    s.dispatch(&Command::TrackRemove { track: 1.into() })
        .expect("remove Kick");
    // 番号 1 は Bass になったが、Kick の ID は Bass を指さない。
    assert_eq!(
        s.dispatch(&rename(kick.into())),
        Err(CommandError::NoSuchTrack(kick.into()))
    );
    s.dispatch(&rename(bass.into())).expect("rename Bass");
    assert_eq!(s.project().tracks[0].name, "X");

    s.dispatch(&Command::TrackAdd {
        name: "New".to_owned(),
    })
    .expect("add");
    let new = s.project().tracks.last().expect("track").id;
    assert!(new > kick && new > bass);

    // Undo で戻ってきた Kick は、前と同じ ID。そのあとに作るものは、取り消した New の ID を使わない。
    for _ in 0..3 {
        s.dispatch(&Command::Undo).expect("undo");
    }
    assert_eq!(s.project().tracks[0].id, kick);
    s.dispatch(&Command::TrackAdd {
        name: "Newer".to_owned(),
    })
    .expect("add");
    assert!(s.project().tracks.last().expect("track").id > new);
}

#[test]
fn a_replaced_clip_gets_a_new_id_and_the_old_one_stops_resolving() {
    let mut s = Session::demo();
    let track: TrackRef = s.project().tracks[0].id.into();
    let old = s.project().tracks[0].clips[0].as_ref().expect("clip").id;
    s.dispatch(&Command::ClipSet {
        track,
        scene: 1.into(),
        name: "Other".to_owned(),
    })
    .expect("replace");
    let new = s.project().tracks[0].clips[0].as_ref().expect("clip").id;
    assert!(new > old);
    let clear = |clip: ClipRef| Command::NotesClear { track, scene: clip };
    assert_eq!(
        s.dispatch(&clear(old.into())),
        Err(CommandError::NoSuchClip {
            track,
            clip: old.into()
        })
    );
    s.dispatch(&clear(new.into())).expect("the new clip");
    // シーンで指せば、いつでも「その行にいまあるクリップ」。
    s.dispatch(&clear(1.into())).expect("by scene number");
    s.dispatch(&clear(s.project().scenes[0].id.into()))
        .expect("by scene id");
    // 別のトラックのクリップは、ID が合っていても指せない。
    let elsewhere: TrackRef = 2.into();
    assert!(matches!(
        s.dispatch(&Command::NotesClear {
            track: elsewhere,
            scene: new.into()
        }),
        Err(CommandError::NoSuchClip { .. })
    ));
}

#[test]
fn selectors_have_one_json_form_and_one_cli_form_each() {
    let project = Project::demo();
    let (track, scene) = (project.tracks[0].id, project.scenes[0].id);
    let clip = project.tracks[0].clips[0].as_ref().expect("clip").id;
    assert_eq!((scene.get(), track.get(), clip.get()), (1, 7, 8));

    // JSON: 番号は数、ID は {"id": n}、クリップの ID は {"clip": n}。
    let by_number = Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    };
    let by_id = Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    };
    let by_clip = Command::ClipLaunch {
        track: track.into(),
        scene: clip.into(),
    };
    for (command, json) in [
        (
            &by_number,
            json!({"type": "clip_launch", "track": 1, "scene": 1}),
        ),
        (
            &by_id,
            json!({"type": "clip_launch", "track": {"id": 7}, "scene": {"id": 1}}),
        ),
        (
            &by_clip,
            json!({"type": "clip_launch", "track": {"id": 7}, "scene": {"clip": 8}}),
        ),
    ] {
        assert_eq!(serde_json::to_value(command).expect("serialize"), json);
        assert_eq!(
            &serde_json::from_value::<Command>(json).expect("parse"),
            command
        );
    }
    for bad in [
        json!({"id": 7, "clip": 8}),
        json!({"id": 7, "position": 1}),
        json!({"position": 1}),
        json!({"id": "7"}),
        json!({"id": -1}),
        json!("id:7"),
        json!(-1),
        json!(1.5),
        json!(null),
        json!([1]),
    ] {
        let error = serde_json::from_value::<ClipRef>(bad.clone())
            .expect_err("accepted")
            .to_string();
        assert!(error.contains("1-based scene number"), "{bad}: {error}");
        assert!(
            serde_json::from_value::<TrackRef>(bad.clone()).is_err(),
            "{bad}"
        );
    }
    // シーンそのものを指すところ (scene-launch、clip-set) に、クリップの ID は書けない。
    assert!(serde_json::from_value::<SceneRef>(json!({"clip": 8})).is_err());

    // CLI: 3、id:17、clip:17。表示も同じ形。
    for (text, selector) in [
        ("3", ClipRef::from(3)),
        ("id:1", scene.into()),
        ("clip:8", clip.into()),
    ] {
        assert_eq!(text.parse::<ClipRef>().expect("parse"), selector);
        assert_eq!(selector.to_string(), text);
    }
    assert_eq!("id:7".parse::<TrackRef>().expect("parse"), track.into());
    assert_eq!("12".parse::<NoteRef>().expect("parse"), Ref::Position(12));
    for bad in [
        "", "-1", "1.5", "id:", "id:x", "ID:1", "clip:", "track:1", "one",
    ] {
        let error = bad.parse::<ClipRef>().expect_err(bad).to_string();
        assert!(error.contains("id:<n>") && error.contains(bad), "{error}");
        assert!(bad.parse::<TrackRef>().is_err(), "{bad}");
    }
    assert!("clip:8".parse::<SceneRef>().is_err());
}

#[test]
fn the_view_carries_the_revision_next_to_the_project() {
    let mut s = Session::demo();
    assert_eq!(s.revision(), Revision::default());
    s.dispatch(&Command::TempoSet { bpm: 140.0 })
        .expect("tempo");
    s.dispatch(&Command::Undo).expect("undo");
    // 中身はデモに戻ったが、revision は戻らない。
    assert_eq!(s.project(), &Project::demo());
    let view = s.view();
    assert_eq!((view.revision.get(), &view.project), (2, s.project()));
    let json = serde_json::to_value(&view).expect("serialize");
    assert_eq!(json["revision"], 2);
    assert_eq!(json["tempo"], 174.0);
    assert_eq!(json["tracks"][0]["id"], 7);
    assert_eq!(json["tracks"][0]["clips"][0]["notes"][0]["id"], 9);
    assert_eq!(
        serde_json::from_value::<ProjectView>(json).expect("parse"),
        view
    );
}

#[test]
fn a_new_session_hands_out_ids_after_the_ones_it_starts_with() {
    let last = entities(&Project::demo())
        .into_keys()
        .next_back()
        .expect("ids");
    let mut s = Session::demo();
    s.dispatch(&Command::TrackAdd {
        name: "New".to_owned(),
    })
    .expect("add");
    assert_eq!(s.project().tracks.last().expect("track").id.get(), last + 1);

    let mut empty = Session::default();
    empty
        .dispatch(&Command::SceneAdd {
            name: "A".to_owned(),
        })
        .expect("add");
    assert_eq!(empty.project().scenes[0].id.get(), 1);
}
