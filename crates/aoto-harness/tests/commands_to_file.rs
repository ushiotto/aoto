//! コマンドで作れる状態は、必ず保存して開き直せて、そのまま鳴らせること。
//! 読み込み時の検査 (`aoto-file`) がコマンドより厳しくなったら、ここで見つかる。

#![cfg(test)]

use aoto_core::strategies::any_command;
use aoto_core::{Project, Session};
use proptest::prelude::*;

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
