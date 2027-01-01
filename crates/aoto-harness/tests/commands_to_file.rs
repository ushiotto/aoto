//! コマンドで作れる状態は、必ず保存して開き直せて、そのまま鳴らせること。
//! 読み込み時の検査 (`aoto-file`) がコマンドより厳しくなったら、ここで見つかる。

#![cfg(test)]

use std::collections::BTreeMap;

use aoto_core::strategies::any_command;
use aoto_core::{Command, DeviceKind, DeviceSettings, Generation, Project, Runtime, Session};
use proptest::prelude::*;
use serde_json::{json, Value};

/// ID と revision ができる前 (版 1) のファイルの形にする: すべての `id` と、`revision`・`next_id` を取り除く。
fn before_ids(session: &Session) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                fields.remove("id");
                fields.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    // 版 3 までの履歴は、プロジェクトの写しの並びだった (Redo は、最後に取り消したものが末尾)。
    let states = timeline(session);
    let (undo, redo) = states.split_at(session.undo_depth());
    let redo: Vec<&Project> = redo.iter().skip(1).rev().collect();
    let mut payload = json!({"project": session.project(), "undo": undo, "redo": redo});
    strip(&mut payload);
    before_devices(&mut payload);
    json!({"format": "aoto-project", "version": 1, "payload": payload})
}

/// デバイスができる前 (版 4 まで) の形にする: トラックの `devices` を、トラックの音作りの項目に戻す。
/// チェーンが、版 4 までのトラックと同じ並び (音源、歪み、クラッシャー、フィルター、音量。バイパスなし) であること。
fn before_devices(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            // 起動の設定は、版 8 から。プロジェクトと、クリップにある。
            // 役割・出力の先・センドは、版 11 から。
            if fields.contains_key("clips") {
                let added = ["role", "output", "sends"].map(|field| fields.remove(field));
                assert_eq!(json!(added), json!(["track", null, []]));
            }
            if let Some(launch) = fields.remove("launch") {
                let defaults = if fields.contains_key("tempo") {
                    json!(aoto_core::LaunchSettings::default())
                } else {
                    json!(aoto_core::ClipLaunchSettings::default())
                };
                assert_eq!(
                    launch, defaults,
                    "版 7 までの形には、既定の設定しか書けません"
                );
            }
            // トランスポートの設定は、版 7 から (版 6 までのプロジェクトには、ない)。
            if fields.contains_key("tempo") {
                let transport = fields.remove("transport").expect("a project has transport");
                let defaults = json!(aoto_core::TransportSettings::default());
                assert_eq!(
                    transport, defaults,
                    "版 6 までの形には、既定の設定しか書けません"
                );
            }
            // 途中の拍子の変化は、版 49 から。
            if let Some(signatures) = fields.remove("signatures") {
                assert_eq!(signatures, json!([]));
            }
            // 途中のテンポの変化は、版 51 から。
            if let Some(tempos) = fields.remove("tempos") {
                assert_eq!(tempos, json!([]));
            }
            // 版 6 で足したもの。値を変えていないこと (古いファイルが持てない編集は、使わない)。
            if let Some(strip) = fields.remove("strip") {
                assert_eq!(strip, json!(aoto_core::Strip::default()));
            }
            if let Some(master) = fields.remove("master") {
                assert_eq!(master, json!(aoto_core::Master::default()));
            }
            if let Some(Value::Array(devices)) = fields.remove("devices") {
                let kinds: Vec<&Value> = devices.iter().map(|device| &device["kind"]).collect();
                assert_eq!(kinds, ["instrument", "drive", "crush", "filter", "gain"]);
                // サンプラーの設定は版 13 から、FM の設定は版 39 から。
                let sampler = json!(DeviceSettings::default_of(DeviceKind::Instrument));
                let is_added = |key: &str| {
                    ["sample", "table"].contains(&key)
                        || ["smp_", "fm_", "wt_", "an_"]
                            .iter()
                            .any(|own| key.starts_with(own))
                };
                for device in devices {
                    assert_eq!(device["bypassed"], false);
                    let Value::Object(device) = device else {
                        panic!("a device is an object")
                    };
                    for (key, value) in device.iter().filter(|(key, _)| is_added(key)) {
                        assert_eq!(value, &sampler[key]);
                    }
                    let own = |key: &String| {
                        !["id", "bypassed", "kind"].contains(&key.as_str()) && !is_added(key)
                    };
                    fields.extend(device.into_iter().filter(|(key, _)| own(key)));
                }
            }
            fields.values_mut().for_each(before_devices);
        }
        Value::Array(items) => items.iter_mut().for_each(before_devices),
        _ => {}
    }
}

