//! 再生の状態 ([`aoto_core::Runtime`]) とプロジェクトの分離。
//!
//! 監査 (#15) の A3 と「停止状態を Undo が復活」: 再生の状態がプロジェクトと Undo の履歴に入っていたので、
//! 起動のたびに履歴が増え、Undo で再生が戻っていた。

#![cfg(test)]

use std::collections::BTreeSet;

use aoto_core::strategies::any_command;
use aoto_core::{
    Command, CommandClass, CommandError, Launch, LaunchAction, LaunchMode, Playing, Revision,
    Runtime, Session,
};
use proptest::prelude::*;

/// 再生の状態が指すものは、すべていまのプロジェクトにある。1 トラックにつき 1 行で、ID の小さい順。
fn assert_runtime_fits(s: &Session) {
    let playing = s.runtime().playing();
    for entry in &playing {
        let track = s
            .project()
            .tracks
            .iter()
            .find(|track| track.id == entry.track)
            .unwrap_or_else(|| panic!("{entry:?}: もうないトラックが鳴っています"));
        assert!(
            track.clips.iter().flatten().any(|c| c.id == entry.clip),
            "{entry:?}: トラックにないクリップが鳴っています"
        );
        assert_eq!(
            s.runtime().playing_clip(track).map(|clip| clip.id),
            Some(entry.clip)
        );
    }
    assert!(
        playing.windows(2).all(|pair| pair[0].track < pair[1].track),
        "{playing:?}"
    );
    for track in &s.project().tracks {
        assert_eq!(
            s.runtime().playing_clip(track).is_some(),
            s.runtime().clip_of(track.id).is_some()
        );
    }
}

fn playing(s: &Session) -> BTreeSet<(u64, u64)> {
    s.runtime()
        .playing()
        .iter()
        .map(|entry| (entry.track.get(), entry.clip.get()))
        .collect()
}

/// 何かが鳴っているデモ (Drop の行)。
fn playing_demo() -> Session {
    let mut s = Session::demo();
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    s
}

