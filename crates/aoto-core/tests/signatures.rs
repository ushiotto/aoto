//! 曲の途中の拍子の変化 (#306): 置く・消す・動かす、時間を入れる・抜く、取り消し。
//!
//! 模型は、1/4 拍を 1 つずつ書き出した表。それぞれに「ここから、この拍子」の印があるかどうかだけを持ち、ずらす・抜くは、表の並びを
//! そのまま入れる・抜く。小節も、表を頭からたどって数える。コアの計算は使わない。

#![cfg(test)]

use aoto_core::{
    Beats, Command, CommandError, Session, SignatureChange, TimeSignature, ValueError,
};
use proptest::prelude::*;

/// 分子と、分母。
type Own = (u8, u8);
/// 1/4 拍ごとの印。頭には、いつもある。
type Table = Vec<Option<Own>>;

const LAST: usize = 160;

fn beats(quarters: usize) -> f64 {
    f64::from(u32::try_from(quarters).expect("small")) / 4.0
}

fn signature((numerator, denominator): Own) -> TimeSignature {
    TimeSignature::new(numerator, denominator).expect("a signature")
}

/// 1 小節の長さ (1/4 拍)。
fn bar((numerator, denominator): Own) -> usize {
    usize::from(numerator) * 16 / usize::from(denominator)
}

fn set(at: usize, (numerator, denominator): Own) -> Command {
    Command::SignatureChangeSet {
        at: beats(at).into(),
        numerator,
        denominator,
    }
}

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

fn refused(session: &mut Session, command: &Command) -> ValueError {
    let before = session.clone();
    let error = session.dispatch(command).expect_err("refused");
    assert_eq!(*session, before, "{command:?} が何かを変えた");
    match error {
        CommandError::InvalidValue(own) => own,
        other => panic!("{command:?}: {other}"),
    }
}

fn song(table: &Table) -> Session {
    let mut session = Session::default();
    for (at, own) in table.iter().enumerate() {
        let Some(own) = *own else { continue };
        run(
            &mut session,
            &if at == 0 {
                Command::TimeSignatureSet {
                    numerator: own.0,
                    denominator: own.1,
                }
            } else {
                set(at, own)
            },
        );
    }
    session
}

/// プロジェクトの並びを、表に。
fn table_of(session: &Session) -> Table {
    let project = session.project();
    let own = |own: TimeSignature| (own.numerator(), own.denominator());
    let mut table = vec![None; LAST * 2];
    table[0] = Some(own(project.signature_at_start()));
    for SignatureChange { at, signature } in project.fields().signatures {
        let at = (0..LAST * 2).find(|quarter| Beats::from_f64(beats(*quarter)) == Ok(*at));
        table[at.expect("on the table")] = Some(own(*signature));
    }
    table
}

/// 1/4 拍ごとの、小節の番号と、その拍子。表を頭からたどるだけ。
fn bars(table: &Table) -> Vec<(u64, Own)> {
    let mut told = Vec::new();
    let (mut number, mut now, mut left) = (0, (4, 4), 0);
    for own in table {
        if let Some(own) = own {
            (number, now, left) = (number + 1, *own, bar(*own));
        } else if left == 0 {
            (number, left) = (number + 1, bar(now));
        }
        left -= 1;
        told.push((number, now));
    }
    told
}

/// 抜いたあとの表と、消えた印の数。
fn cut(table: &Table, from: usize, to: usize) -> (Table, usize) {
    let governs = bars(table)[to].1;
    let mut after = table.clone();
    let gone = after.drain(from..to).flatten().count();
    if gone == 0 {
        return (after, 0);
    }
    let marks = |table: &Table| table.iter().skip(1).flatten().count();
    after[from] = Some(governs);
    // 印がなくても小節の数えかたが同じなら、印は要らない。
    let mut without = after.clone();
    without[from] = None;
    if from > 0 && bars(&without) == bars(&after) {
        after = without;
    }
    // 頭に来たものは、頭の拍子になっただけで、消えてはいない。頭の拍子そのものは、変化として数えない。
    let became_the_start = from == 0 && table[1..=to].iter().flatten().count() > 0;
    let lost = marks(table) - marks(&after) - usize::from(became_the_start);
    (after, lost)
}

