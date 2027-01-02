//! 音声スレッドで通る経路 (計画の受け取り `exchange::Receiver::latest` と `Engine::render`) が、
//! メモリの確保も解放もしないことを検査する。
//!
//! `assert_no_alloc` の中で確保か解放が起きると、その場でプロセスが止まる (`AllocDisabler` は、確保・解放・
//! 大きさの変更のどれも数える。解放で止まることは `aoto-harness/tests/realtime_guard.rs` が確かめる)。
//! 落ちたら、確保を計画を作る側 (`plan::Planner`、制御側) か `Engine::new` へ移す。
//! 計画は音声スレッドでは解放しない: いらなくなったものは `exchange` が制御側へ返す。

#![cfg(test)]

use aoto_core::{
    ChainPart, Command, DeviceKind, DeviceRef, Distortion, Filter, FollowDeed, FollowUnit,
    Generation, Host, HostRef, LineHome, MidiMessage, ParamId, SceneDeed, SceneFollowUnit, Session,
    MAX_EFFECTS_PER_TRACK, MAX_GROUP_DEPTH, MAX_RETURNS, MAX_TRACKS,
};
use aoto_engine::exchange::{exchange, Capacity};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::plan::{ClipPlan, Planner, RenderPlan};
use aoto_engine::voices::VOICES_PER_TRACK;
use aoto_engine::Engine;
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

/// `session` の、いまの状態の計画 (48 kHz)。確保するので、`assert_no_alloc` の外で作る。
fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        48_000,
    )
}

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn render_never_allocates() {
    let mut s = Session::demo();
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    s.dispatch(&Command::tune(2, ParamId::DriveDb, 24.0))
        .expect("drive");
    for c in [
        Command::tune(1, ParamId::DriveDb, 12.0),
        Command::tune(1, ParamId::Distortion, Distortion::Clip),
        Command::tune(3, ParamId::CrushBits, 6),
        Command::tune(3, ParamId::CrushRateHz, 8000.0),
        Command::tune(5, ParamId::Filter, Filter::Bandpass),
        Command::tune(5, ParamId::Resonance, 0.7),
    ] {
        s.dispatch(&c).expect("shape");
    }
    let plan = plan(&s);
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 2048];
    for _ in 0..50 {
        assert_no_alloc(|| engine.render(&plan, &mut out));
    }
    assert!(out.iter().any(|x| *x != 0.0));
}

/// トラックが入れ替わるとき (状態の置き場を空けて、割り当て直す) も確保しない。
#[test]
fn render_never_allocates_while_tracks_come_and_go() {
    let mut s = Session::default();
    s.dispatch(&Command::SceneAdd {
        name: "A".to_owned(),
    })
    .expect("scene");
    let add = |s: &mut Session| {
        s.dispatch(&Command::TrackAdd {
            name: "Voice".to_owned(),
        })
        .expect("track");
        let track = s.project().tracks.last().expect("track").id;
        for c in [
            Command::ClipSet {
                track: track.into(),
                scene: 1.into(),
                name: "Clip".to_owned(),
            },
            Command::NoteAdd {
                track: track.into(),
                scene: 1.into(),
                pitch: 45,
                start: 0.0,
                length: 4.0,
                velocity: 100,
            },
            Command::tune(track, ParamId::Filter, Filter::Lowpass),
            Command::ClipLaunch {
                track: track.into(),
                scene: 1.into(),
            },
        ] {
            s.dispatch(&c).expect("voice");
        }
    };
    for _ in 0..aoto_core::MAX_TRACKS {
        add(&mut s);
    }
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 512];
    for round in 0..8 {
        let before = plan(&s);
        assert_no_alloc(|| engine.render(&before, &mut out));
        assert!(out.iter().any(|x| *x != 0.0));
        s.dispatch(&Command::TrackRemove {
            track: (round * 7 % 60 + 1).into(),
        })
        .expect("remove");
        if round % 2 == 0 {
            let removed = plan(&s);
            assert_no_alloc(|| engine.render(&removed, &mut out));
        }
        add(&mut s);
    }
}

/// 渡されたイベントを数えるだけの受け手。
#[derive(Default)]
struct Count(usize);
impl aoto_engine::scheduler::Sink for Count {
    fn burst(&self) -> usize {
        usize::MAX
    }

    fn skips_short(&self) -> bool {
        false
    }

    fn note_offs(&mut self, _: aoto_core::SampleFrame, _: u64, _: aoto_engine::scheduler::Offs) {
        panic!("まとめずに受け取る受け手です (burst が usize::MAX)");
    }

    fn note_ons_skipped(&mut self, _: aoto_core::SampleFrame, _: usize) {
        panic!("まとめずに受け取る受け手です (burst が usize::MAX)");
    }

    fn note_off(&mut self, _: aoto_core::SampleFrame, _: usize, _: u64) {
        self.0 += 1;
    }
    fn note_on(&mut self, _: aoto_core::SampleFrame, _: usize, _: u64) {
        self.0 += 1;
    }
}

/// 時計とイベントの経路 (`aoto_engine::timeline`) も確保しない: テンポの変更で時計を付け替えるとき、
/// 1 度に入りきらない数のイベントを続きから頼み直すとき、ループの境界をまたぐとき。
#[test]
fn render_never_allocates_on_the_timeline_path() {
    use aoto_core::{Bpm, FrameRange, SampleFrame, SampleRate};
    use aoto_engine::timeline::{EventBuffer, Playback, Timeline};

    let mut s = Session::default();
    let mut commands = vec![
        Command::TrackAdd {
            name: "Busy".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Clip".to_owned(),
        },
        // 下限の長さ (1/480 拍) のループに 64 ノート。999 BPM では 1 秒に 8,000 回近くまわり、
        // エンジンが 1 度に処理する 1,024 フレームのイベントが、置き場に入りきらない。
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: 0.002,
        },
        Command::TempoSet { bpm: 999.0 },
    ];
    commands.extend((0..64u8).map(|index| Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 40 + index,
        start: f64::from(index) * 0.000_03,
        length: 0.001_5,
        velocity: 100,
    }));
    commands.push(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    for command in &commands {
        s.dispatch(command).expect("setup");
    }
    let mut slower = s.clone();
    slower
        .dispatch(&Command::TempoSet { bpm: 173.25 })
        .expect("tempo");

    let fast = plan(&s);
    let alternating: Vec<_> = (0..40)
        .map(|round| plan(if round % 2 == 0 { &slower } else { &s }))
        .collect();
    let mut engine = Engine::new(48_000);
    let mut long = vec![0.0f32; 96_000];
    let mut short = vec![0.0f32; 256];
    assert_no_alloc(|| {
        engine.render(&fast, &mut long);
        for plan in &alternating {
            engine.render(plan, &mut short);
        }
    });
    assert!(long.iter().any(|x| *x != 0.0));
    assert!(short.iter().any(|x| *x != 0.0));

    // 部品を直接呼んでも確保しない (置き場を作る EventBuffer::new だけが確保する)。
    let clip = s.project().tracks[0].clips[0].as_ref().expect("clip");
    let mut buffer = EventBuffer::new();
    let events = assert_no_alloc(|| {
        let mut timeline = Timeline::new(
            SampleRate::clamped(48_000),
            Bpm::clamped(s.project().tempo_at_start()),
        );
        let mut events = 0usize;
        let mut start = SampleFrame::ZERO;
        for round in 0..20u32 {
            timeline.retempo(start, Bpm::clamped(900.0 + f64::from(round)));
            let playback = Playback::looping(clip)
                .entered(timeline.beats_at(start))
                .stopped(timeline.beats_at(start.saturating_add(100_000)));
            events += timeline.sounding(&playback, start).count();
            let end = start.saturating_add(200_000);
            let mut fills = 0;
            while start < end {
                let rest = FrameRange::new(start, end).expect("range");
                start = buffer.fill(&timeline, &playback, rest).end();
                events += buffer.events().len();
                fills += 1;
            }
            assert!(fills > 1, "1 度に入りきる大きさでは、あふれを試せない");
        }
        events
    });
    assert!(events > 100_000);

    // 索引で引く側も確保しない。
    // ノートを 1 フレームに満たない長さにして、フレームの境をまたぐものだけを木で引く経路も通す。
    let mut shorter = s.clone();
    for note in 1..=64 {
        shorter
            .dispatch(&Command::NoteSetLength {
                track: 1.into(),
                scene: 1.into(),
                note: note.into(),
                length: 0.000_2,
            })
            .expect("shorter");
    }
    for session in [&s, &shorter] {
        let clip = session.project().tracks[0].clips[0].as_ref().expect("clip");
        let timeline = Timeline::new(
            SampleRate::clamped(48_000),
            Bpm::clamped(session.project().tempo_at_start()),
        );
        let index = ClipPlan::new(clip, timeline.whole_ticks_per_frame());
        let events = assert_no_alloc(|| {
            let mut count = Count::default();
            let mut visited = 0;
            let start = SampleFrame::new(12_345);
            let whole = FrameRange::new(start, start.saturating_add(200_000)).expect("range");
            assert!(index.schedule(&timeline, whole, &mut visited, &mut count));
            count.0
        });
        assert!(events > 100_000);
    }
}

/// 音声コールバックがすること: 届いている計画のうちいちばん新しいものを借りて、次のブロックを書く。
fn callback(
    receiver: &mut aoto_engine::exchange::Receiver<RenderPlan>,
    engine: &mut Engine,
    out: &mut [f32],
) {
    match receiver.latest() {
        Some(plan) => engine.render(plan, out),
        None => out.fill(0.0),
    }
}

/// 鳴らしている最中に新しい計画が届いても、コールバックは確保も解放もしない。
/// 古い計画を解放するのは、制御側の `send` / `reclaim` (ここでは `assert_no_alloc` の外)。
#[test]
fn a_new_plan_arriving_mid_stream_costs_the_callback_no_allocation_and_no_free() {
    let mut s = Session::demo();
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let (mut sender, mut receiver) = exchange(Capacity::of::<8>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 512];
    // まだ何も届いていないコールバック。
    assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
    assert!(out.iter().all(|x| *x == 0.0));

    let mut heard = 0;
    for round in 0..200u16 {
        // 制御側: 編集して、計画を作って送る (ノートを足す・消す、音量、テンポ、トラックの出入り)。
        let command = match round % 5 {
            0 => Command::tune(1, ParamId::GainDb, -f32::from(round % 12)),
            1 => Command::TempoSet {
                bpm: 120.0 + f64::from(round),
            },
            2 => Command::NoteAdd {
                track: 1.into(),
                scene: 3.into(),
                pitch: 40,
                start: 0.0,
                length: 0.5,
                velocity: 90,
            },
            3 => Command::TrackAdd {
                name: "More".to_owned(),
            },
            _ => Command::Undo,
        };
        s.dispatch(&command).expect("edit");
        sender.send(plan(&s));
        // 音声スレッド: 2 回のコールバック (1 回めで切り替わり、2 回めは同じ計画を使い続ける)。
        assert_no_alloc(|| {
            callback(&mut receiver, &mut engine, &mut out);
            callback(&mut receiver, &mut engine, &mut out);
        });
        heard += usize::from(out.iter().any(|x| *x != 0.0));
    }
    assert!(
        heard > 100,
        "ほとんどのブロックで音が出ているはず ({heard} / 200)"
    );
    assert_eq!(sender.acknowledged(), Some(200));
}