/// 待っていたクリップを消したトラックでは、その前から起動してあったクリップが続く (上の性質テストが見つけた並び)。
#[test]
fn clearing_a_waiting_clip_leaves_the_one_before_it_playing() {
    let mut s = Session::demo();
    let run = |s: &mut Session, command: Command| s.dispatch(&command).expect("command");
    run(
        &mut s,
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
    );
    let before = playing(&s);
    run(
        &mut s,
        Command::ClipLaunch {
            track: 1.into(),
            scene: 2.into(),
        },
    );
    assert_ne!(playing(&s), before);
    run(
        &mut s,
        Command::ClipClear {
            track: 1.into(),
            scene: 2.into(),
        },
    );
    assert_eq!(playing(&s), before);
    // Undo でクリップが戻っても、待っていた起動は戻らない。
    run(&mut s, Command::Undo);
    assert_eq!(playing(&s), before);
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn a_runtime_command_changes_nothing_but_the_runtime_and_an_edit_starts_nothing(
        cmds in prop::collection::vec(any_command(), 0..80)
    ) {
        let mut s = Session::demo();
        for c in &cmds {
            let before = s.clone();
            let result = s.dispatch(c);
            assert_runtime_fits(&s);
            if result.is_err() {
                prop_assert_eq!(&s, &before);
                continue;
            }
            match c.class() {
                CommandClass::Runtime => {
                    // 起動・停止は、プロジェクトも、Undo / Redo の履歴も、プロジェクトの revision も変えない。
                    prop_assert_eq!(s.project(), before.project(), "{:?}", c);
                    prop_assert_eq!(s.position(), before.position(), "{:?}", c);
                    prop_assert_eq!(s.history_bytes(), before.history_bytes(), "{:?}", c);
                    prop_assert_eq!(s.revision(), before.revision(), "{:?}", c);
                    prop_assert_eq!(
                        serde_json::to_string(&s).expect("json"),
                        serde_json::to_string(&before).expect("json"),
                        "{:?} が、保存される中身を変えました", c
                    );
                    prop_assert_eq!(
                        s.runtime().revision().get(),
                        before.runtime().revision().get() + 1
                    );
                }
                CommandClass::Edit => {
                    // 編集 (Undo / Redo を含む) のあとも鳴っているのは、鳴っていたもののうち、同じトラックにまだあるクリップ。
                    // 少なければ、関係のないトラックが止まっている。多くてよいのは、待っていたクリップを消したトラックで、
                    // その前から起動してあったクリップが続くときだけ。ほかに増えたら、編集で鳴り出している。
                    let still_there: BTreeSet<(u64, u64)> = s
                        .project()
                        .tracks
                        .iter()
                        .flat_map(|track| {
                            track.clips.iter().flatten().map(|clip| (track.id.get(), clip.id.get()))
                        })
                        .collect();
                    let was = playing(&before);
                    let kept: BTreeSet<(u64, u64)> =
                        was.intersection(&still_there).copied().collect();
                    let cut: BTreeSet<u64> =
                        was.difference(&still_there).map(|(track, _)| *track).collect();
                    let launched = before.runtime().requests().iter().filter_map(|entry| {
                        let LaunchAction::Start { clip } = entry.action else { return None };
                        Some((entry.track.get(), clip.get()))
                    });
                    let earlier: BTreeSet<(u64, u64)> = launched
                        .filter(|playing| cut.contains(&playing.0) && still_there.contains(playing))
                        .collect();
                    let now = playing(&s);
                    prop_assert!(
                        now.is_superset(&kept)
                            && now.difference(&kept).all(|playing| earlier.contains(playing)),
                        "{:?} のあとの再生 {:?} が、鳴っていたもの {:?} のうち残っているクリップと一致しません", c, now, was
                    );
                    prop_assert_eq!(s.revision().get(), before.revision().get() + 1);
                    prop_assert_eq!(s.runtime().revision(), before.runtime().revision());
                }
            }
        }
    }

    #[test]
    fn the_runtime_is_not_written_and_a_session_read_back_plays_nothing(
        cmds in prop::collection::vec(any_command(), 0..60)
    ) {
        let mut s = playing_demo();
        for c in &cmds {
            let _ = s.dispatch(c);
        }
        let json = serde_json::to_value(&s).expect("serialize");
        let keys: Vec<&String> = json.as_object().expect("object").keys().collect();
        prop_assert_eq!(keys, ["history", "next_id", "project", "revision"]);
        prop_assert!(!json.to_string().contains("requests"));

        // 読んだセッション (開いたファイル) では何も鳴っておらず、Undo / Redo をどれだけしても鳴り出さない。
        let mut back: Session = serde_json::from_value(json).expect("deserialize");
        prop_assert_eq!(back.runtime(), &Runtime::default());
        while back.dispatch(&Command::Undo).is_ok() {
            prop_assert_eq!(back.runtime().playing(), []);
        }
        while back.dispatch(&Command::Redo).is_ok() {
            prop_assert_eq!(back.runtime().playing(), []);
        }
        prop_assert_eq!(back.runtime().revision(), Revision::default());
    }
}

#[test]
fn launching_a_scene_plays_its_row_and_stops_the_tracks_without_a_clip_there() {
    let mut s = Session::demo();
    assert_eq!(s.runtime(), &Runtime::default());
    // Intro の行: Kick、Pad、FX にクリップがある。
    s.dispatch(&Command::SceneLaunch { scene: 1.into() })
        .expect("intro");
    let names = |s: &Session| -> Vec<(String, String)> {
        s.project()
            .tracks
            .iter()
            .filter_map(|track| {
                let clip = s.runtime().playing_clip(track)?;
                Some((track.name.clone(), clip.name.clone()))
            })
            .collect()
    };
    let pairs = |expected: &[(&str, &str)]| -> Vec<(String, String)> {
        expected
            .iter()
            .map(|(track, clip)| ((*track).to_owned(), (*clip).to_owned()))
            .collect()
    };
    assert_eq!(
        names(&s),
        pairs(&[
            ("Kick", "Kick 4x4"),
            ("Pad", "Glass Pad"),
            ("FX", "Noise In")
        ])
    );

    // クリップを 1 つ起動すると、そのトラックだけが替わる。
    s.dispatch(&Command::ClipLaunch {
        track: 2.into(),
        scene: 3.into(),
    })
    .expect("bass");
    s.dispatch(&Command::ClipLaunch {
        track: 1.into(),
        scene: 3.into(),
    })
    .expect("kick");
    assert_eq!(
        names(&s),
        pairs(&[
            ("Kick", "Kick Dist"),
            ("Bass", "Reese Fold"),
            ("Pad", "Glass Pad"),
            ("FX", "Noise In")
        ])
    );

    s.dispatch(&Command::TrackStop { track: 4.into() })
        .expect("stop");
    // 止まっているトラックを止めても成功する。
    s.dispatch(&Command::TrackStop { track: 3.into() })
        .expect("stop a stopped track");
    assert_eq!(
        names(&s),
        pairs(&[
            ("Kick", "Kick Dist"),
            ("Bass", "Reese Fold"),
            ("FX", "Noise In")
        ])
    );
    assert_eq!(s.runtime().revision(), Revision::from(5));
    assert_eq!((s.revision(), s.undo_depth()), (Revision::from(0), 0));

    // 失敗した起動・停止は、何も変えない。
    let before = s.clone();
    for (bad, error) in [
        (
            Command::ClipLaunch {
                track: 2.into(),
                scene: 1.into(),
            },
            CommandError::EmptySlot {
                track: 2.into(),
                scene: 1.into(),
            },
        ),
        (
            Command::SceneLaunch { scene: 7.into() },
            CommandError::NoSuchScene(7.into()),
        ),
        (
            Command::TrackStop { track: 7.into() },
            CommandError::NoSuchTrack(7.into()),
        ),
    ] {
        assert_eq!(s.dispatch(&bad), Err(error));
        assert_eq!(s, before);
    }
}

