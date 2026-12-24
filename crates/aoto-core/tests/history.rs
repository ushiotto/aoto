//! 履歴 (Undo / Redo)、トランザクション (バッチ)、ジェスチャーが守るべき性質。
//!
//! 監査 (#15) の「snapshot Undo」: 履歴がコマンドごとにプロジェクトの写しを持っていたので、
//! メモリとファイルが「履歴の長さ × プロジェクトの大きさ」で増えていた。いまは変更だけを持つ。

#![cfg(test)]

use aoto_core::strategies::{any_command, batch, edit, gesture};
use aoto_core::{
    Command, CommandError, Session, HISTORY_BYTE_BUDGET, MAX_NOTES_PER_CLIP, MAX_TRACKS,
};
use proptest::prelude::*;

/// 1 回の依頼: コマンド 1 つか、バッチ。どちらにもジェスチャーの合言葉が付くことがある。
#[derive(Debug, Clone)]
enum Step {
    One(Command, Option<String>),
    Batch(Vec<Command>, Option<String>),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => (any_command(), gesture()).prop_map(|(command, key)| Step::One(command, key)),
        3 => (batch(), gesture()).prop_map(|(commands, key)| Step::Batch(commands, key)),
    ]
}

fn run(session: &mut Session, step: &Step) -> Result<(), CommandError> {
    match step {
        Step::One(command, key) => session.dispatch_with(command, None, key.as_deref()),
        Step::Batch(commands, key) => session.transact(commands, None, key.as_deref()),
    }
}

/// プロジェクトの JSON (ID を含む)。「同じ状態」は、これが 1 バイトも違わないこと。
/// 違ったときに全文を出すと読めないので、表示は長さと、最初に違うあたりだけにする ([`differ`])。
#[derive(Clone, PartialEq, Eq)]
struct Bytes(String);

impl std::fmt::Debug for Bytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "project JSON ({} bytes)", self.0.len())
    }
}

fn bytes(session: &Session) -> Bytes {
    Bytes(serde_json::to_string(session.project()).expect("json"))
}

/// 2 つの JSON の、最初に違うあたり。同じなら `None`。
fn differ(a: &Bytes, b: &Bytes) -> Option<String> {
    if a == b {
        return None;
    }
    let at =
        a.0.bytes()
            .zip(b.0.bytes())
            .take_while(|(x, y)| x == y)
            .count();
    let around = |text: &str| {
        text.chars()
            .skip(at.saturating_sub(40))
            .take(120)
            .collect::<String>()
    };
    Some(format!(
        "byte {at}:\n  {}\n  {}",
        around(&a.0),
        around(&b.0)
    ))
}

/// 再生中のデモ。編集が再生の状態を巻き込まないことも一緒に見る。
fn playing_demo() -> Session {
    let mut session = Session::demo();
    session
        .dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    session
}

