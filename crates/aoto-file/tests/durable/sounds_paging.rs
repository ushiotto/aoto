//! ページをめくる探し方を、素朴な一覧と比べる: 音が増えたり減ったりするあいだも、2 つの探し方を交互に進めても、続きは、
//! 飛ばさず・くり返さないか、断る。

use std::collections::BTreeMap;
use std::path::Path;

use aoto_file::sounds::Query;
use aoto_file::{Disk as Real, Progress, SoundError, SoundHome};
use proptest::prelude::*;

use crate::assets::wav;
use crate::sounds::{names, put, with, Shelf};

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
    /// 調べる。`outside` なら、別のプロセスが。
    Scan {
        outside: bool,
    },
    /// `slot` で、新しく探しはじめる。
    Search {
        slot: usize,
        query: Query,
    },
    /// `slot` の続きを頼む。
    Next {
        slot: usize,
        limit: usize,
    },
    /// 同じ印を、違う探し方に付ける。
    Mixed {
        slot: usize,
    },
    /// 見るフォルダを足す・外す。
    Toggle,
}

fn name() -> impl Strategy<Value = String> {
    let word = || (0..WORDS.len()).prop_map(|at| WORDS[at]);
    (word(), word(), 0..3_u8)
        .prop_map(|(folder, name, number)| format!("{folder}/{name} {number}.wav"))
}

/// 音は、どれもモノラル・48 kHz・1 から 3 フレーム。
fn query() -> impl Strategy<Value = Query> {
    let seconds = || proptest::option::of((1..4_u16).prop_map(|it| f64::from(it) / 48_000.0));
    let words = prop::collection::vec(0..WORDS.len(), 0..3);
    let words = words.prop_map(|all| {
        all.iter()
            .map(|at| WORDS[*at])
            .collect::<Vec<_>>()
            .join(" ")
    });
    let rate = proptest::option::weighted(0.2, prop_oneof![3 => Just(48_000), 1 => Just(44_100)]);
    let channels = proptest::option::weighted(0.2, prop_oneof![3 => Just(1), 1 => Just(2)]);
    (words, seconds(), seconds(), rate, channels, 1..4_usize).prop_map(
        |(words, one, other, rate, channels, limit)| {
            // 短いほうを下限にする。
            let ordered = one.is_none_or(|one| other.is_none_or(|other| one <= other));
            let (min_seconds, max_seconds) = if ordered { (one, other) } else { (other, one) };
            Query {
                words,
                min_seconds,
                max_seconds,
                rate,
                channels,
                limit: Some(limit),
                after: None,
            }
        },
    )
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (name(), 1..4_u16).prop_map(|(name, frames)| Step::Put { name, frames }),
        1 => (0..20_usize).prop_map(|at| Step::Remove { at }),
        2 => any::<bool>().prop_map(|outside| Step::Scan { outside }),
        3 => (0..2_usize, query()).prop_map(|(slot, query)| Step::Search { slot, query }),
        6 => (0..2_usize, 1..4_usize).prop_map(|(slot, limit)| Step::Next { slot, limit }),
        1 => (0..2_usize).prop_map(|slot| Step::Mixed { slot }),
        1 => Just(Step::Toggle),
    ]
}

