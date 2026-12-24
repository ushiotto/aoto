//! 音声スレッドで呼ぶ `Engine::render` がメモリ確保をしないことを検査する。

#![cfg(test)]

use aoto_core::{Command, Distortion, Filter, Project, Session};
use aoto_engine::Engine;
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn render_never_allocates() {
    let mut s = Session::new(Project::demo());
    s.dispatch(&Command::SceneLaunch { scene: 3 })
        .expect("launch");
    s.dispatch(&Command::TrackSetDrive { track: 2, db: 24.0 })
        .expect("drive");
    for c in [
        Command::TrackSetDrive { track: 1, db: 12.0 },
        Command::TrackSetDistortion {
            track: 1,
            distortion: Distortion::Clip,
        },
        Command::TrackSetCrushBits { track: 3, bits: 6 },
        Command::TrackSetCrushRate {
            track: 3,
            hz: 8000.0,
        },
        Command::TrackSetFilter {
            track: 5,
            filter: Filter::Bandpass,
        },
        Command::TrackSetResonance {
            track: 5,
            amount: 0.7,
        },
    ] {
        s.dispatch(&c).expect("shape");
    }
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 2048];
    for _ in 0..50 {
        assert_no_alloc(|| engine.render(s.project(), &mut out));
    }
    assert!(out.iter().any(|x| *x != 0.0));
}