proptest! {
    /// (a) 対称性: Undo を n 回、Redo を n 回。どの段でも、プロジェクトは前に見た状態と 1 バイトも違わない
    /// (作ったもの・消したものの ID も同じ)。revision は、そのあいだも増え続ける。
    #[test]
    fn undo_and_redo_walk_the_same_states_byte_for_byte(
        steps in prop::collection::vec(step(), 0..40)
    ) {
        let mut s = Session::demo();
        for step in &steps {
            let _ = run(&mut s, step);
        }
        // いまの位置から、戻れるだけ戻る。
        let mut newer = vec![(bytes(&s), s.position())];
        let mut revision = s.revision();
        while s.dispatch(&Command::Undo).is_ok() {
            prop_assert!(s.revision() > revision, "revision は Undo でも増える");
            revision = s.revision();
            newer.push((bytes(&s), s.position()));
        }
        prop_assert_eq!(s.undo_depth(), 0);
        // 端から端まで進み、また端まで戻る。どの状態も、位置が同じなら中身も同じ。
        let mut timeline = vec![newer.pop().expect("oldest")];
        while s.dispatch(&Command::Redo).is_ok() {
            prop_assert!(s.revision() > revision, "revision は Redo でも増える");
            revision = s.revision();
            let now = (bytes(&s), s.position());
            if let Some(expected) = newer.pop() {
                prop_assert_eq!(&now, &expected, "Redo が、Undo の前の状態に戻りません");
            }
            timeline.push(now);
        }
        prop_assert_eq!(s.redo_depth(), 0);
        for expected in timeline.iter().rev().skip(1) {
            s.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(&(bytes(&s), s.position()), expected);
        }
        for expected in timeline.iter().skip(1) {
            s.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(&(bytes(&s), s.position()), expected);
        }
        // 位置は、状態ごとに別々。
        let mut positions: Vec<_> = timeline.iter().map(|(_, position)| format!("{position:?}")).collect();
        positions.sort();
        positions.dedup();
        prop_assert_eq!(positions.len(), timeline.len());
    }

    /// 依頼のたびに JSON を往復しても (ファイルを 1 コマンドずつ編集する CLI がこうする)、ずっとメモリの上で
    /// 実行したのと同じセッションになる。ジェスチャーも同じようにまとまる (続いている合言葉も保存される)。
    #[test]
    fn a_session_saved_and_loaded_between_every_request_ends_up_the_same(
        steps in prop::collection::vec(step(), 0..30),
    ) {
        let (mut in_memory, mut on_file) = (Session::demo(), Session::demo());
        for step in &steps {
            let expected = run(&mut in_memory, step);
            prop_assert_eq!(run(&mut on_file, step), expected);
            let text = serde_json::to_string(&on_file).expect("json");
            on_file = serde_json::from_str(&text).expect("session");
            on_file.validate_history().expect("history");
            prop_assert_eq!(text, serde_json::to_string(&in_memory).expect("json"));
            prop_assert_eq!(on_file.history_bytes(), in_memory.history_bytes());
        }
    }

    /// 履歴ごと JSON を往復しても、同じように戻れて進める (ファイルに保存して開き直したあとの Undo)。
    #[test]
    fn a_session_read_back_from_json_undoes_and_redoes_the_same_way(
        steps in prop::collection::vec(step(), 0..30),
        undos in 0usize..6,
    ) {
        let mut s = Session::demo();
        for step in &steps {
            let _ = run(&mut s, step);
        }
        for _ in 0..undos {
            let _ = s.dispatch(&Command::Undo);
        }
        let json = serde_json::to_string(&s).expect("json");
        let mut back: Session = serde_json::from_str(&json).expect("back");
        back.validate_history().expect("コマンドが作った履歴は、読み込みの検査を通る");
        prop_assert_eq!(back.history_bytes(), s.history_bytes());
        for command in [Command::Undo, Command::Undo, Command::Redo, Command::Redo, Command::Redo] {
            prop_assert_eq!(back.dispatch(&command), s.dispatch(&command));
            prop_assert_eq!(differ(&bytes(&back), &bytes(&s)), None);
            prop_assert_eq!(back.position(), s.position());
        }
    }

    /// (c) バッチの中のどこかに通らないコマンドがあれば、何も変わらない
    /// (プロジェクト、再生、履歴、revision、次に配る ID。`Session` の比較はそのすべてを見る)。
    #[test]
    fn a_batch_with_a_failing_command_anywhere_changes_nothing(
        before in prop::collection::vec(step(), 0..20),
        mut commands in prop::collection::vec(edit(), 0..8),
        at in any::<prop::sample::Index>(),
        failing in prop_oneof![
            Just(Command::TempoSet { bpm: 0.0 }),
            Just(Command::TrackRemove { track: 0.into() }),
            Just(Command::Undo),
            Just(Command::SceneLaunch { scene: 1.into() }),
        ],
        key in gesture(),
    ) {
        let mut s = playing_demo();
        for step in &before {
            let _ = run(&mut s, step);
        }
        let position = at.index(commands.len() + 1);
        commands.insert(position, failing);
        let untouched = s.clone();
        let error = s.transact(&commands, None, key.as_deref()).expect_err("a failing command");
        prop_assert_eq!(&s, &untouched, "{:?}", error);
        prop_assert_eq!(differ(&bytes(&s), &bytes(&untouched)), None);
        if let CommandError::InBatch { position: reported, .. } = error {
            prop_assert!((1..=position + 1).contains(&reported), "{} / {}", reported, position);
        }
    }

    /// 通ったバッチは、同じコマンドを 1 つずつ実行したのと同じプロジェクト (ID も) になり、
    /// 履歴は 1 段、revision は 1 だけ進む。Undo 1 回で、バッチの前に戻る。
    #[test]
    fn a_batch_that_passes_is_one_step_with_the_same_result_as_its_commands_one_by_one(
        before in prop::collection::vec(step(), 0..20),
        commands in prop::collection::vec(edit(), 1..8),
    ) {
        let mut s = playing_demo();
        for step in &before {
            let _ = run(&mut s, step);
        }
        let mut one_by_one = s.clone();
        let passes = commands.iter().all(|command| one_by_one.dispatch(command).is_ok());
        let untouched = s.clone();
        let result = s.transact(&commands, None, None);
        prop_assert_eq!(result.is_ok(), passes, "{:?}", result);
        if passes {
            prop_assert_eq!(differ(&bytes(&s), &bytes(&one_by_one)), None);
            prop_assert_eq!(s.revision().get(), untouched.revision().get() + 1);
            prop_assert_eq!(s.undo_depth(), untouched.undo_depth() + 1);
            prop_assert_eq!(s.redo_depth(), 0);
            // 再生の状態も、1 つずつ実行したときと同じ (もうないクリップは止まり、鳴り出すものはない)。
            prop_assert_eq!(s.runtime().playing(), one_by_one.runtime().playing());
            s.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(differ(&bytes(&s), &bytes(&untouched)), None);
            prop_assert_eq!(s.position(), untouched.position());
        } else {
            prop_assert_eq!(&s, &untouched);
        }
    }

    /// (f) 同じ合言葉で続けた k 回の書き換えは、Undo 1 回でジェスチャーの前に戻る。
    #[test]
    fn k_edits_in_one_gesture_are_one_undo_step_back_to_before_the_gesture(
        before in prop::collection::vec(step(), 0..20),
        values in prop::collection::vec(60u8..200, 1..12),
        target in 0usize..4,
    ) {
        let mut s = Session::demo();
        for step in &before {
            let _ = run(&mut s, step);
        }
        // デモにあるものを確実に指すよう、ここから先の対象は足したものにする。
        s.transact(&[
            Command::TrackAdd { name: "G".to_owned() },
            Command::SceneAdd { name: "G".to_owned() },
        ], None, None).expect("prepare");
        let (track, scene) = (s.project().tracks.len(), s.project().scenes.len());
        s.transact(&[
            Command::ClipSet { track: track.into(), scene: scene.into(), name: "G".to_owned() },
            Command::NoteAdd {
                track: track.into(), scene: scene.into(), pitch: 60, start: 0.0, length: 1.0, velocity: 100,
            },
        ], None, None).expect("prepare");
        let command = |value: u8| match target {
            0 => Command::TempoSet { bpm: f64::from(value) },
            1 => Command::TrackSetGain { track: track.into(), db: f32::from(value) / 10.0 },
            2 => Command::NoteMove {
                track: track.into(), scene: scene.into(), note: 1.into(),
                pitch: value / 2, start: f64::from(value) / 100.0,
            },
            _ => Command::ClipSetLength { track: track.into(), scene: scene.into(), beats: f64::from(value) },
        };
        let untouched = s.clone();
        for (done, value) in values.iter().enumerate() {
            s.dispatch_with(&command(*value), None, Some("drag")).expect("edit");
            prop_assert_eq!(s.undo_depth(), untouched.undo_depth() + 1, "k 回でも 1 段");
            prop_assert_eq!(s.revision().get(), untouched.revision().get() + done as u64 + 1);
            prop_assert_ne!(s.position(), untouched.position());
        }
        let after = bytes(&s);
        let size = s.history_bytes();
        s.dispatch(&Command::Undo).expect("undo");
        prop_assert_eq!(differ(&bytes(&s), &bytes(&untouched)), None);
        prop_assert_eq!(s.position(), untouched.position());
        s.dispatch(&Command::Redo).expect("redo");
        prop_assert_eq!(differ(&bytes(&s), &after), None);
        prop_assert_eq!(s.history_bytes(), size, "まとめても、履歴は大きくならない");
        // Undo / Redo のあとは、同じ合言葉でも新しい段になる。
        s.dispatch_with(&command(100), None, Some("drag")).expect("edit");
        prop_assert_eq!(s.undo_depth(), untouched.undo_depth() + 2);
    }
}