#[test]
fn the_playing_clip_is_held_by_id_and_stops_when_the_clip_goes_away() {
    let mut s = playing_demo();
    let kick = s.project().tracks[0].clone();
    let bass = s.project().tracks[1].clone();
    let held = |s: &Session, track: &aoto_core::Track| s.runtime().clip_of(track.id);
    let drop_of = |track: &aoto_core::Track| track.clips[2].as_ref().map(|clip| clip.id);
    assert_eq!(held(&s, &kick), drop_of(&kick));
    assert_eq!(
        s.runtime().playing().first(),
        Some(&Playing {
            track: kick.id,
            clip: drop_of(&kick).expect("clip"),
            launch: 1,
        })
    );

    // 中身を書き換えても、同じクリップが鳴り続ける。
    s.dispatch(&Command::NotesClear {
        track: 1.into(),
        scene: 3.into(),
    })
    .expect("clear notes");
    assert_eq!(held(&s, &kick), drop_of(&kick));

    // クリップを消すと止まり、Undo でクリップが戻っても鳴り出さない。
    s.dispatch(&Command::ClipClear {
        track: 1.into(),
        scene: 3.into(),
    })
    .expect("clear");
    assert_eq!(held(&s, &kick), None);
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(
        s.project().tracks[0].clips[2].as_ref().map(|c| c.id),
        drop_of(&kick)
    );
    assert_eq!(held(&s, &kick), None);

    // 同じスロットに置き直したクリップは別のクリップ (ID が違う) なので、前のクリップの再生は続かない。
    s.dispatch(&Command::ClipSet {
        track: 2.into(),
        scene: 3.into(),
        name: "New".to_owned(),
    })
    .expect("replace");
    assert_eq!(held(&s, &bass), None);

    // トラックを消すと、そのトラックの行も消える。Undo で戻しても鳴り出さない。
    let lead = s.project().tracks[2].clone();
    assert!(held(&s, &lead).is_some());
    s.dispatch(&Command::TrackRemove { track: 3.into() })
        .expect("remove");
    assert_eq!(held(&s, &lead), None);
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project().tracks[2], lead);
    assert_eq!(held(&s, &lead), None);
    assert_runtime_fits(&s);
}

/// 監査 (#15) の「停止状態を Undo が復活」を、コアだけで見たもの (ファイルを通す版は `aoto-harness`)。
#[test]
fn undo_after_reading_a_session_back_does_not_bring_playback_back() {
    let mut s = playing_demo();
    s.dispatch(&Command::TempoSet { bpm: 140.0 })
        .expect("tempo");
    assert_eq!(s.undo_depth(), 1, "起動は Undo の履歴に残らない");
    let mut opened: Session =
        serde_json::from_str(&serde_json::to_string(&s).expect("save")).expect("open");
    opened.dispatch(&Command::Undo).expect("undo");
    assert_eq!(opened.project().tempo_at_start(), 174.0);
    assert_eq!(opened.runtime().playing(), []);
    assert_eq!(
        opened.dispatch(&Command::Undo),
        Err(CommandError::NothingToUndo)
    );
}

