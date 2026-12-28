//! ディレイとリバーブが、エンジンの中でどう振る舞うか (`docs/architecture.md`「ディレイとリバーブ」)。
//! 音そのもの (間隔、残響時間、響きの質) は `src/chain/{delay,reverb}.rs` のテストが見る。

#![cfg(test)]

use aoto_core::{
    Command, DelayMode, DelaySync, DeviceKind, Generation, LaunchQuantize, LfoRate, LfoShape,
    ParamId, ParamValue, Session, SongPosition, MAX_HISTORY_DEVICES,
};
use aoto_engine::plan::{Crowded, Planner, RenderPlan};
use aoto_engine::{render_offline, Engine};

const RATE: u32 = 48_000;
/// 発音の余韻と、つなぐ時間 (どちらも 5 ms)。
const SWITCH: usize = 240;
/// 120 BPM の 8 分音符。
const EIGHTH: usize = 12_000;

fn edited(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

fn name() -> String {
    "x".to_owned()
}

fn set(track: usize, device: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: track.into(),
        device: device.into(),
        param,
        value: value.into(),
    }
}

fn insert(track: usize, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    }
}

fn remove(track: usize, device: usize) -> Command {
    Command::DeviceRemove {
        track: track.into(),
        device: device.into(),
    }
}

fn bypass(track: usize, device: usize, bypassed: bool) -> Command {
    Command::DeviceSetBypass {
        track: track.into(),
        device: device.into(),
        bypassed,
    }
}

fn send(track: usize, pre: bool) -> [Command; 2] {
    let (track, to) = (track.into(), 3.into());
    [
        Command::SendSet {
            track,
            to,
            level_db: 0.0,
        },
        Command::SendSetPre { track, to, pre },
    ]
}

/// 音源だけのトラック 2 本。頭に短い音 (0.1 拍 = 2,400 フレーム) が 1 つ鳴り、クリップは 8 拍続く。起動してある。
fn plucks() -> Session {
    let mut commands = vec![
        Command::SceneAdd { name: name() },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        Command::TempoSet { bpm: 120.0 },
    ];
    for track in [1usize, 2] {
        commands.push(Command::TrackAdd { name: name() });
        commands.extend((0..4).map(|_| remove(track, 2)));
        commands.push(Command::ClipSet {
            track: track.into(),
            scene: 1.into(),
            name: name(),
        });
        commands.push(Command::ClipSetLength {
            track: track.into(),
            scene: 1.into(),
            beats: 8.0,
        });
        commands.push(Command::NoteAdd {
            track: track.into(),
            scene: 1.into(),
            pitch: 57 + 7 * u8::try_from(track).expect("few"),
            start: 0.0,
            length: 0.1,
            velocity: 100,
        });
    }
    commands.push(Command::SceneLaunch { scene: 1.into() });
    edited(&Session::default(), &commands)
}

/// トラック 1 の、やまびこだけの (元の音を混ぜない) ディレイ。
fn echo(feedback: f32) -> Session {
    edited(
        &plucks(),
        &[
            Command::TrackRemove { track: 2.into() },
            insert(1, 2, DeviceKind::Delay),
            set(1, 2, ParamId::DelayMix, 1.0),
            set(1, 2, ParamId::DelayFeedback, feedback),
            set(1, 2, ParamId::DelayLowCutHz, 20.0),
            set(1, 2, ParamId::DelayHighCutHz, 20_000.0),
        ],
    )
}

/// アプリと同じに、1 つの [`Planner`] で続けて作った計画を鳴らすもの。
struct Player {
    engine: Engine,
    planner: Planner,
}

impl Player {
    fn new() -> Self {
        Self {
            engine: Engine::new(RATE),
            planner: Planner::new(RATE),
        }
    }

    fn plan(&mut self, session: &Session) -> RenderPlan {
        self.planner
            .plan(Generation::FIRST, session.project(), session.runtime())
            .expect("room")
    }

    fn hear(&mut self, session: &Session, frames: usize) -> Vec<f32> {
        let plan = self.plan(session);
        let mut out = vec![0.0f32; frames * 2];
        self.engine.render(&plan, &mut out);
        out
    }
}