#[test]
fn a_gesture_merges_only_the_same_key_and_the_same_target() {
    let mut s = Session::demo();
    let tempo = |bpm: f64| Command::TempoSet { bpm };
    let gain = |track: usize, db: f32| Command::TrackSetGain {
        track: track.into(),
        db,
    };
    let depth = |s: &Session| s.undo_depth();
    s.dispatch_with(&tempo(100.0), None, Some("a")).expect("a");
    s.dispatch_with(&tempo(101.0), None, Some("a")).expect("a");
    assert_eq!(depth(&s), 1, "同じ合言葉・同じ対象はまとまる");
    s.dispatch_with(&tempo(102.0), None, Some("b")).expect("b");
    assert_eq!(depth(&s), 2, "合言葉が違えば別の段");
    s.dispatch_with(&gain(1, -3.0), None, Some("b")).expect("b");
    assert_eq!(depth(&s), 3, "合言葉が同じでも、対象が違えば別の段");
    s.dispatch_with(&gain(2, -3.0), None, Some("b")).expect("b");
    assert_eq!(depth(&s), 4, "別のトラックは別の対象");
    s.dispatch_with(&gain(2, -4.0), None, Some("b")).expect("b");
    assert_eq!(depth(&s), 4);
    s.dispatch(&gain(2, -5.0)).expect("plain");
    assert_eq!(depth(&s), 5, "合言葉のない編集はまとまらない");
    s.dispatch_with(&gain(2, -6.0), None, Some("b")).expect("b");
    assert_eq!(
        depth(&s),
        6,
        "あいだに別の編集が入ると、ジェスチャーは切れる"
    );
    // まとめた段の大きさが変わったら (長い名前)、履歴の大きさも数え直す (保存して開き直したときの数と同じ)。
    let rename = |name: &str| Command::TrackRename {
        track: 1.into(),
        name: name.to_owned(),
    };
    s.dispatch_with(&rename("a"), None, Some("name"))
        .expect("name");
    let short = s.history_bytes();
    s.dispatch_with(&rename("a much longer name"), None, Some("name"))
        .expect("name");
    assert_eq!(depth(&s), 7);
    assert_eq!(s.history_bytes(), short + "a much longer name".len() - 1);
    let reloaded: Session =
        serde_json::from_str(&serde_json::to_string(&s).expect("json")).expect("session");
    assert_eq!(reloaded.history_bytes(), s.history_bytes());
    s.dispatch(&Command::Undo).expect("undo");
    // 足す・消す編集は、同じ合言葉でもまとまらない。
    let add = Command::TrackAdd {
        name: "T".to_owned(),
    };
    s.dispatch_with(&add, None, Some("c")).expect("c");
    s.dispatch_with(&add, None, Some("c")).expect("c");
    assert_eq!(depth(&s), 8);
    // バッチも、同じものの書き換えだけならまとまる。
    let both = |db: f32| [gain(1, db), gain(2, db)];
    s.transact(&both(1.0), None, Some("d")).expect("d");
    s.transact(&both(2.0), None, Some("d")).expect("d");
    s.dispatch_with(&gain(2, 3.0), None, Some("d")).expect("d");
    assert_eq!(depth(&s), 9);
    s.dispatch(&Command::Undo).expect("undo");
    // "d" の 3 回は 1 段。取り消すと、どちらのトラックも "d" の前の値に戻る。
    assert_eq!(s.project().tracks[0].gain_db, -3.0);
    assert_eq!(s.project().tracks[1].gain_db, -6.0);
}