#[test]
fn a_view_tells_what_is_playing() {
    let s = playing_demo();
    let view = serde_json::to_value(s.view()).expect("view");
    assert_eq!(view["revision"], 0);
    assert_eq!(view["runtime"]["revision"], 1);
    let kick = &s.project().tracks[0];
    assert_eq!(
        view["runtime"]["requests"][0],
        serde_json::json!({
            "track": kick.id.get(),
            "launch": 1,
            "action": {"type": "start", "clip": kick.clips[2].as_ref().expect("clip").id.get()},
            "quantize": "none",
            "seeks": 0,
            "follows": false,
            "moved": null,
        })
    );
    assert!(view["tracks"][0].get("playing").is_none());
    let back: aoto_core::ProjectView = serde_json::from_value(view.clone()).expect("read");
    // 行の依頼 (`Runtime::rows`) は、アプリの中だけのもので、書かない。
    assert_eq!(back.project, s.view().project);
    assert_eq!(serde_json::to_value(back).expect("view"), view);
}

/// 書き出しで指したクリップは、toggle でも、シーンと同じものを指しても、鳴る。
#[test]
fn launching_a_toggle_clip_that_its_scene_already_started_still_plays_it() {
    let mut s = Session::demo();
    s.dispatch(&Command::ClipSetLaunchMode {
        track: 1.into(),
        scene: 1.into(),
        mode: LaunchMode::Toggle,
    })
    .expect("toggle");
    let clip = Launch::Clip {
        track: 1.into(),
        scene: 1.into(),
    };
    let built = Runtime::launching(s.project(), &[Launch::Scene(1.into()), clip]).expect("launch");
    let kick = &s.project().tracks[0];
    let own = kick.clips[0].as_ref().expect("clip").id;
    assert_eq!(built.clip_of(kick.id), Some(own));
}

#[test]
fn launching_builds_the_state_the_commands_would_reach_without_touching_a_session() {
    let mut s = Session::demo();
    let before = s.clone();
    let built = Runtime::launching(
        s.project(),
        &[
            Launch::Scene(3.into()),
            Launch::Clip {
                track: 1.into(),
                scene: 1.into(),
            },
        ],
    )
    .expect("launch");
    assert_eq!(s, before);
    for c in [
        Command::SceneLaunch { scene: 3.into() },
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
    ] {
        s.dispatch(&c).expect("launch");
    }
    assert_eq!(&built, s.runtime());
    assert_eq!(
        Runtime::launching(s.project(), &[]).expect("nothing"),
        Runtime::default()
    );
    assert_eq!(
        Runtime::launching(s.project(), &[Launch::Scene(9.into())]),
        Err(CommandError::NoSuchScene(9.into()))
    );
}

/// 録音の対象から外したことは、入れ直しても、取り消しても、エンジンがその世代に届くまで残る。消えたトラックのぶんは持たない。
#[test]
fn an_arm_that_went_off_is_remembered_until_the_engine_has_seen_it() {
    let mut s = Session::demo();
    let ids: Vec<_> = s.project().tracks.iter().map(|track| track.id).collect();
    let arm = |track: usize, armed| Command::TrackSetArm {
        track: track.into(),
        armed,
    };
    let at = |s: &Session| [0, 1].map(|track| s.runtime().disarmed_at(ids[track]));
    let run = |s: &mut Session, command| s.dispatch(&command).expect("command");
    run(&mut s, arm(1, true));
    run(&mut s, arm(2, true));
    assert_eq!(at(&s), [0, 0]);
    let before = s.runtime().launches();
    run(&mut s, arm(1, false));
    run(&mut s, arm(1, true));
    assert_eq!(at(&s), [before + 1, 0]);
    // 入れたことの取り消しも、外したこと。
    run(&mut s, Command::Undo);
    assert_eq!(at(&s), [before + 2, 0]);
    let report = |applied| aoto_core::LaunchReport {
        row: aoto_core::RowReport::default(),
        applied,
        lanes: Vec::new(),
    };
    s.settle_launches(&report(before + 1), false);
    assert_eq!(at(&s), [before + 2, 0]);
    s.settle_launches(&report(before + 2), false);
    assert_eq!(at(&s), [0, 0]);
    // 消えたトラックは、別の印 (`LaunchAction::Cut`) で止まる。
    run(&mut s, arm(2, false));
    assert!(at(&s)[1] > 0);
    run(&mut s, Command::TrackRemove { track: 2.into() });
    assert_eq!(at(&s), [0, 0]);
}