/// `steps` を続けて鳴らした音。
fn play(steps: &[(&Session, usize)]) -> Vec<f32> {
    let mut player = Player::new();
    let each = steps.iter();
    each.flat_map(|(session, frames)| player.hear(session, *frames))
        .collect()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

/// 隣のフレームとの差の、いちばん大きいもの。
fn step(samples: &[f32]) -> f32 {
    let pairs = samples.iter().zip(samples.iter().skip(2));
    pairs.fold(0.0, |most, (a, b)| most.max((a - b).abs()))
}

/// `from` フレームめから `frames` フレームの大きさ。
fn at(heard: &[f32], from: usize, frames: usize) -> f32 {
    peak(&heard[from * 2..(from + frames) * 2])
}

/// 止めても、やまびこは同じ間隔で鳴り続け、間 (無音) では切れず、聞こえなくなってから終わる。終わったあとの仕事は 0。
#[test]
fn echoes_go_on_after_a_stop_across_the_silence_between_them() {
    let playing = echo(0.5);
    for stop in [
        Command::TransportStop,
        Command::TrackStopNow { track: 1.into() },
    ] {
        let stopped = edited(&playing, &[stop]);
        let mut player = Player::new();
        let mut heard = player.hear(&playing, 3_000);
        heard.extend(player.hear(&stopped, 40 * EIGHTH));
        let first = at(&heard, EIGHTH, 3_000);
        assert!(first > 0.1);
        for turn in 2..8i16 {
            let from = usize::try_from(turn).expect("positive") * EIGHTH;
            let before = at(&heard, from - 4_000, 3_900);
            assert!(before < 1e-7, "{turn} つめの前は無音のはず ({before:e})");
            let level = at(&heard, from, 3_000);
            let expected = first * 0.5f32.powi(i32::from(turn) - 1);
            assert!(
                level > expected * 0.7 && level <= expected * 1.5,
                "{turn}: {level} / {expected}"
            );
        }
        // -140 dB まで。24 回めくらいで聞こえなくなり、そこからいちばん長い読みどころのぶん待つ。
        player.hear(&stopped, 100);
        assert_eq!(player.engine.work().mixed_frames, 0, "まだ通しています");
    }
}

/// 鳴り続ける設定 (100 % 以上) でも、止めれば、上限 (30 秒) で消える。
#[test]
fn self_oscillation_ends_at_the_tail_limit() {
    let playing = echo(1.2);
    let stopped = edited(&playing, &[Command::TransportStop]);
    let mut player = Player::new();
    player.hear(&playing, 3_000);
    let second = RATE as usize;
    let heard = player.hear(&stopped, 32 * second);
    assert!(at(&heard, 29 * second, second) > 0.2);
    assert_eq!(at(&heard, 31 * second, second), 0.0);
}

/// 間隔は、曲の位置に依らない: 頭出しをしても、ループが折り返しても、残っているやまびこは、同じところで鳴る。
#[test]
fn a_seek_or_a_loop_does_not_move_the_echoes() {
    let playing = echo(0.8);
    // 音のない 4 拍めへ。鳴らし直さない。
    let sought = edited(
        &playing,
        &[Command::TransportSeek {
            position: SongPosition::Beats(4.0),
        }],
    );
    // 頭出しの前後とも、鳴っているのはやまびこだけ。
    let kept = play(&[(&playing, 20_000), (&playing, 60_000)]);
    let moved = play(&[(&playing, 20_000), (&sought, 60_000)]);
    assert!(at(&kept, 24_000, 3_000) > 0.1);
    assert!(moved == kept, "頭出しで、やまびこが変わりました");

    // 1 拍めから 2 拍めを繰り返す: 音は鳴らないところ。
    let looped = edited(
        &playing,
        &[
            Command::LoopSet {
                start: SongPosition::Beats(1.0),
                end: SongPosition::Beats(2.0),
            },
            Command::LoopSetEnabled { enabled: true },
        ],
    );
    let around = play(&[(&playing, 20_000), (&looped, 60_000)]);
    assert!(around == kept, "ループで、やまびこが変わりました");
}

/// テンポを変えると、拍に合わせたディレイの間隔も変わる。次のやまびこは新しい間隔で鳴り、途中で音は飛ばない。
/// ミリ秒の間隔は変わらない。
#[test]
fn a_tempo_change_moves_a_synced_echo_and_not_a_free_one() {
    let synced = echo(0.0);
    let free = edited(
        &synced,
        &[
            set(1, 2, ParamId::DelaySync, DelaySync::Free),
            set(1, 2, ParamId::DelayTimeMs, 250.0),
        ],
    );
    for (session, expected) in [(synced, EIGHTH / 2), (free, EIGHTH)] {
        let fast = edited(&session, &[Command::TempoSet { bpm: 240.0 }]);
        let heard = play(&[(&session, 3_000), (&fast, 20_000)]);
        let first = heard.iter().position(|x| x.abs() > 1e-3).expect("an echo") / 2;
        assert!(
            (expected..expected + 20).contains(&first),
            "{first} / {expected}"
        );
    }
}

/// 鳴っている途中で間隔を変えても、音は飛ばない。どの大きさのブロックで、何度動かしても。
#[test]
fn moving_the_time_while_sounding_does_not_step() {
    let mut commands = vec![
        Command::NotesClear {
            track: 1.into(),
            scene: 1.into(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 33,
            start: 0.0,
            length: 8.0,
            velocity: 100,
        },
        // 鋸波の段差を丸めておく。
        insert(1, 2, DeviceKind::Filter),
        set(1, 2, ParamId::Filter, aoto_core::Filter::Lowpass),
        set(1, 2, ParamId::CutoffHz, 200.0),
        set(1, 3, ParamId::DelaySync, DelaySync::Free),
        set(1, 3, ParamId::DelayTimeMs, 100.0),
    ];
    for kind in [DeviceKind::Delay, DeviceKind::Reverb, DeviceKind::Chorus] {
        if kind == DeviceKind::Reverb {
            commands.extend([
                remove(1, 3),
                insert(1, 3, kind),
                set(1, 3, ParamId::ReverbMix, 1.0),
            ]);
        }
        if kind == DeviceKind::Chorus {
            commands.extend([
                remove(1, 3),
                insert(1, 3, kind),
                set(1, 3, ParamId::ChorusMix, 1.0),
            ]);
        }
        let base = edited(&echo(0.6), &commands);
        let steady = step(&play(&[(&base, 40_000)])[20_000..]);
        let mut player = Player::new();
        player.hear(&base, 20_000);
        for turn in 0..60u16 {
            let share = f32::from(turn * 37 % 60) / 60.0;
            let moved = match kind {
                DeviceKind::Delay => vec![
                    set(1, 3, ParamId::DelayTimeMs, 1.0 + 300.0 * share),
                    set(1, 3, ParamId::DelayOffsetMs, 50.0 - 100.0 * share),
                ],
                DeviceKind::Chorus => vec![
                    set(1, 3, ParamId::ChorusRateHz, 0.01 + 5.0 * share),
                    set(1, 3, ParamId::ChorusDepthMs, 10.0 * share),
                    set(1, 3, ParamId::ChorusSpread, 1.0 - share),
                    set(1, 3, ParamId::ChorusVoices, f32::from(1 + turn % 4)),
                ],
                _ => vec![
                    set(1, 3, ParamId::ReverbSize, share),
                    set(1, 3, ParamId::ReverbPreDelayMs, 250.0 * share),
                    set(1, 3, ParamId::ReverbDecayS, 0.1 + 5.0 * share),
                ],
            };
            let heard = player.hear(&edited(&base, &moved), 200 + 23 * usize::from(turn));
            let most = step(&heard);
            assert!(
                most < steady * 2.0,
                "{kind:?} {turn}: {most} (ふだんは {steady})"
            );
        }
    }
}

/// バイパスし終わったら、履歴を捨てる: 戻しても、前に入れた音は出てこない。バイパスの途中で戻せば、続く。
#[test]
fn a_bypass_throws_the_history_away() {
    // 音は 2,400 フレームほどで止まる。コーラスの余韻は、そこから 14 ms しかない。
    for (kind, heard) in [
        (DeviceKind::Delay, 3_000),
        (DeviceKind::Reverb, 3_000),
        (DeviceKind::Chorus, 2_700),
    ] {
        let on = edited(
            &plucks(),
            &[Command::TrackRemove { track: 2.into() }, insert(1, 2, kind)],
        );
        let off = edited(&on, &[bypass(1, 2, true)]);
        let back = play(&[(&on, heard), (&off, SWITCH + 1), (&on, 40_000)]);
        assert_eq!(peak(&back[(heard + SWITCH) * 2..]), 0.0, "{kind:?}");
        let short = play(&[(&on, heard), (&off, SWITCH / 2), (&on, 40_000)]);
        assert!(peak(&short[(heard + SWITCH) * 2..]) > 1e-2, "{kind:?}");
    }
}

/// 残響への送り元を、響きの途中で止める・ミュートする・ほかをソロにする。もう入れた音の響き (1 つめのノート) は、どれでも最後まで
/// 鳴る。そのあとの音 (2 つめのノート) が新しく入るかは、操作と、センドの位置で決まる: pre のセンドは、送り元のミュートのあとも送る。
#[test]
fn a_reverb_on_a_return_keeps_its_tail_and_takes_only_what_is_still_sent() {
    let mute = |track: usize| Command::TrackSetMute {
        track: track.into(),
        muted: true,
    };
    let solo = |track: usize| Command::TrackSetSolo {
        track: track.into(),
        soloed: true,
    };
    let second = Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 71,
        start: 0.25,
        length: 0.1,
        velocity: 127,
    };
    for pre in [false, true] {
        let mut commands = vec![
            Command::ReturnAdd { name: name() },
            insert(3, 1, DeviceKind::Reverb),
            set(3, 1, ParamId::ReverbMix, 1.0),
            Command::TrackStopNow { track: 2.into() },
        ];
        commands.extend(send(1, pre));
        let one = edited(&plucks(), &commands);
        let two = edited(&one, std::slice::from_ref(&second));
        // 1 つめのノートが鳴り終わり、2 つめ (6,000 フレーム) が鳴る前に、操作する。
        let after = |base: &Session, command: &[Command]| {
            let heard = play(&[(base, 3_000), (&edited(base, command), 60_000)]);
            heard[2 * 3_300..].to_vec()
        };
        let gap = |a: &[f32], b: &[f32]| {
            let both = a.iter().zip(b);
            both.fold(0.0f32, |most, (a, b)| most.max((a - b).abs()))
        };
        let tail = after(&one, &[]);
        assert!(peak(&tail) > 0.02, "前提: 響いている");
        for (what, command, sends) in [
            ("stop", Command::TrackStopNow { track: 1.into() }, false),
            ("mute", mute(1), pre),
            ("solo another", solo(2), false),
            ("mute another", mute(2), true),
        ] {
            let command = [command];
            let kept = after(&one, &command);
            assert!(
                gap(&kept, &tail) < 1e-6,
                "{what}, pre {pre}: 響きが変わりました"
            );
            let new = gap(&after(&two, &command), &kept);
            if sends {
                assert!(
                    new > 0.02,
                    "{what}, pre {pre}: 新しい音が入りません ({new})"
                );
            } else {
                assert!(
                    new < 1e-6,
                    "{what}, pre {pre}: 新しい音が入りました ({new})"
                );
            }
        }
        // リターンそのものをミュートすれば、響きも消える。
        assert_eq!(peak(&after(&one, &[mute(3)])), 0.0);
    }
}

/// 消して、つなぎ終える (5 ms) 前に Undo しても、消したことがエンジンに届かなくても、前の音は戻らない: 消えたものは自分の履歴の
/// まま消え、戻ったものは空から始まる。トラック・グループ・リターンのどこにあっても、デバイスだけを消しても、トラックごと消しても。
#[test]
fn undoing_a_deletion_never_brings_the_old_echoes_back() {
    for kind in [DeviceKind::Delay, DeviceKind::Reverb] {
        // トラック 1 → グループ 3、センド → リターン 4。
        for place in [1usize, 3, 4] {
            let position = if place == 1 { 2 } else { 1 };
            let base = edited(
                &plucks(),
                &[
                    Command::TrackStopNow { track: 2.into() },
                    Command::GroupAdd { name: name() },
                    Command::ReturnAdd { name: name() },
                    Command::TrackSetOutput {
                        track: 1.into(),
                        group: Some(3.into()),
                    },
                    Command::SendSet {
                        track: 1.into(),
                        to: 4.into(),
                        level_db: 0.0,
                    },
                    insert(place, position, kind),
                    set(place, position, ParamId::DelayMix, 1.0),
                    set(place, position, ParamId::ReverbMix, 1.0),
                    set(place, position, ParamId::ReverbPreDelayMs, 200.0),
                ]
                .into_iter()
                .filter(|command| match command {
                    Command::DeviceSetParam { param, .. } => param.descriptor().device == kind,
                    _ => true,
                })
                .collect::<Vec<_>>(),
            );
            // 音の途中 (鳴っているものが、つなぐ間の履歴に入る) でも、鳴り終わったあとでも。
            for heard in [3_000usize, 13_000] {
                let kept = play(&[(&base, heard), (&base, 40_000)]);
                assert!(at(&kept, heard + 400, 39_000) > 0.02, "前提: 響いている");
                for delete in [
                    remove(place, position),
                    Command::TrackRemove {
                        track: place.into(),
                    },
                ] {
                    let gone = edited(&base, &[delete]);
                    let back = edited(&gone, &[Command::Undo]);
                    assert_eq!(base.project(), back.project());
                    for away in [0usize, 1, 128, 239, 240, 1_000] {
                        // 0 は、消した計画が 1 度も届かないとき。
                        let mut steps = vec![(&base, heard), (&back, 40_000)];
                        if away > 0 {
                            steps.insert(1, (&gone, away));
                        }
                        let after = play(&steps);
                        let from = heard + away + 300;
                        let left = at(&after, from, 39_000);
                        assert!(left < 1e-6, "{kind:?} {place} {heard} {away}: {left}");
                    }
                }
            }
            // 中身が同じ計画をもう 1 度送っても、何も失わない。
            let mut twice = play(&[(&base, 3_000), (&base, 1)]);
            twice.truncate(6_000);
            let mut player = Player::new();
            let mut heard = player.hear(&base, 3_000);
            heard.extend(player.hear(&base.clone(), 40_000));
            assert_eq!(heard, play(&[(&base, 43_000)]));
        }
    }
}

/// つなぐ途中で何度も消しては戻し、消えかけのものがいくつ並んでいても、同じ計画をもう 1 度送ったところで、音は 1 ビットも変わらない。
#[test]
fn an_equal_plan_sent_again_does_not_reorder_what_is_leaving() {
    let base = edited(
        &plucks(),
        &[
            insert(1, 2, DeviceKind::Drive),
            set(1, 2, ParamId::DriveDb, 24.0),
            insert(1, 3, DeviceKind::Crush),
            set(1, 3, ParamId::CrushBits, 3.0),
            insert(1, 4, DeviceKind::Delay),
            set(1, 4, ParamId::DelayTimeMs, 5.0),
            set(1, 4, ParamId::DelaySync, DelaySync::Free),
        ],
    );
    for device in [2usize, 3, 4] {
        let again = [remove(1, device), Command::Undo];
        let once = edited(&base, &again);
        let twice = edited(&once, &again);
        let steps = [(&base, 700), (&once, 30), (&twice, 400)];
        let whole = play(&steps);
        assert!(at(&whole, 740, 380) > 0.05, "前提: 鳴っている");
        let cut = play(&[
            steps[0],
            (&once, 10),
            (&once, 20),
            (&twice, 1),
            (&twice, 99),
            (&twice, 300),
        ]);
        assert_eq!(cut, whole, "{device}");
    }
}

/// 消えて戻ったデバイスは、前のものと置き場を分け合わない: 前のものがつなぎ終えるまで、どちらも同じところに書かない。
#[test]
fn a_device_that_came_back_has_a_history_of_its_own() {
    for kind in [DeviceKind::Delay, DeviceKind::Reverb, DeviceKind::Chorus] {
        let base = edited(&plucks(), &[insert(1, 2, kind)]);
        let back = edited(&base, &[remove(1, 2), Command::Undo]);
        let again = edited(&back, &[Command::Redo, Command::Undo]);
        let mut player = Player::new();
        let before = player.plan(&base);
        let one = player.planner.history_bytes();
        let returned = player.plan(&back);
        assert_eq!(player.planner.history_bytes(), 2 * one);
        let twice = player.plan(&again);
        assert_eq!(player.planner.history_bytes(), 3 * one);
        drop((before, returned));
        let same = player.plan(&again);
        assert_eq!(player.planner.history_bytes(), one);
        drop((twice, same));
    }
}

/// 帰還が 100 % の手前・ちょうど・超えたところで、両側のフィルターと間隔を動かし続けたあと: 言った上限 (30 秒) まで、または
/// 消えるまで、大きさは、+6 dB と入れた音の和を超えない。100 % を超えていれば、途切れもしない。
#[test]
fn moving_everything_near_full_feedback_stays_bounded_for_many_rounds() {
    for feedback in [0.99f32, 1.0, 1.2] {
        // 動かしているあいだ、鳴り続ける音。
        let long = Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 45,
            start: 0.2,
            length: 2.6,
            velocity: 100,
        };
        let base = edited(&echo(feedback), &[long]);
        let mut player = Player::new();
        player.hear(&base, 4_000);
        for turn in 0..40u16 {
            let share = f32::from(turn * 17 % 40) / 40.0;
            let moved = edited(
                &base,
                &[
                    set(1, 2, ParamId::DelaySync, DelaySync::Free),
                    set(1, 2, ParamId::DelayTimeMs, 20.0 + 100.0 * share),
                    set(1, 2, ParamId::DelayLowCutHz, 20.0 + 100.0 * share),
                    set(1, 2, ParamId::DelayHighCutHz, 20_000.0 - 12_000.0 * share),
                ],
            );
            assert!(peak(&player.hear(&moved, 1_500)) < 2.5);
        }
        let mut most = Vec::new();
        for _ in 0..20 {
            most.push(peak(&player.hear(&base, EIGHTH)));
        }
        assert!(most.iter().all(|peak| *peak < 2.5), "{most:?}");
        if feedback > 1.0 {
            assert!(most.iter().all(|peak| *peak > 1e-3), "{most:?}");
        }
    }
}