/// 上限いっぱいの音の道 (64 本: グループ 8 段、リターン 12 本の連なり、全員のセンド、遅れるデバイスで埋めたチェーン) を、
/// 鳴らしながらつなぎ替えても (道・センド・遅れ・役割ごとの削除と Undo)、コールバックは確保も解放もしない。
#[test]
fn rewiring_the_largest_graph_mid_note_costs_the_callback_no_allocation_and_no_free() {
    const VOICES: usize = MAX_TRACKS - MAX_GROUP_DEPTH - MAX_RETURNS;
    let name = || "x".to_owned();
    let (group, ret) = (VOICES + 1, VOICES + MAX_GROUP_DEPTH + 1);
    let output = |track: usize, group: Option<usize>| Command::TrackSetOutput {
        track: track.into(),
        group: group.map(Into::into),
    };
    let send = |track: usize, to: usize, level_db: f32| Command::SendSet {
        track: track.into(),
        to: to.into(),
        level_db,
    };
    let late = |track: usize, position: usize| Command::DeviceInsert {
        track: track.into(),
        position,
        kind: DeviceKind::Saturator,
        chain: None,
    };
    let mut s = Session::default();
    let mut edits = vec![Command::SceneAdd { name: name() }];
    edits.extend((0..VOICES).map(|_| Command::TrackAdd { name: name() }));
    edits.extend((0..MAX_GROUP_DEPTH).map(|_| Command::GroupAdd { name: name() }));
    edits.extend((0..MAX_RETURNS).map(|_| Command::ReturnAdd { name: name() }));
    edits.extend((group..ret - 1).map(|own| output(own, Some(own + 1))));
    for voice in 1..=VOICES {
        let (track, scene) = (voice.into(), 1.into());
        edits.push(Command::ClipSet {
            track,
            scene,
            name: name(),
        });
        edits.push(Command::NoteAdd {
            track,
            scene: 1.into(),
            pitch: 40,
            start: 0.0,
            length: 4.0,
            velocity: 40,
        });
        edits.push(output(voice, Some(group)));
    }
    for own in 1..=MAX_TRACKS {
        edits.extend((ret.max(own + 1)..=MAX_TRACKS).map(|to| send(own, to, -30.0)));
    }
    for own in [1].into_iter().chain(group..=MAX_TRACKS) {
        let first = if own == 1 { 6 } else { 1 };
        edits.extend((first..first + MAX_EFFECTS_PER_TRACK - 4).map(|_| late(own, first)));
    }
    edits.push(Command::SceneLaunch { scene: 1.into() });
    for command in &edits {
        s.dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    let last = MAX_TRACKS;
    let cycle = [
        late(group + 3, 1),
        Command::Undo,
        output(2, Some(group + 7)),
        output(2, None),
        output(2, Some(group)),
        Command::SendRemove {
            track: 3.into(),
            to: last.into(),
        },
        send(3, last, -6.0),
        Command::SendSetPre {
            track: 3.into(),
            to: last.into(),
            pre: true,
        },
        Command::TrackSetSolo {
            track: 4.into(),
            soloed: true,
        },
        Command::Undo,
        Command::TrackRemove { track: last.into() },
        Command::Undo,
        // グループごと、中身もすべて消える。
        Command::TrackRemove {
            track: group.into(),
        },
        Command::Undo,
        Command::TransportStop,
        Command::SceneLaunch { scene: 1.into() },
    ];
    let (mut sender, mut receiver) = exchange(Capacity::of::<8>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 2 * 100];
    let mut heard = 0;
    sender.send(plan(&s));
    // 遅れきるまで鳴らしておく。
    for _ in 0..100 {
        assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
    }
    for command in cycle.iter().cycle().take(3 * cycle.len()) {
        s.dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
        sender.send(plan(&s));
        assert_no_alloc(|| {
            callback(&mut receiver, &mut engine, &mut out);
            callback(&mut receiver, &mut engine, &mut out);
        });
        heard += usize::from(out.iter().any(|x| *x != 0.0));
    }
    assert!(heard > cycle.len(), "ほとんど鳴っていません ({heard})");
}

/// 鳴らしている最中にチェーンを編集しても (デバイスを挿す・値を動かす・動かす・バイパスする・抜く・Undo で戻す)、
/// コールバックは確保も解放もしない。デバイスの状態の置き場は計画が持ってきて、前の置き場は計画と一緒に帰る。
/// チェーンを持つ計画 (`Vec`) を解放するのは、制御側の `send` / `reclaim` (ここでは `assert_no_alloc` の外)。
#[test]
fn editing_the_device_chain_mid_note_costs_the_callback_no_allocation_and_no_free() {
    let mut s = Session::demo();
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let (mut sender, mut receiver) = exchange(Capacity::of::<8>());
    let mut engine = Engine::new(48_000);
    // ブロックは、パラメータが新しい値に着くまでの時間 (240 フレーム) より短い: 向かっている途中の切れ目も通る。
    let mut out = vec![0.0f32; 2 * 100];
    let (track, second, fourth) = (1.into(), DeviceRef::from(2), 4.into());
    let mut heard = 0;
    let mut longest = 0;
    for round in 0..40u16 {
        // 1 巡りで、チェーンは元の長さに戻る。
        let cycle = [
            Command::DeviceInsert {
                track,
                position: 2,
                kind: DeviceKind::Filter,
                chain: None,
            },
            Command::DeviceSetParam {
                track,
                device: second.into(),
                param: ParamId::Filter,
                value: Filter::Lowpass.into(),
            },
            Command::DeviceSetParam {
                track,
                device: second.into(),
                param: ParamId::CutoffHz,
                value: (300.0 + f32::from(round) * 50.0).into(),
            },
            // 音量のデバイスは、フィルターを挿したので 1 つ後ろ (6 番め) にいる。
            Command::DeviceSetParam {
                track,
                device: 6.into(),
                param: ParamId::GainDb,
                value: (-f32::from(round % 12)).into(),
            },
            Command::DeviceMove {
                track,
                device: second,
                position: 4,
                chain: None,
            },
            Command::DeviceSetBypass {
                track,
                device: fourth,
                bypassed: true,
            },
            Command::DeviceRemove {
                track,
                device: fourth,
            },
            Command::Undo,
            Command::Redo,
        ];
        for command in cycle {
            s.dispatch(&command).expect("edit");
            longest = longest.max(s.project().tracks[0].devices.len());
            sender.send(plan(&s));
            assert_no_alloc(|| {
                callback(&mut receiver, &mut engine, &mut out);
                callback(&mut receiver, &mut engine, &mut out);
            });
            heard += usize::from(out.iter().any(|x| *x != 0.0));
        }
    }
    assert_eq!(longest, 6);
    assert_eq!(s.project().tracks[0].devices.len(), 5);
    assert!(
        heard > 300,
        "ほとんどのブロックで音が出ているはず ({heard} / 360)"
    );
    assert_eq!(sender.acknowledged(), Some(360));

    // 上限いっぱいのチェーンでも同じ。
    while s.project().tracks[0].devices.len() < aoto_core::MAX_DEVICES_PER_TRACK {
        let effects: Vec<DeviceKind> = DeviceKind::ALL
            .into_iter()
            .filter(|kind| kind.part() == ChainPart::Audio)
            .collect();
        let kind = effects[s.project().tracks[0].devices.len() % effects.len()];
        s.dispatch(&Command::DeviceInsert {
            track,
            position: 2,
            kind,
            chain: None,
        })
        .expect("insert");
        sender.send(plan(&s));
        assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
    }
    let full = Command::DeviceInsert {
        track,
        position: 2,
        kind: DeviceKind::Gain,
        chain: None,
    };
    assert!(s.dispatch(&full).is_err(), "上限を超えては挿せない");
}

/// EQ とサチュレーターを挿す・動かす・バイパスする・抜くあいだも、確保も解放もしない。
#[test]
fn the_new_devices_cost_the_callback_no_allocation_and_no_free() {
    let mut s = Session::demo();
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 2 * 100];
    let track = 1.into();
    let set = |device: usize, param, value: aoto_core::ParamValue| Command::DeviceSetParam {
        track,
        device: device.into(),
        param,
        value,
    };
    let insert = |kind| Command::DeviceInsert {
        track,
        position: 2,
        kind,
        chain: None,
    };
    let shift = |device: usize, position: usize| Command::DeviceMove {
        track,
        device: device.into(),
        position,
        chain: None,
    };
    let mut heard = 0;
    for round in 0..20u8 {
        let level = f32::from(round);
        let bypass = |bypassed| Command::DeviceSetBypass {
            track,
            device: 2.into(),
            bypassed,
        };
        let cycle = [
            insert(DeviceKind::Saturator),
            insert(DeviceKind::Eq),
            set(2, ParamId::EqLowCut, aoto_core::BandSwitch::Enabled.into()),
            set(2, ParamId::EqBell1Db, level.into()),
            set(2, ParamId::EqBell1Hz, (300.0 + level * 50.0).into()),
            set(3, ParamId::SatDriveDb, level.into()),
            set(3, ParamId::SatShape, aoto_core::SatShape::Sine.into()),
            // 並べ替えの途中 (200 フレームで次が届く) に、また並べ替える: 前の並びが重なる。
            shift(2, 5),
            shift(5, 2),
            shift(3, 6),
            shift(6, 3),
            shift(2, 4),
            Command::Undo,
            bypass(true),
            bypass(false),
            Command::DeviceRemove {
                track,
                device: 2.into(),
            },
            Command::DeviceRemove {
                track,
                device: 2.into(),
            },
            Command::Undo,
            Command::Redo,
        ];
        for command in cycle {
            s.dispatch(&command).expect("edit");
            sender.send(plan(&s));
            assert_no_alloc(|| {
                callback(&mut receiver, &mut engine, &mut out);
                callback(&mut receiver, &mut engine, &mut out);
            });
            heard += usize::from(out.iter().any(|x| *x != 0.0));
        }
    }
    assert!(
        heard > 300,
        "ほとんどのブロックで音が出ているはず ({heard} / 380)"
    );
}

/// 長い履歴を持つデバイスを挿す・抜く・動かす・バイパスする・間隔や大きさを変えるあいだも、確保も解放もしない。履歴の置き場が、
/// 前の計画と同じでも (アプリはいつもこちら)、違っても (別の [`Planner`] の計画が届いても)。
#[test]
fn long_histories_cost_the_callback_no_allocation_and_no_free() {
    let mut s = Session::demo();
    // 鳴りっぱなしの音: 曲の休みに当たって黙ったのと、操作で音が消えたのを、取り違えない。
    let length = s.project().tracks[0].clips[2]
        .as_ref()
        .expect("clip")
        .length_beats;
    for command in [
        Command::NoteAdd {
            track: 1.into(),
            scene: 3.into(),
            pitch: 40,
            start: 0.0,
            length,
            velocity: 100,
        },
        Command::SceneLaunch { scene: 3.into() },
    ] {
        s.dispatch(&command).expect("launch");
    }
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut planner = Planner::new(48_000);
    let mut out = vec![0.0f32; 2 * 100];
    let track = 1.into();
    let set = |device: usize, param, value: aoto_core::ParamValue| Command::DeviceSetParam {
        track,
        device: device.into(),
        param,
        value,
    };
    let insert = |kind| Command::DeviceInsert {
        track,
        position: 2,
        kind,
        chain: None,
    };
    let shift = |device: usize, position: usize| Command::DeviceMove {
        track,
        device: device.into(),
        position,
        chain: None,
    };
    let bypass = |device: usize, bypassed| Command::DeviceSetBypass {
        track,
        device: device.into(),
        bypassed,
    };
    let remove = |device: usize| Command::DeviceRemove {
        track,
        device: device.into(),
    };
    for round in 0..20u8 {
        let level = f32::from(round) / 20.0;
        let cycle = [
            insert(DeviceKind::Chorus),
            set(2, ParamId::ChorusVoices, f32::from(round % 4 + 1).into()),
            set(2, ParamId::ChorusDepthMs, (level * 10.0).into()),
            bypass(2, true),
            bypass(2, false),
            shift(2, 3),
            remove(3),
            Command::Undo,
            remove(3),
            insert(DeviceKind::Delay),
            insert(DeviceKind::Reverb),
            set(2, ParamId::ReverbSize, level.into()),
            set(2, ParamId::ReverbDecayS, (level + 0.1).into()),
            set(
                3,
                ParamId::DelaySync,
                aoto_core::DelaySync::Sixteenth.into(),
            ),
            shift(2, 4),
            shift(3, 5),
            shift(4, 2),
            shift(5, 2),
            bypass(2, true),
            bypass(2, false),
            remove(2),
            Command::Undo,
            shift(2, 6),
            remove(2),
            remove(2),
            remove(2),
            Command::Undo,
            Command::Undo,
            Command::Undo,
            Command::Undo,
        ];
        for command in cycle {
            s.dispatch(&command).expect("edit");
            let shared = planner
                .plan(Generation::FIRST, s.project(), s.runtime())
                .expect("room");
            sender.send(if round % 3 == 2 { plan(&s) } else { shared });
            assert_no_alloc(|| {
                callback(&mut receiver, &mut engine, &mut out);
                callback(&mut receiver, &mut engine, &mut out);
            });
        }
        assert!(out.iter().any(|x| *x != 0.0), "{round}: 音が出ているはず");
        while s.project().tracks[0].devices.len() > 5 {
            s.dispatch(&Command::Undo).expect("undo");
        }
    }
}

