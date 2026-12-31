//! 履歴 (Undo / Redo)、トランザクション (バッチ)、ジェスチャーが守るべき性質。
//!
//! 監査 (#15) の「snapshot Undo」: 履歴がコマンドごとにプロジェクトの写しを持っていたので、
//! メモリとファイルが「履歴の長さ × プロジェクトの大きさ」で増えていた。いまは変更だけを持つ。

#![cfg(test)]

use aoto_core::strategies::{any_command, batch, edit, gesture};
use aoto_core::{
    ClipRef, Command, CommandClass, CommandError, DeviceKind, DeviceSettings, LaunchAction,
    LaunchQuantize, MixParam, NoteRef, ParamId, Playing, Project, Revision, Runtime, Session,
    TrackRef, HISTORY_BYTE_BUDGET, MAX_NOTES_PER_CLIP, MAX_TRACKS,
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

/// 少ない宛先 (テンポ、トラック 1・2 の Gain と Drive、トラック 1 / シーン 1 のクリップの長さとノート 1・2) だけを
/// 書き換える編集。合言葉を付けて続けると、同じ宛先・同じパラメータに何度も当たる。
fn close_edit() -> impl Strategy<Value = Command> {
    let track = || (1usize..3).prop_map(TrackRef::from);
    let note = || (1usize..3).prop_map(NoteRef::from);
    let zero = || prop_oneof![Just(0.0f32), Just(-0.0f32), (0u8..4).prop_map(f32::from)];
    let (first, clip) = (TrackRef::from(1), ClipRef::from(1));
    prop_oneof![
        (100u8..104).prop_map(|bpm| Command::TempoSet {
            bpm: f64::from(bpm)
        }),
        (track(), zero()).prop_map(|(track, db)| Command::tune(track, ParamId::GainDb, db)),
        (track(), zero()).prop_map(|(track, db)| Command::tune(track, ParamId::DriveDb, db)),
        (1u8..9).prop_map(move |beats| Command::ClipSetLength {
            track: first,
            scene: clip,
            beats: f64::from(beats),
        }),
        (note(), 58u8..62, 0u8..8).prop_map(move |(note, pitch, start)| Command::NoteMove {
            track: first,
            scene: clip,
            note,
            pitch,
            start: f64::from(start),
        }),
        (note(), 1u8..3).prop_map(move |(note, length)| Command::NoteSetLength {
            track: first,
            scene: clip,
            note,
            length: f64::from(length),
        }),
        (note(), 90u8..93).prop_map(move |(note, velocity)| Command::NoteSetVelocity {
            track: first,
            scene: clip,
            note,
            velocity,
        }),
    ]
}

/// 1 つのデバイス (トラック 1・2 のクラッシャー) の、ビット数とレートを一緒に書き換えるバッチ。順番は、たまに逆になる。
fn crush_pair() -> impl Strategy<Value = Vec<Command>> {
    (1usize..3, 1u8..5, 0u8..4, prop::bool::weighted(0.2)).prop_map(
        |(track, bits, rate, reversed)| {
            let mut commands = vec![
                Command::tune(track, ParamId::CrushBits, f32::from(bits)),
                Command::tune(track, ParamId::CrushRateHz, 100.0 + f32::from(rate)),
            ];
            if reversed {
                commands.reverse();
            }
            commands
        },
    )
}

fn close_step() -> impl Strategy<Value = Step> {
    let key = || {
        prop_oneof![
            1 => Just(None),
            5 => prop::sample::select(vec!["a", "b"]).prop_map(|key| Some(key.to_owned())),
        ]
    };
    prop_oneof![
        8 => (close_edit(), key()).prop_map(|(command, key)| Step::One(command, key)),
        4 => (prop::collection::vec(close_edit(), 1..4), key())
            .prop_map(|(commands, key)| Step::Batch(commands, key)),
        4 => (crush_pair(), key()).prop_map(|(commands, key)| Step::Batch(commands, key)),
        1 => Just(Step::One(Command::Undo, None)),
        1 => Just(Step::One(Command::Redo, None)),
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

/// 小さなプロジェクト (トラック 2 つ、シーン 2 つ、トラック 1 / シーン 1 にノート 2 つのクリップ) を鳴らしたもの。
/// 状態を何度も書き留めて比べる性質テストのためのもの (デモは大きい)。
fn small_playing() -> Session {
    let mut session = Session::default();
    let name = || "x".to_owned();
    let (track, scene) = (TrackRef::from(1), ClipRef::from(1));
    let note = |start: f64| Command::NoteAdd {
        track,
        scene,
        pitch: 60,
        start,
        length: 1.0,
        velocity: 100,
    };
    let setup = [
        Command::SceneAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::ClipSet {
            track,
            scene: 1.into(),
            name: name(),
        },
        note(0.0),
        note(3.0),
        Command::ClipSet {
            track: 2.into(),
            scene: 1.into(),
            name: name(),
        },
    ];
    session.transact(&setup, None, None).expect("setup");
    session
        .dispatch(&Command::SceneLaunch { scene: 1.into() })
        .expect("launch");
    session
}

/// `before` が受けていた依頼のうち、`project` にもうないクリップの起動を抜いたときに、トラックごとに最後に効くもの。
///
/// 待っていた起動のクリップが消えたら、その前に鳴っていたものは鳴り続ける。止めた・曲に戻したあとなら、前のものは生き返らない。
/// フォローアクションで移った先と、置き換えられて並びから外れた依頼は、ここには出てこない (エンジンの報告がない)。
fn left_of(before: &Runtime, project: &Project) -> Vec<Playing> {
    let mut left = Vec::new();
    for track in &project.tracks {
        let requests = before.requests_of(track.id);
        let withdrawn = |launch: u64| {
            let mut all = requests.iter();
            all.any(|own| own.action == LaunchAction::Withdraw { launch })
        };
        let here = |clip| track.clips.iter().flatten().any(|own| own.id == clip);
        for own in requests.iter().rev() {
            assert_eq!(own.moved, None);
            match own.action {
                LaunchAction::Start { clip } if here(clip) && !withdrawn(own.launch) => {
                    left.push(Playing {
                        track: track.id,
                        clip,
                        launch: own.launch,
                    });
                    break;
                }
                LaunchAction::Stop | LaunchAction::Return | LaunchAction::Cut => break,
                LaunchAction::Start { .. }
                | LaunchAction::Withdraw { .. }
                | LaunchAction::Cancelled => {}
            }
        }
    }
    left.sort_by_key(|own| own.track);
    left
}

/// #424 の例: 鳴っている起動の上で、写したクリップの起動が待っているときに、写しを取り消す。
#[test]
fn undoing_a_waiting_clip_leaves_the_launch_that_still_sounds() {
    let mut session = small_playing();
    let sounding = session.runtime().playing();
    let copy = Command::ClipDuplicate {
        track: 1.into(),
        scene: 1.into(),
    };
    session.dispatch(&copy).expect("copy");
    let launch = Command::SceneLaunch { scene: 2.into() };
    session.dispatch(&launch).expect("launch");
    let waiting = session.runtime().clone();
    assert_ne!(waiting.playing(), sounding);
    let track = session.project().tracks[0].id;
    let requests = waiting.requests_of(track);
    assert_eq!(requests.len(), 2);
    assert_ne!(requests[1].quantize, LaunchQuantize::None);
    session.dispatch(&Command::Undo).expect("undo");
    let now = session.runtime();
    let actions: Vec<_> = now
        .requests_of(track)
        .iter()
        .map(|own| own.action)
        .collect();
    assert_eq!(actions, [requests[0].action, LaunchAction::Cancelled]);
    assert_eq!(now.launch_of(track), Some(sounding[0].launch));
    assert_eq!(now.playing(), left_of(&waiting, session.project()));
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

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

    /// 依頼 1 つごとに: 保存 → 開く → 端まで Undo → 端まで Redo が通り、通る状態はどれも、実行しながら書き留めた
    /// プロジェクトのバイトと同じ (書き留めるのは実行のときで、Undo の結果からは作らない)。次に配る ID は動かず、
    /// 再生の状態は「前に鳴っていたもののうち、その状態にまだあるクリップ」だけになる。
    ///
    /// 合言葉は少ない種類から選び、宛先も少なくするので、同じ合言葉の繰り返し、バッチをまたぐ合言葉、
    /// 同じ合言葉の別のパラメータ、同じ宛先が 2 度出るバッチ、ノートとクリップの長さを一緒に変えるバッチが出る。
    /// まとめ方の決まり ([`aoto_core`] の履歴の「ジェスチャー」) がどうであれ、この性質は守る。
    #[test]
    fn after_every_request_the_saved_history_walks_exactly_the_states_that_were_recorded(
        steps in prop::collection::vec(prop_oneof![2 => close_step(), 1 => step()], 0..30),
    ) {
        let mut s = small_playing();
        // 履歴の中の状態 (古い順) と、いまの位置
        // (小さなプロジェクトは、空の状態からバッチ 1 つで作ってある。)
        let mut states = vec![bytes(&Session::default()), bytes(&s)];
        let mut cursor = 1;
        // 直前に履歴へ残った編集の合言葉 (Undo / Redo で切れる)。
        let mut open_key: Option<String> = None;
        for step in &steps {
            let (depth, before) = (s.undo_depth(), bytes(&s));
            if run(&mut s, step).is_ok() {
                match step {
                    Step::One(Command::Undo, _) => {
                        cursor -= 1;
                        open_key = None;
                    }
                    Step::One(Command::Redo, _) => {
                        cursor += 1;
                        open_key = None;
                    }
                    Step::One(command, _) if command.class() == CommandClass::Runtime => {}
                    // 何も変えない編集: 段も Redo もそのまま。違う合言葉なら、続きは切れる。
                    Step::One(_, key) | Step::Batch(_, key) if bytes(&s) == before => {
                        open_key = open_key.filter(|own| Some(own) == key.as_ref());
                    }
                    Step::One(_, key) | Step::Batch(_, key) => {
                        states.truncate(cursor + 1);
                        if s.undo_depth() == depth {
                            // まとまった: 段の数はそのままで、いちばん新しい状態だけが替わる。
                            prop_assert!(key.is_some() && *key == open_key, "{:?} / {:?}", key, open_key);
                            prop_assert!(cursor > 0);
                            states.pop();
                        } else {
                            prop_assert_eq!(s.undo_depth(), depth + 1);
                            cursor += 1;
                        }
                        states.push(bytes(&s));
                        open_key.clone_from(key);
                    }
                }
            }
            prop_assert_eq!(differ(&bytes(&s), &states[cursor]), None);
            prop_assert_eq!((s.undo_depth(), s.redo_depth()), (cursor, states.len() - 1 - cursor));

            let text = serde_json::to_string(&s).expect("json");
            let mut loaded: Session = serde_json::from_str(&text).expect("session");
            if let Err(error) = loaded.validate_history() {
                return Err(TestCaseError::fail(format!("保存した履歴が読めません: {error}")));
            }
            let next_id = |session: &Session| {
                serde_json::to_value(session).expect("json")["next_id"].clone()
            };
            // 開いたセッション (何も鳴っていない) と、開きっぱなしのセッションの写し (鳴っている) の両方で歩く。
            let mut live = s.clone();
            let order = (0..cursor).rev().map(|at| (Command::Undo, at))
                .chain((1..states.len()).map(|at| (Command::Redo, at)))
                .chain((cursor..states.len() - 1).rev().map(|at| (Command::Undo, at)));
            for (command, at) in order {
                let expected = &states[at];
                let before = live.runtime().clone();
                for session in [&mut loaded, &mut live] {
                    if let Err(error) = session.dispatch(&command) {
                        return Err(TestCaseError::fail(format!("{command:?} → 状態 {at}: {error}")));
                    }
                    prop_assert_eq!(differ(&bytes(session), expected), None, "{:?} → 状態 {}", command, at);
                    prop_assert_eq!(next_id(session), next_id(&s));
                }
                let project: Project = serde_json::from_str(&expected.0).expect("project");
                prop_assert_eq!(live.runtime().playing(), left_of(&before, &project));
                prop_assert_eq!(live.runtime().revision(), s.runtime().revision());
                // 開いたセッションでは、何も鳴り出さない。残るのは、消えたトラックの記録だけ。
                prop_assert_eq!(loaded.runtime().playing(), &[]);
                let mut requests = loaded.runtime().requests().iter();
                prop_assert!(requests.all(|entry| entry.action == LaunchAction::Cut));
                prop_assert_eq!(loaded.runtime().revision(), Revision::default());
            }
            // 歩き終えたら、元の位置。保存し直しても、プロジェクトと ID のカウンタは同じ。
            prop_assert_eq!(differ(&bytes(&loaded), &states[cursor]), None);
            prop_assert_eq!(loaded.position(), s.position());
        }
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
            let changed = differ(&bytes(&s), &bytes(&untouched)).is_some();
            prop_assert_eq!(s.undo_depth(), untouched.undo_depth() + usize::from(changed));
            prop_assert_eq!(s.redo_depth(), if changed { 0 } else { untouched.redo_depth() });
            // 再生の状態も、1 つずつ実行したときと同じ (もうないクリップは止まり、鳴り出すものはない)。
            prop_assert_eq!(s.runtime().playing(), one_by_one.runtime().playing());
            if changed {
                s.dispatch(&Command::Undo).expect("undo");
            }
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
            1 => Command::tune(track, ParamId::GainDb, f32::from(value) / 10.0),
            2 => Command::NoteMove {
                track: track.into(), scene: scene.into(), note: 1.into(),
                pitch: value / 2, start: f64::from(value) / 100.0,
            },
            _ => Command::ClipSetLength { track: track.into(), scene: scene.into(), beats: f64::from(value) },
        };
        // はじめの 1 回が、必ず何かを変えるように (あとの回は、同じ値が続くこともある)。
        s.dispatch(&command(59)).expect("prepare");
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
        s.dispatch_with(&command(200), None, Some("drag")).expect("edit");
        prop_assert_eq!(s.undo_depth(), untouched.undo_depth() + 2);
    }

    /// 1 つのデバイスの同じパラメータの組を、同じ合言葉のバッチで k 回書き換えても、Undo 1 回でジェスチャーの前に戻る
    /// (EQ のハンドルのドラッグ)。片方の値が動かない回があっても同じ。
    #[test]
    fn k_batches_on_the_same_parameters_of_one_device_are_one_undo_step(
        before in prop::collection::vec(step(), 0..12),
        values in prop::collection::vec((1u16..200, 0i8..4), 1..12),
    ) {
        let mut s = Session::demo();
        for step in &before {
            let _ = run(&mut s, step);
        }
        s.dispatch(&Command::TrackAdd { name: "EQ".to_owned() }).expect("track");
        let track = s.project().tracks.len();
        s.dispatch(&Command::DeviceInsert { track: track.into(), position: 2, kind: DeviceKind::Eq, chain: None }).expect("eq");
        let set = |param, value: f32| Command::DeviceSetParam {
            track: track.into(), device: 2.into(), param, value: value.into(),
        };
        s.dispatch(&set(ParamId::EqBell1Db, -1.0)).expect("prepare");
        let untouched = s.clone();
        for (hz, db) in &values {
            let moved = [
                set(ParamId::EqBell1Hz, 20.0 * f32::from(*hz)),
                set(ParamId::EqBell1Db, f32::from(*db)),
            ];
            s.transact(&moved, None, Some("band")).expect("edit");
            prop_assert_eq!(s.undo_depth(), untouched.undo_depth() + 1, "k 回でも 1 段");
        }
        let after = bytes(&s);
        s.dispatch(&Command::Undo).expect("undo");
        prop_assert_eq!(differ(&bytes(&s), &bytes(&untouched)), None);
        s.dispatch(&Command::Redo).expect("redo");
        prop_assert_eq!(differ(&bytes(&s), &after), None);
    }
}

/// いまの `session` を、何も変えない依頼。どれも、いまの値から作る。
fn idle(session: &Session, which: u8) -> Step {
    let project = session.project();
    let tempo = Command::TempoSet {
        bpm: project.tempo_at_start(),
    };
    let volume = Command::MasterSetVolume {
        volume_db: project.master.volume_db,
    };
    let there_and_back = [90.0, 91.0].map(|bpm| Command::TempoSet { bpm });
    let first = project.tracks.first();
    let named = first.map(|own| Command::TrackRename {
        track: 1.into(),
        name: own.name.clone(),
    });
    match (which % 5, named) {
        (0, _) => Step::One(tempo, None),
        (1, _) => Step::One(volume, None),
        (2, _) => Step::Batch([&there_and_back[..], &[tempo]].concat(), None),
        (3, Some(named)) => Step::One(named, None),
        (_, Some(named)) => Step::Batch(vec![volume, named], None),
        (_, None) => Step::One(volume, None),
    }
}

/// 履歴の、JSON の形。段も、位置も、続いている合言葉も入る。
fn history_of(session: &Session) -> serde_json::Value {
    serde_json::to_value(session).expect("json")["history"].clone()
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 何も変えない依頼を、どこにいくつはさんでも、はさまないときと、履歴 (Undo も Redo も位置も) もプロジェクトも同じになる。
    /// 進むのは revision だけ。はさむものには、続いているジェスチャーと同じ合言葉を付ける (付けなければ、そこで続きが切れる)。
    #[test]
    fn requests_that_change_nothing_leave_no_trace_in_the_history(
        steps in prop::collection::vec((prop_oneof![2 => close_step(), 1 => step()], any::<u8>()), 0..30),
    ) {
        let mut plain = small_playing();
        let mut mixed = plain.clone();
        for (step, which) in &steps {
            prop_assert_eq!(run(&mut plain, step).is_ok(), run(&mut mixed, step).is_ok());
            let open = history_of(&mixed)["gesture"].as_str().map(str::to_owned);
            let (revision, position) = (mixed.revision().get(), mixed.position());
            let own = match idle(&mixed, *which) {
                Step::One(command, _) => Step::One(command, open),
                Step::Batch(commands, _) => Step::Batch(commands, open),
            };
            prop_assert!(run(&mut mixed, &own).is_ok(), "{:?}", own);
            prop_assert_eq!((mixed.revision().get(), mixed.position()), (revision + 1, position));
            prop_assert_eq!(history_of(&mixed), history_of(&plain));
            prop_assert_eq!(mixed.history_bytes(), plain.history_bytes());
            prop_assert_eq!(differ(&bytes(&mixed), &bytes(&plain)), None);
        }
    }
}

/// 何も変えない編集は、続いていたジェスチャーを、違う合言葉なら終わらせる。その合言葉のものにもしない: 直前の段は、別の手のもの。
#[test]
fn an_edit_that_changes_nothing_never_joins_another_hand_to_the_step_before() {
    let mut s = Session::demo();
    let depth = s.undo_depth();
    let tempo = |s: &mut Session, bpm: f64, key: Option<&str>| {
        s.dispatch_with(&Command::TempoSet { bpm }, None, key)
            .expect("tempo");
        s.undo_depth() - depth
    };
    assert_eq!(tempo(&mut s, 130.0, Some("a")), 1);
    assert_eq!(tempo(&mut s, 130.0, Some("b")), 1);
    assert_eq!(tempo(&mut s, 131.0, Some("b")), 2, "a の段には、足さない");
    assert_eq!(tempo(&mut s, 131.0, Some("b")), 2);
    assert_eq!(tempo(&mut s, 132.0, Some("b")), 2, "同じ合言葉なら、続く");
    assert_eq!(tempo(&mut s, 132.0, None), 2);
    assert_eq!(
        tempo(&mut s, 133.0, Some("b")),
        3,
        "合言葉のない編集で切れた"
    );
    // はじめの値に戻った続きは、段のまま残る。取り消したあとの何も変えない編集は、Redo を消さず、合言葉も始めない。
    assert_eq!(tempo(&mut s, 132.0, Some("b")), 3);
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(tempo(&mut s, 132.0, Some("b")), 2);
    assert_eq!(s.redo_depth(), 1);
    s.validate_history().expect("history");
    s.dispatch(&Command::Redo).expect("redo");
}

/// まとめて書き換えたうち、値の変わらなかったノートは、段に残らない。それでも、同じノートを続けて書き換えれば、1 段のまま。
#[test]
fn a_run_goes_on_past_a_note_that_does_not_change() {
    let mut s = Session::default();
    let note = |pitch, velocity| Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch,
        start: 0.0,
        length: 1.0,
        velocity,
    };
    let clip = Command::ClipSet {
        track: 1.into(),
        scene: 1.into(),
        name: "c".to_owned(),
    };
    let (track, scene) = ("T".to_owned(), "S".to_owned());
    let setup = [
        Command::TrackAdd { name: track },
        Command::SceneAdd { name: scene },
        clip,
        note(60, 127),
        note(62, 100),
    ];
    s.transact(&setup, None, None).expect("setup");
    let velocity = |note: usize, velocity| Command::NoteSetVelocity {
        track: 1.into(),
        scene: 1.into(),
        note: note.into(),
        velocity,
    };
    for louder in 101..104 {
        s.transact(
            &[velocity(1, 127), velocity(2, louder)],
            None,
            Some("louder"),
        )
        .expect("louder");
        assert_eq!(s.undo_depth(), 2);
        let changes = &history_of(&s)["undo"][1]["changes"];
        assert_eq!(changes.as_array().map(Vec::len), Some(1), "{changes}");
    }
    // 段になかったノートが本当に変わったら、別の段。
    let both = [velocity(1, 90), velocity(2, 110)];
    s.transact(&both, None, Some("louder")).expect("softer");
    assert_eq!(s.undo_depth(), 3);
}

/// 0.0 と -0.0 は、保存したバイトが違う: 値として等しいだけでは「何も変えない」と数えない。
#[test]
fn the_sign_of_zero_is_a_change() {
    let mut s = Session::default();
    let track = "T".to_owned();
    s.dispatch(&Command::TrackAdd { name: track })
        .expect("track");
    let text = serde_json::to_string(&s).expect("json");
    let forged = text.replace("\"gain_db\":0.0", "\"gain_db\":-0.0");
    let mut s: Session = serde_json::from_str(&forged).expect("session");
    let depth = s.undo_depth();
    s.dispatch(&Command::tune(1, ParamId::GainDb, 0.0))
        .expect("gain");
    assert_eq!(s.undo_depth(), depth + 1);
}

/// バッチがまとまるのは、直前の段のつまみをすべて含むときだけ。
#[test]
fn a_batch_merges_only_onto_an_entry_whose_dials_it_all_turns() {
    let mut s = Session::demo();
    let set = |track: usize, param, value: f32| Command::tune(track, param, value);
    let pair = |track: usize, bits: f32, rate: f32| {
        [
            set(track, ParamId::CrushBits, bits),
            set(track, ParamId::CrushRateHz, rate),
        ]
    };
    let k = Some("k");
    s.transact(&pair(1, 8.0, 100.0), None, k).expect("first");
    s.transact(&pair(1, 7.0, 200.0), None, k).expect("again");
    assert_eq!(s.undo_depth(), 1);
    s.transact(&pair(2, 7.0, 200.0), None, k).expect("other");
    assert_eq!(s.undo_depth(), 2, "別のデバイス");
    s.transact(&pair(2, 6.0, 300.0), None, Some("l"))
        .expect("key");
    assert_eq!(s.undo_depth(), 3, "別の合言葉");
    s.dispatch_with(&set(2, ParamId::CrushBits, 5.0), None, Some("l"))
        .expect("one");
    assert_eq!(s.undo_depth(), 4, "組と 1 つ");
    s.transact(&pair(2, 4.0, 400.0), None, Some("l"))
        .expect("pair");
    assert_eq!(s.undo_depth(), 4, "1 つに、つまみが 1 つ増えた");
    // 同じパラメータが 2 度出るバッチは、前と後の違い (1 つの書き換え) になるので、1 度だけ出るものと同じにまとまる。
    let before = bytes(&s);
    let twice = |values: [f32; 2]| values.map(|value| set(1, ParamId::GainDb, value));
    s.transact(&twice([1.0, 2.0]), None, Some("m"))
        .expect("twice");
    s.transact(&twice([3.0, 4.0]), None, Some("m"))
        .expect("twice");
    assert_eq!(s.undo_depth(), 5);
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(differ(&bytes(&s), &before), None);
}

/// 違うトラックのつまみの組も、同じ合言葉で続ければ 1 段 (MIDI のつまみを 2 つ同時に回す: #43)。Undo で、どちらも回す前に戻る。
/// 途中までまとめて壊れた段を作らないこと (レビュー #82 / #107) は、`after_every_request_…` が、どの並びでも確かめる。
#[test]
fn a_batch_across_two_tracks_is_one_undo_step_that_restores_both() {
    let mut s = Session::demo();
    let start = s.project().clone();
    let across = |db: f32, bits: f32| {
        [
            Command::tune(1, ParamId::GainDb, db),
            Command::tune(2, ParamId::CrushBits, bits),
        ]
    };
    s.transact(&across(3.0, 8.0), None, Some("k"))
        .expect("first");
    s.transact(&across(5.0, 7.0), None, Some("k"))
        .expect("again");
    assert_eq!(s.undo_depth(), 1);
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(*s.project(), start);
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 合言葉の違うバッチは、つまみが同じでも、決してまとまらない。まとまった段の Undo は、その回しの前の状態に戻る。
    #[test]
    fn batches_merge_only_within_one_gesture_and_undo_restores_the_state_before_it(
        turns in prop::collection::vec(
            (0u8..3, prop::collection::vec((0usize..4, 0u8..=20), 1..4)),
            1..20,
        )
    ) {
        let mut s = Session::demo();
        // 段ごとの、その前の状態と、回しの名前と、つまみ。
        let mut steps: Vec<(Project, u8, Vec<usize>)> = Vec::new();
        for (gesture, turned) in turns {
            let mut dials: Vec<usize> = Vec::new();
            let mut commands = Vec::new();
            for (dial, value) in turned {
                if dials.contains(&dial) {
                    continue;
                }
                dials.push(dial);
                let value = f32::from(value) / 20.0;
                commands.push(match dial {
                    0 => Command::tune(1, ParamId::Resonance, value),
                    1 => Command::tune(2, ParamId::GainDb, value),
                    2 => Command::TrackSetMix { track: 1.into(), param: MixParam::Pan, value },
                    _ => Command::MasterSetVolume { volume_db: -value },
                });
            }
            let (before, depth) = (s.project().clone(), s.undo_depth());
            // 段に残るのは、値の変わったつまみだけ。
            let changed: Vec<usize> = dials.iter().zip(&commands).filter_map(|(dial, command)| {
                let mut own = s.clone();
                own.dispatch(command).expect("turn");
                (own.project() != s.project()).then_some(*dial)
            }).collect();
            let key = format!("midi:{gesture}");
            s.transact(&commands, None, Some(&key)).expect("turn");
            // まとまるのは、同じ回しの、前の段のつまみをすべて含むときだけ。
            let merges = steps.last().is_some_and(|(_, own, known)| {
                *own == gesture && known.iter().all(|dial| dials.contains(dial))
            });
            if changed.is_empty() {
                prop_assert_eq!(s.undo_depth(), depth);
                if let Some((_, own, _)) = steps.last_mut().filter(|own| own.1 != gesture) {
                    *own = u8::MAX; // 違う回しが、続きを切った。
                }
                continue;
            }
            prop_assert_eq!(s.undo_depth(), depth + usize::from(!merges));
            match steps.last_mut().filter(|_| merges) {
                Some((_, _, known)) => known.extend(changed),
                None => steps.push((before, gesture, changed)),
            }
        }
        let end = s.project().clone();
        let count = steps.len();
        while let Some((before, ..)) = steps.pop() {
            s.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(s.project(), &before);
        }
        for _ in 0..count {
            s.dispatch(&Command::Redo).expect("redo");
        }
        prop_assert_eq!(s.project(), &end);
    }
}

/// 画面の ＋ を続けて押したときと同じ: メトロノームの音量は 1 段にまとまり、カウントインの小節数とはまとまらない。
#[test]
fn the_metronome_level_merges_in_one_gesture_and_not_with_the_count_in() {
    let mut s = Session::demo();
    let before = s.project().clone();
    for db in [-11.0, -10.0, -9.0] {
        s.dispatch_with(&Command::MetronomeSetLevel { db }, None, Some("click:0"))
            .expect("level");
    }
    assert_eq!(s.undo_depth(), 1);
    s.dispatch_with(&Command::CountInSet { bars: 1 }, None, Some("click:0"))
        .expect("count-in");
    assert_eq!(s.undo_depth(), 2);
    s.dispatch(&Command::Undo).expect("undo");
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project(), &before);
}