/// リターンにもグループにも置ける。
#[test]
fn the_echoes_work_on_returns_and_groups() {
    let grouped = edited(
        &plucks(),
        &[
            Command::GroupAdd { name: name() },
            Command::TrackSetOutput {
                track: 1.into(),
                group: Some(3.into()),
            },
            Command::TrackSetMute {
                track: 2.into(),
                muted: true,
            },
            insert(3, 1, DeviceKind::Delay),
            set(3, 1, ParamId::DelayMix, 1.0),
            set(3, 1, ParamId::DelayMode, DelayMode::PingPong),
        ],
    );
    let heard = play(&[(&grouped, 3 * EIGHTH)]);
    let side = |side: usize, from: usize| {
        let frames = heard[from * 2..(from + 3_000) * 2].iter();
        frames
            .skip(side)
            .step_by(2)
            .fold(0.0f32, |most, x| most.max(x.abs()))
    };
    assert!(side(0, EIGHTH) > 0.05 && side(1, EIGHTH) == 0.0);
    assert!(side(1, 2 * EIGHTH) > 0.02 && side(0, 2 * EIGHTH) == 0.0);
}

/// 書き出しは、頼んだ長さちょうど。同じ入力からは、同じ音。
#[test]
fn an_export_has_the_length_asked_for_and_is_repeatable() {
    let session = edited(&echo(0.9), &[insert(1, 3, DeviceKind::Reverb)]);
    let render = |frames| render_offline(session.project(), session.runtime(), RATE, frames);
    let (short, long) = (render(30_000), render(60_000));
    assert_eq!(short.len(), 60_000);
    assert_eq!(short[..], long[..60_000]);
    assert!(peak(&short[59_000..]) > 1e-3, "響きの途中で切れる");
}