#[test]
fn a_gesture_key_is_refused_on_commands_that_are_not_edits_and_when_it_is_empty_or_too_long() {
    let mut s = Session::demo();
    s.dispatch(&Command::TempoSet { bpm: 100.0 }).expect("edit");
    let before = s.clone();
    for command in [
        Command::Undo,
        Command::Redo,
        Command::SceneLaunch { scene: 1.into() },
    ] {
        assert_eq!(
            s.dispatch_with(&command, None, Some("key")),
            Err(CommandError::GestureNeedsEdit),
            "{command:?}"
        );
        assert_eq!(s, before);
    }
    let long = "x".repeat(aoto_core::MAX_GESTURE_BYTES + 1);
    for key in ["", long.as_str()] {
        let error = s
            .dispatch_with(&Command::TempoSet { bpm: 90.0 }, None, Some(key))
            .expect_err("bad key");
        assert!(error.to_string().contains("gesture key"), "{error}");
        assert_eq!(s, before);
    }
}

#[test]
fn a_batch_reports_which_command_failed_and_refuses_an_empty_one() {
    let mut s = Session::demo();
    let before = s.clone();
    assert_eq!(s.transact(&[], None, None), Err(CommandError::EmptyBatch));
    let commands = [
        Command::TempoSet { bpm: 100.0 },
        Command::TrackAdd {
            name: "New".to_owned(),
        },
        Command::TrackRemove { track: 99.into() },
    ];
    let error = s.transact(&commands, None, None).expect_err("third fails");
    assert_eq!(
        error.to_string(),
        "command 3 of the batch: track 99 does not exist (nothing was changed)"
    );
    assert_eq!(s, before);
    let error = s
        .transact(
            &[Command::TempoSet { bpm: 100.0 }, Command::Undo],
            None,
            None,
        )
        .expect_err("undo in a batch");
    assert!(
        matches!(&error, CommandError::InBatch { position: 2, source } if **source == CommandError::NotAnEdit),
        "{error}"
    );
    assert_eq!(s, before);
    // 古い revision を前提にしたバッチも、何も変えない。
    let stale = s.transact(&commands[..2], Some(7.into()), None);
    assert!(matches!(stale, Err(CommandError::StaleRevision { .. })));
    assert_eq!(s, before);
    // あとのコマンドは、前のコマンドの結果を見る (足したトラックを、続けて番号で指せる)。
    let tracks = s.project().tracks.len();
    s.transact(
        &[
            commands[1].clone(),
            Command::TrackSetGain {
                track: (tracks + 1).into(),
                db: -6.0,
            },
        ],
        None,
        None,
    )
    .expect("batch");
    assert_eq!(s.project().tracks[tracks].gain_db, -6.0);
    assert_eq!(s.undo_depth(), 1);
}