/// ノートを加工するデバイスを挿す・抜く・並べ替える・バイパスする・値を変えるあいだも、クリップと弾いた鍵の両方が鳴っていて、
/// 頭出しと停止をはさんでも、確保も解放もしない。
#[test]
fn note_devices_cost_the_callback_no_allocation_and_no_free() {
    let mut s = Session::demo();
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut planner = Planner::new(48_000);
    let mut out = vec![0.0f32; 2 * 300];
    let insert = |position, kind| Command::DeviceInsert {
        track: 2.into(),
        position,
        kind,
        chain: None,
    };
    let set = |device: usize, param, value: f32| Command::DeviceSetParam {
        track: 2.into(),
        device: device.into(),
        param,
        value: value.into(),
    };
    for command in [
        Command::SceneLaunch { scene: 3.into() },
        Command::TempoSet { bpm: 999.0 },
        Command::TrackSetArm {
            track: 2.into(),
            armed: true,
        },
    ] {
        s.dispatch(&command).expect("setup");
    }
    let choose = |device: usize, param, value: aoto_core::ParamValue| Command::DeviceSetParam {
        track: 2.into(),
        device: device.into(),
        param,
        value,
    };
    let cycle = [
        insert(1, DeviceKind::Chord),
        set(1, ParamId::Chord1, 7.0),
        set(1, ParamId::Chord2, 12.0),
        insert(2, DeviceKind::Arpeggiator),
        choose(
            2,
            ParamId::ArpRate,
            aoto_core::DelaySync::ThirtySecondTriplet.into(),
        ),
        choose(2, ParamId::ArpHold, aoto_core::BandSwitch::Enabled.into()),
        choose(2, ParamId::ArpStyle, aoto_core::ArpStyle::Chord.into()),
        // 後ろの 1 台は、前の 1 台が鳴らしている音から作り直す。
        insert(3, DeviceKind::Arpeggiator),
        insert(1, DeviceKind::Scale),
        set(1, ParamId::ScaleTranspose, 3.0),
        Command::DeviceMove {
            track: 2.into(),
            device: 3.into(),
            position: 1,
            chain: None,
        },
        Command::TransportSeek {
            position: aoto_core::SongPosition::Beats(1.05),
        },
        Command::DeviceSetBypass {
            track: 2.into(),
            device: 1.into(),
            bypassed: true,
        },
        Command::TransportStop,
        Command::DeviceSetBypass {
            track: 2.into(),
            device: 1.into(),
            bypassed: false,
        },
        Command::TransportStart,
        Command::DeviceRemove {
            track: 2.into(),
            device: 1.into(),
        },
        Command::DeviceRemove {
            track: 2.into(),
            device: 1.into(),
        },
        Command::DeviceRemove {
            track: 2.into(),
            device: 1.into(),
        },
        Command::DeviceRemove {
            track: 2.into(),
            device: 1.into(),
        },
    ];
    let key = |offset, on: bool, key| LiveEvent {
        offset,
        deed: LiveDeed::Message {
            source: LiveSource(2),
            message: if on {
                MidiMessage::NoteOn {
                    channel: 0,
                    key,
                    velocity: 90,
                }
            } else {
                MidiMessage::NoteOff { channel: 0, key }
            },
        },
    };
    let mut most = 0;
    for (turn, command) in cycle.iter().cycle().take(cycle.len() * 2).enumerate() {
        s.dispatch(command).expect("edit");
        let plan = planner.plan(Generation::FIRST, s.project(), s.runtime());
        sender.send(plan.expect("room"));
        // 40 個まで重ねて押さえ、あとから離していく。
        let pitch = 30 + u8::try_from(turn % 40).expect("a key");
        let bend = LiveEvent {
            offset: 100,
            deed: LiveDeed::Message {
                source: LiveSource(2),
                message: MidiMessage::Bend {
                    channel: 0,
                    value: 4_000,
                },
            },
        };
        let gone = LiveEvent {
            offset: 200,
            deed: LiveDeed::Release(LiveSource(1 + u32::from(turn % 16 == 15))),
        };
        let events = [
            key(0, true, pitch),
            bend,
            key(150, false, pitch.wrapping_sub(5)),
            gone,
        ];
        assert_no_alloc(|| {
            for block in 0..6 {
                if let Some(plan) = receiver.latest() {
                    let events = if block == 0 { &events[..] } else { &[] };
                    engine.render_live(plan, events, &mut out);
                }
            }
        });
        most = most.max(engine.sounding().count());
    }
    assert!(most > 5, "{most}");
}

/// 鍵を付ける・替える・外す、鍵のトラックに遅れを足す、コンプレッサーとリミッターを挿す・抜く・動かす・バイパスするあいだも、
/// 確保も解放もしない。
#[test]
fn keyed_compressors_cost_the_callback_no_allocation_and_no_free() {
    let mut s = Session::demo();
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut planner = Planner::new(48_000);
    let mut out = vec![0.0f32; 2 * 100];
    let insert = |track: usize, kind| Command::DeviceInsert {
        track: track.into(),
        position: 2,
        kind,
        chain: None,
    };
    let master = |kind| Command::DeviceInsert {
        track: Host::Master,
        position: 1,
        kind,
        chain: None,
    };
    let key = |track: usize, device: usize, source: Option<usize>| Command::DeviceSetKey {
        track: track.into(),
        device: device.into(),
        source: source.map(Into::into),
    };
    let shift = |device: usize, position| Command::DeviceMove {
        track: 2.into(),
        device: device.into(),
        position,
        chain: None,
    };
    let bypass = |bypassed| Command::DeviceSetBypass {
        track: 2.into(),
        device: 3.into(),
        bypassed,
    };
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let cycle = [
        insert(2, DeviceKind::Compressor),
        key(2, 2, Some(1)),
        insert(1, DeviceKind::Saturator),
        insert(2, DeviceKind::Limiter),
        key(2, 3, Some(3)),
        insert(3, DeviceKind::Compressor),
        key(3, 2, Some(1)),
        shift(3, 5),
        shift(5, 3),
        bypass(true),
        bypass(false),
        key(2, 3, None),
        key(2, 3, Some(4)),
        Command::TrackRemove { track: 4.into() },
        Command::Undo,
        Command::DeviceRemove {
            track: 2.into(),
            device: 3.into(),
        },
        Command::Undo,
        Command::DeviceRemove {
            track: 1.into(),
            device: 2.into(),
        },
    ];
    let (track, device) = (Host::Master, 1.into());
    let on_master = [
        master(DeviceKind::Limiter),
        master(DeviceKind::Compressor),
        Command::DeviceSetKey {
            track,
            device,
            source: Some(1.into()),
        },
        master(DeviceKind::Chorus),
        master(DeviceKind::Reverb),
        Command::DeviceMove {
            track,
            device,
            position: 3,
            chain: None,
        },
        Command::MasterSetVolume { volume_db: 3.0 },
        Command::DeviceSetBypass {
            track,
            device,
            bypassed: true,
        },
        Command::DeviceRemove { track, device },
        Command::Undo,
        Command::TransportStop,
    ];
    for command in cycle.iter().chain(&on_master) {
        s.dispatch(command).expect("edit");
        let plan = planner.plan(Generation::FIRST, s.project(), s.runtime());
        sender.send(plan.expect("room"));
        assert_no_alloc(|| {
            for _ in 0..9 {
                callback(&mut receiver, &mut engine, &mut out);
            }
        });
        assert!(out.iter().any(|x| *x != 0.0), "{command:?}");
    }
}

/// 止めたトラックの余韻を鳴らし、終わりを決め、上限で消すあいだも、鳴らし直しても、確保も解放もしない。
/// どの種類のデバイスでも (種類を足せば、[`DeviceKind::ALL`] から、ここでも試される)。
#[test]
fn a_tail_ringing_out_costs_the_callback_no_allocation_and_no_free() {
    let mut s = Session::demo();
    let kinds = DeviceKind::ALL.into_iter();
    for kind in kinds.filter(|kind| kind.part() == ChainPart::Audio) {
        s.dispatch(&Command::DeviceInsert {
            track: 1.into(),
            position: 2,
            kind,
            chain: None,
        })
        .expect("insert");
    }
    for (param, value) in [
        (ParamId::EqBell1Hz, 20.0),
        (ParamId::EqBell1Db, 24.0),
        (ParamId::EqBell1Q, 20.0),
        (ParamId::EqBell2Hz, 20.0),
        (ParamId::EqBell2Db, 24.0),
        (ParamId::EqBell2Q, 20.0),
        (ParamId::GainDb, 24.0),
    ] {
        let devices = &s.project().tracks[0].devices;
        let owner = devices.iter().find(|device| {
            let kind = device.settings.kind();
            kind.params().contains(&param)
        });
        let set = Command::DeviceSetParam {
            track: 1.into(),
            device: owner.expect("a device").id.into(),
            param,
            value: value.into(),
        };
        s.dispatch(&set).expect("tune");
    }
    s.dispatch(&Command::SceneLaunch { scene: 1.into() })
        .expect("launch");
    let playing = plan(&s);
    s.dispatch(&Command::TransportStop).expect("stop");
    let stopped = plan(&s);
    s.dispatch(&Command::TransportStart).expect("start");
    let again = plan(&s);
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 2 * 512];
    let mut rung = 0;
    for (plan, blocks) in [(&playing, 40), (&stopped, 3_000), (&again, 40)] {
        for _ in 0..blocks {
            assert_no_alloc(|| engine.render(plan, &mut out));
            rung += usize::from(
                std::ptr::eq(plan, &raw const stopped) && engine.work().mixed_frames > 0,
            );
        }
    }
    assert!(
        (100..2_900).contains(&rung),
        "余韻が鳴り、終わっているはず ({rung} ブロック)"
    );
}

/// 2 回のコールバックのあいだにたくさんの計画が届いても、コールバックは確保も解放もせず、いちばん新しいものを鳴らす。
#[test]
fn many_plans_between_two_callbacks_cost_the_callback_no_allocation_and_no_free() {
    const CAPACITY: usize = 8;
    let mut s = Session::demo();
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let (mut sender, mut receiver) = exchange(Capacity::of::<CAPACITY>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 512];
    let mut newest = 0;
    for burst in 1..=20u16 {
        // 列に入りきる数のときも、入りきらずに待ちができる数のときも。
        for step in 0..burst * 3 {
            s.dispatch(&Command::TempoSet {
                bpm: 100.0 + f64::from(burst) + f64::from(step) / 100.0,
            })
            .expect("tempo");
            newest = sender.send(plan(&s));
        }
        assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
        if usize::from(burst * 3) < CAPACITY {
            assert_eq!(sender.acknowledged(), Some(newest));
        }
        // 待ちに残った計画は、次の reclaim が送り、その次のコールバックが切り替える。
        sender.reclaim();
        assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
        assert_eq!(sender.acknowledged(), Some(newest));
        assert_eq!(
            receiver
                .latest()
                .map(|plan| plan.time().tempo().at(aoto_core::Beats::ZERO)),
            Some(aoto_core::Bpm::clamped(s.project().tempo_at_start()))
        );
    }
}