#[test]
fn undo_returns_to_the_metronome_level_before_each_run_of_steps() {
    let mut s = Session::demo();
    let level = |s: &Session| s.project().transport.metronome.level_db;
    let start = level(&s);
    let step = |s: &mut Session, db: f64| {
        s.dispatch_with(&Command::MetronomeSetLevel { db }, None, Some("click:0"))
            .expect("level");
    };
    step(&mut s, -11.0);
    step(&mut s, -10.0);
    // ほかの操作役 (CLI) の、合言葉のない編集。同じ値の書き換えでも、段を分ける。
    s.dispatch(&Command::MetronomeSetLevel { db: -20.0 })
        .expect("another client");
    step(&mut s, -19.0);
    step(&mut s, -18.0);
    for expected in [-20.0, -10.0] {
        s.dispatch(&Command::Undo).expect("undo");
        assert_eq!(level(&s), expected);
    }
    // Undo のあとの続きは、Undo した先から始まる新しい段。
    step(&mut s, -9.0);
    for expected in [-10.0, start] {
        s.dispatch(&Command::Undo).expect("undo");
        assert_eq!(level(&s), expected);
    }
}

#[test]
fn a_gesture_merges_only_the_same_key_and_the_same_target() {
    let mut s = Session::demo();
    let tempo = |bpm: f64| Command::TempoSet { bpm };
    let gain = |track: usize, db: f32| Command::tune(track, ParamId::GainDb, db);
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
    // 2 つのデバイスにまたがるバッチも、つまみが同じなら、同じ合言葉でまとまる。
    let both = |db: f32| [gain(1, db), gain(2, db)];
    s.transact(&both(1.0), None, Some("d")).expect("d");
    s.transact(&both(2.0), None, Some("d")).expect("d");
    assert_eq!(depth(&s), 9);
    // バッチのあとの 1 つの編集も、バッチの段にはまとまらない (新しい段になり、そこから先はまとまる)。
    s.dispatch_with(&gain(2, 3.0), None, Some("d")).expect("d");
    assert_eq!(depth(&s), 10);
    s.dispatch_with(&gain(2, 4.0), None, Some("d")).expect("d");
    assert_eq!(depth(&s), 10);
    // 変更が 1 つだけのバッチは、そのコマンドを 1 つ実行したのと同じ。
    s.transact(&[gain(2, 5.0)], None, Some("d")).expect("d");
    assert_eq!(depth(&s), 10);
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project().tracks[1].number(ParamId::GainDb), Some(2.0));
}