/// 版 4 までのファイルには書けない編集: チェーンの並びやバイパス、ミキサー、トランスポートと起動の設定、MIDI の割り当てを変える、
/// トラックを動かす・複製する、シーンを足すほかの編集 (その版の履歴は、同じ行のクリップを同じものと見る)、クリップを別のトラックへ移す (その版の履歴の検査は、
/// クリップの入っているトラックが変わることを許さない)。
fn needs_a_newer_version(command: &Command) -> bool {
    aoto_core::strategies::needs_pads(command)
        || aoto_core::strategies::needs_a_newer_instrument(command)
        || aoto_core::strategies::needs_audio_clips(command)
        || aoto_core::strategies::needs_envelopes(command)
        || aoto_core::strategies::needs_warp(command)
        || aoto_core::strategies::needs_lfos(command)
        || aoto_core::strategies::needs_racks(command)
        || aoto_core::strategies::needs_the_song(command)
        || matches!(
            command,
            Command::ReturnAdd { .. }
                | Command::GroupAdd { .. }
                | Command::TrackSetOutput { .. }
                | Command::SendSet { .. }
                | Command::SendSetPre { .. }
                | Command::SendRemove { .. }
                | Command::TimeSignatureSet { .. }
                | Command::SignatureChangeSet { .. }
                | Command::SignatureChangeRemove { .. }
                | Command::SignatureChangeMove { .. }
                | Command::TempoChangeSet { .. }
                | Command::TempoChangeRemove { .. }
                | Command::TempoChangeMove { .. }
                | Command::LoopSet { .. }
                | Command::LoopSetEnabled { .. }
                | Command::PunchSet { .. }
                | Command::PunchSetEnabled { .. }
                | Command::MetronomeSetEnabled { .. }
                | Command::MetronomeSetLevel { .. }
                | Command::CountInSet { .. }
                | Command::LaunchSetQuantize { .. }
                | Command::LaunchSetEmptySlots { .. }
                | Command::ClipSetLaunchMode { .. }
                | Command::ClipSetLaunchQuantize { .. }
                | Command::ClipSetFollow { .. }
                | Command::ClipClearFollow { .. }
                | Command::TrackMove { .. }
                | Command::TrackDuplicate { .. }
                | Command::SceneInsert { .. }
                | Command::SceneRename { .. }
                | Command::SceneRemove { .. }
                | Command::SceneMove { .. }
                | Command::SceneDuplicate { .. }
                | Command::SceneSetFollow { .. }
                | Command::SceneClearFollow { .. }
                | Command::ClipMove { .. }
                | Command::DeviceInsert { .. }
                | Command::DeviceRemove { .. }
                | Command::DeviceMove { .. }
                | Command::DeviceSetBypass { .. }
                | Command::TrackSetMix { .. }
                | Command::TrackSetMute { .. }
                | Command::TrackSetOff { .. }
                | Command::TrackSetSolo { .. }
                | Command::TrackSetArm { .. }
                | Command::TrackSetMonitor { .. }
                | Command::MasterSetVolume { .. }
                | Command::AssetAdd { .. }
                | Command::AssetRemove { .. }
                | Command::AssetReplace { .. }
                | Command::MappingAdd { .. }
                | Command::MappingSetSource { .. }
                | Command::MappingSetRange { .. }
                | Command::MappingRemove { .. }
        )
}

/// `value` から、すべての `id` を取り除いた形 (中身だけの比較に使う)。
fn plain<T: serde::Serialize>(value: &T) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                fields.remove("id");
                fields.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(value).expect("serialize");
    strip(&mut value);
    value
}