/// 発音が始まるとき、横取りされるとき、鳴り終わるとき、計画が替わって離すときも、コールバックは確保も解放もしない。
/// 上限より多いノートを、少しずつずらして鳴らし続ける (横取りが続き、鳴らさないノートも出る)。
#[test]
fn voices_starting_stealing_and_ending_cost_the_callback_no_allocation_and_no_free() {
    let mut s = Session::default();
    let mut commands = vec![
        Command::TrackAdd {
            name: "Crowd".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Clip".to_owned(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: 0.25,
        },
    ];
    // 0.25 拍 (6000 フレーム) のループに、上限の 3 倍のノート。前半は同じフレームに重なり、後半は 1 フレームおき。
    let notes = u8::try_from(VOICES_PER_TRACK * 3).expect("notes");
    commands.extend((0..notes).map(|index| Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 30 + index % 60,
        start: if index < notes / 2 {
            0.0
        } else {
            0.01 + f64::from(index) / 24_000.0
        },
        length: 0.02 + f64::from(index % 7) * 0.01,
        velocity: 100,
    }));
    commands.push(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    for command in &commands {
        s.dispatch(command).expect("setup");
    }
    let mut stopped = s.clone();
    stopped
        .dispatch(&Command::TrackStop { track: 1.into() })
        .expect("stop");
    let mut hats = s.clone();
    hats.dispatch(&Command::tune(
        1,
        ParamId::Instrument,
        aoto_core::Instrument::Hat,
    ))
    .expect("hat");
    // FM の音源と、つまみを回し、LFO で揺らした計画 (鳴っている音が、新しい深さへ動く)。
    let mut fm = s.clone();
    fm.dispatch(&Command::tune(
        1,
        ParamId::Instrument,
        aoto_core::Instrument::Fm,
    ))
    .expect("fm");
    let mut turned = fm.clone();
    turned
        .dispatch(&Command::tune(1, ParamId::FmIndex, 40.0))
        .expect("index");
    turned
        .dispatch(&Command::LfoAdd {
            track: 1.into(),
            shape: aoto_core::LfoShape::Square,
            rate: "9hz".parse().unwrap(),
        })
        .expect("lfo");
    for own in ["fm_index", "fm_ratio", "fm_fine"] {
        turned
            .dispatch(&Command::LfoSetDepth {
                track: 1.into(),
                lfo: 1.into(),
                target: format!("device_param/1/{own}").parse().unwrap(),
                depth: 0.3,
            })
            .expect("depth");
    }

    // ウェーブテーブルと、鳴っているあいだに表を替え、位置とワープを揺らした計画。
    let mut waves = turned.clone();
    waves
        .dispatch(&Command::tune(
            1,
            ParamId::Instrument,
            aoto_core::Instrument::Wavetable,
        ))
        .expect("wavetable");
    let mut other = waves.clone();
    other
        .dispatch(&Command::tune(
            1,
            ParamId::WtTable,
            aoto_core::WaveTable::Clang,
        ))
        .expect("table");
    for own in ["wt_position", "wt_warp"] {
        other
            .dispatch(&Command::LfoSetDepth {
                track: 1.into(),
                lfo: 1.into(),
                target: format!("device_param/1/{own}").parse().unwrap(),
                depth: 0.9,
            })
            .expect("depth");
    }

    // アナログと、鳴っているあいだにフィルターを替え、カットオフを揺らした計画。
    let mut analog = waves.clone();
    analog
        .dispatch(&Command::tune(
            1,
            ParamId::Instrument,
            aoto_core::Instrument::Analog,
        ))
        .expect("analog");
    let mut ladder = analog.clone();
    for (param, value) in [
        (ParamId::AnFilter, aoto_core::AnalogFilter::Ladder.into()),
        (ParamId::AnResonance, 1.0.into()),
        (ParamId::AnSub, 1.0.into()),
        (ParamId::AnNoise, aoto_core::ParamValue::Number(1.0)),
    ] {
        ladder
            .dispatch(&Command::tune(1, param, value))
            .expect("ladder");
    }
    for own in ["an_cutoff_hz", "an_resonance", "an_width"] {
        ladder
            .dispatch(&Command::LfoSetDepth {
                track: 1.into(),
                lfo: 1.into(),
                target: format!("device_param/1/{own}").parse().unwrap(),
                depth: 0.9,
            })
            .expect("depth");
    }

    // 同じものを、ノート 1 つずつの頭から揺らした計画。
    let by_note = |own: &Session| {
        let mut own = own.clone();
        own.dispatch(&Command::LfoSetStart {
            track: 1.into(),
            lfo: 1.into(),
            start: aoto_core::LfoStart::Note,
        })
        .expect("by note");
        own
    };
    let [fms, tables, ladders] = [&turned, &other, &ladder].map(by_note);

    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 257 * 2];
    let plans = [
        &s, &hats, &fm, &turned, &fms, &waves, &tables, &other, &waves, &analog, &ladders, &ladder,
        &analog, &stopped, &s,
    ];
    for round in 0..30 * plans.len() {
        if round % 30 == 0 {
            sender.send(plan(plans[round / 30]));
        }
        assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
        sender.reclaim();
    }
    let census = engine.census();
    assert!(census.started > 300, "{census:?}");
    assert!(census.stolen > 30 && census.rejected > 0, "{census:?}");
    assert!(census.finished > 30 && census.released > 30, "{census:?}");
}

/// 同じフレームに何百ものノートが重なるとき (まとめて受け取る消音と、飛ばす発音) も、クリップに入って途中のノートを
/// 途中から鳴らすとき (起動し直し、位置の移動) も、コールバックは確保も解放もしない。
#[test]
fn same_frame_bursts_and_resumed_notes_cost_the_callback_no_allocation_and_no_free() {
    let mut s = Session::default();
    let mut commands = vec![
        Command::TrackAdd {
            name: "Crowd".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Clip".to_owned(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: 0.25,
        },
    ];
    // 0.25 拍 (6000 フレーム) のループに、頭から終わりまで鳴るノートが 200 個: 折り返しのフレームに、200 個の消音と
    // 200 個の発音が来る。
    commands.extend((0..200u8).map(|index| Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 30 + index % 60,
        start: 0.0,
        length: 0.25,
        velocity: 100,
    }));
    commands.push(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    for command in &commands {
        s.dispatch(command).expect("setup");
    }
    let mut stopped = s.clone();
    stopped
        .dispatch(&Command::TrackStop { track: 1.into() })
        .expect("stop");

    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 257 * 2];
    let plans = [&s, &stopped, &s, &stopped, &s];
    for round in 0..150 {
        if round % 30 == 0 {
            sender.send(plan(plans[round / 30]));
        }
        if round == 140 {
            assert_no_alloc(|| engine.locate(aoto_core::SampleFrame::new(1_000)));
        }
        assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
        assert!(engine.census().sounding <= 32);
        sender.reclaim();
    }
    let census = engine.census();
    // 折り返しを 3 回通り、そのたびに 200 個が始まる (飛ばしたぶんも数える)。途中から鳴らしたのは 32 個ずつ 3 回。
    assert!(census.started > 600, "{census:?}");
    assert!(census.released > 100 && census.stolen > 500, "{census:?}");
    assert!(out.iter().any(|x| *x != 0.0));
}

/// トランスポートの切り替わり (頭出し、鳴らし直し、ループの折り返し、カウントイン、メトロノーム、停止) も確保しない。
#[test]
fn render_never_allocates_through_seeks_loop_wraps_count_ins_and_clicks() {
    let mut s = Session::demo();
    for c in [
        Command::SceneLaunch { scene: 3.into() },
        Command::TempoSet { bpm: 300.0 },
        Command::LoopSet {
            start: 1.0.into(),
            end: 1.25.into(),
        },
        Command::LoopSetEnabled { enabled: true },
        Command::MetronomeSetEnabled { enabled: true },
        Command::CountInSet { bars: 1 },
    ] {
        s.dispatch(&c).expect("setup");
    }
    // 計画は、先に作っておく (確保する)。
    let mut plans = vec![plan(&s)];
    for c in [
        Command::TransportSeek {
            position: 1.0.into(),
        },
        Command::TransportStart,
        Command::TransportStop,
        Command::TransportStart,
        Command::ClipLaunch {
            track: 1.into(),
            scene: 3.into(),
        },
        Command::LoopSetEnabled { enabled: false },
        Command::TransportSeek {
            position: "3:2:120".parse().expect("position"),
        },
        Command::MetronomeSetEnabled { enabled: false },
        Command::TransportStop,
        Command::TransportStop,
    ] {
        s.dispatch(&c).expect("step");
        plans.push(plan(&s));
    }
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 256];
    let (mut jumps, mut counted, mut sounded) = (0, false, false);
    for plan in &plans {
        // 1 つの計画で 0.4 秒: 1/4 拍のループ (2400 フレーム) を何度も折り返し、カウントイン (4 拍 = 0.8 秒) の途中で次が届く。
        for _ in 0..150 {
            assert_no_alloc(|| engine.render(plan, &mut out));
            jumps += engine.work().jumps;
            counted |= engine.is_counting_in();
            sounded |= out.iter().any(|x| *x != 0.0);
        }
    }
    assert!(jumps > 10 && counted && sounded, "{jumps} {counted}");
    assert!(!engine.is_rolling());
}

/// 拍子がたくさん変わる曲で、カウントインを数え、変わるところを越えて拍を鳴らし、起動をそろえ、小節で移り、折り返しても、
/// 拍子の並びを写しも解放もしない。計画は、音声スレッドの外で捨てる。
#[test]
fn a_song_of_many_signatures_costs_the_callback_no_allocation_and_no_free() {
    let mut s = Session::demo();
    s.dispatch(&Command::TimeSignatureSet {
        numerator: 4,
        denominator: 8,
    })
    .expect("signature");
    for at in 1..=256_u16 {
        s.dispatch(&Command::SignatureChangeSet {
            at: f64::from(at).into(),
            numerator: if at.is_multiple_of(2) { 2 } else { 3 },
            denominator: 8,
        })
        .expect("a change");
    }
    for scene in 1..=s.project().scenes.len() {
        // 空の行は、進む先にならない。
        let _ = s.dispatch(&Command::SceneSetFollow {
            scene: scene.into(),
            count: 1,
            unit: SceneFollowUnit::Bars,
            a: SceneDeed::Any,
            chance_a: 1,
            b: SceneDeed::Nothing,
            chance_b: 0,
        });
    }
    for c in [
        Command::TempoSet { bpm: 999.0 },
        Command::LoopSet {
            start: 2.0.into(),
            end: 9.0.into(),
        },
        Command::LoopSetEnabled { enabled: true },
        Command::MetronomeSetEnabled { enabled: true },
        Command::CountInSet { bars: 2 },
        Command::TransportSeek {
            position: 3.0.into(),
        },
        Command::TransportStart,
    ] {
        s.dispatch(&c).expect("setup");
    }
    let mut plans = vec![plan(&s)];
    for c in [
        Command::SceneLaunch { scene: 3.into() },
        Command::LoopSetEnabled { enabled: false },
    ] {
        s.dispatch(&c).expect("step");
        plans.push(plan(&s));
    }
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 256];
    let (mut jumps, mut counted, mut steps) = (0, false, 0);
    for plan in &plans {
        for _ in 0..600 {
            assert_no_alloc(|| engine.render(plan, &mut out));
            jumps += engine.work().jumps;
            counted |= engine.is_counting_in();
            let row = engine.launches().row.active;
            steps = steps.max(row.map_or(0, |own| own.step));
        }
    }
    assert!(
        jumps > 3 && counted && steps > 3,
        "{jumps} {counted} {steps}"
    );
}