/// 音の大きさを変えないデバイスを挟んで、長い履歴を持つデバイスを動かしても、音は 1 ビットも変わらない: 前の並びは、
/// 分かれる前の音を同じ置き場から、分かれたあとの音を別の場所から読む。つなぐ途中で何度動かしても、置き場が前の計画と違っても。
#[test]
fn moving_past_a_neutral_device_changes_nothing() {
    let base = edited(
        &plucks(),
        &[
            Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch: 40,
                start: 0.1,
                length: 4.0,
                velocity: 90,
            },
            insert(1, 2, DeviceKind::Delay),
            // 分かれたあとの音も、つなぐあいだに読む。
            set(1, 2, ParamId::DelaySync, DelaySync::Free),
            set(1, 2, ParamId::DelayTimeMs, 1.0),
            set(1, 2, ParamId::DelayFeedback, 0.9),
            insert(1, 3, DeviceKind::Reverb),
            set(1, 3, ParamId::ReverbSize, 0.0),
            insert(1, 4, DeviceKind::Gain),
        ],
    );
    neutral_moves_change_nothing(&base);
    let sways = [
        remove(1, 3),
        insert(1, 3, DeviceKind::Chorus),
        set(1, 3, ParamId::ChorusRateHz, 5.0),
        set(1, 3, ParamId::ChorusDepthMs, 10.0),
        set(1, 3, ParamId::ChorusVoices, 4.0),
        set(1, 3, ParamId::ChorusMix, 1.0),
    ];
    neutral_moves_change_nothing(&edited(&base, &sways));
}

