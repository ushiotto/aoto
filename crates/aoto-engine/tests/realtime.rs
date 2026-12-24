//! 音声スレッドで通る経路 (計画の受け取り `exchange::Receiver::latest` と `Engine::render`) が、
//! メモリの確保も解放もしないことを検査する。
//!
//! `assert_no_alloc` の中で確保か解放が起きると、その場でプロセスが止まる (`AllocDisabler` は、確保・解放・
//! 大きさの変更のどれも数える。解放で止まることは `aoto-harness/tests/realtime_guard.rs` が確かめる)。
//! 落ちたら、確保を計画を作る側 (`plan::Planner`、制御側) か `Engine::new` へ移す。
//! 計画は音声スレッドでは解放しない: いらなくなったものは `exchange` が制御側へ返す。

#![cfg(test)]

use aoto_core::{Command, Distortion, Filter, Generation, Session};
use aoto_engine::exchange::{exchange, Capacity};
use aoto_engine::plan::{ClipPlan, EventList, RenderPlan};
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
    s.dispatch(&Command::TrackSetDrive {
        track: 2.into(),
        db: 24.0,
    })
    .expect("drive");
    for c in [
        Command::TrackSetDrive {
            track: 1.into(),
            db: 12.0,
        },
        Command::TrackSetDistortion {
            track: 1.into(),
            distortion: Distortion::Clip,
        },
        Command::TrackSetCrushBits {
            track: 3.into(),
            bits: 6,
        },
        Command::TrackSetCrushRate {
            track: 3.into(),
            hz: 8000.0,
        },
        Command::TrackSetFilter {
            track: 5.into(),
            filter: Filter::Bandpass,
        },
        Command::TrackSetResonance {
            track: 5.into(),
            amount: 0.7,
        },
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
            Command::TrackSetFilter {
                track: track.into(),
                filter: Filter::Lowpass,
            },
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

    let (fast, slow) = (plan(&s), plan(&slower));
    let mut engine = Engine::new(48_000);
    let mut long = vec![0.0f32; 96_000];
    let mut short = vec![0.0f32; 256];
    assert_no_alloc(|| {
        engine.render(&fast, &mut long);
        for round in 0..40 {
            engine.render(if round % 2 == 0 { &slow } else { &fast }, &mut short);
        }
    });
    assert!(long.iter().any(|x| *x != 0.0));
    assert!(short.iter().any(|x| *x != 0.0));

    // 部品を直接呼んでも確保しない (置き場を作る EventBuffer::new だけが確保する)。
    let clip = s.project().tracks[0].clips[0].as_ref().expect("clip");
    let mut buffer = EventBuffer::new();
    let events = assert_no_alloc(|| {
        let mut timeline =
            Timeline::new(SampleRate::clamped(48_000), Bpm::clamped(s.project().tempo));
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

    // 索引で引く側も確保しない (置き場を作る EventList::new だけが確保する)。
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
    let mut list = EventList::new();
    for session in [&s, &shorter] {
        let clip = session.project().tracks[0].clips[0].as_ref().expect("clip");
        let timeline = Timeline::new(
            SampleRate::clamped(48_000),
            Bpm::clamped(session.project().tempo),
        );
        let index = ClipPlan::new(clip, timeline.whole_ticks_per_frame());
        let events = assert_no_alloc(|| {
            let mut events = 0usize;
            let mut start = SampleFrame::new(12_345);
            let end = start.saturating_add(200_000);
            let mut fills = 0;
            while start < end {
                let rest = FrameRange::new(start, end).expect("range");
                let filled = index.fill_sounding(&timeline, rest, &mut list);
                start = filled.map_or(end, FrameRange::end);
                events += list.events().len() + list.sounding().len();
                fills += 1;
            }
            assert!(fills > 1, "1 度に入りきる大きさでは、あふれを試せない");
            events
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
            0 => Command::TrackSetGain {
                track: 1.into(),
                db: -f32::from(round % 12),
            },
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
            receiver.latest().map(RenderPlan::bpm),
            Some(aoto_core::Bpm::clamped(s.project().tempo))
        );
    }
}