/// テンポが上限 (1,000) まで変わる曲で、カウントインを数え、1 フレームに何百もある変化と、1 フレームおきの変化を越え、折り返し、
/// 遅れて届いた起動を数え戻しても、確保も解放もしない。計画は、音声スレッドの外で捨てる。
#[test]
fn a_song_of_many_tempos_costs_the_callback_no_allocation_and_no_free() {
    use aoto_core::{Beats, Bpm, Tempo, TempoChange, TempoMap, TICKS_PER_BEAT};
    let bpm = |step: u32| Bpm::new(100.0 + f64::from(step * 7 % 800)).expect("a tempo");
    let changes = (0..1_000u32).map(|step| {
        // はじめの 300 は 1 tick ごと、次の 300 は 1 フレームほどごと、残りは 1/64 拍ごと。
        let ticks = match u64::from(step) {
            near @ 0..300 => near,
            near @ 300..600 => 300 + (near - 300) * 2_000,
            far => 600_300 + (far - 600) * TICKS_PER_BEAT / 64,
        };
        TempoChange {
            at: Beats::from_ticks(3 * TICKS_PER_BEAT + ticks),
            bpm: bpm(step),
        }
    });
    let map = TempoMap::new(bpm(1), changes.collect()).expect("in order");
    let mut s = Session::demo();
    for c in [
        Command::LoopSet {
            start: 2.5.into(),
            end: 9.0.into(),
        },
        Command::LoopSetEnabled { enabled: true },
        Command::MetronomeSetEnabled { enabled: true },
        Command::CountInSet { bars: 1 },
        Command::DeviceInsert {
            track: 1.into(),
            position: 2,
            kind: DeviceKind::Delay,
            chain: None,
        },
        Command::TransportSeek {
            position: 2.5.into(),
        },
        Command::TransportStart,
    ] {
        s.dispatch(&c).expect("setup");
    }
    // テンポで急になる線を、まっすぐなものと曲がったもので、どのクリップにも。1 フレームにいくつも点のあるところも。
    let points: Vec<_> = (0..600_u32)
        .map(|own| aoto_core::EnvelopePoint {
            beat: f64::from(own / 20) / 8.0 + f64::from(own % 20) / 40_000.0,
            value: [-0.9, 0.9, 0.0][own as usize % 3].into(),
            shape: aoto_core::PointShape::Line(
                aoto_core::Bend::new([0.0, 0.6][own as usize % 2]).expect("a bend"),
            ),
        })
        .collect();
    let mut drawn = 0;
    for track in 1..=s.project().tracks.len() {
        for scene in 1..=s.project().scenes.len() {
            let line = Command::EnvelopeSet {
                track: track.into(),
                scene: aoto_core::LineHome::Clip(scene.into()),
                target: "track_mix/pan".parse().expect("a target"),
                points: points.clone(),
            };
            // クリップのないところもある。
            drawn += usize::from(s.dispatch(&line).is_ok());
        }
    }
    assert!(drawn > 4, "{drawn}");
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 256];
    let (mut jumps, mut counted, mut now) = (0, false, 1_000_000_000);
    for round in 0..12u8 {
        let scene = usize::from(round % 2) + 2;
        s.press(
            &Command::SceneLaunch {
                scene: scene.into(),
            },
            now - 40_000_000,
        )
        .expect("a press");
        let heard = (s.runtime(), &aoto_pcm::Samples::NONE);
        let tempo = Tempo::changing(map.clone());
        let plan = RenderPlan::with_tempo(tempo, Generation::FIRST, s.project(), heard, 48_000);
        for _ in 0..200 {
            assert_no_alloc(|| {
                engine.hear_at(Some(now));
                engine.render(&plan, &mut out);
            });
            now += 128 * 1_000_000_000 / 48_000;
            jumps += engine.work().jumps;
            counted |= engine.is_counting_in();
        }
    }
    assert!(jumps > 3 && counted, "{jumps} {counted}");
}

/// ミキサーを動かし続けても (どの値も傾斜の途中)、メーターを書いても、確保しない。上限のトラック数で。
#[test]
fn the_mixer_and_the_meters_never_allocate() {
    use aoto_core::MixParam;
    let mut s = Session::demo();
    while s.project().tracks.len() < aoto_core::MAX_TRACKS {
        let name = "Voice".to_owned();
        s.dispatch(&Command::TrackAdd { name }).expect("track");
    }
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    let board = aoto_engine::meters::Board::default();
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 256];
    for round in 0..24u8 {
        let on = round % 2 == 0;
        let track = (usize::from(round) % 6 + 1).into();
        let commands = [
            Command::TrackSetMix {
                track,
                param: MixParam::VolumeDb,
                value: -f32::from(round),
            },
            Command::TrackSetMix {
                track,
                param: MixParam::Pan,
                value: if on { -1.0 } else { 1.0 },
            },
            Command::TrackSetMute { track, muted: on },
            Command::TrackSetOff {
                track: (usize::from(round) % 5 + 2).into(),
                off: round % 3 != 0,
            },
            Command::TrackSetSolo {
                track: 1.into(),
                soloed: on,
            },
            Command::MasterSetVolume {
                volume_db: -f32::from(round),
            },
        ];
        for command in commands {
            s.dispatch(&command).expect("mix");
        }
        let plan = plan(&s);
        assert_no_alloc(|| {
            engine.render(&plan, &mut out);
            engine.publish_meters(&board);
        });
    }
    assert!(board.read().expect("a reading").master().peak[0] > 0.0);
}

/// すべてのトラックが、フォローアクションで移り続けても (計画が途中で変わっても、ループを折り返しても)、確保も解放もしない。
#[test]
fn follow_actions_cost_the_callback_no_allocation_and_no_free() {
    let mut s = Session::demo();
    for track in 1..=s.project().tracks.len() {
        for scene in 1..=s.project().scenes.len() {
            // 空きスロットには付かない。
            let _ = s.dispatch(&Command::ClipSetFollow {
                track: track.into(),
                scene: scene.into(),
                count: 1,
                unit: FollowUnit::Beats,
                a: FollowDeed::Any,
                chance_a: 90,
                b: FollowDeed::Nothing,
                chance_b: 10,
            });
        }
    }
    for c in [
        Command::TempoSet { bpm: 999.0 },
        Command::LoopSet {
            start: 0.0.into(),
            end: 1.25.into(),
        },
        Command::SceneLaunch { scene: 3.into() },
    ] {
        s.dispatch(&c).expect("setup");
    }
    let mut plans = vec![plan(&s)];
    for c in [
        Command::LoopSetEnabled { enabled: true },
        Command::ClipClear {
            track: 1.into(),
            scene: 3.into(),
        },
        Command::Undo,
        Command::FollowSetSeed { seed: 5 },
        Command::TransportSeek {
            position: 3.0.into(),
        },
    ] {
        s.dispatch(&c).expect("step");
        plans.push(plan(&s));
    }
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 256];
    let mut follows = 0;
    for plan in &plans {
        for _ in 0..200 {
            assert_no_alloc(|| engine.render(plan, &mut out));
            follows += engine.work().follows;
            assert_no_alloc(|| engine.launches().to_words());
        }
    }
    assert!(follows > 100, "{follows}");
}

/// 上限の数のトラックが、行と一緒に 1 つのフレームで替わり続けても、確保も解放もしない。
#[test]
fn moving_rows_cost_the_callback_no_allocation_and_no_free() {
    let mut s = Session::default();
    let mut all = vec![Command::TempoSet { bpm: 999.0 }];
    let name = || "n".to_owned();
    all.extend((0..4).map(|_| Command::SceneAdd { name: name() }));
    for track in 1..=MAX_TRACKS {
        all.push(Command::TrackAdd { name: name() });
        for scene in 1..=3 {
            all.push(Command::ClipSet {
                track: track.into(),
                scene: scene.into(),
                name: name(),
            });
            all.push(Command::NoteAdd {
                track: track.into(),
                scene: scene.into(),
                pitch: 60,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            });
        }
    }
    all.extend((1..=3usize).map(|scene| Command::SceneSetFollow {
        scene: scene.into(),
        count: 1,
        unit: SceneFollowUnit::Beats,
        a: SceneDeed::Other,
        chance_a: 90,
        b: SceneDeed::Again,
        chance_b: 10,
    }));
    all.push(Command::SceneLaunch { scene: 1.into() });
    for command in &all {
        s.dispatch(command).expect("setup");
    }
    let mut plans = vec![plan(&s)];
    for c in [
        Command::TrackStop { track: 1.into() },
        Command::SceneMove {
            scene: 3.into(),
            position: 1,
        },
        Command::SceneLaunch { scene: 2.into() },
        Command::TransportSeek {
            position: 3.0.into(),
        },
    ] {
        s.dispatch(&c).expect("step");
        plans.push(plan(&s));
    }
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 256];
    let mut steps = 0;
    for plan in &plans {
        for _ in 0..120 {
            assert_no_alloc(|| engine.render(plan, &mut out));
            assert_no_alloc(|| engine.launches().to_words());
            let row = engine.launches().row.active.expect("a row");
            steps = steps.max(row.step);
        }
    }
    assert!(steps > 3, "{steps}");
}

/// 弾いた音は、鍵の表がいっぱいでも、計画が替わっても、確保も解放もしない。
#[test]
fn played_notes_never_allocate() {
    let mut session = Session::demo();
    for track in 1..=session.project().tracks.len() {
        let track = track.into();
        // リターンとグループは、録音の対象にできない。
        let _ = session.dispatch(&Command::TrackSetArm { track, armed: true });
    }
    let plans = [plan(&session), plan(&session)];
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 1024];
    let source = LiveSource(1);
    for round in 0..40u8 {
        let deeds = [
            MidiMessage::NoteOn {
                channel: 0,
                key: 30 + round,
                velocity: 90,
            },
            MidiMessage::Bend {
                channel: 0,
                value: i16::from(round) * 50,
            },
            MidiMessage::Control {
                channel: 0,
                controller: 64,
                value: 127,
            },
            MidiMessage::NoteOff {
                channel: 0,
                key: 20 + round,
            },
        ];
        let mut events = deeds.map(|message| LiveEvent {
            offset: usize::from(round) * 7,
            deed: LiveDeed::Message { source, message },
        });
        if round == 38 {
            events[3].deed = LiveDeed::ReleaseAll;
        }
        let plan = &plans[usize::from(round >= 20)];
        assert_no_alloc(|| engine.render_live(plan, &events, &mut out));
        assert!(out.iter().any(|x| *x != 0.0));
    }
}

mod sampler_support;
mod table_support;

/// サンプラーが鳴り、横取りされ、サンプルを替えられ、外され、アセットごと消され、置き場から手放されても、コールバックは
/// 確保も解放もしない。鳴っている音を最後に手放すのは、いつも置き場 (制御側)。
#[test]
fn sampler_voices_cost_the_callback_no_allocation_and_no_free() {
    use sampler_support::{sound, Studio, SR};

    let tone = |level: f64, frames: usize, channels: usize| {
        sound(SR, &vec![vec![level; frames]; channels])
    };
    let notes: Vec<_> = (0..48_u8)
        .map(|n| (36 + n, 0.002 * f64::from(n), 0.3, 100))
        .collect();
    let mut studio = Studio::playing(tone(0.1, 30_000, 2), 0.5, &notes);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0_f32; 257 * 2];
    let mut evicted = 0;
    for round in 0..60 {
        match round % 4 {
            0 => {
                let asset = studio.add(tone(0.1, 20_000 + round * 7, 1 + round / 4 % 2));
                studio.run(&[Command::TrackSetSample {
                    track: 1.into(),
                    asset: asset.into(),
                }]);
            }
            1 => studio.set(
                ParamId::SmpLoop,
                [
                    aoto_core::BandSwitch::Enabled,
                    aoto_core::BandSwitch::Disabled,
                ][round / 4 % 2],
            ),
            2 => studio.set(ParamId::SmpMode, aoto_core::SampleMode::ALL[round / 8 % 2]),
            _ => studio.run(&[Command::TrackClearSample { track: 1.into() }]),
        }
        sender.send(studio.plan());
        assert_no_alloc(|| {
            for _ in 0..30 {
                callback(&mut receiver, &mut engine, &mut out);
            }
        });
        sender.reclaim();
        // 誰も読んでいない音を、(ほぼ) すべて手放す: 残せる量を増やしながら、はじめて通るところまで。
        let (before, limit) = (studio.shelf.bytes(), studio.shelf.limit());
        let kept = (0..200).find(|kept| studio.shelf.make_room(limit - kept * 50_000).is_ok());
        assert!(kept.is_some());
        evicted += usize::from(studio.shelf.bytes() < before);
    }
    let census = engine.census();
    assert!(census.stolen > 30 && census.finished > 100, "{census:?}");
    assert!(evicted > 10, "{evicted}");
    // 文書が替われば、鳴っている音をその場で捨てる。それも、数を減らすだけ。
    let other = Session::default();
    let plan = RenderPlan::new(
        Generation::from_raw(9),
        other.project(),
        other.runtime(),
        SR,
    );
    assert_no_alloc(|| engine.render(&plan, &mut out));
    assert_eq!(engine.census().sounding, 0);
}

