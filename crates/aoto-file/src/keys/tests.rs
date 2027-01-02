//! 割り当ての決まり。aoto の一覧ではなく、作った一覧で確かめる: 既定のキーがあとで増えた aoto も、ここにある。

use proptest::prelude::*;
use serde_json::{json, Value};

use super::table::{lay, reset, set, Entries};
use super::*;

const ROWS: &str = r#"[
    {"id":"save","label":"保存","keys":["cmd+s"],"areas":["global"]},
    {"id":"undo","label":"取り消す","keys":["cmd+z"],"areas":["global"]},
    {"id":"copy","label":"複製","keys":["cmd+d"],"areas":["grid"]},
    {"id":"twice","label":"ノートを複製","keys":["cmd+d","d"],"areas":["roll","velocity"]},
    {"id":"zoom","label":"拡大","keys":["+","="],"areas":["roll"]},
    {"id":"steer","label":"動かす","keys":["left","right"],"areas":["grid"],"fixed":"menu"},
    {"id":"cancel","label":"やめる","keys":["escape"],"areas":["global","dialog"],"fixed":"dialog"},
    {"id":"pick","label":"選ぶ","keys":["p"],"areas":["dialog"]},
    {"id":"late","label":"あとの aoto が足したもの","keys":["cmd+b","b"],"areas":["roll"]},
    {"id":"mute","label":"ミュート","keys":[],"areas":["grid"]},
    {"id":"punch","label":"パンチ","keys":[],"areas":["global"]}
]"#;

fn rows() -> Vec<Row> {
    register::read(ROWS).expect("rows")
}

fn entries(value: Value) -> Entries {
    match value {
        Value::Object(entries) => entries,
        other => panic!("not entries: {other}"),
    }
}

fn texts(keys: &[&str]) -> Vec<String> {
    keys.iter().map(ToString::to_string).collect()
}

/// いまの `operation` のキー。
fn keys_of(entries: &Entries, operation: &str) -> Vec<String> {
    let (bound, _) = lay(&rows(), entries);
    let bound = bound.into_iter().find(|bound| bound.row.id == operation);
    let keys = bound.expect("the operation").keys;
    keys.iter().map(ToString::to_string).collect()
}

/// 同じ場所で同じキーを持つ、2 つの操作。
fn doubled(entries: &Entries) -> Option<(String, String)> {
    let (bound, _) = lay(&rows(), entries);
    bound.iter().enumerate().find_map(|(at, one)| {
        let other = bound.iter().skip(at + 1).find(|other| {
            one.row.meets(&other.row).is_some()
                && one.keys.iter().any(|key| other.keys.contains(key))
        })?;
        Some((one.row.id.clone(), other.row.id.clone()))
    })
}

#[test]
fn a_taken_key_is_refused_with_every_holder_and_nothing_changes() {
    let before = entries(json!({"undo": []}));
    let mut now = before.clone();
    let refused = set(&rows(), &mut now, "save", &texts(&["cmd+d"]), false);
    let Err(KeyError::Taken { key, holders }) = refused else {
        panic!("{refused:?}");
    };
    let holders: Vec<_> = holders
        .iter()
        .map(|own| (own.operation.as_str(), own.area.as_str()))
        .collect();
    assert_eq!(
        (key.to_string().as_str(), holders),
        ("cmd+d", vec![("copy", "grid"), ("twice", "roll")])
    );
    assert_eq!(now, before);
}

#[test]
fn taking_a_key_gives_it_here_and_removes_it_from_every_holder_at_once() {
    let mut now = Entries::new();
    set(&rows(), &mut now, "save", &texts(&["cmd+d", "cmd+s"]), true).expect("taken");
    assert_eq!(
        now,
        entries(json!({"save": ["cmd+d", "cmd+s"], "copy": [], "twice": ["d"]}))
    );
    assert_eq!(doubled(&now), None);
}

#[test]
fn a_key_of_an_operation_that_cannot_change_is_not_taken_either() {
    for take in [false, true] {
        let mut now = Entries::new();
        let refused = set(&rows(), &mut now, "save", &texts(&["left"]), take);
        assert!(
            matches!(&refused, Err(KeyError::Taken { holders, .. }) if holders[0].fixed == Some(Fixed::Menu)),
            "{refused:?}"
        );
        assert!(now.is_empty());
    }
}

#[test]
fn the_same_key_may_be_used_where_the_two_places_never_meet() {
    let mut now = Entries::new();
    set(
        &rows(),
        &mut now,
        "pick",
        &texts(&["cmd+s", "cmd+d"]),
        false,
    )
    .expect("a dialog");
    set(&rows(), &mut now, "copy", &texts(&["="]), false).expect("the grid");
    assert_eq!(doubled(&now), None);
}

