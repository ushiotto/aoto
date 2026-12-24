//! コマンドで作れる状態は、必ず保存して開き直せて、そのまま鳴らせること。
//! 読み込み時の検査 (`aoto-file`) がコマンドより厳しくなったら、ここで見つかる。

#![cfg(test)]

use std::collections::BTreeSet;

use aoto_core::strategies::any_command;
use aoto_core::{Project, Session};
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
    let mut payload = serde_json::to_value(session).expect("serialize");
    strip(&mut payload);
    let fields = payload.as_object_mut().expect("object");
    fields.remove("revision");
    fields.remove("next_id");
    json!({"format": "aoto-project", "version": 1, "payload": payload})
}

/// プロジェクトの中のすべての ID。
fn ids(project: &Project) -> BTreeSet<u64> {
    let mut all: BTreeSet<u64> = project.scenes.iter().map(|scene| scene.id.get()).collect();
    for track in &project.tracks {
        all.insert(track.id.get());
        for clip in track.clips.iter().flatten() {
            all.insert(clip.id.get());
            all.extend(clip.notes.iter().map(|note| note.id.get()));
        }
    }
    all
}

/// ID を持つものの数 (ID が重なっていれば、`ids` より多い)。
fn entity_count(project: &Project) -> usize {
    let clips = project.tracks.iter().flat_map(|t| t.clips.iter().flatten());
    project.scenes.len() + project.tracks.len() + clips.map(|c| 1 + c.notes.len()).sum::<usize>()
}

/// 古い順に並べた、セッションの中のすべての状態。
fn timeline(session: &Session) -> Vec<&Project> {
    let mut states: Vec<&Project> = session.undo_history().iter().collect();
    states.push(session.project());
    states.extend(session.redo_history().iter().rev());
    states
}

fn without_ids(project: &Project) -> Value {
    before_ids(&Session::new(project.clone()))["payload"]["project"].take()
}

proptest! {
    #[test]
    fn whatever_commands_build_passes_the_file_checks_and_plays(
        cmds in prop::collection::vec(any_command(), 0..60)
    ) {
        let mut s = Session::new(Project::demo());
        for c in &cmds {
            let _ = s.dispatch(c);
        }
        let text = aoto_file::format::encode(&s).expect("encode");
        let loaded = aoto_file::format::decode(&text).expect("decode");
        prop_assert_eq!(aoto_file::validation::validate(&loaded), Ok(()));
        prop_assert_eq!(&loaded, &s);
        // 封筒ができる前のファイルは、裸の Session だった。その形でも同じものが読める。
        let legacy = serde_json::to_string(&s).expect("serialize");
        prop_assert_eq!(&aoto_file::format::decode(&legacy).expect("version 0"), &s);

        let mut engine = aoto_engine::Engine::new(48_000);
        let mut out = [0.0f32; 256];
        for _ in 0..4 {
            engine.render(loaded.project(), &mut out);
            prop_assert!(out.iter().all(|x| x.is_finite()));
        }
    }
}

proptest! {
    /// 版 1 のファイル (ID なし) を上げた結果が、版 2 の aoto が同じコマンドで作るものと食い違わないこと。
    #[test]
    fn a_file_from_before_ids_migrates_to_what_the_commands_would_have_built(
        cmds in prop::collection::vec(any_command(), 0..60),
        from_demo in any::<bool>(),
    ) {
        let mut real = Session::new(if from_demo { Project::demo() } else { Project::default() });
        for c in &cmds {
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

        // ID のほかは何も変わらず、1 つの状態の中で ID は重ならない。
        let (was, now) = (timeline(&real), timeline(&migrated));
        prop_assert_eq!(was.len(), now.len());
        for (was, now) in was.iter().zip(&now) {
            prop_assert_eq!(without_ids(was), without_ids(now));
            prop_assert_eq!(ids(now).len(), entity_count(now));
        }
        // 履歴の中で同じものは同じ ID のまま: 隣り合う状態で共有される ID は、本物より減らない。
        for (was, now) in was.windows(2).zip(now.windows(2)) {
            let shared = |pair: &[&Project]| ids(pair[0]).intersection(&ids(pair[1])).count();
            prop_assert!(shared(now) >= shared(was), "{} < {}", shared(now), shared(was));
        }
        // 振った ID と revision は、本物が配った数を超えない (最初から履歴が残っていれば一致する)。
        let counters = |session: &Session| {
            let json = serde_json::to_value(session).expect("serialize");
            (json["next_id"].as_u64().expect("next_id"), json["revision"].as_u64().expect("revision"))
        };
        let (real_counters, migrated_counters) = (counters(&real), counters(&migrated));
        prop_assert!(migrated_counters.0 <= real_counters.0, "{migrated_counters:?} / {real_counters:?}");
        prop_assert!(migrated_counters.1 <= real_counters.1, "{migrated_counters:?} / {real_counters:?}");
    }
}
