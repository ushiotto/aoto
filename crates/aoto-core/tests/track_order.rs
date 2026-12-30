//! トラックの並びと ID (#369)。エンジンは、トラックの音を ID の順に足し合わせる (`aoto-engine/src/route.rs`)。並べ替えたことも、
//! 複製したこともないプロジェクトでは、それが場所の順と同じなので、前のエンジンと 1 ビットも違わない音になる。

#![cfg(test)]

use aoto_core::strategies::{any_command, routing};
use aoto_core::{Command, Session, TrackId};
use proptest::prelude::*;

/// 動かすのと複製するのを除く、どの編集も。
fn other() -> impl Strategy<Value = Command> {
    any_command().prop_filter("the order stays", |own| {
        !matches!(
            own,
            Command::TrackMove { .. } | Command::TrackDuplicate { .. }
        )
    })
}

/// 足す・消す・戻す・やり直すが、よく混ざる手順。
fn step() -> impl Strategy<Value = Vec<Command>> {
    let add = prop_oneof![
        Just("track_add"),
        Just("audio_track_add"),
        Just("return_add"),
        Just("group_add"),
    ];
    let add = add.prop_map(|kind| {
        let value = serde_json::json!({"type": kind, "name": "new"});
        vec![serde_json::from_value(value).expect("a command")]
    });
    prop_oneof![
        3 => add,
        3 => (1_usize..12).prop_map(|track| vec![Command::TrackRemove { track: track.into() }]),
        3 => Just(vec![Command::Undo]),
        2 => Just(vec![Command::Redo]),
        2 => routing().prop_map(|command| vec![command]),
        2 => other().prop_map(|command| vec![command]),
        1 => prop::collection::vec(other(), 1..6),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn tracks_that_were_never_moved_stand_in_the_order_of_their_ids(
        demo in any::<bool>(),
        steps in prop::collection::vec(step(), 0..60),
    ) {
        let mut session = if demo { Session::demo() } else { Session::default() };
        for commands in &steps {
            let _ = match commands.as_slice() {
                [one] => session.dispatch(one),
                several => session.transact(several, None, None),
            };
            let ids: Vec<TrackId> = session.project().tracks.iter().map(|own| own.id).collect();
            prop_assert!(ids.is_sorted(), "{:?} after {:?}", ids, commands);
        }
    }
}