#[test]
fn a_reserved_key_stays_with_the_operation_that_had_it_from_the_start() {
    let mut now = Entries::new();
    let refused = set(&rows(), &mut now, "save", &texts(&["cmd+z"]), true);
    assert!(
        matches!(refused, Err(KeyError::Reserved { .. })),
        "{refused:?}"
    );
    set(&rows(), &mut now, "undo", &[], false).expect("no key");
    assert_eq!(keys_of(&now, "undo"), texts(&[]));
    let refused = set(&rows(), &mut now, "save", &texts(&["cmd+z"]), true);
    assert!(
        matches!(refused, Err(KeyError::Reserved { .. })),
        "{refused:?}"
    );
    set(
        &rows(),
        &mut now,
        "undo",
        &texts(&["cmd+z", "cmd+u"]),
        false,
    )
    .expect("its own");
    assert_eq!(keys_of(&now, "undo"), texts(&["cmd+z", "cmd+u"]));
}

#[test]
fn going_back_to_the_default_can_collide_too_and_leaves_no_entry() {
    let mut now = Entries::new();
    set(&rows(), &mut now, "save", &texts(&["cmd+j"]), false).expect("free");
    set(&rows(), &mut now, "copy", &texts(&["cmd+s"]), false).expect("free again");
    let before = now.clone();
    let refused = reset(&rows(), &mut now, "save", false);
    assert!(
        matches!(&refused, Err(KeyError::Taken { holders, .. }) if holders[0].operation == "copy"),
        "{refused:?}"
    );
    assert_eq!(now, before);
    reset(&rows(), &mut now, "save", true).expect("taken back");
    assert_eq!(now, entries(json!({"copy": []})));
    set(&rows(), &mut now, "copy", &texts(&["cmd+d"]), false).expect("the default, written out");
    assert!(now.is_empty());
}

/// 人が `cmd+b` を選んだあとで、aoto が `late` にそのキーを付けた。
#[test]
fn a_later_default_that_collides_loses_to_the_key_of_the_person_and_says_so() {
    let now = entries(json!({"save": ["cmd+b"]}));
    let (bound, skipped) = lay(&rows(), &now);
    let late = bound
        .iter()
        .find(|bound| bound.row.id == "late")
        .expect("late");
    assert_eq!(late.keys, [Key::parse("b").expect("b")]);
    assert_eq!(
        late.lost,
        [Lost {
            key: Key::parse("cmd+b").expect("cmd+b"),
            to: "save".to_owned()
        }]
    );
    assert_eq!(
        (keys_of(&now, "save"), skipped),
        (texts(&["cmd+b"]), Vec::new())
    );
}

#[test]
fn an_entry_that_cannot_be_used_is_skipped_with_its_reason_and_survives_other_changes() {
    let before = json!({
        "gone": ["cmd+g"], "steer": ["h"], "copy": "cmd+j", "zoom": ["ctrl+z"], "late": ["cmd+z"],
        "twice": ["cmd+k"], "save": ["cmd+k"], "undo": ["cmd+u"],
    });
    let mut now = entries(before.clone());
    let (_, skipped) = lay(&rows(), &now);
    let mut names: Vec<_> = skipped.iter().map(|own| own.operation.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["copy", "gone", "late", "steer", "twice", "zoom"]);
    assert_eq!(doubled(&now), None);
    assert_eq!(keys_of(&now, "undo"), texts(&["cmd+u"]));
    set(&rows(), &mut now, "undo", &texts(&["cmd+y"]), false).expect("set");
    let mut expected = before;
    expected["undo"] = json!(["cmd+y"]);
    assert_eq!(Value::Object(now.clone()), expected);
    reset(&rows(), &mut now, "gone", false).expect("an operation of another aoto");
    assert!(!now.contains_key("gone"));
    let refused = reset(&rows(), &mut now, "gone", false);
    assert!(
        matches!(refused, Err(KeyError::UnknownOperation { .. })),
        "{refused:?}"
    );
}

/// 手で書いて重なったファイル: 使われていない変更が、もう一方を戻すときに生きる。
#[test]
fn a_change_that_was_skipped_cannot_steal_a_key_when_the_other_goes_back() {
    let before = entries(json!({"twice": ["cmd+d"], "zoom": ["cmd+d"]}));
    let mut now = before.clone();
    let refused = reset(&rows(), &mut now, "twice", false);
    assert!(
        matches!(&refused, Err(KeyError::Taken { holders, .. }) if holders[0].operation == "zoom"),
        "{refused:?}"
    );
    assert_eq!(now, before);
    reset(&rows(), &mut now, "twice", true).expect("taken back");
    assert_eq!(keys_of(&now, "twice"), texts(&["cmd+d", "d"]));
    assert_eq!(keys_of(&now, "zoom"), texts(&[]));
}

const SOME: [&str; 14] = [
    "cmd+s", "cmd+z", "cmd+d", "d", "+", "=", "left", "escape", "p", "cmd+b", "b", "f2", "ctrl+x",
    "?!",
];