/// 音声ファイルから作った表も同じ: 鳴っているあいだに、別のファイルや aoto の表と取り替えられ、外され、置き場から手放されても、
/// コールバックは確保も解放もしない。
#[test]
fn own_tables_cost_the_callback_no_allocation_and_no_free() {
    use sampler_support::{sound, Studio, LAUNCH, SR};

    let notes: Vec<_> = (0..48_u8)
        .map(|n| (36 + n, 0.002 * f64::from(n), 0.3, 100))
        .collect();
    let mut studio = Studio::new(0.5, &notes);
    studio.run(&[LAUNCH]);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0_f32; 257 * 2];
    let mut evicted = 0;
    for round in 0..40 {
        match round % 4 {
            0 => {
                let edge = |at: usize| {
                    if at % 2_048 < 100 + round * 9 {
                        0.5
                    } else {
                        -0.5
                    }
                };
                let wave: Vec<f64> = (0..2_048 * (1 + round / 8)).map(edge).collect();
                let asset = table_support::add_table(&mut studio, &sound(SR, &[wave]));
                studio.run(&[Command::TrackSetTable {
                    track: 1.into(),
                    asset: asset.into(),
                }]);
            }
            1 => studio.set(ParamId::WtPosition, 0.02 * round as f32),
            2 => studio.set(ParamId::WtTable, aoto_core::WaveTable::Comb),
            _ => studio.run(&[Command::TrackClearTable { track: 1.into() }]),
        }
        sender.send(studio.plan());
        // 前の計画が返ってきて、置き場を片付けるときにも、前の表を借りている発音は、まだ鳴っている。最後に手放すのが音声スレッドになっては
        // いけない。
        for blocks in [2, 28] {
            assert_no_alloc(|| {
                for _ in 0..blocks {
                    callback(&mut receiver, &mut engine, &mut out);
                }
            });
            sender.reclaim();
            let before = studio.shelf.bytes();
            studio.shelf.trim(0);
            evicted += usize::from(studio.shelf.bytes() < before);
        }
    }
    let census = engine.census();
    assert!(census.stolen > 30 && census.finished > 100, "{census:?}");
    assert!(evicted > 5, "{evicted}");
}

/// ドラムのパッドも同じ: 足され、音を替えられ、ミュートされ、消され、横取りされ、止めあっても、確保も解放もしない。
#[test]
fn drum_pads_cost_the_callback_no_allocation_and_no_free() {
    use sampler_support::{sound, Studio, LAUNCH, SR};

    let tone = |frames: usize| sound(SR, &vec![vec![0.1; frames]; 2]);
    let notes: Vec<_> = (0..48_u8)
        .map(|n| (n, 0.002 * f64::from(n), 0.3, 100))
        .collect();
    let mut studio = Studio::new(0.5, &notes);
    let asset = studio.add(tone(30_000));
    let add = |note: u8, asset: usize| Command::PadAdd {
        track: 1.into(),
        note,
        asset: Some(asset.into()),
        low: None,
        high: None,
        name: None,
    };
    studio.run(&(0..64).map(|note| add(note, asset)).collect::<Vec<_>>());
    let group = |pad: usize| Command::DeviceSetParam {
        track: 1.into(),
        device: aoto_core::ParamHome::Pad { pad: pad.into() },
        param: ParamId::PadChoke,
        // 4 枚に 1 枚が、2 つの組のどちらか。すべてを組に入れると、止めあって発音が減り、横取りが起きない。
        value: [1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0][pad % 8].into(),
    };
    studio.run(&(1..=64).map(group).collect::<Vec<_>>());
    studio.run(&[LAUNCH]);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0_f32; 257 * 2];
    let mut evicted = 0;
    for round in 0..60_usize {
        let track = 1.into();
        match round % 4 {
            0 => {
                let asset = studio.add(tone(20_000 + round * 7));
                let sounds = (1..=64_usize).map(|pad| Command::PadSetSample {
                    track,
                    pad: pad.into(),
                    asset: Some(asset.into()),
                });
                studio.run(&sounds.collect::<Vec<_>>());
            }
            1 => {
                let pad = (round / 4 + 1).into();
                studio.run(&[Command::DeviceSetParam {
                    track: 1.into(),
                    device: aoto_core::ParamHome::Pad { pad },
                    param: ParamId::PadMute,
                    value: aoto_core::BandSwitch::Enabled.into(),
                }]);
            }
            2 => studio.run(&[Command::PadsClear { track }]),
            _ => studio.run(&[Command::Undo]),
        }
        sender.send(studio.plan());
        assert_no_alloc(|| {
            for _ in 0..30 {
                callback(&mut receiver, &mut engine, &mut out);
            }
        });
        sender.reclaim();
        let (before, limit) = (studio.shelf.bytes(), studio.shelf.limit());
        let kept = (0..200).find(|kept| studio.shelf.make_room(limit - kept * 50_000).is_ok());
        assert!(kept.is_some());
        evicted += usize::from(studio.shelf.bytes() < before);
    }
    let census = engine.census();
    assert!(census.stolen > 30 && census.finished > 100, "{census:?}");
    assert!(evicted > 10, "{evicted}");
}

/// 出口を分けたキットも同じ: 名指しを変えても、ラックの形が変わっても、チェーンごと消えても。
#[test]
fn exits_of_the_pads_cost_the_callback_no_allocation_and_no_free() {
    use aoto_core::{ChainPlace, DeviceKind};
    use sampler_support::{sound, Studio, LAUNCH, SR};

    let notes: Vec<_> = (0..32_u8)
        .map(|n| (n % 8, 0.015 * f64::from(n), 0.1, 100))
        .collect();
    let mut studio = Studio::new(0.5, &notes);
    let asset = studio.add(sound(SR, &vec![vec![0.1; 9_000]; 2]));
    let host = Host::Track(1.into());
    studio.run(
        &(0..8)
            .map(|note| Command::PadAdd {
                track: 1.into(),
                note,
                asset: Some(asset.into()),
                low: None,
                high: None,
                name: None,
            })
            .collect::<Vec<_>>(),
    );
    let insert = |position, kind, chain| Command::DeviceInsert {
        track: host,
        position,
        kind,
        chain,
    };
    let add = Command::RackChainAdd {
        track: host,
        rack: 1.into(),
        name: None,
    };
    let into = |chain: usize| {
        Some(ChainPlace::Within {
            rack: 1.into(),
            chain: chain.into(),
        })
    };
    studio.run(&[
        insert(2, DeviceKind::Drive, None),
        Command::RackGroup {
            track: host,
            first: 2.into(),
            last: 2.into(),
        },
        add.clone(),
        add.clone(),
        insert(3, DeviceKind::Saturator, into(2)),
        LAUNCH,
    ]);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0_f32; 257 * 2];
    for round in 0..60_usize {
        let named = |pad: usize| Command::PadSetChain {
            track: 1.into(),
            pad: pad.into(),
            chain: [None, Some(1), Some(2), Some(3)][(round + pad) % 4].map(Into::into),
        };
        match round % 5 {
            0 => studio.run(&(1..=8).map(named).collect::<Vec<_>>()),
            1 => studio.run(&[Command::RackChainRemove {
                track: host,
                rack: 1.into(),
                chain: 3.into(),
            }]),
            2 => studio.run(std::slice::from_ref(&add)),
            3 => studio.run(&[insert(2, DeviceKind::Gain, None)]),
            _ => studio.run(&[Command::Undo]),
        }
        sender.send(studio.plan());
        assert_no_alloc(|| {
            for _ in 0..12 {
                callback(&mut receiver, &mut engine, &mut out);
            }
        });
        sender.reclaim();
    }
    assert!(engine.census().finished > 100, "{:?}", engine.census());
}

/// スライスの引き継ぎも同じ: 隣へ続くたびに前の発音を手放しても、その音を持つ計画がもうなくても、確保も解放もしない。
#[test]
fn slices_hand_over_without_an_allocation_or_a_free() {
    use sampler_support::{sound, Studio, LAUNCH, SR};

    const PADS: usize = 32;
    let note = |pad: usize| u8::try_from(pad).expect("few pads");
    let step = 0.5 / PADS as f64;
    let notes: Vec<_> = (0..PADS)
        .map(|n| (note(n), step * n as f64, step, 127))
        .collect();
    let mut studio = Studio::new(0.5, &notes);
    // 1 枚が 375 フレーム: 120 BPM の 1/64 拍。
    let tone = || sound(SR, &vec![vec![0.1; 375 * PADS]; 2]);
    let asset = studio.add(tone());
    for pad in 0..PADS {
        let place = |at: usize| at as f32 / PADS as f32;
        let turn = |param: ParamId, value: f32| Command::DeviceSetParam {
            track: 1.into(),
            device: aoto_core::ParamHome::Pad {
                pad: (pad + 1).into(),
            },
            param,
            value: value.into(),
        };
        studio.run(&[
            Command::PadAdd {
                track: 1.into(),
                note: note(pad),
                asset: Some(asset.into()),
                low: None,
                high: None,
                name: None,
            },
            turn(ParamId::SmpEnd, place(pad + 1)),
            turn(ParamId::SmpStart, place(pad)),
            turn(ParamId::PadChoke, 1.0),
        ]);
    }
    studio.run(&[LAUNCH]);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0_f32; 257 * 2];
    let mut most = 0;
    for _ in 0..40 {
        let asset = studio.add(tone());
        let sounds = (1..=PADS).map(|pad| Command::PadSetSample {
            track: 1.into(),
            pad: pad.into(),
            asset: Some(asset.into()),
        });
        studio.run(&sounds.collect::<Vec<_>>());
        sender.send(studio.plan());
        assert_no_alloc(|| {
            for _ in 0..30 {
                callback(&mut receiver, &mut engine, &mut out);
                most = most.max(engine.census().sounding);
            }
        });
        sender.reclaim();
    }
    // 引き継いだ音は、その場で終わる: 音の替わった切れ目でだけ、消えていく前の音と 2 つになる。
    let census = engine.census();
    assert!(census.finished > 500 && most <= 2, "{most} {census:?}");
}

/// オーディオクリップも同じ: 値を変えられ (そのたびに、鳴っている発音を取り替える)、起動し直され、別の音に差し替えられ、消され、
/// 音を置き場から手放されても、コールバックは確保も解放もしない。
#[test]
fn audio_clips_cost_the_callback_no_allocation_and_no_free() {
    use aoto_core::{ClipParam, ClipRef};
    use sampler_support::{sound, Studio, SR};

    let (track, scene) = (2.into(), ClipRef::from(1));
    let mut studio = Studio::new(4.0, &[]);
    studio.run(&[
        Command::AudioTrackAdd {
            name: "Loops".to_owned(),
        },
        Command::LaunchSetQuantize {
            quantize: aoto_core::LaunchQuantize::None,
        },
    ]);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0_f32; 257 * 2];
    let (mut heard, mut evicted) = (0, 0);
    for round in 0..60_u16 {
        let edits = match round % 6 {
            0 => {
                let frames = 20_000 + usize::from(round) * 7;
                let asset = studio.add(sound(
                    SR,
                    &vec![vec![0.1; frames]; 1 + usize::from(round / 6 % 2)],
                ));
                vec![
                    Command::ClipSetAudio {
                        track,
                        scene: 1.into(),
                        asset: asset.into(),
                        name: None,
                    },
                    Command::ClipLaunch { track, scene },
                ]
            }
            1 => vec![Command::ClipSetLoopEnabled {
                track,
                scene,
                enabled: true,
            }],
            2 => vec![Command::ClipSetSound {
                track,
                scene,
                param: ClipParam::Transpose,
                value: 24.0,
            }],
            3 => vec![Command::ClipSetLength {
                track,
                scene,
                beats: 0.05,
            }],
            4 => vec![Command::ClipSetRegion {
                track,
                scene,
                start: 50,
                end: 5_000,
            }],
            _ => vec![Command::ClipClear { track, scene }],
        };
        studio.run(&edits);
        sender.send(studio.plan());
        assert_no_alloc(|| {
            for _ in 0..10 {
                callback(&mut receiver, &mut engine, &mut out);
            }
        });
        heard += usize::from(out.iter().any(|x| *x != 0.0));
        sender.reclaim();
        let (before, limit) = (studio.shelf.bytes(), studio.shelf.limit());
        let kept = (0..200).find(|kept| studio.shelf.make_room(limit - kept * 50_000).is_ok());
        assert!(kept.is_some());
        evicted += usize::from(studio.shelf.bytes() < before);
    }
    assert!(heard >= 40, "{heard}");
    assert!(evicted >= 5, "{evicted}");

    // 鳴っている途中でトラックごと消しても、戻しても。しまってあった発音は、また使える。
    let asset = studio.add(sound(SR, &[vec![0.1; 40_000]]));
    studio.run(&[Command::ClipSetAudio {
        track,
        scene: 1.into(),
        asset: asset.into(),
        name: None,
    }]);
    for _ in 0..3 {
        studio.run(&[Command::ClipLaunch { track, scene }]);
        sender.send(studio.plan());
        assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
        assert!(out.iter().any(|x| *x != 0.0));
        studio.run(&[Command::TrackRemove { track }]);
        sender.send(studio.plan());
        assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
        studio.run(&[Command::Undo]);
        sender.reclaim();
    }
}