/// レビュー (#82): 同じ合言葉で Gain → Drive と動かすと 1 段にまとまり、Undo 1 回で両方が戻っていた。
/// パラメータが違えば別の段にする。値を変えなかった編集は、どのパラメータの続きにもなる。
#[test]
fn different_parameters_under_one_key_are_separate_undo_steps() {
    let mut s = Session::demo();
    let gain = |db: f32| Command::tune(1, ParamId::GainDb, db);
    let drive = |db: f32| Command::tune(1, ParamId::DriveDb, db);
    let k = Some("k");
    s.dispatch_with(&gain(4.0), None, k).expect("gain");
    s.dispatch_with(&drive(6.0), None, k).expect("drive");
    assert_eq!(s.undo_depth(), 2, "Gain と Drive は別のパラメータ");
    s.dispatch_with(&drive(7.0), None, k).expect("drive");
    s.dispatch_with(&drive(7.0), None, k).expect("同じ値");
    assert_eq!(s.undo_depth(), 2, "Drive の続きは Drive の段にまとまる");
    s.dispatch(&Command::Undo).expect("undo");
    let track = &s.project().tracks[0];
    assert_eq!(track.number(ParamId::GainDb), Some(4.0));
    assert_eq!(track.number(ParamId::DriveDb), Some(0.0));
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project().tracks[0].number(ParamId::GainDb), Some(0.0));

    // 値がつながっていても (前の変更のあとの値 = 次の変更のまえの値)、パラメータが違えば別の段:
    // Gain 0 → 3、Drive 0 → 3、Gain 3 → 5。まとめてしまうと、Undo で Drive が 0 に、Gain が 3 のまま、などになる。
    let depth = s.undo_depth();
    s.dispatch_with(&gain(3.0), None, k).expect("gain");
    s.dispatch_with(&drive(3.0), None, k).expect("drive");
    s.dispatch_with(&gain(5.0), None, k).expect("gain");
    assert_eq!(s.undo_depth(), depth + 3);
    let values = |s: &Session| {
        let track = &s.project().tracks[0];
        (
            track.number(ParamId::GainDb),
            track.number(ParamId::DriveDb),
        )
    };
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(values(&s), (Some(3.0), Some(3.0)));
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(values(&s), (Some(3.0), Some(0.0)));
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(values(&s), (Some(0.0), Some(0.0)));

    // 同じデバイスの 2 つのパラメータ (クラッシャーのビット数とレート) も、値がつながっていても別の段:
    // ビット数 8 → 0、レート 0 → 100。
    let crush = |param: ParamId, value: f32| Command::tune(1, param, value);
    s.dispatch(&crush(ParamId::CrushBits, 8.0)).expect("bits");
    let depth = s.undo_depth();
    s.dispatch_with(&crush(ParamId::CrushBits, 0.0), None, k)
        .expect("bits");
    s.dispatch_with(&crush(ParamId::CrushRateHz, 100.0), None, k)
        .expect("rate");
    assert_eq!(
        s.undo_depth(),
        depth + 2,
        "ビット数とレートは別のパラメータ"
    );
    s.dispatch(&Command::Undo).expect("undo");
    let track = &s.project().tracks[0];
    assert_eq!(track.number(ParamId::CrushBits), Some(0.0));
    assert_eq!(track.number(ParamId::CrushRateHz), Some(0.0));
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(s.project().tracks[0].number(ParamId::CrushBits), Some(8.0));

    // 同じ名前のパラメータでも、デバイスが違えば別の段 (同じ種類のデバイスを 2 つ持つトラック)。
    let insert = Command::DeviceInsert {
        track: 1.into(),
        position: 6,
        kind: DeviceKind::Gain,
        chain: None,
    };
    s.dispatch(&insert).expect("a second gain");
    let gain_of = |device: usize, db: f32| Command::DeviceSetParam {
        track: 1.into(),
        device: device.into(),
        param: ParamId::GainDb,
        value: db.into(),
    };
    let depth = s.undo_depth();
    s.dispatch_with(&gain_of(5, 2.0), None, k).expect("first");
    s.dispatch_with(&gain_of(5, 0.0), None, k).expect("first");
    assert_eq!(s.undo_depth(), depth + 1);
    s.dispatch_with(&gain_of(6, 4.0), None, k).expect("second");
    assert_eq!(s.undo_depth(), depth + 2, "別のデバイスの Gain");
    s.dispatch(&Command::Undo).expect("undo");
    let gains: Vec<_> = s.project().tracks[0].devices[4..]
        .iter()
        .map(|device| device.settings.get(ParamId::GainDb))
        .collect();
    assert_eq!(gains, [Some(0.0.into()), Some(0.0.into())]);

    // ノートは、位置 (高さ・開始)・長さ・強さが別のパラメータ。
    let at = (TrackRef::from(1), ClipRef::from(1), NoteRef::from(1));
    let moved = |pitch: u8, start: f64| Command::NoteMove {
        track: at.0,
        scene: at.1,
        note: at.2,
        pitch,
        start,
    };
    let depth = s.undo_depth();
    s.dispatch_with(&moved(40, 0.0), None, k).expect("pitch");
    s.dispatch_with(&moved(40, 0.5), None, k).expect("start");
    s.dispatch_with(&moved(41, 0.75), None, k).expect("both");
    assert_eq!(s.undo_depth(), depth + 1, "高さと開始は、どちらも位置");
    let resize = Command::NoteSetLength {
        track: at.0,
        scene: at.1,
        note: at.2,
        length: 0.125,
    };
    s.dispatch_with(&resize, None, k).expect("length");
    assert_eq!(s.undo_depth(), depth + 2, "長さは別のパラメータ");
}

