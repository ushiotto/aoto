//! 名前の決まり: 付けるときに確かめ、断ったら何も変えない。aoto が作る名前は、いつも決まりに合う。

use std::collections::BTreeSet;

use aoto_core::strategies::any_command;
use aoto_core::{tidy_name, Command, Session, MAX_NAME_BYTES};
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::TestRunner;

fn rename(name: &str) -> Command {
    Command::TrackRename {
        track: 1.into(),
        name: name.to_owned(),
    }
}

/// 名前を付けるコマンドは、どれも同じ決まりを見る。名前を持つコマンドを足して、決まりにつなぎ忘れると落ちる。
#[test]
fn every_command_that_gives_a_name_refuses_what_a_name_cannot_have() {
    let mut runner = TestRunner::deterministic();
    let mut seen = BTreeSet::new();
    for _ in 0..20_000 {
        let command = any_command().new_tree(&mut runner).expect("a command");
        let mut json = serde_json::to_value(command.current()).expect("json");
        if !json["name"].is_string() || !seen.insert(json["type"].to_string()) {
            continue;
        }
        for (name, why) in [
            ("a\nb".to_owned(), "U+000A"),
            ("\u{1b}[31mred".to_owned(), "U+001B"),
            ("a\u{202e}b".to_owned(), "U+202E"),
            ("n".repeat(MAX_NAME_BYTES + 1), "255 bytes"),
        ] {
            json["name"] = name.into();
            let command: Command = serde_json::from_value(json.clone()).expect("a command");
            let mut session = Session::demo();
            let refused = session
                .dispatch(&command)
                .map_err(|error| error.to_string());
            // 長さは、パッドなどでは相手を探したあとに見る。
            let elsewhere =
                ["pad", "rack", "macro"].map(|own| json["type"].to_string().contains(own));
            if why == "255 bytes" && elsewhere.contains(&true) {
                refused.expect_err("too long");
            } else {
                let refused = refused.expect_err("not a name");
                assert!(refused.contains(why), "{json}: {refused}");
            }
            assert_eq!(session, Session::demo());
        }
    }
    assert_eq!(seen.len(), 16, "{seen:?}");
}

#[test]
fn what_a_name_can_have_is_kept_as_it_is() {
    let mut session = Session::demo();
    // 家族の絵文字は、見えない字 (U+200D) でつながっている。
    let longest = "あ".repeat(MAX_NAME_BYTES / 3);
    for name in ["", " a ", "👨\u{200d}👩\u{200d}👧", &longest] {
        session.dispatch(&rename(name)).expect("a name");
        assert_eq!(session.project().tracks[0].name, name);
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 直した名前は、どんな字からでも通り、うしろに付けたものは切られない。もう 1 度直しても変わらない。
    #[test]
    fn a_tidied_name_is_always_accepted(
        name in prop_oneof![any::<String>(), "[a\u{1b}\u{202e}\u{2028}あ ]{0,300}"],
        tail in prop::sample::select(vec!["", " (sliced)", " (bounced)"]),
    ) {
        let own = tidy_name(&name, tail);
        prop_assert!(own.ends_with(tail));
        Session::demo().dispatch(&rename(&own)).map_err(|error| TestCaseError::fail(error.to_string()))?;
        if tail.is_empty() {
            prop_assert_eq!(tidy_name(&own, ""), own);
        }
    }
}