/// 短いループの写しも同じ: ループが動き続け、写しを借りた計画が解放され、最後に読んでいた発音が消えても、コールバックは確保も解放もしない。
#[test]
fn copies_of_short_loops_cost_the_callback_no_allocation_and_no_free() {
    use sampler_support::{sound, Studio, SR};

    let notes: Vec<_> = (0..24_u8)
        .map(|n| (40 + 2 * n, 0.02 * f64::from(n), 0.1, 100))
        .collect();
    let mut studio = Studio::playing(sound(SR, &vec![vec![0.1; 20_000]; 2]), 0.5, &notes);
    studio.set(ParamId::SmpLoop, aoto_core::BandSwitch::Enabled);
    studio.set(ParamId::SmpLoopFadeMs, 0.0);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut planner = Planner::new(SR);
    let mut out = vec![0.0_f32; 257 * 2];
    for round in 0..80_u16 {
        // 48 フレームから 4,048 フレームまで。
        let around = 48 + 1_000 * (round % 5);
        studio.set(ParamId::SmpLoopEnd, f32::from(around) / 20_000.0);
        let project = studio.session.project();
        let sounds = project.assets.iter();
        let sounds = sounds.map(|asset| aoto_pcm::SoundKey::from(&asset.source));
        let samples = studio.shelf.lend(sounds);
        let runtime = studio.session.runtime();
        let plan = planner.plan_with(Generation::FIRST, project, runtime, &samples);
        sender.send(plan.expect("room"));
        assert_no_alloc(|| {
            for _ in 0..9 {
                callback(&mut receiver, &mut engine, &mut out);
            }
        });
        assert!(out.iter().any(|x| *x != 0.0));
        sender.reclaim();
    }
    assert!(engine.census().finished > 100, "{:?}", engine.census());
}

/// 伸び縮みさせる音も同じ: テンポと写しが変わり続け、写しを持つ計画が解放され、クリップが消えても、コールバックは確保も解放もしない。
/// 写しは、発音がまだ読んでいるあいだに、制御側の控えから外れる。
#[test]
fn warped_clips_cost_the_callback_no_allocation_and_no_free() {
    use aoto_core::{Beats, Bpm, ClipParam, ClipRef, Tempo, TempoChange, TempoMap};
    use sampler_support::{sound, Studio, SR};

    let bpm = |value: u32| Bpm::new(f64::from(value)).expect("a tempo");
    // 1/50 拍ごとに変わる曲。
    let changes = (1..900_u32).map(|step| TempoChange {
        at: Beats::from_f64(f64::from(step) / 50.0).expect("a beat"),
        bpm: bpm(60 + step * 37 % 300),
    });
    let map = TempoMap::new(bpm(120), changes.collect()).expect("in order");
    let (track, scene) = (2.into(), ClipRef::from(1));
    let mut studio = Studio::new(4.0, &[]);
    // 0.1 秒ごとの打音と、そのあいだの音。
    let wave = |n: usize| 0.4 * (-((n % 4_800) as f64) / 900.0).exp() * (n as f64 * 0.05).cos();
    let asset = studio.add(sound(
        SR,
        &[(0..60_000).map(wave).collect(), vec![0.1; 60_000]],
    ));
    let place = Command::ClipSetAudio {
        track,
        scene: 1.into(),
        asset: asset.into(),
        name: None,
    };
    studio.run(&[
        Command::AudioTrackAdd {
            name: "Loops".to_owned(),
        },
        Command::LaunchSetQuantize {
            quantize: aoto_core::LaunchQuantize::None,
        },
    ]);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut planner = Planner::new(SR);
    let mut out = vec![0.0_f32; 257 * 2];
    let mut heard = 0;
    for round in 0..120_u32 {
        let marker = |frame, beat| Command::WarpMarkerAdd {
            track,
            scene,
            frame,
            beat: Some(beat),
        };
        let edits = match round % 8 {
            0 => vec![
                place.clone(),
                Command::ClipSetWarpTempo {
                    track,
                    scene,
                    bpm: 60.0 + f64::from(round),
                },
                Command::ClipLaunch { track, scene },
            ],
            1 => vec![Command::TempoSet {
                bpm: 40.0 + f64::from(round) * 7.0,
            }],
            2 => vec![marker(10_000, 0.4)],
            3 => vec![Command::TransportSeek {
                position: aoto_core::SongPosition::Beats(1.3),
            }],
            4 => vec![Command::ClipSetSound {
                track,
                scene,
                param: ClipParam::Transpose,
                value: if round % 16 == 4 { 48.0 } else { -48.0 },
            }],
            5 => vec![Command::ClipSetLoopEnabled {
                track,
                scene,
                enabled: true,
            }],
            6 => vec![Command::ClipSetWarp {
                track,
                scene,
                enabled: false,
            }],
            _ => vec![Command::ClipClear { track, scene }],
        };
        studio.run(&edits);
        let project = studio.session.project();
        let sounds = project.assets.iter();
        let sounds = sounds.map(|asset| aoto_pcm::SoundKey::from(&asset.source));
        let samples = studio.shelf.lend(sounds);
        let runtime = studio.session.runtime();
        // 半分は、いつもの制御側から。半分は、作ってすぐに捨てられる制御側から。
        // 8 回ごとに、途中でテンポの変わる曲と、変わらない曲。
        let tempo = (round / 8 % 2 == 1).then(|| Tempo::changing(map.clone()));
        let plan = if round % 2 == 0 {
            planner.with_tempo(tempo);
            let plan = planner.plan_with(Generation::FIRST, project, runtime, &samples);
            plan.expect("room")
        } else if let Some(tempo) = tempo {
            RenderPlan::with_tempo(
                tempo,
                Generation::FIRST,
                studio.session.project(),
                (studio.session.runtime(), &studio.samples()),
                SR,
            )
        } else {
            studio.plan()
        };
        sender.send(plan);
        assert_no_alloc(|| {
            for _ in 0..12 {
                callback(&mut receiver, &mut engine, &mut out);
            }
        });
        sender.reclaim();
        heard += usize::from(out.iter().any(|x| *x != 0.0));
    }
    assert!(heard >= 80, "{heard}");
}

/// マーカーが上限近くまである音も同じ: 1 つのブロックで何十ものマーカーを越え、区間ごとに、もとの速さと伸び縮みが入れ替わっても、コールバックは
/// 確保も解放もしない。
#[test]
fn a_thousand_sections_cost_the_callback_no_allocation_and_no_free() {
    use aoto_core::{ClipRef, WarpMarker};
    use sampler_support::{sound, Studio, SR};

    const MARKERS: u64 = 1_000;
    const GAP: u64 = 60;
    let frames = MARKERS * GAP;
    let (track, scene) = (2.into(), ClipRef::from(1));
    let mut studio = Studio::new(4.0, &[]);
    let wave = |n: u64| 0.4 * (n as f64 * 0.05).cos();
    let asset = studio.add(sound(SR, &[(0..frames).map(wave).collect()]));
    studio.run(&[
        Command::AudioTrackAdd {
            name: "Written".to_owned(),
        },
        Command::LaunchSetQuantize {
            quantize: aoto_core::LaunchQuantize::None,
        },
        Command::ClipSetAudio {
            track,
            scene: 1.into(),
            asset: asset.into(),
            name: None,
        },
        Command::TempoSet { bpm: 120.0 },
    ]);
    // 60 フレームずつ、120 BPM と、その 1.5 倍の長さを、3 区間ごとに。
    let own = 120.0 / 60.0 / f64::from(SR);
    let mut beat = 0.0;
    let mut markers = Vec::new();
    for marker in 0..=MARKERS {
        markers.push(WarpMarker {
            frame: marker * GAP,
            beat,
        });
        beat += GAP as f64 * own * if marker / 3 % 2 == 0 { 1.0 } else { 1.5 };
    }
    let whole = beat * 60.0 * f64::from(SR) / frames as f64;
    let inner = &markers[1..markers.len() - 1];
    studio.run(&[Command::ClipSetWarpTempo {
        track,
        scene,
        bpm: whole,
    }]);
    studio.run(
        &inner
            .iter()
            .map(|own| Command::WarpMarkerAdd {
                track,
                scene,
                frame: own.frame,
                beat: Some(own.beat),
            })
            .collect::<Vec<_>>(),
    );
    studio.run(&[Command::ClipLaunch { track, scene }]);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0_f32; 2_048 * 2];
    let mut heard = 0;
    for round in 0..40_u32 {
        // ときどき、区間の途中でテンポが動く: どの区間も、読み方が入れ替わる。
        let bpm = if round % 10 < 7 { 120.0 } else { 80.0 };
        studio.run(&[Command::TempoSet { bpm }]);
        sender.send(studio.plan());
        assert_no_alloc(|| callback(&mut receiver, &mut engine, &mut out));
        sender.reclaim();
        heard += usize::from(out.iter().any(|x| *x != 0.0));
    }
    assert!(heard >= 30, "{heard}");
}

/// 弾いたサンプラーの音も同じ: 離したあとのワンショットを横取りしても、止めても、音を外した計画に替わっても、確保も解放もしない。
#[test]
fn played_sampler_notes_never_allocate_or_free() {
    use sampler_support::{sound, Studio, SR};

    let mut studio = Studio::playing(sound(SR, &[vec![0.1; 30_000]]), 4.0, &[]);
    studio.set(ParamId::SmpMode, aoto_core::SampleMode::OneShot);
    studio.run(&[Command::TrackSetArm {
        track: 1.into(),
        armed: true,
    }]);
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0_f32; 257 * 2];
    let source = LiveSource(1);
    for round in 0..120_u8 {
        match round {
            60 => studio.run(&[Command::TrackClearSample { track: 1.into() }]),
            _ => studio.set(ParamId::SmpGainDb, f32::from(round) / 100.0),
        }
        sender.send(studio.plan());
        let key = 40 + round % 60;
        let message = |message| LiveDeed::Message { source, message };
        let velocity = 90;
        let press = MidiMessage::NoteOn {
            channel: 0,
            key,
            velocity,
        };
        let lift = MidiMessage::NoteOff { channel: 0, key };
        let mut events = [press, lift]
            .map(message)
            .map(|deed| LiveEvent { offset: 0, deed });
        events[1].offset = 9;
        if round == 100 {
            events[1].deed = LiveDeed::ReleaseAll;
        }
        assert_no_alloc(|| {
            let plan = receiver.latest().expect("a plan");
            engine.render_live(plan, &events, &mut out);
        });
        sender.reclaim();
    }
    let census = engine.census();
    assert!(census.stolen > 10 && census.sounding == 0, "{census:?}");
}

/// クリップのエンベロープが値を動かしているあいだも、頭出しも、起動も、点の書き換えも、先のデバイスを消しても、確保も解放もしない。
#[test]
fn moving_values_with_envelopes_never_allocates_or_frees() {
    let mut s = Session::demo();
    let echo = s.project().tracks.len() + 1;
    let set = |to: &str, points: &str| Command::EnvelopeSet {
        track: 2.into(),
        scene: 3.into(),
        target: to.parse().unwrap(),
        points: (points.split_whitespace())
            .map(|own| own.parse().unwrap())
            .collect(),
    };
    let insert = |position, kind| Command::DeviceInsert {
        track: 2.into(),
        position,
        kind,
        chain: None,
    };
    let mut steps = vec![
        Command::ReturnAdd { name: "r".into() },
        insert(2, DeviceKind::Saturator),
        insert(3, DeviceKind::Limiter),
        insert(4, DeviceKind::Eq),
        Command::SendSet {
            track: 2.into(),
            to: echo.into(),
            level_db: -6.0,
        },
        set("device_param/2/sat_drive_db", "0:0 1:20"),
        set("device_param/3/lim_ceiling_db", "0:0 0.1:-9:hold 0.2:-3"),
        set("device_param/4/eq_bell1_db", "0:-18 1:18"),
        set("track_mix/volume_db", "0:0:hold 0.05:-9"),
        set(&format!("send_level/{echo}"), "0:-60 0.5:0"),
        Command::SceneLaunch { scene: 3.into() },
    ];
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0_f32; 1_024];
    for round in 0..60 {
        for step in &steps {
            s.dispatch(step).unwrap();
        }
        steps = vec![match round {
            10 => insert(2, DeviceKind::Saturator),
            20 => Command::DeviceMove {
                track: 2.into(),
                device: 3.into(),
                position: 5,
                chain: None,
            },
            30 => Command::DeviceRemove {
                track: 2.into(),
                device: 2.into(),
            },
            40 => Command::TrackStop { track: 2.into() },
            45 | 50 => Command::SceneLaunch { scene: 3.into() },
            _ if round % 3 == 0 => Command::TransportSeek {
                position: "1.5".parse().unwrap(),
            },
            _ => set(
                "track_mix/pan",
                &format!("0:0 {}:1", 0.1 + f64::from(round)),
            ),
        }];
        sender.send(plan(&s));
        assert_no_alloc(|| {
            let plan = receiver.latest().expect("a plan");
            engine.render(plan, &mut out);
        });
        sender.reclaim();
    }
    assert!(out.iter().any(|x| *x != 0.0));
}