/// 古い順に並べた、セッションの中のすべての状態 (Undo で戻れる状態、いまの状態、Redo で進める状態)。
fn timeline(session: &Session) -> Vec<Project> {
    let mut walker = session.clone();
    while walker.undo_depth() > 0 {
        walker.dispatch(&Command::Undo).expect("undo");
    }
    let mut states = vec![walker.project().clone()];
    while walker.redo_depth() > 0 {
        walker.dispatch(&Command::Redo).expect("redo");
        states.push(walker.project().clone());
    }
    states
}

/// ある状態の中の 1 つのもの。版 2 の aoto が配った ID (`real`) と、版 1 から上げたときに振られた ID (`migrated`)。
#[derive(Debug, Clone)]
struct Entity {
    what: String,
    real: u64,
    migrated: u64,
    /// 1 つ前の状態のものと同じだと、版 1 のファイルからは証明できない (新しい ID になってよい)。
    unprovable: bool,
}

/// 並び `now` の中の `this` が、1 つ前の並び `before` のどれなのか決められないか:
/// 並びが短くなり、`this` と中身が等しいものの数が前後で違う。
fn lost_among_equals<T: serde::Serialize>(before: &[T], now: &[T], this: &T) -> bool {
    let this = plain(this);
    let count = |list: &[T]| list.iter().filter(|other| plain(other) == this).count();
    before.len() > now.len() && count(before) != count(now)
}

/// `real` と `migrated` (ID のほかは同じ状態) の、すべてのものの対応。`before` は、`real` の 1 つ前の状態。
fn entities(real: &Project, migrated: &Project, before: Option<&Project>) -> Vec<Entity> {
    let unchanged = before.is_some_and(|before| plain(before) == plain(real));
    let mut all = Vec::new();
    for (index, (scene, other)) in real.scenes.iter().zip(&migrated.scenes).enumerate() {
        all.push(Entity {
            what: format!("scene {}", index + 1),
            real: scene.id.get(),
            migrated: other.id.get(),
            // シーンを消すコマンドはない。
            unprovable: false,
        });
    }
    for (t, (track, other)) in real.tracks.iter().zip(&migrated.tracks).enumerate() {
        let lost_track =
            before.is_some_and(|before| lost_among_equals(&before.tracks, &real.tracks, track));
        all.push(Entity {
            what: format!("track {}", t + 1),
            real: track.id.get(),
            migrated: other.id.get(),
            unprovable: lost_track,
        });
        // デバイスは、トラックと運命をともにする (トラックが同じ ID なら、デバイスも同じ ID)。
        for (d, (device, other)) in track.devices.iter().zip(&other.devices).enumerate() {
            all.push(Entity {
                what: format!("track {} / device {}", t + 1, d + 1),
                real: device.id.get(),
                migrated: other.id.get(),
                unprovable: lost_track,
            });
        }
        let track_before = before.and_then(|b| b.tracks.iter().find(|x| x.id == track.id));
        for (s, (clip, other)) in track.clips.iter().zip(&other.clips).enumerate() {
            let (Some(clip), Some(other)) = (clip, other) else {
                continue;
            };
            let clip_before = track_before
                .and_then(|track| track.clips.get(s))
                .and_then(Option::as_ref)
                .filter(|before| before.id == clip.id);
            // clip-set が作る形 (空で 4 拍) は、ほかの場所が変わったときにだけ、触れていないと分かる。
            let fresh_shape = clip.notes().is_empty() && clip.length_beats == 4.0;
            let touched = clip_before.is_none_or(|before| plain(before) != plain(clip));
            let lost_clip = lost_track || (fresh_shape && (touched || unchanged));
            all.push(Entity {
                what: format!("track {} / scene {}", t + 1, s + 1),
                real: clip.id.get(),
                migrated: other.id.get(),
                unprovable: lost_clip,
            });
            for (n, (note, other)) in clip.notes().iter().zip(other.notes().iter()).enumerate() {
                let lost_note = clip_before
                    .is_some_and(|before| lost_among_equals(before.notes(), clip.notes(), note));
                all.push(Entity {
                    what: format!("track {} / scene {} / note {}", t + 1, s + 1, n + 1),
                    real: note.id.get(),
                    migrated: other.id.get(),
                    unprovable: lost_clip || lost_note,
                });
            }
        }
    }
    all
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn whatever_commands_build_passes_the_file_checks_and_plays(
        cmds in prop::collection::vec(any_command(), 0..60)
    ) {
        let mut s = Session::demo();
        for c in &cmds {
            let _ = s.dispatch(c);
        }
        let text = aoto_file::format::encode(&s).expect("encode");
        let loaded = aoto_file::format::decode(&text).expect("decode");
        prop_assert_eq!(aoto_file::validation::validate(&loaded), Ok(()));
        // プロジェクトと履歴は同じ。再生の状態はファイルに入らないので、読んだほうは何も鳴っていない。
        prop_assert_eq!(aoto_file::format::encode(&loaded).expect("encode"), text);
        prop_assert_eq!(loaded.project(), s.project());
        prop_assert_eq!(
            (loaded.undo_depth(), loaded.redo_depth(), loaded.position()),
            (s.undo_depth(), s.redo_depth(), s.position())
        );
        prop_assert!(timeline(&loaded) == timeline(&s), "Undo / Redo でたどる状態が違います");
        prop_assert_eq!(loaded.revision(), s.revision());
        prop_assert_eq!(loaded.runtime(), &Runtime::default());
        // 封筒のない JSON は、封筒ができる前 (版 0) のファイルと名乗っている。いまの版の形の中身は、そうではないので断る
        // (デモのトラックは、消しても履歴に残る。だから、どのコマンド列のあとでも、版 4 までの形にはならない)。
        let bare = serde_json::to_string(&s).expect("serialize");
        prop_assert!(aoto_file::format::decode(&bare).is_err());

        let mut engine = aoto_engine::Engine::new(48_000);
        let mut out = [0.0f32; 256];
        for _ in 0..4 {
            // 保存する前に鳴っていたものを、読んだプロジェクトで鳴らす。
            engine.render_project(Generation::FIRST, loaded.project(), s.runtime(), &mut out);
            prop_assert!(out.iter().all(|x| x.is_finite()));
        }
    }
}