fn some_keys() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(
        prop::sample::select(&SOME[..]).prop_map(str::to_owned),
        0..4,
    )
}

fn some_operation() -> impl Strategy<Value = String> {
    let names = [
        "save", "undo", "copy", "twice", "zoom", "steer", "cancel", "pick", "late", "mute",
        "punch", "gone",
    ];
    prop::sample::select(names.to_vec()).prop_map(str::to_owned)
}

/// 手で書いたかもしれないファイルの中身。
fn any_entries() -> impl Strategy<Value = Entries> {
    let entry = prop_oneof![
        6 => some_keys().prop_map(|keys| json!(keys)),
        1 => Just(json!("cmd+s")),
        1 => Just(json!([1])),
    ];
    prop::collection::btree_map(some_operation(), entry, 0..8)
        .prop_map(|map| map.into_iter().collect())
}

proptest! {
    #![proptest_config(aoto_cases::usual(512))]

    /// どんなファイルから始めて、どう替えても、1 度押して 2 つの操作に当たることはなく、通った変更は頼んだとおりになり、
    /// 断られた変更は何も変えない。
    #[test]
    fn no_press_ever_reaches_two_operations(
        start in any_entries(),
        steps in prop::collection::vec((some_operation(), prop::option::of(some_keys()), any::<bool>()), 1..12),
    ) {
        let rows = rows();
        let mut now = start;
        prop_assert_eq!(doubled(&now), None);
        for (operation, keys, take) in steps {
            let before = now.clone();
            let done = match &keys {
                Some(keys) => set(&rows, &mut now, &operation, keys, take),
                None => reset(&rows, &mut now, &operation, take),
            };
            prop_assert_eq!(doubled(&now), None);
            if done.is_err() {
                prop_assert_eq!(&now, &before);
                continue;
            }
            let Some(row) = rows.iter().find(|row| row.id == operation) else {
                prop_assert!(!now.contains_key(&operation));
                continue;
            };
            let mut wanted = keys.unwrap_or_else(|| row.keys.iter().map(ToString::to_string).collect());
            let mut seen = Vec::new();
            wanted.retain(|key| !seen.contains(key) && { seen.push(key.clone()); true });
            prop_assert_eq!(keys_of(&now, &operation), wanted);
        }
    }
}

/// 本物の一覧のどの行も、替える・ほかから外して付ける・なくす・既定に戻す、のすべてができる。できないのは、理由の書いてある行だけ。
#[test]
fn every_operation_of_the_window_can_be_given_a_key_take_one_lose_it_and_go_back() {
    let rows = built_in();
    let wanted = texts(&["cmd+alt+shift+f12"]);
    for row in rows {
        let mut now = Entries::new();
        let given = set(rows, &mut now, &row.id, &wanted, false);
        if row.fixed.is_some() {
            assert!(matches!(given, Err(KeyError::Fixed { .. })), "{}", row.id);
            continue;
        }
        given.expect("a free key");
        let met = rows.iter().find(|other| {
            other.id != row.id && other.fixed.is_none() && other.meets(row).is_some()
        });
        let other = met.expect("another operation in the same place");
        let refused = set(rows, &mut now, &other.id, &wanted, false);
        assert!(
            matches!(&refused, Err(KeyError::Taken { holders, .. }) if holders[0].operation == row.id),
            "{} and {}: {refused:?}",
            row.id,
            other.id
        );
        set(rows, &mut now, &other.id, &wanted, true).expect("taken");
        // はじめからキーの無い操作は、外されると既定に戻る: 何も書き残さない。
        let left = (!row.keys.is_empty()).then(|| json!([]));
        assert_eq!(now.get(&row.id), left.as_ref(), "{}", row.id);
        reset(rows, &mut now, &other.id, false).expect("its own keys");
        reset(rows, &mut now, &row.id, false).expect("its own keys");
        assert!(now.is_empty(), "{}: {now:?}", row.id);
    }
}

/// 既定のキーの無い操作も、ほかと同じに、付けられ、ぶつかれば断られ、なくせば何も残らない。
#[test]
fn an_operation_without_a_key_of_its_own_can_be_given_one() {
    let mut now = Entries::new();
    let refused = set(&rows(), &mut now, "mute", &texts(&["cmd+d"]), false);
    assert!(
        matches!(&refused, Err(KeyError::Taken { holders, .. }) if holders[0].operation == "copy"),
        "{refused:?}"
    );
    set(&rows(), &mut now, "mute", &texts(&["m"]), false).expect("a free key");
    assert_eq!(keys_of(&now, "mute"), texts(&["m"]));
    set(&rows(), &mut now, "punch", &texts(&["m"]), false).expect_err("everywhere meets the grid");
    set(&rows(), &mut now, "mute", &[], false).expect("no key");
    assert!(now.is_empty(), "{now:?}");
}