fn neutral_moves_change_nothing(base: &Session) {
    let shift = |device: usize, position: usize| Command::DeviceMove {
        track: 1.into(),
        device: device.into(),
        position,
        chain: None,
    };
    let front = edited(base, &[shift(4, 2)]);
    let middle = edited(base, &[shift(4, 3)]);
    for gaps in [[3_000, 5, 5, 5, 5], [900, 100, 64, 239, 1], [30; 5]] {
        let orders = [&front, &middle, base, &front, base];
        let mut steps = vec![(base, 9_000)];
        steps.extend(orders.into_iter().zip(gaps));
        steps.push((&middle, 20_000));
        let heard = play(&steps);
        let still = play(&[(base, heard.len() / 2)]);
        // 同じ音どうしをつなぐ計算の丸めだけが残る。
        let most = heard.iter().zip(&still).map(|(a, b)| (a - b).abs());
        let most = most.fold(0.0, f32::max);
        assert!(most < 1e-6, "{gaps:?}: {most}");

        let mut engine = Engine::new(RATE);
        let mut apart = Vec::new();
        for (session, frames) in &steps {
            let mut out = vec![0.0; frames * 2];
            let plan = RenderPlan::new(
                Generation::FIRST,
                session.project(),
                session.runtime(),
                RATE,
            );
            engine.render(&plan, &mut out);
            apart.extend(out);
        }
        assert!(apart == heard, "置き場が違うと、音が変わりました");
    }
}

