//! 続けて作った計画と、いちから作った計画を比べる。
//!
//! [`Planner`] が前の計画から持ち越すもののうち、覚えていないと決まらないのは、分けた配置のノートの名前だけ ([`crate::names`]):
//! 左を動かすか消したあとでは、もう 1 つだったことが、いまのプロジェクトからは分からない。だから、比べる相手は、**名前だけ** を覚えていて、
//! 索引も線も置き場もいちから作る [`namesake`]。名前も忘れた作り手との違いは、下の 1 つのテストが言う。

use aoto_core::strategies::any_command;
use aoto_core::{Command, Generation, LineHome, NoteId, Session};
use proptest::prelude::*;

use super::planner::{Kept, KeptLane, KeptLanes};
use super::{Planner, RenderPlan};
use crate::chain::Tanks;
use crate::voices::Lender;
use crate::Engine;

/// `planner` と同じ名前を次に付ける、索引も線も置き場も持たない作り手。前の中身は、名前を決めるためだけに渡す。
fn namesake(planner: &Planner) -> Planner {
    let kept = planner.kept.iter().map(|(id, own)| {
        let own = Kept {
            content: own.content.clone(),
            sample: own.sample.clone(),
            length_bits: own.length_bits,
            indexes: Vec::new(),
        };
        (*id, own)
    });
    let before = planner.lanes.before.iter().map(|(id, own)| {
        let own = KeptLane {
            envelopes: own.envelopes.clone(),
            // どの長さとも違うので、使い回されない。
            length_bits: u64::MAX,
            bpm: own.bpm,
            lanes: own.lanes.clone(),
        };
        (*id, own)
    });
    Planner {
        rate: planner.rate,
        kept: kept.collect(),
        lanes: KeptLanes {
            before: before.collect(),
            ..KeptLanes::default()
        },
        names: planner.names.clone(),
        tanks: Tanks::default(),
        lender: Lender::default(),
    }
}

fn next(planner: &mut Planner, session: &Session) -> RenderPlan {
    let (project, runtime) = (session.project(), session.runtime());
    let plan = planner.plan(Generation::FIRST, project, runtime);
    plan.expect("room")
}

/// 音を 1 ビットずつ比べるための形。
fn heard(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<u32> {
    let mut out = vec![0.0f32; frames * 2];
    engine.render(plan, &mut out);
    out.iter().map(|sample| sample.to_bits()).collect()
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どんなコマンドの並びのあとでも (編集、起動と停止、Undo、テンポ、トラックの出入り)、1 つの `Planner` で続けて作った
    /// 計画 (変わっていないクリップの索引と線を使い回す) は、名前だけを覚えていて残りをいちから作った計画と同じもので、
    /// 同じ音になる (1 ビットも違わない)。
    #[test]
    fn continued_plans_sound_bit_identical_to_fresh_plans_across_any_commands(
        steps in prop::collection::vec((any_command(), 1usize..700), 1..40),
        rate in prop::sample::select(&[8_000, 44_100, 48_000, 96_000][..]),
        scene in 1usize..=4,
    ) {
        let mut session = Session::demo();
        let _ = session.dispatch(&Command::SceneLaunch { scene: scene.into() });
        let mut planner = Planner::new(rate);
        let mut continued = Engine::new(rate);
        let mut fresh = Engine::new(rate);
        for (command, frames) in steps {
            let _ = session.dispatch(&command);
            let mut other = namesake(&planner);
            let plan = next(&mut planner, &session);
            let again = next(&mut other, &session);
            prop_assert!(plan == again, "{:?} のあと", command);
            prop_assert_ne!(plan.stamp(), again.stamp(), "作るたびに、違う印");
            let actual = heard(&mut continued, &plan, frames);
            prop_assert_eq!(actual, heard(&mut fresh, &again, frames), "{:?} のあと", command);
        }
    }
}

/// シーン 2 を曲の `start` に置く。
fn arrange(start: &str, length: Option<&str>) -> Command {
    Command::ArrangeScene {
        scene: 2.into(),
        start: start.parse().expect("a position"),
        length: length.map(|own| own.parse().expect("a length")),
        rests: false,
    }
}

/// 分けた配置の左を動かすか消すと、続けて作った計画の右のノートは左の名前のまま、いちから作った計画では自分の ID になる。
/// 違うのは名前だけ (#407 の CI が見つけた 3 つのコマンドと、分けて動かす・消す)。鳴っている右が途切れないために覚えている。
#[test]
fn a_right_part_keeps_its_names_when_the_left_goes_and_a_fresh_plan_cannot_know_them() {
    let (track, placement) = (1.into(), 1.into());
    let split = |at: &str| Command::ArrangeSplit {
        track,
        placement,
        at: at.parse().expect("a position"),
    };
    let to_the_head = Command::ArrangeMove {
        track,
        placement,
        start: "0".parse().expect("a position"),
        to_track: None,
    };
    let remove = Command::ArrangeRemove { track, placement };
    let over = [
        arrange("5.5", Some("7.75")),
        arrange("9.140029670006278", None),
    ];
    let cut = [arrange("4", Some("8")), split("6")];
    for (steps, last) in [(&over, &to_the_head), (&cut, &to_the_head), (&cut, &remove)] {
        let mut session = Session::demo();
        let mut planner = Planner::new(48_000);
        for command in steps {
            session.dispatch(command).expect("arranged");
            let plan = next(&mut planner, &session);
            let fresh = next(&mut Planner::new(48_000), &session);
            assert!(plan == fresh, "左があるあいだは、覚えていなくても同じ");
        }
        let ids = |session: &Session, nth: usize| -> Vec<NoteId> {
            let song = &session.project().tracks[0].song;
            song[nth].clip.notes().iter().map(|note| note.id).collect()
        };
        let left = ids(&session, 0);
        session.dispatch(last).expect("the left part goes");
        let mut other = namesake(&planner);
        let plan = next(&mut planner, &session);
        assert!(plan == next(&mut other, &session), "名前のほかは同じ");
        assert!(
            plan != next(&mut Planner::new(48_000), &session),
            "{last:?}"
        );

        let right = session.project().tracks[0]
            .song
            .last()
            .expect("the right part");
        let names = planner.names.notes(right.clip.id).expect("remembered");
        let mut names: Vec<NoteId> = names.iter().map(|own| own.1).collect();
        names.sort_unstable();
        assert_eq!(names, left, "{last:?}");
    }
}

/// 線の点だけを直しても (数も、つながる先も、長さも、テンポも同じ)、前の線を使い回さない。クリップの線も、曲の時間の線も。
#[test]
fn a_line_whose_points_moved_is_made_again() {
    for scene in [1.into(), LineHome::Song] {
        let line = |points: [&str; 2]| Command::EnvelopeSet {
            track: 1.into(),
            scene,
            target: "track_mix/pan".parse().expect("a target"),
            points: points.map(|own| own.parse().expect("a point")).to_vec(),
        };
        let mut session = Session::demo();
        let mut planner = Planner::new(48_000);
        session.dispatch(&line(["0:-1", "2:1"])).expect("a line");
        let before = next(&mut planner, &session);
        session.dispatch(&line(["0:-1", "2:0.5"])).expect("a line");
        let mut other = namesake(&planner);
        let plan = next(&mut planner, &session);
        assert!(plan != before, "線は計画に入っている");
        assert!(plan == next(&mut other, &session), "{scene:?}");
    }
}
