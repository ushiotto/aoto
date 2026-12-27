//! ページをめくる探し方を、素朴な一覧と比べる: 音が増えたり減ったりするあいだも、続きは、飛ばさず・くり返さないか、断る。

use std::collections::BTreeMap;
use std::path::Path;

use aoto_file::sounds::Query;
use aoto_file::SoundError;
use proptest::prelude::*;

use crate::assets::wav;
use crate::sounds::{names, put, Shelf};

const WORDS: [&str; 5] = ["kick", "Snare", "a", "b", "loop"];

/// 索引を作ったときに、何があったか。
type Disk = BTreeMap<String, u16>;

#[derive(Debug, Clone)]
enum Step {
    Put {
        name: String,
        frames: u16,
    },
    Remove {
        at: usize,
    },
    Scan,
    /// 新しく探しはじめる。
    Search {
        word: Option<usize>,
        longest: Option<u16>,
        limit: usize,
    },
    /// 続きを頼む。
    Next {
        limit: usize,
    },
    /// 同じ印を、違う探し方に付ける。
    Mixed,
    /// 見るフォルダを足す・外す。
    Toggle,
}

fn name() -> impl Strategy<Value = String> {
    let word = || (0..WORDS.len()).prop_map(|at| WORDS[at]);
    (word(), word(), 0..3_u8)
        .prop_map(|(folder, name, number)| format!("{folder}/{name} {number}.wav"))
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (name(), 1..4_u16).prop_map(|(name, frames)| Step::Put { name, frames }),
        1 => (0..20_usize).prop_map(|at| Step::Remove { at }),
        2 => Just(Step::Scan),
        2 => (
            proptest::option::of(0..WORDS.len()),
            proptest::option::of(1..4_u16),
            1..4_usize,
        ).prop_map(|(word, longest, limit)| Step::Search { word, longest, limit }),
        5 => (1..4_usize).prop_map(|limit| Step::Next { limit }),
        1 => Just(Step::Mixed),
        1 => Just(Step::Toggle),
    ]
}

/// 素朴な一覧: 全部を並べて、絞る。
fn naive(disk: &Disk, query: &Query) -> Vec<String> {
    let word = query.words.to_lowercase();
    let mut all: Vec<_> = disk
        .iter()
        .filter(|(name, frames)| {
            let seconds = f64::from(**frames) / 48_000.0;
            format!("Samples/{name}").to_lowercase().contains(&word)
                && query.max_seconds.is_none_or(|max| seconds <= max)
        })
        .map(|(name, _)| name.clone())
        .collect();
    let last = |name: &String| name.rsplit('/').next().unwrap_or_default().to_lowercase();
    all.sort_by_key(|name| (last(name), name.clone()));
    all
}

