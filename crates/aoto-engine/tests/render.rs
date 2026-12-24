#![cfg(test)]
use aoto_core::{Command, Distortion, Filter, Instrument, Project, Session};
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
    let stats = analyze(&render_offline(playing_demo().project(), SR, 48_000), SR);
    let peak = stats.peak_db.expect("sound");
    assert!(peak > -30.0 && peak < 6.0, "peak {peak}");
}

/// 音作りの項目をすべて使ったデモ (状態を持つ処理がすべて動く)。
fn shaped_demo() -> Session {
    let mut s = playing_demo();
    for c in [
        Command::TrackSetDrive { track: 1, db: 18.0 },
        Command::TrackSetDistortion {
            track: 1,
            distortion: Distortion::Clip,
        },
        Command::TrackSetCrushBits { track: 2, bits: 4 },
        Command::TrackSetCrushRate {
            track: 2,
            hz: 6000.0,
        },
        Command::TrackSetFilter {
            track: 3,
            filter: Filter::Lowpass,
        },
        Command::TrackSetCutoff {
            track: 3,
            hz: 900.0,
        },
        Command::TrackSetResonance {
            track: 3,
            amount: 0.9,
        },
        Command::TrackSetFilter {
            track: 5,
            filter: Filter::Highpass,
        },
        Command::TrackSetCrushRate {
            track: 5,
            hz: 11025.0,
        },
    ] {
        s.dispatch(&c).expect("shape");
    }
    s
}

/// 1 トラックに 1 拍めから 2 拍ぶんのノートを 1 つ置いて鳴らす。120 BPM なので 1 秒。
fn solo(instrument: Instrument, pitch: u8) -> Session {
    let mut s = Session::default();
    for c in [
        Command::TrackAdd {
            name: "Solo".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1,
            scene: 1,
            name: "One".to_owned(),
        },
        Command::NoteAdd {
            track: 1,
            scene: 1,
            pitch,
            start: 0.0,
            length: 2.0,
            velocity: 127,
        },
        Command::TrackSetInstrument {
            track: 1,
            instrument,
        },
        Command::ClipLaunch { track: 1, scene: 1 },
    ] {
        s.dispatch(&c).expect("setup");
    }
    s
}

fn left(samples: &[f32]) -> Vec<f64> {
    samples.iter().step_by(2).map(|s| f64::from(*s)).collect()
}

/// 符号が変わる回数 (1 秒あたり)。音の高さのおおまかな目安。
fn crossings_per_second(samples: &[f32]) -> f64 {
    let x = left(samples);
    let n = x
        .windows(2)
        .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
        .count();
    n as f64 * f64::from(SR) / x.len() as f64
}

/// 周波数 `hz` の成分の大きさ (dB、相対値)。
fn level_at(samples: &[f32], hz: f64) -> f64 {
    let x = left(samples);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let window = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / x.len() as f64).cos();
        let phase = std::f64::consts::TAU * hz * i as f64 / f64::from(SR);
        re += v * window * phase.cos();
        im += v * window * phase.sin();
    }
    20.0 * (re.hypot(im) / x.len() as f64).log10()
}

fn rms_db(s: &Session, frames: usize) -> f64 {
    analyze(&render_offline(s.project(), SR, frames), SR)
        .rms_db
        .expect("sound")
}

#[test]
fn kick_is_low_and_hat_is_high() {
    let kick = render_offline(solo(Instrument::Kick, 33).project(), SR, 24_000);
    let hat = render_offline(solo(Instrument::Hat, 60).project(), SR, 24_000);
    let (kick_rate, hat_rate) = (crossings_per_second(&kick), crossings_per_second(&hat));
    assert!(kick_rate < 400.0, "kick {kick_rate}");
    assert!(hat_rate > 4000.0, "hat {hat_rate}");
    // キックは叩いた直後が大きく、0.5 秒後にはほぼ消えている。
    let head = analyze(&kick[..9600], SR).peak_db.expect("sound");
    let tail = analyze(&kick[48_000 - 2400..], SR).peak_db.expect("sound");
    assert!(head > -3.0 && head <= 0.0, "head {head}");
    assert!(tail < head - 20.0, "tail {tail}");
}

