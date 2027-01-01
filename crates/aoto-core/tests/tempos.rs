//! 曲の途中のテンポの変化 (#306): 置く・消す・動かす、時間を入れる・抜くときの行き先、取り消し、置けない並び。
//!
//! 模型は、1/32 拍を 1 つずつ書き出した表で、そこのテンポだけを持つ。ずらす・抜くは、表の並びをそのまま入れる・抜く。

#![cfg(test)]

use aoto_core::{
    Beats, Command, CommandError, Session, ValueError, MAX_TEMPO_CHANGES, MIN_TEMPO_STRETCH,
};
use proptest::prelude::*;

/// 見る長さ (1/32 拍)。
const LAST: usize = 320;

fn beats(steps: usize) -> f64 {
    f64::from(u32::try_from(steps).expect("small")) / 32.0
}

fn set(at: f64, bpm: f64) -> Command {
    Command::TempoChangeSet { at: at.into(), bpm }
}

fn shift(from: f64, to: f64) -> Command {
    Command::TempoChangeMove {
        from: from.into(),
        to: to.into(),
    }
}

/// 断られて、何も変わらない。
fn refused(session: &mut Session, command: &Command) -> ValueError {
    let before = session.clone();
    let error = session.dispatch(command).expect_err("refused");
    assert_eq!(*session, before, "{command:?} が何かを変えた");
    match error {
        CommandError::InvalidValue(own) => own,
        other => panic!("{command:?}: {other}"),
    }
}

/// 120 BPM で始まり、`changes` (1/32 拍、BPM) で変わる曲。
fn song(changes: &[(usize, f64)]) -> Session {
    let mut session = Session::default();
    for (at, bpm) in changes {
        run(&mut session, &set(beats(*at), *bpm));
    }
    session
}

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

/// それぞれの 1/32 拍のテンポ。
fn table(session: &Session) -> Vec<f64> {
    let tempo = session.project().song_tempo();
    let at = |step| Beats::from_f64(beats(step)).expect("beats");
    (0..LAST).map(|step| tempo.at(at(step)).get()).collect()
}

/// 曲の頭のテンポと、変化。
fn told(session: &Session) -> (f64, Vec<(f64, f64)>) {
    let project = session.project();
    let own = project.fields().tempos.iter();
    let own = own.map(|own| (own.at.to_f64(), own.bpm.get())).collect();
    (project.tempo_at_start(), own)
}

fn lost(session: &Session) -> usize {
    let lost = session.aftermath().removed_time.iter();
    lost.map(|own| own.tempos).sum()
}

fn insert(at: usize, by: usize) -> Command {
    Command::ArrangeInsertTime {
        at: beats(at).into(),
        length: beats(by),
    }
}

fn delete(from: usize, to: usize) -> Command {
    Command::ArrangeDeleteTime {
        start: beats(from).into(),
        end: beats(to).into(),
    }
}

/// 抜いたあとの曲の頭のテンポと変化、消えた数。はじめは 120 BPM。
#[test]
fn what_follows_a_cut_keeps_its_tempo() {
    let four = [(64, 60.0), (96, 90.0), (128, 120.0), (192, 200.0)];
    let cases = [
        // 途中まで: 最後に抜いたもののテンポが、継ぎ目から続く。
        (
            (48, 112),
            (120.0, vec![(1.5, 90.0), (2.0, 120.0), (4.0, 200.0)], 1),
        ),
        // 変化のちょうど手前まで: その変化が、継ぎ目に来る。
        (
            (48, 96),
            (120.0, vec![(1.5, 90.0), (2.5, 120.0), (4.5, 200.0)], 1),
        ),
        // 継ぎ目の前と同じテンポに戻れば、そこには何も残らない。
        ((48, 160), (120.0, vec![(2.5, 200.0)], 3)),
        // 曲の頭から: 続くテンポが、曲の頭のものになる。それは、消えたとは言わない。
        (
            (0, 80),
            (60.0, vec![(0.5, 90.0), (1.5, 120.0), (3.5, 200.0)], 0),
        ),
        ((0, 112), (90.0, vec![(0.5, 120.0), (2.5, 200.0)], 1)),
        // 何もないところ。
        (
            (8, 40),
            (
                120.0,
                vec![(1.0, 60.0), (2.0, 90.0), (3.0, 120.0), (5.0, 200.0)],
                0,
            ),
        ),
    ];
    for ((from, to), (first, changes, gone)) in cases {
        let mut session = song(&four);
        let before = session.project().clone();
        run(&mut session, &delete(from, to));
        assert_eq!(told(&session), (first, changes), "{from} to {to}");
        assert_eq!(lost(&session), gone, "{from} to {to}");
        run(&mut session, &Command::Undo);
        assert_eq!(*session.project(), before, "{from} to {to}");
    }
}