/// 大きなプロジェクト: 64 トラック、それぞれに 4096 ノートのクリップ。履歴は空
/// (作るのに使った履歴は、それだけで上限に達するので、ファイルを開き直す形で外す)。
fn large_session() -> Session {
    let mut s = Session::default();
    s.dispatch(&Command::SceneAdd {
        name: "A".to_owned(),
    })
    .expect("scene");
    for track in 1..=MAX_TRACKS {
        let mut commands = vec![
            Command::TrackAdd {
                name: format!("T{track}"),
            },
            Command::ClipSet {
                track: track.into(),
                scene: 1.into(),
                name: "C".to_owned(),
            },
        ];
        commands.extend(notes(track));
        s.transact(&commands, None, None).expect("track");
        assert!(s.history_bytes() <= HISTORY_BYTE_BUDGET);
    }
    let mut json = serde_json::to_value(&s).expect("json");
    json["history"] = serde_json::to_value(Session::default()).expect("json")["history"].take();
    let s: Session = serde_json::from_value(json).expect("session");
    assert_eq!((s.undo_depth(), s.history_bytes()), (0, 0));
    s
}

/// クリップを埋める 4096 個のノート。
fn notes(track: usize) -> impl Iterator<Item = Command> {
    (0..MAX_NOTES_PER_CLIP).map(move |note| Command::NoteAdd {
        track: track.into(),
        scene: 1.into(),
        pitch: 60,
        start: (note % 16) as f64 * 0.25,
        length: 0.25,
        velocity: 100,
    })
}