/// 止めて、余韻まで消えてから鳴らし直したコーラスは、1 度も鳴らしていないのと 1 ビットも違わない。前の音が残っているうちに
/// (止めて 1 フレームでも) 鳴らし直しても、揺れは頭から始まり、前の音がどれだけ続いていたかは、残っている音のほかには出ない。
#[test]
fn a_chorus_sways_from_the_same_place_every_time_it_is_launched() {
    let base = edited(
        &plucks(),
        &[
            Command::TrackRemove { track: 2.into() },
            Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch: 45,
                start: 0.1,
                length: 7.0,
                velocity: 90,
            },
            insert(1, 2, DeviceKind::Chorus),
            set(1, 2, ParamId::ChorusRateHz, 3.0),
            set(1, 2, ParamId::ChorusDepthMs, 8.0),
            set(1, 2, ParamId::ChorusMix, 1.0),
        ],
    );
    let stopped = edited(&base, &[Command::TrackStopNow { track: 1.into() }]);
    let again = edited(&stopped, &[Command::SceneLaunch { scene: 1.into() }]);
    let first = play(&[(&base, 20_000)]);
    for heard in [7_001usize, 10_000] {
        // 発音の余韻 (240 フレーム) の途中で鳴らし直しても、チェーンの余韻だけになってからでも。
        let soon = [1usize, 100, 239, 240, 241, 400].map(|rest| (rest, 2_000usize));
        for (rest, from) in soon.into_iter().chain([(30_000, 0)]) {
            let steps = [(&base, heard), (&stopped, rest), (&again, 20_000)];
            let second = play(&steps).split_off((heard + rest) * 2);
            let apart = second[from * 2..].iter().zip(&first[from * 2..]);
            let most = apart.map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
            // 発音の余韻が通っていたフィルターには、丸めの違いだけが残る (-140 dB)。
            let rounding = if rest < 240 { 1e-7 } else { 0.0 };
            assert!(most <= rounding, "{heard} {rest}: {most}");
        }
    }
}

/// 鳴りっぱなしの音 1 つの曲 (45 番、8 拍)。
fn drone() -> Session {
    let note = Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 45,
        start: 0.1,
        length: 7.0,
        velocity: 90,
    };
    edited(&plucks(), &[Command::TrackRemove { track: 2.into() }, note])
}

fn envelope(param: &str, points: &str) -> Command {
    let points = points.split_whitespace();
    Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: format!("device_param/2/{param}").parse().expect("target"),
        points: points.map(|x| x.parse().expect("point")).collect(),
    }
}

/// 鳴っているトラックに挿したコーラスも、消してから取り消しで戻したものも、読むところまで音が溜まるまでは、元の音のまま:
/// 途切れず、あとから飛び出さない。挿したときから値がエンベロープで動いていても同じ。
#[test]
fn a_chorus_put_into_a_sounding_track_waits_for_something_to_read() {
    let filled = 22 * RATE as usize / 1_000;
    for steps in [
        &[][..],
        &[envelope("chorus_depth_ms", "0:1:linear 4:6:linear")],
    ] {
        let dry = drone();
        let mut on = edited(
            &dry,
            &[
                insert(1, 2, DeviceKind::Chorus),
                set(1, 2, ParamId::ChorusMix, 1.0),
                set(1, 2, ParamId::ChorusDryBelowHz, 0.0),
            ],
        );
        on = edited(&on, steps);
        let off = edited(&on, &[remove(1, 2)]);
        let back = edited(&off, &[Command::Undo]);
        for (heard, from) in [
            (play(&[(&dry, 9_000), (&on, 9_000)]), 9_000),
            (play(&[(&on, 6_000), (&off, 3_000), (&back, 9_000)]), 9_000),
        ] {
            let plain = play(&[(&dry, 18_000)]);
            assert_eq!(
                heard[from * 2..][..filled * 2],
                plain[from * 2..][..filled * 2]
            );
            assert_ne!(
                heard[from * 2 + filled * 4..],
                plain[from * 2 + filled * 4..]
            );
            let (moved, own) = (step(&heard[from * 2..]), step(&plain[from * 2..]));
            assert!(moved < own * 1.5, "{moved} / {own}");
        }
    }
}