#[test]
fn longer_hat_notes_ring_longer() {
    let mut s = solo(Instrument::Hat, 60);
    let open = render_offline(s.project(), SR, 12_000);
    s.dispatch(&Command::NotesClear { track: 1, scene: 1 })
        .expect("clear");
    s.dispatch(&Command::NoteAdd {
        track: 1,
        scene: 1,
        pitch: 60,
        start: 0.0,
        length: 0.25,
        velocity: 127,
    })
    .expect("short");
    let closed = render_offline(s.project(), SR, 12_000);
    // 50 ms 後から 100 ms 後まで: 短いノートはもう鳴っていない。
    let window = 4800..9600;
    let open_tail = analyze(&open[window.clone()], SR).rms_db.expect("open");
    let closed_tail = analyze(&closed[window], SR).rms_db.unwrap_or(-200.0);
    assert!(
        open_tail > closed_tail + 12.0,
        "{open_tail} vs {closed_tail}"
    );
}

#[test]
fn saw_aliasing_is_suppressed() {
    // ノート 108 (4186 Hz) の 11 倍音は 46046 Hz。48 kHz では 1954 Hz に折り返す。
    // 何もしないノコギリ波だと基音の -21 dB (1/11) で聞こえてしまう。
    let out = render_offline(solo(Instrument::Saw, 108).project(), SR, 48_000);
    let fundamental = level_at(&out, 4186.009);
    let alias = level_at(&out, 48_000.0 - 11.0 * 4186.009);
    assert!(alias < fundamental - 40.0, "alias {}", alias - fundamental);
}

#[test]
fn hard_clip_stops_at_0db_and_gain_still_goes_past_it() {
    let mut s = solo(Instrument::Saw, 41);
    let clean = rms_db(&s, 48_000);
    s.dispatch(&Command::TrackSetDistortion {
        track: 1,
        distortion: Distortion::Clip,
    })
    .expect("clip");
    s.dispatch(&Command::TrackSetDrive { track: 1, db: 36.0 })
        .expect("drive");
    let clipped = analyze(&render_offline(s.project(), SR, 48_000), SR);
    assert_eq!(clipped.peak_db, Some(0.0));
    assert_eq!(clipped.samples_over_0db, 0);
    assert!(clipped.rms_db.expect("sound") > clean + 12.0);
    // 歪みのあとのゲインは止めない。
    s.dispatch(&Command::TrackSetGain { track: 1, db: 6.0 })
        .expect("gain");
    let loud = analyze(&render_offline(s.project(), SR, 48_000), SR);
    assert!(loud.samples_over_0db > 0);
}

#[test]
fn crush_bits_quantize_and_crush_rate_holds_samples() {
    let mut s = solo(Instrument::Saw, 41);
    s.dispatch(&Command::TrackSetCrushBits { track: 1, bits: 3 })
        .expect("bits");
    let out = render_offline(s.project(), SR, 24_000);
    // 3 ビット = 0.25 刻み
    assert!(out.iter().all(|v| (v * 4.0).fract() == 0.0));
    assert!(out.iter().any(|v| *v != 0.0));

    s.dispatch(&Command::TrackSetCrushBits { track: 1, bits: 0 })
        .expect("bits off");
    let smooth = left(&render_offline(s.project(), SR, 24_000));
    s.dispatch(&Command::TrackSetCrushRate {
        track: 1,
        hz: 1000.0,
    })
    .expect("rate");
    let held = left(&render_offline(s.project(), SR, 24_000));
    let changes = |x: &[f64]| x.windows(2).filter(|w| w[0] != w[1]).count();
    // 48 kHz を 1 kHz で取り直すと、0.5 秒で値が変わるのは 500 回ほど。
    assert!(changes(&smooth) > 20_000);
    assert!((450..=500).contains(&changes(&held)), "{}", changes(&held));
}