/// レビュー (#82) の P0: まとめた段が、保存したあとで読めなくなっていた 2 つの並び。
/// 1 つめは、バッチが前と後の違いになってから、正しくまとまる。2 つめは、まとめずに別の段にする。どちらも、保存して開き直し、端から端まで Undo / Redo できる。
#[test]
fn the_two_sequences_that_used_to_corrupt_a_merged_entry_stay_loadable() {
    let walk = |s: &Session, states: &[Bytes]| {
        let text = serde_json::to_string(s).expect("json");
        let mut back: Session = serde_json::from_str(&text).expect("session");
        back.validate_history().expect("保存した履歴は読める");
        for expected in states.iter().rev().skip(1) {
            back.dispatch(&Command::Undo).expect("undo");
            assert_eq!(differ(&bytes(&back), expected), None);
        }
        for expected in states.iter().skip(1) {
            back.dispatch(&Command::Redo).expect("redo");
            assert_eq!(differ(&bytes(&back), expected), None);
        }
    };
    // 1. 同じ宛先が 2 つあるバッチのあとに、同じ合言葉の編集。
    let mut s = Session::default();
    let tempo = |bpm: f64| Command::TempoSet { bpm };
    let mut states = vec![bytes(&s)];
    s.transact(&[tempo(100.0), tempo(110.0)], None, Some("k"))
        .expect("batch");
    s.dispatch_with(&tempo(130.0), None, Some("k"))
        .expect("single");
    states.push(bytes(&s));
    assert_eq!(s.undo_depth(), 1);
    walk(&s, &states);

    // 2. 同じクリップの、ノートの移動と長さの変更 (適用の順番に意味がある)。
    let mut s = Session::default();
    let (track, scene, note) = (TrackRef::from(1), ClipRef::from(1), NoteRef::from(1));
    s.transact(
        &[
            Command::SceneAdd {
                name: "A".to_owned(),
            },
            Command::TrackAdd {
                name: "T".to_owned(),
            },
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: "C".to_owned(),
            },
            Command::NoteAdd {
                track,
                scene,
                pitch: 60,
                start: 3.0,
                length: 1.0,
                velocity: 100,
            },
        ],
        None,
        None,
    )
    .expect("prepare");
    let moved = |start: f64| Command::NoteMove {
        track,
        scene,
        note,
        pitch: 60,
        start,
    };
    let longer = Command::ClipSetLength {
        track,
        scene,
        beats: 8.0,
    };
    let mut states = vec![bytes(&Session::default()), bytes(&s)];
    s.transact(&[moved(1.0), longer], None, Some("k"))
        .expect("batch");
    states.push(bytes(&s));
    s.dispatch_with(&moved(6.0), None, Some("k"))
        .expect("single");
    states.push(bytes(&s));
    assert_eq!(s.undo_depth(), 3);
    walk(&s, &states);
}