/// 値を動かしているのがつまみでも、線や LFO でも、起動の頭から同じ音: 値の決まり方は、聞き逃した音があるかどうかと関わらない。
#[test]
fn a_driven_chorus_starts_like_one_set_by_hand() {
    let square = |target: &str| {
        let (track, lfo) = (1.into(), 1.into());
        [
            Command::LfoAdd {
                track,
                shape: LfoShape::Square,
                rate: LfoRate::Beats(8.0),
            },
            Command::LfoSetDepth {
                track,
                lfo,
                target: target.parse().expect("target"),
                depth: 0.5,
            },
        ]
    };
    for (param, name, knob, value) in [
        (ParamId::ChorusRateHz, "chorus_rate_hz", 0.8, 3.0),
        (ParamId::ChorusDepthMs, "chorus_depth_ms", 1.0, 6.0),
        (ParamId::ChorusMix, "chorus_mix", 0.5, 1.0),
        (
            ParamId::ChorusDryBelowHz,
            "chorus_dry_below_hz",
            150.0,
            60.0,
        ),
    ] {
        let mix = set(1, 2, ParamId::ChorusMix, 1.0);
        let base = edited(&drone(), &[insert(1, 2, DeviceKind::Chorus), mix]);
        let hand = edited(&base, &[set(1, 2, param, value)]);
        let line = [
            set(1, 2, param, knob),
            envelope(name, &format!("0:{value}:hold")),
        ];
        let driven = edited(&base, &line);
        assert!(
            play(&[(&hand, 6_000)]) == play(&[(&driven, 6_000)]),
            "{name}"
        );
    }
    // 四角の LFO は、はじめの半周、つまみを深さのぶん上げたところにいる。
    let base = edited(
        &drone(),
        &[
            insert(1, 2, DeviceKind::Chorus),
            set(1, 2, ParamId::ChorusMix, 1.0),
            set(1, 2, ParamId::ChorusDepthMs, 1.0),
        ],
    );
    let hand = edited(&base, &[set(1, 2, ParamId::ChorusDepthMs, 6.0)]);
    let driven = edited(&base, &square("device_param/2/chorus_depth_ms"));
    let (hand, driven) = (play(&[(&hand, 6_000)]), play(&[(&driven, 6_000)]));
    assert!(hand == driven, "LFO で動かすと、起動の音が変わります");
}

/// 鳴っている途中でバイパスして止め、余韻が終わってからバイパスを解いたコーラスは、次の起動で待たない: 聞き逃した音は、もう過ぎた。
#[test]
fn a_chorus_bypassed_before_the_silence_does_not_wait_after_it() {
    let insert = [
        insert(1, 2, DeviceKind::Chorus),
        set(1, 2, ParamId::ChorusMix, 1.0),
    ];
    let on = edited(&drone(), &insert);
    let off = edited(&on, &[bypass(1, 2, true)]);
    let stop = edited(&off, &[Command::TrackStopNow { track: 1.into() }]);
    let ready = edited(&stop, &[bypass(1, 2, false)]);
    let again = edited(&ready, &[Command::SceneLaunch { scene: 1.into() }]);
    let steps = [(&on, 6_000), (&off, 3_000), (&stop, 9_000), (&again, 6_000)];
    let second = play(&steps).split_off(18_000 * 2);
    let first = play(&[(&on, 6_000)]);
    assert!(second == first, "無音のあとの起動で、待っています");
}

/// 声の数は、エンベロープで段に動かしても、つまみで動かしたのと同じ速さ (20 ms) で出入りする。値は整数のまま。
#[test]
fn a_voice_comes_in_as_slowly_by_an_envelope_as_by_hand() {
    let base = edited(
        &drone(),
        &[
            insert(1, 2, DeviceKind::Chorus),
            set(1, 2, ParamId::ChorusMix, 1.0),
            set(1, 2, ParamId::ChorusVoices, 1.0),
        ],
    );
    // 0.5 拍 = 12,000 フレーム。
    let from = 12_000;
    let by_hand = edited(&base, &[set(1, 2, ParamId::ChorusVoices, 4.0)]);
    let by_hand = play(&[(&base, from), (&by_hand, 6_000)]);
    let driven = edited(&base, &[envelope("chorus_voices", "0:1:hold 0.5:4:hold")]);
    let driven = play(&[(&driven, from + 6_000)]);
    let apart = by_hand.iter().zip(&driven);
    let apart = apart.map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
    assert!(apart < 1e-3, "{apart}");
    let kept = play(&[(&base, from + 6_000)]);
    assert_ne!(kept[from * 2 + 200..], driven[from * 2 + 200..]);
}