/// マスターの線が音量とデバイスを動かしているあいだも、頭出し・停止・点の書き換え・線の抜き差し・遅れの長くなる計画への取り替えのどれも、
/// 確保も解放もしない。
#[test]
fn moving_the_master_along_the_song_never_allocates_or_frees() {
    let mut s = Session::demo();
    let set = |to: &str, points: &str| Command::EnvelopeSet {
        track: HostRef::Master,
        scene: LineHome::Song,
        target: to.parse().unwrap(),
        points: (points.split_whitespace())
            .map(|own| own.parse().unwrap())
            .collect(),
    };
    let insert = |position, kind| Command::DeviceInsert {
        track: HostRef::Master,
        position,
        kind,
        chain: None,
    };
    let mut steps = vec![
        insert(1, DeviceKind::Limiter),
        insert(2, DeviceKind::Eq),
        set("track_mix/volume_db", "0:-9 1:0"),
        set("device_param/2/eq_bell1_db", "0:-18 1:18"),
        Command::SceneLaunch { scene: 3.into() },
    ];
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0_f32; 1_024];
    let mut heard = 0;
    for round in 0..60 {
        for step in &steps {
            s.dispatch(step).unwrap();
        }
        steps = vec![match round {
            10 | 25 => insert(1, DeviceKind::Saturator),
            20 | 50 => Command::DeviceRemove {
                track: HostRef::Master,
                device: 1.into(),
            },
            30 => Command::EnvelopeClear {
                track: HostRef::Master,
                scene: LineHome::Song,
                target: "track_mix/volume_db".parse().unwrap(),
            },
            40 => Command::TransportStop,
            45 => Command::SceneLaunch { scene: 3.into() },
            _ if round % 3 == 0 => Command::TransportSeek {
                position: "1.5".parse().unwrap(),
            },
            _ => set(
                "track_mix/volume_db",
                &format!("0:0 {}:-6", 0.1 + f64::from(round)),
            ),
        }];
        sender.send(plan(&s));
        assert_no_alloc(|| {
            let plan = receiver.latest().expect("a plan");
            engine.render(plan, &mut out);
        });
        heard += usize::from(out.iter().any(|x| *x != 0.0));
        sender.reclaim();
    }
    assert!(heard > 40, "{heard}");
}

/// マスターの LFO が音量とデバイスを揺らしているあいだも (線と一緒でも、LFO だけでも)、頭出し・停止・量の書き換え・LFO の抜き差し・遅れの
/// 長くなる計画への取り替えのどれも、確保も解放もしない。
#[test]
fn swaying_the_master_with_lfos_never_allocates_or_frees() {
    let mut s = Session::demo();
    let set = |to: &str, points: &str| Command::EnvelopeSet {
        track: HostRef::Master,
        scene: LineHome::Song,
        target: to.parse().unwrap(),
        points: (points.split_whitespace())
            .map(|own| own.parse().unwrap())
            .collect(),
    };
    let add = |rate| Command::LfoAdd {
        track: HostRef::Master,
        shape: aoto_core::LfoShape::Sine,
        rate,
    };
    let depth = |lfo: usize, to: &str, depth| Command::LfoSetDepth {
        track: HostRef::Master,
        lfo: lfo.into(),
        target: to.parse().unwrap(),
        depth,
    };
    let insert = |position, kind| Command::DeviceInsert {
        track: HostRef::Master,
        position,
        kind,
        chain: None,
    };
    let mut steps = vec![
        insert(1, DeviceKind::Limiter),
        insert(2, DeviceKind::Eq),
        set("track_mix/volume_db", "0:-9 1:0"),
        add(aoto_core::LfoRate::Hz(20.0)),
        depth(1, "track_mix/volume_db", 0.1),
        depth(1, "device_param/2/eq_bell1_db", 0.5),
        add(aoto_core::LfoRate::Beats(0.25)),
        depth(2, "device_param/2/eq_bell1_db", 0.5),
        Command::SceneLaunch { scene: 3.into() },
    ];
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0_f32; 1_024];
    let mut heard = 0;
    for round in 0..60 {
        for step in &steps {
            s.dispatch(step).unwrap();
        }
        steps = vec![match round {
            10 | 25 => insert(1, DeviceKind::Saturator),
            20 | 50 => Command::DeviceRemove {
                track: HostRef::Master,
                device: 1.into(),
            },
            30 => Command::EnvelopeClear {
                track: HostRef::Master,
                scene: LineHome::Song,
                target: "track_mix/volume_db".parse().unwrap(),
            },
            35 => Command::LfoRemove {
                track: HostRef::Master,
                lfo: 1.into(),
            },
            40 => Command::TransportStop,
            45 => Command::SceneLaunch { scene: 3.into() },
            _ if round % 3 == 0 => Command::TransportSeek {
                position: "1.5".parse().unwrap(),
            },
            // LFO 1 は途中で消えるので、いつもある、終わりのものを。
            _ => depth(
                if round < 35 { 2 } else { 1 },
                "track_mix/volume_db",
                0.01 * (round % 7) as f32,
            ),
        }];
        sender.send(plan(&s));
        assert_no_alloc(|| {
            let plan = receiver.latest().expect("a plan");
            engine.render(plan, &mut out);
        });
        heard += usize::from(out.iter().any(|x| *x != 0.0));
        sender.reclaim();
    }
    assert!(heard > 40, "{heard}");
}

/// 上限いっぱいの LFO が、すべてのトラックの値を揺らしているあいだも、頭出し・停止・速さの書き換え・先のデバイスの抜き差し・遅れの
/// 長くなる計画への取り替えのどれも、確保も解放もしない。
#[test]
fn moving_values_with_lfos_never_allocates_or_frees() {
    use aoto_core::LfoShape::{SampleHold, SawDown, SawUp, Sine, Square, Triangle};
    let shapes = [Sine, Triangle, SawUp, SawDown, Square, SampleHold];
    let mut s = Session::demo();
    let tracks = s.project().tracks.len();
    for track in 1..=tracks {
        let devices = s.project().tracks[track - 1].devices.clone();
        let mut knobs = devices
            .iter()
            .flat_map(|own| {
                let params = own.kind().params().iter();
                let linear = params
                    .filter(|own| own.descriptor().automation == aoto_core::Automation::Linear);
                linear.map(|param| aoto_core::EnvelopeTargetRef::DeviceParam {
                    device: aoto_core::Ref::Id { id: own.id },
                    param: *param,
                })
            })
            .cycle();
        for lfo in 1..=aoto_core::MAX_LFOS_PER_TRACK {
            let shape = shapes[lfo % shapes.len()];
            let rate = if lfo % 2 == 0 { "0.125" } else { "17hz" }.parse().unwrap();
            s.dispatch(&Command::LfoAdd {
                track: track.into(),
                shape,
                rate,
            })
            .unwrap();
            for target in knobs.by_ref().take(aoto_core::MAX_LFO_TARGETS) {
                s.dispatch(&Command::LfoSetDepth {
                    track: track.into(),
                    lfo: lfo.into(),
                    target,
                    depth: 0.2,
                })
                .unwrap();
            }
        }
    }
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0_f32; 1_024];
    let mut step = Command::SceneLaunch { scene: 3.into() };
    let mut heard = false;
    for round in 0..80 {
        s.dispatch(&step).unwrap();
        step = match round {
            10 | 30 => Command::DeviceInsert {
                track: 2.into(),
                position: 2,
                kind: DeviceKind::Limiter,
                chain: None,
            },
            20 => Command::DeviceRemove {
                track: 2.into(),
                device: 3.into(),
            },
            40 => Command::TransportStop,
            45 => Command::SceneLaunch { scene: 3.into() },
            60 => Command::LfoRemove {
                track: 2.into(),
                lfo: 1.into(),
            },
            _ if round % 3 == 0 => Command::TransportSeek {
                position: "1.5".parse().unwrap(),
            },
            _ => Command::LfoSetRate {
                track: 2.into(),
                lfo: 2.into(),
                rate: aoto_core::LfoRate::Beats(0.1 + f64::from(round)),
            },
        };
        sender.send(plan(&s));
        assert_no_alloc(|| {
            let plan = receiver.latest().expect("a plan");
            engine.render(plan, &mut out);
        });
        sender.reclaim();
        assert!(out.iter().all(|x| x.is_finite()));
        heard |= out.iter().any(|x| *x != 0.0);
    }
    assert!(heard);
}

/// 1 つのクリップの上限いっぱい (32 本、どれも 4,096 点) を、1 ブロックに集めても、離れたところへの頭出しと、線を引き直した計画への
/// 取り替えを混ぜても、確保も解放もしない。
#[test]
fn the_most_envelopes_and_points_cost_the_callback_no_allocation_and_no_free() {
    const POINTS: usize = aoto_core::MAX_ENVELOPE_POINTS;
    let mut s = Session::demo();
    let kinds = [DeviceKind::Eq, DeviceKind::Compressor, DeviceKind::Limiter];
    for kind in kinds {
        let at = Command::DeviceInsert {
            track: 2.into(),
            position: 2,
            kind,
            chain: None,
        };
        s.dispatch(&at).unwrap();
    }
    // `width` 拍に、すべての点を集めた線。
    let lanes = |s: &Session, width: f64| {
        let devices = s.project().tracks[1].devices.iter();
        let params =
            devices.flat_map(|own| own.kind().params().iter().map(|param| (own.id, *param)));
        let numbers = params.filter_map(|(id, param)| {
            let own = param.descriptor();
            let aoto_core::Range::Number { min, max, .. } = own.range else {
                return None;
            };
            (own.automation == aoto_core::Automation::Linear).then_some((id, param, [max, min]))
        });
        let lanes = numbers.map(|(id, param, ends)| Command::EnvelopeSet {
            track: 2.into(),
            scene: 3.into(),
            target: aoto_core::EnvelopeTarget::DeviceParam {
                device: aoto_core::Ref::Id { id },
                param,
            },
            points: (0..POINTS)
                .map(|at| aoto_core::EnvelopePoint {
                    beat: 0.1 + width * at as f64 / POINTS as f64,
                    value: ends[at % 2].into(),
                    shape: aoto_core::PointShape::LINEAR,
                })
                .collect(),
        });
        lanes
            .take(aoto_core::MAX_ENVELOPES_PER_CLIP)
            .collect::<Vec<_>>()
    };
    let (mut sender, mut receiver) = exchange(Capacity::of::<4>());
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0_f32; 1_024];
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .unwrap();
    for round in 0..12 {
        if round % 4 == 0 {
            let lanes = lanes(&s, if round == 4 { 3.0 } else { 0.01 });
            assert_eq!(lanes.len(), aoto_core::MAX_ENVELOPES_PER_CLIP);
            for lane in &lanes {
                s.dispatch(lane).unwrap();
            }
        } else if round % 4 == 2 {
            let position = if round == 6 { "3" } else { "0.09" };
            let position = position.parse().unwrap();
            s.dispatch(&Command::TransportSeek { position }).unwrap();
        }
        sender.send(plan(&s));
        assert_no_alloc(|| {
            let plan = receiver.latest().expect("a plan");
            engine.render(plan, &mut out);
        });
        sender.reclaim();
        assert!(out.iter().all(|x| x.is_finite()));
    }
}