/// レビュー (#82) の P1: -0.0 と 0.0 は JSON では別の文字列。値として等しいだけの履歴を通すと、
/// 保存した位置に戻ってもバイトが違う (それでも「変更なし」になる)。
#[test]
fn a_history_that_only_matches_the_project_up_to_the_sign_of_zero_is_refused() {
    let mut s = Session::default();
    s.dispatch(&Command::TrackAdd {
        name: "T".to_owned(),
    })
    .expect("track");
    let text = serde_json::to_string(&s).expect("json");
    assert_eq!(text.matches("\"gain_db\":0.0").count(), 2, "{text}");
    // いまのプロジェクトの gain だけを -0.0 にする (履歴の中の「足したトラック」は 0.0 のまま)。
    let forged = text.replacen("\"gain_db\":0.0", "\"gain_db\":-0.0", 1);
    let back: Session = serde_json::from_str(&forged).expect("session");
    let gain = back.project().tracks[0].number(ParamId::GainDb);
    assert!(gain.expect("gain").is_sign_negative());
    let error = back.validate_history().expect_err("符号が合わない");
    assert!(
        error.problem.contains("not the one that was recorded"),
        "{error}"
    );

    // どちらも -0.0 なら、履歴はプロジェクトに合っていて、そのまま往復する (Undo → Redo で符号が変わらない)。
    let both = text.replace("\"gain_db\":0.0", "\"gain_db\":-0.0");
    let mut back: Session = serde_json::from_str(&both).expect("session");
    back.validate_history().expect("history");
    let after = bytes(&back);
    assert!(after.0.contains("\"gain_db\":-0.0"));
    back.dispatch(&Command::Undo).expect("undo");
    back.dispatch(&Command::Redo).expect("redo");
    assert_eq!(differ(&bytes(&back), &after), None);
    // コマンドは -0.0 を保存しない (0.0 にする)。
    s.dispatch(&Command::tune(1, ParamId::GainDb, -0.0))
        .expect("gain");
    assert!(!bytes(&s).0.contains("-0.0"));
    // -0.0 と 0.0 は「違う」と数える (値のつながりも、プロジェクトの比較も、ビットで見る)。
    let mut zero = s.project().clone();
    zero.tracks[0].devices[4].settings = DeviceSettings::Gain { gain_db: -0.0 };
    assert_ne!(&zero, s.project(), "-0.0 と 0.0 は同じプロジェクトではない");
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
            Command::tune(tracks + 1, ParamId::GainDb, -6.0),
        ],
        None,
        None,
    )
    .expect("batch");
    assert_eq!(
        s.project().tracks[tracks].number(ParamId::GainDb),
        Some(-6.0)
    );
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

/// 履歴のない写しに当てた編集は、もとに当てたものと、ID まで同じプロジェクトになる。履歴だけがない。
#[test]
fn a_copy_without_the_history_takes_the_same_edits() {
    let mut own = Session::demo();
    let add = |name: &str| Command::TrackAdd {
        name: name.to_owned(),
    };
    for command in [add("A"), add("B"), Command::Undo] {
        own.dispatch(&command).expect("an edit");
    }
    let mut copy = own.without_history();
    assert_eq!((copy.undo_depth(), copy.redo_depth()), (0, 0));
    assert_eq!(copy.position(), own.position());
    for session in [&mut own, &mut copy] {
        session.dispatch(&add("C")).expect("an edit");
    }
    assert_eq!(copy.project(), own.project());
    assert_eq!(copy.position(), own.position());
    assert_eq!((copy.undo_depth(), own.undo_depth()), (1, 2));
}
