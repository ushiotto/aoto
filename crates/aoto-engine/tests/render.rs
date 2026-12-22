use aoto_core::{Command, Project, Session};
use aoto_engine::{analyze, render_offline, Engine};

const SR: u32 = 48_000;

fn playing_demo() -> Session {
    let mut s = Session::new(Project::demo());
    s.dispatch(&Command::SceneLaunch { scene: 3 })
        .expect("launch");
    s
}

#[test]
fn nothing_playing_is_silent() {
    let out = render_offline(&Project::demo(), SR, 4800);
    assert!(out.iter().all(|s| *s == 0.0));
    assert_eq!(analyze(&out, SR).peak_db, None);
}

#[test]
fn launched_scene_makes_sound() {
    let stats = analyze(&render_offline(&playing_demo().project, SR, 48_000), SR);
    let peak = stats.peak_db.expect("sound");
    assert!(peak > -30.0 && peak < 6.0, "peak {peak}");
}

#[test]
fn output_does_not_depend_on_block_size() {
    let project = playing_demo().project;
    let whole = render_offline(&project, SR, 10_000);
    let mut engine = Engine::new(SR);
    let mut chunked = vec![0.0f32; 20_000];
    let mut rest = chunked.as_mut_slice();
    for frames in [1usize, 63, 64, 512, 1000, 8360] {
        let (head, tail) = rest.split_at_mut(frames * 2);
        engine.render(&project, head);
        rest = tail;
    }
    assert!(rest.is_empty());
    assert_eq!(whole, chunked);
}

#[test]
fn gain_can_push_past_0db_and_nothing_limits_it() {
    let mut s = playing_demo();
    let before = analyze(&render_offline(&s.project, SR, 48_000), SR);
    for track in 1..=6 {
        s.dispatch(&Command::TrackSetGain { track, db: 24.0 })
            .expect("gain");
    }
    let after = analyze(&render_offline(&s.project, SR, 48_000), SR);
    let diff = after.peak_db.expect("sound") - before.peak_db.expect("sound");
    assert!((diff - 24.0).abs() < 0.01, "diff {diff}");
    assert!(after.samples_over_0db > 0);
}

#[test]
fn drive_folds_instead_of_growing() {
    let mut s = Session::new(Project::demo());
    s.dispatch(&Command::ClipLaunch { track: 2, scene: 3 })
        .expect("launch");
    let clean = analyze(&render_offline(&s.project, SR, 48_000), SR);
    s.dispatch(&Command::TrackSetDrive { track: 2, db: 36.0 })
        .expect("drive");
    let driven = analyze(&render_offline(&s.project, SR, 48_000), SR);
    assert!(driven.peak_db.expect("sound") <= 0.001);
    assert!(driven.rms_db.expect("sound") > clean.rms_db.expect("sound") + 6.0);
    assert_eq!(driven.samples_over_0db, 0);
}