/// 素朴な一覧: 全部を並べて、絞る。
fn naive(disk: &Disk, query: &Query) -> Vec<String> {
    let words = query.words.to_lowercase();
    let shaped =
        query.rate.is_none_or(|it| it == 48_000) && query.channels.is_none_or(|it| it == 1);
    let mut all: Vec<_> = disk
        .iter()
        .filter(|(name, frames)| {
            let seconds = f64::from(**frames) / 48_000.0;
            let place = format!("Samples/{name}").to_lowercase();
            shaped
                && words.split(' ').all(|word| place.contains(word))
                && query.min_seconds.is_none_or(|min| seconds >= min)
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
        let mut going: [Option<Search>; 2] = [None, None];
        // 終わりには、どちらも最後までめくる。
        let rest = (0..200).map(|at| Step::Next { slot: at % 2, limit: 3 });
        for step in steps.into_iter().chain(rest) {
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
                Step::Scan { outside } => {
                    if outside {
                        let home = SoundHome::at(&shelf.app());
                        with(&Real, |task| home.scan(&task)).expect("scan");
                    } else {
                        shelf.scan();
                    }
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
                Step::Search { slot, query } => {
                    let limit = query.limit.expect("a limit");
                    let now = indexed.clone().unwrap_or_default();
                    let expected = naive(&now, &query);
                    let page = shelf.search(&query).expect("search");
                    prop_assert_eq!(page.matched, expected.len());
                    let given = names(&page);
                    prop_assert_eq!(&given[..], &expected[..limit.min(expected.len())]);
                    prop_assert_eq!(page.next.is_some(), given.len() < expected.len());
                    going[slot] = page.next.map(|next| Search {
                        query: Query { after: Some(next), ..query },
                        expected,
                        given,
                        current: (now, with_other),
                    });
                }
                Step::Next { slot, limit } => {
                    let Some(mut search) = going[slot].take() else { continue };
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
                            going[slot] = search.query.after.is_some().then_some(search);
                        }
                        // 中身が同じ索引でも、書き直したファイルがあれば変わっている。
                        Err(SoundError::Moved) => {}
                        Err(error) => prop_assert!(false, "{}", error),
                    }
                }
                Step::Mixed { slot } => {
                    let Some(search) = &going[slot] else { continue };
                    let mixed = Query { words: "zzz".to_owned(), ..search.query.clone() };
                    let refused = shelf.search(&mixed);
                    prop_assert!(matches!(refused, Err(SoundError::Moved)));
                }
            }
        }
    }
}

/// 続きのページは、索引を見直さない。やめると言われていても返せるのは、見直すときだけ、それを確かめるから。別の探し方をしたあとは、
/// 見直す (覚えるのは 1 つだけ)。
#[test]
fn the_pages_after_the_first_do_not_look_through_the_index_again() {
    let shelf = Shelf::new("sound-kept");
    let root = shelf.root("Samples");
    for name in ["a.wav", "b.wav", "c.wav"] {
        put(&root.join(name), &wav(4, 1));
    }
    shelf.add(&root).expect("add");
    shelf.scan();
    let stopped = Progress::default();
    assert!(stopped.cancel());
    let page = |words: &str, after: Option<&String>, progress: &Progress| {
        let query = Query {
            words: words.to_owned(),
            limit: Some(1),
            after: after.cloned(),
            ..Query::default()
        };
        shelf.home.search(&query, progress).map(|(page, _)| page)
    };
    let looks = |words: &str, after: Option<&String>| {
        let page = page(words, after, &stopped);
        matches!(page, Err(SoundError::Cancelled))
    };
    // やめた探し方は、覚えない。
    assert!(looks("", None) && looks("", None));
    let next = page("", None, &Progress::default()).expect("first").next;
    let second = page("", next.as_ref(), &stopped).expect("kept");
    assert_eq!(
        (names(&second), second.matched),
        (vec!["b.wav".to_owned()], 3)
    );
    assert!(!looks("", None), "はじめのページも");
    assert!(looks("a", None));
    assert!(
        !looks("", next.as_ref()),
        "やめた探し方が、前のものを消した"
    );
    page("a", None, &Progress::default()).expect("another");
    assert!(looks("", next.as_ref()));
    page("", next.as_ref(), &Progress::default()).expect("again");
    // 索引が替われば、覚えたものも使わない。
    put(&root.join("d.wav"), &wav(4, 1));
    shelf.scan();
    assert!(looks("", None));
    let all = page("", None, &Progress::default()).expect("all");
    assert_eq!(all.matched, 4);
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