#[test]
fn filters_remove_the_right_end_of_the_spectrum() {
    let mut s = solo(Instrument::Saw, 57); // 220 Hz
    let run = |s: &mut Session, filter, hz| {
        s.dispatch(&Command::TrackSetFilter { track: 1, filter })
            .expect("filter");
        s.dispatch(&Command::TrackSetCutoff { track: 1, hz })
            .expect("cutoff");
        let out = render_offline(s.project(), SR, 48_000);
        (level_at(&out, 220.0), level_at(&out, 220.0 * 20.0))
    };
    let (low, high) = run(&mut s, Filter::Off, 1000.0);
    let (lp_low, lp_high) = run(&mut s, Filter::Lowpass, 500.0);
    assert!((lp_low - low).abs() < 3.0 && lp_high < high - 30.0);
    let (hp_low, hp_high) = run(&mut s, Filter::Highpass, 2000.0);
    assert!(hp_low < low - 30.0 && (hp_high - high).abs() < 3.0);
    let (bp_low, bp_high) = run(&mut s, Filter::Bandpass, 20_000.0);
    assert!(bp_low < low - 30.0 && bp_high < high);
}

#[test]
fn resonance_boosts_the_cutoff_and_is_not_limited() {
    let mut s = solo(Instrument::Saw, 57);
    for c in [
        Command::TrackSetGain { track: 1, db: 12.0 },
        Command::TrackSetFilter {
            track: 1,
            filter: Filter::Lowpass,
        },
        Command::TrackSetCutoff {
            track: 1,
            hz: 880.0,
        },
    ] {
        s.dispatch(&c).expect("setup");
    }
    let flat = analyze(&render_offline(s.project(), SR, 48_000), SR);
    s.dispatch(&Command::TrackSetResonance {
        track: 1,
        amount: 1.0,
    })
    .expect("resonance");
    let out = render_offline(s.project(), SR, 48_000);
    let ringing = analyze(&out, SR);
    assert!(out.iter().all(|v| v.is_finite()));
    assert!(ringing.peak_db.expect("sound") > flat.peak_db.expect("sound") + 6.0);
    assert!(ringing.samples_over_0db > 0);
}

#[test]
fn stopping_a_track_clears_its_filter_and_crusher_state() {
    let mut s = shaped_demo();
    let mut engine = Engine::new(SR);
    let mut first = vec![0.0f32; 9600];
    engine.render(s.project(), &mut first);
    s.dispatch(&Command::TrackStop { track: 3 }).expect("stop");
    let mut gap = vec![0.0f32; 512];
    engine.render(s.project(), &mut gap);
    s.dispatch(&Command::ClipLaunch { track: 3, scene: 3 })
        .expect("launch");
    engine.reset();
    let mut again = vec![0.0f32; 9600];
    engine.render(s.project(), &mut again);
    assert_eq!(first, again);
}

#[test]
fn output_does_not_depend_on_block_size() {
    let project = shaped_demo().into_project();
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
    let before = analyze(&render_offline(s.project(), SR, 48_000), SR);
    for track in 1..=6 {
        s.dispatch(&Command::TrackSetGain { track, db: 24.0 })
            .expect("gain");
    }
    let after = analyze(&render_offline(s.project(), SR, 48_000), SR);
    let diff = after.peak_db.expect("sound") - before.peak_db.expect("sound");
    assert!((diff - 24.0).abs() < 0.01, "diff {diff}");
    assert!(after.samples_over_0db > 0);
}

#[test]
fn drive_folds_instead_of_growing() {
    let mut s = Session::new(Project::demo());
    s.dispatch(&Command::ClipLaunch { track: 2, scene: 3 })
        .expect("launch");
    let clean = analyze(&render_offline(s.project(), SR, 48_000), SR);
    s.dispatch(&Command::TrackSetDrive { track: 2, db: 36.0 })
        .expect("drive");
    let driven = analyze(&render_offline(s.project(), SR, 48_000), SR);
    assert!(driven.peak_db.expect("sound") <= 0.001);
    assert!(driven.rms_db.expect("sound") > clean.rms_db.expect("sound") + 6.0);
    assert_eq!(driven.samples_over_0db, 0);
}