/// 1/4 拍の位置。半分は、拍子が変わらなければ小節の頭になりやすいところ。
fn place(last: usize) -> impl Strategy<Value = usize> {
    prop_oneof![1..last, (1..last.div_ceil(4)).prop_map(|own| own * 4)]
}

fn own() -> impl Strategy<Value = Own> {
    let of = |own: &'static [Own]| prop::sample::select(own);
    of(&[(4, 4), (3, 4), (7, 8), (5, 16), (2, 4), (1, 4), (6, 8)])
}

prop_compose! {
    fn tables()(first in own(), marks in prop::collection::btree_map(place(LAST), own(), 0..9)) -> Table {
        let mut table = vec![None; LAST * 2];
        table[0] = Some(first);
        for (at, own) in marks {
            table[at] = Some(own);
        }
        table
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 抜いたあとの小節は、表から抜いたもの。消えた数も言う。取り消せば、並びごと戻る。
    #[test]
    fn a_cut_keeps_the_bars_of_what_follows(table in tables(), from in prop_oneof![1 => Just(0), 9 => place(LAST)], by in place(60)) {
        let mut session = song(&table);
        prop_assert_eq!(&table_of(&session), &table);
        let before = session.project().clone();
        run(&mut session, &Command::ArrangeDeleteTime {
            start: beats(from).into(),
            end: beats(from + by).into(),
        });
        let (mut wanted, lost) = cut(&table, from, from + by);
        wanted.resize(LAST * 2, None);
        let told = table_of(&session);
        prop_assert_eq!(&told, &wanted);
        let said: usize = session.aftermath().removed_time.iter().map(|own| own.signatures).sum();
        prop_assert_eq!(said, lost);
        let after = session.project().clone();
        // 何も変えない編集は、取り消す段にならない。
        if after != before {
            run(&mut session, &Command::Undo);
            prop_assert_eq!(session.project(), &before);
            run(&mut session, &Command::Redo);
            prop_assert_eq!(session.project(), &after);
        }
    }

    /// 入れた時間は手前の拍子で、後ろは一緒に動く。入れて抜けば、元に戻る。
    #[test]
    fn inserted_time_goes_on_with_the_bars_before_it(table in tables(), at in prop_oneof![1 => Just(0), 9 => place(LAST)], by in place(60)) {
        let mut session = song(&table);
        let before = session.project().clone();
        run(&mut session, &Command::ArrangeInsertTime { at: beats(at).into(), length: beats(by) });
        let mut wanted = table.clone();
        // 頭に入れたら、頭の拍子は、入れた時間のもの。
        let seam = at.max(1);
        wanted.splice(seam..seam, vec![None; by]);
        wanted.truncate(LAST * 2);
        prop_assert_eq!(&table_of(&session), &wanted);
        prop_assert_eq!(&session.aftermath().removed_time, &[]);
        run(&mut session, &Command::ArrangeDeleteTime {
            start: beats(at).into(),
            end: beats(at + by).into(),
        });
        prop_assert_eq!(session.project(), &before);
    }

    /// 置く・動かす・消すと、短くなった小節をぜんぶ言い、前から短いものは言わない。1 回の取り消しで戻る。
    #[test]
    fn a_bar_cut_short_is_told(table in tables(), at in place(LAST), to in place(LAST), own in own(), which in 0..3) {
        let mut session = song(&table);
        let before = session.project().clone();
        let mut wanted = table.clone();
        let command = match which {
            0 => { wanted[at] = Some(own); set(at, own) }
            1 => { wanted[at] = None; Command::SignatureChangeRemove { at: beats(at).into() } }
            _ => {
                let moved = wanted[at].take();
                if moved.is_some() && wanted[to].is_some() { return Ok(()); }
                wanted[to] = moved;
                Command::SignatureChangeMove { from: beats(at).into(), to: beats(to).into() }
            }
        };
        if which > 0 && table[at].is_none() {
            let missing = ValueError::NoSignatureChange { at: beats(at) };
            prop_assert_eq!(refused(&mut session, &command), missing);
            return Ok(());
        }
        run(&mut session, &command);
        prop_assert_eq!(&table_of(&session), &wanted);
        let short = |table: &Table| {
            let told = bars(table);
            let marks = table.iter().enumerate().skip(1).filter(|(_, own)| own.is_some());
            let cut = marks.filter_map(|(at, _)| {
                let (number, own) = told[at - 1];
                let long = told.iter().filter(|(bar, _)| *bar == number).count();
                (long < bar(own)).then_some((at, number, long, own))
            });
            cut.collect::<Vec<_>>()
        };
        let known = short(&table);
        let new = short(&wanted).into_iter().filter(|(at, _, long, own)| {
            !known.iter().any(|old| (old.0, old.2, old.3) == (*at, *long, *own))
        });
        let new: Vec<_> = new.map(|(_, bar, long, own)| (bar, beats(long), signature(own))).collect();
        let told = session.aftermath().short_bars.iter();
        let told: Vec<_> = told.map(|own| (own.bar, own.beats.to_f64(), own.signature)).collect();
        prop_assert_eq!(told, new);
        if *session.project() != before {
            run(&mut session, &Command::Undo);
            prop_assert_eq!(session.project(), &before);
        }
    }
}

/// 抜いたあと、継ぎ目が小節の頭で、拍子も手前と同じなら、そこに変化は残らない。小節の途中か、違う拍子なら残る。
#[test]
fn a_change_that_would_do_nothing_does_not_stay_at_the_seam() {
    let changes = |marks: &[(usize, Own)], from: usize, to: usize| {
        let mut table = vec![None; LAST];
        table[0] = Some((4, 4));
        for (at, own) in marks {
            table[*at] = Some(*own);
        }
        let mut session = song(&table);
        let cut = Command::ArrangeDeleteTime {
            start: beats(from).into(),
            end: beats(to).into(),
        };
        run(&mut session, &cut);
        let lost = &session.aftermath().removed_time;
        let lost: usize = lost.iter().map(|own| own.signatures).sum();
        let told = table_of(&session).into_iter().enumerate().skip(1);
        let told: Vec<_> = told.filter_map(|(at, own)| Some((at, own?))).collect();
        (told, lost)
    };
    // 4/4 へ戻る変化の先まで抜く: 16 (2 小節めの頭) には何も残らず、2 つとも消える。
    let there_and_back = [(32, (3, 4)), (56, (4, 4))];
    assert_eq!(changes(&there_and_back, 16, 72), (vec![], 2));
    assert_eq!(changes(&there_and_back, 20, 72), (vec![(20, (4, 4))], 1));
    assert_eq!(
        changes(&there_and_back, 16, 44),
        (vec![(16, (3, 4)), (28, (4, 4))], 0)
    );
}

/// 断るときは、何も変えない。曲の頭、許されるいちばん長い曲より先、ほかの変化の上、数の上限。
#[test]
fn what_cannot_be_a_change_is_refused() {
    let mut session = song(&vec![Some((4, 4))]);
    let start = ValueError::SignatureChangeAtStart;
    assert_eq!(refused(&mut session, &set(0, (3, 4))), start);
    let far = |at: f64| Command::SignatureChangeSet {
        at: at.into(),
        numerator: 3,
        denominator: 4,
    };
    assert_eq!(
        refused(&mut session, &far(1_000_000.5)),
        ValueError::Position
    );
    // 音がまだなくても、どこにでも置ける。いまと同じ拍子も。
    run(&mut session, &far(1_000_000.0));
    run(&mut session, &set(16, (4, 4)));
    run(&mut session, &set(32, (3, 4)));
    let shift = |from: usize, to: usize| Command::SignatureChangeMove {
        from: beats(from).into(),
        to: beats(to).into(),
    };
    let there = ValueError::SignatureChangeThere { at: 8.0 };
    assert_eq!(refused(&mut session, &shift(16, 32)), there);
    let start = ValueError::SignatureChangeAtStart;
    assert_eq!(refused(&mut session, &shift(16, 0)), start);
    // 時間を入れて、変化が終わりを越える。
    let insert = Command::ArrangeInsertTime {
        at: 0.0.into(),
        length: 1.0,
    };
    let past = refused(&mut session, &insert);
    assert!(matches!(past, ValueError::PastTheSong { .. }), "{past:?}");
    while session.project().fields().signatures.len() < aoto_core::MAX_SIGNATURE_CHANGES {
        let next = 40 + session.project().fields().signatures.len();
        run(&mut session, &set(next, (3, 4)));
    }
    let many = ValueError::TooManySignatureChanges;
    assert_eq!(refused(&mut session, &set(36, (3, 4))), many);
    // 置き換えは、増えない。
    run(&mut session, &set(32, (5, 4)));
}
