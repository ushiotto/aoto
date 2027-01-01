use std::collections::BTreeSet;

use aoto_core::{AssetSource, Identity, SampleRate};
use aoto_pcm::{Seal, Surveyor};
use proptest::prelude::*;

use super::*;

fn place(n: usize) -> Place {
    let source = AssetSource {
        name: "a.wav".into(),
        content: Identity::from_digest(1_000, [u8::try_from(n % 3).expect("small"); 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: 10,
    };
    Place {
        sound: SoundKey::from(&source),
        piece: n / 3,
    }
}

/// 値がどれも `n` の塊。どれが返ったかを、中身でも見分ける。
fn piece(n: usize) -> Piece {
    let rate = SampleRate::new(48_000).expect("rate");
    let samples = [n as f64 / 64.0; 10];
    let mut surveyor = Surveyor::new(10, 1, rate).expect("room");
    surveyor.push(&samples, |_| Seal([0; 32]));
    let survey = surveyor.finish(|_| Seal([0; 32])).expect("whole");
    let mut loader = survey.piece(0).expect("piece");
    loader.push(&samples);
    loader.finish().expect("whole")
}

#[derive(Debug, Clone)]
enum Step {
    Lend(usize),
    Recall(usize),
    Reclaim,
    /// 1 ブロック: 引く塊。
    Block(Vec<usize>),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0_usize..12).prop_map(Step::Lend),
        2 => (0_usize..12).prop_map(Step::Recall),
        1 => Just(Step::Reclaim),
        3 => prop::collection::vec(0_usize..12, 0..4).prop_map(Step::Block),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// どんな順でも: 貸した塊はなくならず、増えず、引けば中身はその塊のもの。前のブロックで引いた塊は、次のブロックにもある。
    /// 終われば、すべて戻る。
    #[test]
    fn no_piece_is_lost_or_taken_from_under_a_voice(
        steps in prop::collection::vec(step(), 0..80),
        room in 1_usize..8,
    ) {
        let (mut keeper, mut larder) = larder(room);
        // 貸しているもの、音声の側に届いているもの、前のブロックで引いたもの。
        let (mut out, mut here) = (BTreeSet::new(), BTreeSet::new());
        let mut heard = Vec::new();
        for step in steps {
            match step {
                Step::Lend(n) => match keeper.lend(place(n), piece(n), Stay::Kept) {
                    Ok(()) => prop_assert!(out.insert(n) && out.len() <= room),
                    Err(NotLent::Already(own)) => {
                        prop_assert!(out.contains(&n));
                        prop_assert_eq!(own, piece(n));
                    }
                    Err(NotLent::Full(_)) => prop_assert_eq!(out.len(), room),
                    Err(NotLent::Gone(_)) => prop_assert!(false, "まだある"),
                },
                Step::Recall(n) => keeper.recall(&place(n)),
                Step::Reclaim => while let Some((at, own)) = keeper.reclaim() {
                    let n = (0..12).find(|n| place(*n) == at).expect("ours");
                    prop_assert!(out.remove(&n));
                    prop_assert_eq!(own, piece(n));
                },
                Step::Block(wanted) => {
                    larder.settle();
                    for n in heard.drain(..) {
                        prop_assert!(larder.held.iter().any(|own| own.place == place(n)));
                    }
                    here = (0..12).filter(|n| larder.find(&place(*n)).is_ok()).collect();
                    for n in wanted {
                        let found = larder.get(&place(n));
                        prop_assert_eq!(found.is_some(), here.contains(&n));
                        if let Some(found) = found {
                            prop_assert_eq!(found, &piece(n));
                            heard.push(n);
                        }
                    }
                }
            }
            prop_assert!(here.len() <= room);
            prop_assert_eq!(keeper.lent(), out.len());
        }
        drop(larder);
        while keeper.reclaim().is_some() {}
        prop_assert_eq!(keeper.lent(), 0);
        prop_assert!(matches!(keeper.lend(place(0), piece(0), Stay::Kept), Err(NotLent::Gone(_))));
    }
}

#[test]
fn a_recalled_piece_comes_back_only_after_a_block_that_did_not_need_it() {
    let (mut keeper, mut larder) = larder(1);
    keeper.lend(place(0), piece(5), Stay::Kept).expect("room");
    assert!(
        larder.get(&place(0)).is_none(),
        "ブロックの頭までは、届かない"
    );
    larder.settle();
    for _ in 0..3 {
        assert!(larder.get(&place(0)).is_some());
        keeper.recall(&place(0));
        larder.settle();
        assert!(keeper.reclaim().is_none() && keeper.has_lent(&place(0)));
    }
    larder.settle();
    assert_eq!(keeper.reclaim(), Some((place(0), piece(5))));
    assert!(larder.get(&place(0)).is_none() && !keeper.has_lent(&place(0)));
    // 1 度返せば、また貸せる。
    assert_eq!(keeper.lend(place(0), piece(6), Stay::Kept), Ok(()));
}

/// 先に貸したもの (`Kept`) は、誰も要らなくても残る。通りすがりのものは、要らなくなったら、ひとりでに返る。
#[test]
fn a_passing_piece_leaves_by_itself_and_a_kept_one_stays() {
    let (mut keeper, mut larder) = larder(4);
    for (n, stay) in [(0, Stay::Kept), (1, Stay::Passing)] {
        keeper.lend(place(n), piece(n), stay).expect("room");
    }
    larder.settle();
    for _ in 0..4 {
        larder.want(place(1), 10);
        larder.settle();
    }
    assert!(keeper.reclaim().is_none() && keeper.news().is_none());
    larder.settle();
    assert_eq!(keeper.reclaim(), Some((place(1), piece(1))));
    assert!(keeper.reclaim().is_none() && keeper.has_lent(&place(0)));
    // ないものは、届くまで頼み続ける。
    larder.want(place(1), 7);
    larder.settle();
    larder.want(place(1), 3);
    let wanted = |due| News::Wanted {
        place: place(1),
        due,
    };
    assert_eq!(
        [keeper.news(), keeper.news()],
        [7, 3].map(|due| Some(wanted(due)))
    );
    // 列があふれても、止まらない。
    for due in 0..3_000 {
        larder.want(place(2), due);
    }
    assert_eq!(std::iter::from_fn(|| keeper.news()).count(), NEWS);
}

/// 返るはずの塊も、置いておくと頼めば、何ブロック引かれなくても残る。もう返っていれば、そう答える。
#[test]
fn a_piece_that_was_to_leave_can_be_kept_after_all() {
    for recalled in [false, true] {
        let (mut keeper, mut larder) = larder(2);
        let stay = if recalled { Stay::Kept } else { Stay::Passing };
        keeper.lend(place(0), piece(0), stay).expect("room");
        larder.settle();
        if recalled {
            keeper.recall(&place(0));
        }
        assert!(keeper.keep(&place(0)));
        for _ in 0..5 {
            larder.settle();
            assert!(keeper.reclaim().is_none());
        }
        keeper.recall(&place(0));
        for _ in 0..3 {
            larder.settle();
        }
        assert_eq!(keeper.reclaim(), Some((place(0), piece(0))));
        assert!(!keeper.keep(&place(0)));
    }
}