/// 前と同じテンポの変化も、人が置いたもの。継ぎ目のほかでは、消さない。
#[test]
fn a_change_to_the_same_tempo_stays_where_it_was_put() {
    let mut session = song(&[(64, 120.0), (128, 90.0), (192, 90.0)]);
    run(&mut session, &delete(16, 32));
    let kept = vec![(1.5, 120.0), (3.5, 90.0), (5.5, 90.0)];
    assert_eq!((told(&session), lost(&session)), ((120.0, kept), 0));
    run(&mut session, &insert(0, 16));
    let kept = vec![(2.0, 120.0), (4.0, 90.0), (6.0, 90.0)];
    assert_eq!(told(&session), (120.0, kept));
    // 変化だけが違う曲は、違う曲。
    assert_ne!(song(&[(64, 60.0)]).project(), song(&[]).project());
}

/// 抜いて 2 つが近づきすぎたら、前のものが消える。曲の頭に近づきすぎたら、曲の頭のテンポになる。
#[test]
fn of_two_changes_brought_too_close_the_earlier_goes() {
    let mut session = song(&[(63, 60.0), (97, 90.0), (160, 75.0)]);
    run(&mut session, &delete(64, 96));
    // 63 の変化と、65 に来た変化は、ちょうど 1/16 拍: 残る。
    let kept = vec![(1.96875, 60.0), (2.03125, 90.0), (4.0, 75.0)];
    assert_eq!((told(&session), lost(&session)), ((120.0, kept), 0));
    run(&mut session, &Command::Undo);
    run(&mut session, &delete(64, 97));
    let kept = vec![(2.0, 90.0), (3.96875, 75.0)];
    assert_eq!((told(&session), lost(&session)), ((120.0, kept), 1));
    run(&mut session, &Command::Undo);
    // 継ぎ目から続くはずのテンポも、次がすぐなら消える。
    run(&mut session, &delete(70, 159));
    let kept = vec![(1.96875, 60.0), (2.21875, 75.0)];
    assert_eq!((told(&session), lost(&session)), ((120.0, kept), 1));
    run(&mut session, &Command::Undo);
    // 手前のものと継ぎ目、継ぎ目と次が近すぎる。消えるのは継ぎ目のものだけ: 残る 2 つは、離れている。
    let mut three = song(&[(63, 60.0), (80, 75.0), (97, 90.0)]);
    run(&mut three, &delete(64, 96));
    let kept = vec![(1.96875, 60.0), (2.03125, 90.0)];
    assert_eq!((told(&three), lost(&three)), ((120.0, kept), 1));
    run(&mut session, &delete(1, 63));
    assert_eq!(told(&session).0, 60.0);
    assert_eq!(lost(&session), 0);
}

/// 断るときは、何も変えない。曲の頭、許されるいちばん長い曲より先、近すぎるところ、数の上限、範囲の外のテンポ。
#[test]
fn what_cannot_be_a_change_is_refused() {
    let least = MIN_TEMPO_STRETCH.to_f64();
    let close = |before, at| ValueError::TempoChangesTooClose { before, at };
    let mut s = Session::default();
    assert_eq!(
        refused(&mut s, &set(0.0, 60.0)),
        ValueError::TempoChangeAtStart
    );
    assert_eq!(
        refused(&mut s, &set(1_000_000.5, 60.0)),
        ValueError::Position
    );
    assert_eq!(
        refused(&mut s, &set(least / 2.0, 60.0)),
        close(0.0, least / 2.0)
    );
    for bpm in [19.9, 999.1, f64::NAN] {
        assert_eq!(refused(&mut s, &set(4.0, bpm)), ValueError::Tempo);
    }
    for at in [least, 4.0, 4.0 + least, 1_000_000.0] {
        run(&mut s, &set(at, 60.0));
    }
    let middle = 4.0 + least / 2.0;
    assert_eq!(refused(&mut s, &set(middle, 90.0)), close(4.0, middle));
    assert_eq!(
        refused(&mut s, &set(4.0 - least / 2.0, 90.0)),
        close(4.0 - least / 2.0, 4.0)
    );
    // ほかの変化の上は、いちばん近い。自分のいたところは、空く。
    assert_eq!(refused(&mut s, &shift(1_000_000.0, 4.0)), close(4.0, 4.0));
    assert_eq!(
        refused(&mut s, &shift(4.0, 0.0)),
        ValueError::TempoChangeAtStart
    );
    run(&mut s, &shift(4.0, 4.0 - least / 2.0));
    for gone in [
        shift(4.0, 9.0),
        Command::TempoChangeRemove { at: 4.0.into() },
    ] {
        assert_eq!(
            refused(&mut s, &gone),
            ValueError::NoTempoChange { at: 4.0 }
        );
    }
    // 時間を入れて、変化が終わりを越える。
    let past = refused(&mut s, &insert(0, 32));
    assert!(matches!(past, ValueError::PastTheSong { .. }), "{past:?}");

    let mut many = Session::default();
    for at in 1..=MAX_TEMPO_CHANGES {
        run(&mut many, &set(beats(at * 32), 90.0));
    }
    assert_eq!(
        refused(&mut many, &set(0.5, 90.0)),
        ValueError::TooManyTempoChanges
    );
    // 置き換えは、増えない。
    run(&mut many, &set(1.0, 60.0));
}