/// 見分けのつかないものができやすいコマンド: 名前は 2 通り、ノートは 2 通り、場所は先頭の 2 つだけ。
/// 同じ名前でのクリップの置き換えや、中身が等しいトラック・ノートの片方を消す場面が、すぐに起きる。
fn lookalike_command() -> impl Strategy<Value = Command> {
    let name = || prop_oneof![Just("a".to_owned()), Just("b".to_owned())];
    let place = || (1usize..=2, 1usize..=2);
    prop_oneof![
        1 => name().prop_map(|name| Command::TrackAdd { name }),
        1 => name().prop_map(|name| Command::SceneAdd { name }),
        1 => (1usize..=3).prop_map(|track| Command::TrackRemove { track: track.into() }),
        1 => (1usize..=2, name()).prop_map(|(track, name)| Command::TrackRename {
            track: track.into(),
            name
        }),
        1 => (1usize..=2).prop_map(|track| Command::TrackStop { track: track.into() }),
        3 => (place(), name()).prop_map(|((track, scene), name)| Command::ClipSet {
            track: track.into(),
            scene: scene.into(),
            name
        }),
        3 => (place(), prop_oneof![Just(60u8), Just(72u8)]).prop_map(|((track, scene), pitch)| {
            Command::NoteAdd {
                track: track.into(),
                scene: scene.into(),
                pitch,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            }
        }),
        2 => (place(), 1usize..=3).prop_map(|((track, scene), note)| Command::NoteRemove {
            track: track.into(),
            scene: scene.into(),
            note: note.into()
        }),
        1 => place().prop_map(|(track, scene)| Command::NotesClear {
            track: track.into(),
            scene: scene.into()
        }),
        1 => place().prop_map(|(track, scene)| Command::ClipClear {
            track: track.into(),
            scene: scene.into()
        }),
        1 => (place(), prop_oneof![Just(4.0), Just(8.0)]).prop_map(|((track, scene), beats)| {
            Command::ClipSetLength {
                track: track.into(),
                scene: scene.into(),
                beats,
            }
        }),
        1 => Just(Command::Undo),
        1 => Just(Command::Redo),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 版 1 のファイル (ID なし) を上げた結果が、版 2 の aoto が同じコマンドで作るものと食い違わないこと。
    #[test]
    fn a_file_from_before_ids_migrates_to_what_the_commands_would_have_built(
        cmds in prop::collection::vec(prop_oneof![any_command(), lookalike_command()], 0..60),
        from_demo in any::<bool>(),
    ) {
        let mut real = if from_demo { Session::demo() } else { Session::default() };
        for c in cmds.iter().filter(|c| !needs_a_newer_version(c)) {
            let _ = real.dispatch(c);
        }
        let old = before_ids(&real).to_string();
        let migrated = aoto_file::format::decode(&old).expect("decode");
        prop_assert_eq!(aoto_file::validation::validate(&migrated), Ok(()));
        // 何度上げても同じ。
        prop_assert_eq!(&aoto_file::format::decode(&old).expect("again"), &migrated);
        prop_assert_eq!(
            aoto_file::format::migrate(&old).expect("migrate"),
            aoto_file::format::migrate(&old).expect("migrate")
        );

        // ID のほかは何も変わらない。
        let (was, now) = (timeline(&real), timeline(&migrated));
        prop_assert_eq!(was.len(), now.len());
        for (was, now) in was.iter().zip(&now) {
            prop_assert_eq!(plain(was), plain(now));
        }

        // 1 つ 1 つのものについて、本物の ID と、上げたときの ID を突き合わせる。
        let mut named: BTreeMap<u64, u64> = BTreeMap::new();
        let mut before: Option<(&Project, BTreeMap<u64, u64>)> = None;
        let mut every_identity_was_provable = true;
        for (state, (was, now)) in was.iter().zip(&now).enumerate() {
            let all = entities(was, now, before.as_ref().map(|(project, _)| *project));
            for entity in &all {
                // 上げたときの ID 1 つが、別々のもの 2 つを指さない (指すと、ID で指したコマンドが別のものを書き換える)。
                let first = *named.entry(entity.migrated).or_insert(entity.real);
                prop_assert_eq!(
                    first, entity.real,
                    "状態 {} の {}: 上げたときの ID {} は、本物の ID {} のものにすでに使われています",
                    state + 1, &entity.what, entity.migrated, first
                );
                // 1 つ前の状態にもあったものは、同じだと証明できるかぎり、同じ ID のまま。
                let kept = before.as_ref().and_then(|(_, ids)| ids.get(&entity.real));
                if let Some(kept) = kept {
                    every_identity_was_provable &= !entity.unprovable;
                    prop_assert!(
                        entity.unprovable || *kept == entity.migrated,
                        "状態 {} の {}: 1 つ前の状態と同じものなのに、ID が {} から {} に変わりました",
                        state + 1, &entity.what, kept, entity.migrated
                    );
                }
            }
            let ids = all.iter().map(|entity| (entity.real, entity.migrated)).collect();
            before = Some((was, ids));
        }

        // revision は、本物が進んだ数を超えない。ID も、どれも引き継げたなら、本物が配った数を超えない
        // (最初から履歴が残っていれば一致する。aoto-file/tests/format.rs の決まった例で確かめている)。
        let counters = |session: &Session| {
            let json = serde_json::to_value(session).expect("serialize");
            (json["next_id"].as_u64().expect("next_id"), json["revision"].as_u64().expect("revision"))
        };
        let (real_counters, migrated_counters) = (counters(&real), counters(&migrated));
        prop_assert!(migrated_counters.1 <= real_counters.1, "{migrated_counters:?} / {real_counters:?}");
        if every_identity_was_provable {
            prop_assert!(migrated_counters.0 <= real_counters.0, "{migrated_counters:?} / {real_counters:?}");
        }
    }
}