/// 進んでいる探し方。
struct Search {
    query: Query,
    expected: Vec<String>,
    given: Vec<String>,
    /// 索引もフォルダも、始めたときと同じか。
    current: (Disk, bool),
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    #[test]
    fn pages_never_skip_or_repeat_while_sounds_come_and_go(steps in prop::collection::vec(step(), 1..40)) {
        let shelf = Shelf::new("sound-model");
        let root = shelf.root("Samples");
        let other = shelf.root("Other");
        shelf.add(&root).expect("add");
        let (mut disk, mut indexed) = (Disk::new(), None::<Disk>);
        let mut with_other = false;
        let mut going: Option<Search> = None;
        for step in steps {
            match step {
                Step::Put { name, frames } => {
                    put(&root.join(&name), &wav(frames, 1));
                    disk.insert(name, frames);
                }
                Step::Remove { at } => {
                    let name = disk.keys().nth(at).cloned();
                    if let Some(name) = name {
                        std::fs::remove_file(root.join(Path::new(&name))).expect("remove");
                        disk.remove(&name);
                    }
                }
                Step::Scan => {
                    shelf.scan();
                    indexed = Some(disk.clone());
                    // 書き直しただけで中身の同じファイルも、索引の上では変わりうる: 続きは、断られてもよい。
                }
                Step::Toggle => {
                    if with_other {
                        shelf.remove(&other).expect("remove");
                    } else {
                        shelf.add(&other).expect("add");
                    }
                    with_other = !with_other;
                }
                Step::Search { word, longest, limit } => {
                    let query = Query {
                        words: word.map_or_else(String::new, |at| WORDS[at].to_owned()),
                        max_seconds: longest.map(|frames| f64::from(frames) / 48_000.0),
                        limit: Some(limit),
                        ..Query::default()
                    };
                    let now = indexed.clone().unwrap_or_default();
                    let expected = naive(&now, &query);
                    let page = shelf.search(&query).expect("search");
                    prop_assert_eq!(page.matched, expected.len());
                    let given = names(&page);
                    prop_assert_eq!(&given[..], &expected[..limit.min(expected.len())]);
                    prop_assert_eq!(page.next.is_some(), given.len() < expected.len());
                    going = page.next.map(|next| Search {
                        query: Query { after: Some(next), ..query },
                        expected,
                        given,
                        current: (now, with_other),
                    });
                }
                Step::Next { limit } => {
                    let Some(mut search) = going.take() else { continue };
                    search.query.limit = Some(limit);
                    let same = (indexed.clone().unwrap_or_default(), with_other) == search.current;
                    match shelf.search(&search.query) {
                        Ok(page) => {
                            prop_assert!(same, "変わった索引で、続きを返した");
                            prop_assert_eq!(page.matched, search.expected.len());
                            search.given.extend(names(&page));
                            let given = &search.given;
                            prop_assert_eq!(&given[..], &search.expected[..given.len()]);
                            prop_assert_eq!(page.next.is_some(), given.len() < search.expected.len());
                            search.query.after = page.next;
                            going = search.query.after.is_some().then_some(search);
                        }
                        Err(SoundError::Moved) => {}
                        Err(error) => prop_assert!(false, "{}", error),
                    }
                }
                Step::Mixed => {
                    let Some(search) = &going else { continue };
                    let mixed = Query { words: "zzz".to_owned(), ..search.query.clone() };
                    let refused = shelf.search(&mixed);
                    prop_assert!(matches!(refused, Err(SoundError::Moved)));
                }
            }
        }
    }
}

/// 何も変わっていない調べ直しでは、続きが使える。印の中身が違えば、断る。
#[test]
fn a_page_goes_on_after_a_scan_that_found_nothing_new() {
    let shelf = Shelf::new("sound-cursor");
    let root = shelf.root("Samples");
    for name in ["a.wav", "b.wav", "c.wav"] {
        put(&root.join(name), &wav(4, 1));
    }
    shelf.add(&root).expect("add");
    shelf.scan();
    let first = Query {
        limit: Some(1),
        ..Query::default()
    };
    let next = shelf.search(&first).expect("first").next.expect("more");
    let after = |after: &str| {
        let after = Some(after.to_owned());
        shelf.search(&Query {
            after,
            ..first.clone()
        })
    };
    shelf.scan();
    assert_eq!(names(&after(&next).expect("second")), ["b.wav"]);
    let digits = next.split_once('-').expect("cursor").1;
    for wrong in [
        "",
        "1",
        "x-y",
        "-",
        &format!("999999999-{digits}"),
        &format!("-1-{digits}"),
        &format!("{next}0"),
    ] {
        let refused = after(wrong).expect_err(wrong);
        assert!(matches!(refused, SoundError::Moved), "{wrong}: {refused}");
    }
    // 索引が替われば、断る。前のページより前に、音が 1 つ増えている。
    put(&root.join("a0.wav"), &wav(4, 1));
    shelf.scan();
    assert!(matches!(after(&next), Err(SoundError::Moved)));
    std::fs::remove_file(shelf.index()).expect("cleared");
    assert!(matches!(after(&next), Err(SoundError::Moved)));
}

/// 見るフォルダの数が同じでも、別のフォルダに替わっていれば、続きは断る: 外したフォルダのぶん、並びが変わっている。
#[test]
fn a_page_does_not_go_on_when_one_folder_was_swapped_for_another() {
    let shelf = Shelf::new("sound-swap");
    let [one, two, three] = ["one", "two", "three"].map(|name| shelf.root(name));
    for root in [&one, &two] {
        put(&root.join("a.wav"), &wav(4, 1));
        shelf.add(root).expect("add");
    }
    shelf.scan();
    let page = |after| {
        shelf.search(&Query {
            limit: Some(1),
            after,
            ..Query::default()
        })
    };
    let next = page(None).expect("first").next;
    shelf.remove(&one).expect("remove");
    shelf.add(&three).expect("add");
    assert!(matches!(page(next), Err(SoundError::Moved)));
}