/// 置く・置き換える・動かす・消す。どれも Undo の 1 段。
#[test]
fn a_change_can_be_put_replaced_moved_and_removed() {
    let mut session = Session::default();
    let steps = [
        (set(8.0, 90.0), vec![(8.0, 90.0)]),
        (set(4.0, 60.0), vec![(4.0, 60.0), (8.0, 90.0)]),
        (set(8.0, 80.0), vec![(4.0, 60.0), (8.0, 80.0)]),
        (set(8.0, 100.0), vec![(4.0, 60.0), (8.0, 100.0)]),
        // ほかの変化を越える。
        (shift(4.0, 12.5), vec![(8.0, 100.0), (12.5, 60.0)]),
        (
            Command::TempoChangeRemove { at: 8.0.into() },
            vec![(12.5, 60.0)],
        ),
        // 曲の頭のテンポを変えても、変化は動かない。
        (Command::TempoSet { bpm: 77.0 }, vec![(12.5, 60.0)]),
    ];
    let mut seen = vec![session.project().clone()];
    for (command, changes) in &steps {
        run(&mut session, command);
        assert_eq!(&told(&session).1, changes, "{command:?}");
        seen.push(session.project().clone());
    }
    seen.pop();
    while let Some(before) = seen.pop() {
        run(&mut session, &Command::Undo);
        assert_eq!(*session.project(), before);
    }
}

fn changes() -> impl Strategy<Value = Vec<(usize, f64)>> {
    let tempo = prop::sample::select(vec![20.0, 60.0, 90.0, 120.0, 137.5, 999.0]);
    prop::collection::vec((2usize..40, tempo), 0..12).prop_map(|all| {
        let mut at = 0;
        let all = all.into_iter().map(|(gap, bpm)| {
            at += gap;
            (at, bpm)
        });
        all.collect()
    })
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 2 つの編集をまとめても、1 つずつと同じ曲になり、1 度の Undo で、消えた変化もすべて戻る。
    #[test]
    fn a_batch_is_the_same_as_its_edits(
        changes in changes(),
        cuts in prop::collection::vec((any::<bool>(), 0usize..200, 1usize..100), 2..4),
    ) {
        let start = song(&changes);
        let edits: Vec<_> = cuts.into_iter().map(|(cut, at, by)| {
            if cut { delete(at, at + by) } else { insert(at, by) }
        }).collect();
        let (mut one, mut all) = (start.clone(), start.clone());
        for edit in &edits {
            run(&mut one, edit);
        }
        all.replay_batch(&edits, None).expect("a batch");
        prop_assert_eq!(all.project(), one.project());
        // 前と後の違いだけの 1 段になる。
        prop_assert_eq!(all.unjoined_steps(), 0);
        if all.project() != start.project() {
            all.dispatch(&Command::Undo).expect("one step");
            prop_assert_eq!(all.project(), start.project());
        }
    }

    /// どの拍も、時間を入れる・抜く前と同じテンポで鳴る。違ってよいのは、継ぎ目のところの 1/32 拍 1 つ (1/16 拍に満たない) だけ。並びはいつも置けるもので、
    /// 消えた数は合い、Undo でビットまで戻り、Redo で同じになる。
    #[test]
    fn every_beat_keeps_its_tempo(
        changes in changes(),
        cuts in any::<bool>(),
        (at, by) in (0usize..200, 1usize..100),
    ) {
        let mut session = song(&changes);
        let (before, mut wanted) = (session.project().clone(), table(&session));
        if cuts {
            wanted.drain(at..at + by);
            run(&mut session, &delete(at, at + by));
        } else {
            // 入れたところは、その手前のテンポのまま。曲の頭に入れたなら、曲の頭のテンポ。
            let own = at.checked_sub(1).map_or(120.0, |last| wanted[last]);
            wanted.splice(at..at, vec![own; by]);
            run(&mut session, &insert(at, by));
        }
        let now = table(&session);
        let other = now.iter().zip(&wanted).enumerate().filter(|(_, (own, wanted))| own != wanted);
        let other: Vec<_> = other.map(|(step, _)| step).collect();
        let seam = other.iter().all(|step| cuts && step.abs_diff(at) < 2);
        prop_assert!(seam && other.len() < 2, "{other:?}");
        let after = session.project().clone();
        prop_assert!(after.validate().is_ok());
        // 曲の頭のテンポになったものは、消えたとは言わない。なれるのは、頭から、またはすぐ後ろから抜いたときだけ。
        let left = told(&session).1.len() + lost(&session);
        prop_assert!(left == changes.len() || (cuts && at < 2 && left + 1 == changes.len()));
        if after != before {
            run(&mut session, &Command::Undo);
            prop_assert_eq!(session.project(), &before);
            run(&mut session, &Command::Redo);
            prop_assert_eq!(session.project(), &after);
        }
    }
}