/// 長い履歴は、デバイスに 1 つだけ: 計画をいくつ作っても、生きているかぎり増えず、最後の計画と一緒に解放される。
#[test]
fn a_history_is_allocated_once_per_device_however_many_plans_are_alive() {
    let session = edited(
        &plucks(),
        &[
            insert(1, 2, DeviceKind::Delay),
            insert(2, 2, DeviceKind::Reverb),
        ],
    );
    for (rate, most) in [(48_000, 2_600_000), (192_000, 10_100_000)] {
        let mut planner = Planner::new(rate);
        let mut plan = |session: &Session| {
            let plan = planner
                .plan(Generation::FIRST, session.project(), session.runtime())
                .expect("room");
            (plan, planner.history_bytes())
        };
        let (first, bytes) = plan(&session);
        println!("{rate} Hz: ディレイとリバーブ 1 つずつで {bytes} バイト");
        assert!((most / 2..most).contains(&bytes), "{bytes}");
        let plans: Vec<_> = (0..17).map(|_| plan(&session)).collect();
        assert!(plans.iter().all(|(_, now)| *now == bytes));
        // 片方を消した計画だけが残れば、その履歴だけが残る。
        let without = plan(&edited(&session, &[remove(1, 2)]));
        assert_eq!(without.1, bytes, "前の計画が、まだ持っている");
        drop((first, plans));
        let after = plan(&edited(&session, &[remove(1, 2)]));
        assert!(after.1 < bytes && after.1 > 0);
        drop((without, after));
        assert_eq!(planner.history_bytes(), 0);
    }
}

/// 生きている計画が持つ履歴には、上限がある: 続けて消して足しても、ほかの文書に替えても、2 つのプロジェクトぶんを超える計画は、
/// 確保する前に断る。前の計画を解放すれば、作れる。いまと同じデバイスの計画は、いつでも作れる。
#[test]
fn the_histories_of_every_plan_still_alive_are_bounded() {
    let full = |kind| {
        let mut commands = vec![Command::TrackAdd { name: name() }; 10];
        commands.extend((0..MAX_HISTORY_DEVICES).map(|n| insert(n % 10 + 1, 2, kind)));
        edited(&Session::default(), &commands)
    };
    let first = full(DeviceKind::Delay);
    let mut planner = Planner::new(8_000);
    let mut plan = |generation, session: &Session| {
        let plan = planner.plan(generation, session.project(), session.runtime());
        (plan, planner.history_bytes())
    };
    let (one, single) = plan(Generation::FIRST, &first);
    let mut alive = vec![one.expect("room")];
    // 別の文書の、同じ ID のデバイスは、別の履歴を持つ。
    let (two, double) = plan(Generation::FIRST.next(), &first);
    alive.push(two.expect("room"));
    assert_eq!(double, 2 * single);
    let mut session = first.clone();
    for round in 0..20usize {
        session = edited(&session, &[remove(1, 2), insert(1, 2, DeviceKind::Delay)]);
        let (refused, bytes) = plan(Generation::FIRST, &session);
        assert_eq!(refused.err(), Some(Crowded), "{round}");
        assert_eq!(bytes, double, "断ったのに、確保しました");
        let (same, bytes) = plan(Generation::FIRST, &first);
        assert_eq!((same.is_ok(), bytes), (true, double));
    }
    alive.remove(0);
    let (made, bytes) = plan(Generation::FIRST, &session);
    assert!(made.is_ok() && bytes <= double);
    drop(alive);
}

/// 上限いっぱいの履歴の大きさ (`docs/architecture.md` の表)。
#[test]
fn a_full_project_of_histories_fits_the_documented_budget() {
    for kind in [DeviceKind::Delay, DeviceKind::Reverb, DeviceKind::Chorus] {
        let mut commands = vec![Command::TrackAdd { name: name() }; 10];
        commands.extend((0..MAX_HISTORY_DEVICES).map(|n| insert(n % 10 + 1, 2, kind)));
        // 上限ちょうどまで入り、もう 1 つは入らない。
        let full = edited(&Session::default(), &commands);
        assert!(full.clone().dispatch(&insert(1, 2, kind)).is_err());
        let mut planner = Planner::new(RATE);
        let plan = planner
            .plan(Generation::FIRST, full.project(), full.runtime())
            .expect("room");
        let bytes = planner.history_bytes();
        println!("{kind:?} {MAX_HISTORY_DEVICES} 個: {bytes} バイト (48 kHz)");
        assert!(bytes < 155_000_000, "{bytes}");
        drop(plan);
    }
}

/// 履歴 1 つの大きさ (`docs/architecture.md` の表)。
#[test]
fn a_history_takes_the_documented_memory_at_every_rate() {
    let documented = [
        (DeviceKind::Delay, [0.893, 3.571, 14.28]),
        (DeviceKind::Reverb, [1.602, 6.41, 25.64]),
        (DeviceKind::Chorus, [0.114, 0.456, 1.825]),
    ];
    for (kind, sizes) in documented {
        let commands = [Command::TrackAdd { name: name() }, insert(1, 2, kind)];
        let one = edited(&Session::default(), &commands);
        for (rate, expected) in [48_000, 192_000, 768_000].into_iter().zip(sizes) {
            let mut planner = Planner::new(rate);
            let plan = planner
                .plan(Generation::FIRST, one.project(), one.runtime())
                .expect("room");
            let megabytes = planner.history_bytes() as f64 / 1e6;
            println!("{kind:?} {rate} Hz: {megabytes:.2} MB");
            assert!((megabytes / expected - 1.0f64).abs() < 0.01, "{megabytes}");
            drop(plan);
        }
    }
}
