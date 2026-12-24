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
