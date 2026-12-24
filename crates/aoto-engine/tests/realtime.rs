//! 音声スレッドで呼ぶ `Engine::render` がメモリ確保をしないことを検査する。

#![cfg(test)]

use aoto_core::{Command, Distortion, Filter, Generation, Session};
use aoto_engine::Engine;
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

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
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 2048];
    for _ in 0..50 {
        assert_no_alloc(|| engine.render(Generation::FIRST, s.project(), s.runtime(), &mut out));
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
        assert_no_alloc(|| engine.render(Generation::FIRST, s.project(), s.runtime(), &mut out));
        assert!(out.iter().any(|x| *x != 0.0));
        s.dispatch(&Command::TrackRemove {
            track: (round * 7 % 60 + 1).into(),
        })
        .expect("remove");
        if round % 2 == 0 {
            assert_no_alloc(|| {
                engine.render(Generation::FIRST, s.project(), s.runtime(), &mut out);
            });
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

    let mut engine = Engine::new(48_000);
    let mut long = vec![0.0f32; 96_000];
    let mut short = vec![0.0f32; 256];
    assert_no_alloc(|| {
        engine.render(Generation::FIRST, s.project(), s.runtime(), &mut long);
        for round in 0..40 {
            let session = if round % 2 == 0 { &slower } else { &s };
            engine.render(
                Generation::FIRST,
                session.project(),
                session.runtime(),
                &mut short,
            );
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
}