/// (e) 履歴の大きさは、編集の数で決まる。プロジェクトの大きさでは決まらない。
/// 監査 (#15) の計測では、写しを持つ履歴は、編集 1 つごとにプロジェクト 1 つぶん増えていた。
#[test]
fn history_grows_with_the_edits_and_not_with_the_size_of_the_project() {
    const EDITS: usize = 200;
    let mut s = large_session();
    let project = bytes(&s).0.len();
    assert!(project > 16 * 1024 * 1024, "{project}");
    let file = serde_json::to_string(&s).expect("json").len();
    for edit in 0..EDITS {
        s.dispatch(&Command::NoteMove {
            track: (edit % MAX_TRACKS + 1).into(),
            scene: 1.into(),
            note: (edit + 1).into(),
            pitch: 72,
            start: 1.0,
        })
        .expect("move");
    }
    let memory = s.history_bytes();
    let file = serde_json::to_string(&s).expect("json").len() - file;
    assert_eq!(s.undo_depth(), EDITS);
    // 編集 1 つは、ノート 2 つぶん (前と後) と少し。プロジェクト (16 MiB を超える JSON) の大きさには比例しない。
    assert!(
        memory <= EDITS * 256,
        "メモリ: 編集 1 つあたり {} バイト",
        memory / EDITS
    );
    assert!(
        file <= EDITS * 512,
        "ファイル: 編集 1 つあたり {} バイト",
        file / EDITS
    );
    // 写しを持つ履歴なら、少なくともプロジェクト 200 個ぶん。
    assert!(file * 1000 < EDITS * project);
}

/// (e) 大きな変更を続けても、履歴は上限に収まる。捨てられるのは古い段で、残った段は取り消せる。
#[test]
fn history_stays_under_the_byte_budget_by_dropping_the_oldest_entries() {
    let mut s = large_session();
    let start = s.position();
    // 4096 ノートのクリップを空にして、また埋める。どちらも、クリップ 1 つぶんより大きい変更になる。
    let mut dropped = false;
    for track in 1..=MAX_TRACKS {
        let clear = Command::NotesClear {
            track: track.into(),
            scene: 1.into(),
        };
        for step in [vec![clear], notes(track).collect()] {
            let depth = s.undo_depth();
            s.transact(&step, None, None).expect("edit");
            assert!(
                s.history_bytes() <= HISTORY_BYTE_BUDGET,
                "トラック {track} で {} バイト",
                s.history_bytes()
            );
            dropped |= s.undo_depth() <= depth;
        }
    }
    assert!(
        dropped,
        "上限に達しないまま終わりました (テストの編集が小さすぎます)"
    );
    assert!(s.undo_depth() >= 1 && s.undo_depth() < 2 * MAX_TRACKS);
    // 残っている段は、すべて取り消せて、やり直せる。捨てた段より前 (最初の位置) には戻れない。
    let newest = bytes(&s);
    while s.dispatch(&Command::Undo).is_ok() {}
    assert_ne!(s.position(), start);
    while s.dispatch(&Command::Redo).is_ok() {}
    assert_eq!(differ(&bytes(&s), &newest), None);
    s.validate_history().expect("捨てたあとの履歴も検査を通る");
}
