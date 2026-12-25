#![cfg(test)]
use aoto_core::{
    Command, Distortion, Filter, Generation, Instrument, LaunchQuantize, ParamId, Session,
};
use aoto_engine::{analyze, render_offline, Engine};

const SR: u32 = 48_000;

fn playing_demo() -> Session {
    let mut s = Session::demo();
    s.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    s
}

#[test]
fn nothing_playing_is_silent() {
    let demo = Session::demo();
    let out = render_offline(demo.project(), demo.runtime(), SR, 4800);
    assert!(out.iter().all(|s| *s == 0.0));
    assert_eq!(analyze(&out, SR).peak_db, None);
}

#[test]
fn launched_scene_makes_sound() {
    let s = playing_demo();
    let stats = analyze(&render_offline(s.project(), s.runtime(), SR, 48_000), SR);
    let peak = stats.peak_db.expect("sound");
    assert!(peak > -30.0 && peak < 6.0, "peak {peak}");
}

/// 音作りの項目をすべて使ったデモ (状態を持つ処理がすべて動く)。
fn shaped_demo() -> Session {
    let mut s = playing_demo();
    for c in [
        Command::tune(1, ParamId::DriveDb, 18.0),
        Command::tune(1, ParamId::Distortion, Distortion::Clip),
        Command::tune(2, ParamId::CrushBits, 4),
        Command::tune(2, ParamId::CrushRateHz, 6000.0),
        Command::tune(3, ParamId::Filter, Filter::Lowpass),
        Command::tune(3, ParamId::CutoffHz, 900.0),
        Command::tune(3, ParamId::Resonance, 0.9),
        Command::tune(5, ParamId::Filter, Filter::Highpass),
        Command::tune(5, ParamId::CrushRateHz, 11025.0),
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
            track: 1.into(),
            scene: 1.into(),
            name: "One".to_owned(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch,
            start: 0.0,
            length: 2.0,
            velocity: 127,
        },
        Command::tune(1, ParamId::Instrument, instrument),
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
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
    analyze(&render_offline(s.project(), s.runtime(), SR, frames), SR)
        .rms_db
        .expect("sound")
}

#[test]
fn kick_is_low_and_hat_is_high() {
    let kick = render_offline(
        solo(Instrument::Kick, 33).project(),
        solo(Instrument::Kick, 33).runtime(),
        SR,
        24_000,
    );
    let hat = render_offline(
        solo(Instrument::Hat, 60).project(),
        solo(Instrument::Hat, 60).runtime(),
        SR,
        24_000,
    );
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
    let open = render_offline(s.project(), s.runtime(), SR, 12_000);
    s.dispatch(&Command::NotesClear {
        track: 1.into(),
        scene: 1.into(),
    })
    .expect("clear");
    s.dispatch(&Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 60,
        start: 0.0,
        length: 0.25,
        velocity: 127,
    })
    .expect("short");
    let closed = render_offline(s.project(), s.runtime(), SR, 12_000);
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
    let out = render_offline(
        solo(Instrument::Saw, 108).project(),
        solo(Instrument::Saw, 108).runtime(),
        SR,
        48_000,
    );
    let fundamental = level_at(&out, 4186.009);
    let alias = level_at(&out, 48_000.0 - 11.0 * 4186.009);
    assert!(alias < fundamental - 40.0, "alias {}", alias - fundamental);
}

#[test]
fn hard_clip_stops_at_0db_and_gain_still_goes_past_it() {
    let mut s = solo(Instrument::Saw, 41);
    let clean = rms_db(&s, 48_000);
    s.dispatch(&Command::tune(1, ParamId::Distortion, Distortion::Clip))
        .expect("clip");
    s.dispatch(&Command::tune(1, ParamId::DriveDb, 36.0))
        .expect("drive");
    let clipped = analyze(&render_offline(s.project(), s.runtime(), SR, 48_000), SR);
    assert_eq!(clipped.peak_db, Some(0.0));
    assert_eq!(clipped.samples_over_0db, 0);
    assert!(clipped.rms_db.expect("sound") > clean + 12.0);
    // 歪みのあとのゲインは止めない。
    s.dispatch(&Command::tune(1, ParamId::GainDb, 6.0))
        .expect("gain");
    let loud = analyze(&render_offline(s.project(), s.runtime(), SR, 48_000), SR);
    assert!(loud.samples_over_0db > 0);
}

#[test]
fn crush_bits_quantize_and_crush_rate_holds_samples() {
    let mut s = solo(Instrument::Saw, 41);
    s.dispatch(&Command::tune(1, ParamId::CrushBits, 3))
        .expect("bits");
    let out = render_offline(s.project(), s.runtime(), SR, 24_000);
    // 3 ビット = 0.25 刻み
    assert!(out.iter().all(|v| (v * 4.0).fract() == 0.0));
    assert!(out.iter().any(|v| *v != 0.0));

    s.dispatch(&Command::tune(1, ParamId::CrushBits, 0))
        .expect("bits off");
    let smooth = left(&render_offline(s.project(), s.runtime(), SR, 24_000));
    s.dispatch(&Command::tune(1, ParamId::CrushRateHz, 1000.0))
        .expect("rate");
    let held = left(&render_offline(s.project(), s.runtime(), SR, 24_000));
    let changes = |x: &[f64]| x.windows(2).filter(|w| w[0] != w[1]).count();
    // 48 kHz を 1 kHz で取り直すと、0.5 秒で値が変わるのは 500 回ほど。
    assert!(changes(&smooth) > 20_000);
    assert!((450..=500).contains(&changes(&held)), "{}", changes(&held));
}

#[test]
fn filters_remove_the_right_end_of_the_spectrum() {
    let mut s = solo(Instrument::Saw, 57); // 220 Hz
    let run = |s: &mut Session, filter, hz| {
        s.dispatch(&Command::tune(1, ParamId::Filter, filter))
            .expect("filter");
        s.dispatch(&Command::tune(1, ParamId::CutoffHz, hz))
            .expect("cutoff");
        let out = render_offline(s.project(), s.runtime(), SR, 48_000);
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
        Command::tune(1, ParamId::GainDb, 12.0),
        Command::tune(1, ParamId::Filter, Filter::Lowpass),
        Command::tune(1, ParamId::CutoffHz, 880.0),
    ] {
        s.dispatch(&c).expect("setup");
    }
    let flat = analyze(&render_offline(s.project(), s.runtime(), SR, 48_000), SR);
    s.dispatch(&Command::tune(1, ParamId::Resonance, 1.0))
        .expect("resonance");
    let out = render_offline(s.project(), s.runtime(), SR, 48_000);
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
    engine.render_project(Generation::FIRST, s.project(), s.runtime(), &mut first);
    s.dispatch(&Command::TrackStop { track: 3.into() })
        .expect("stop");
    let mut gap = vec![0.0f32; 512];
    engine.render_project(Generation::FIRST, s.project(), s.runtime(), &mut gap);
    s.dispatch(&Command::ClipLaunch {
        track: 3.into(),
        scene: 3.into(),
    })
    .expect("launch");
    engine.reset();
    let mut again = vec![0.0f32; 9600];
    engine.render_project(Generation::FIRST, s.project(), s.runtime(), &mut again);
    assert_eq!(first, again);
}

#[test]
fn output_does_not_depend_on_block_size() {
    let s = shaped_demo();
    let whole = render_offline(s.project(), s.runtime(), SR, 10_000);
    let mut engine = Engine::new(SR);
    let mut chunked = vec![0.0f32; 20_000];
    let mut rest = chunked.as_mut_slice();
    for frames in [1usize, 63, 64, 512, 1000, 8360] {
        let (head, tail) = rest.split_at_mut(frames * 2);
        engine.render_project(Generation::FIRST, s.project(), s.runtime(), head);
        rest = tail;
    }
    assert_eq!(rest, []);
    assert_eq!(whole, chunked);
}

#[test]
fn gain_can_push_past_0db_and_nothing_limits_it() {
    let mut s = playing_demo();
    let before = analyze(&render_offline(s.project(), s.runtime(), SR, 48_000), SR);
    for track in 1..=6 {
        s.dispatch(&Command::tune(track, ParamId::GainDb, 24.0))
            .expect("gain");
    }
    let after = analyze(&render_offline(s.project(), s.runtime(), SR, 48_000), SR);
    let diff = after.peak_db.expect("sound") - before.peak_db.expect("sound");
    assert!((diff - 24.0).abs() < 0.01, "diff {diff}");
    assert!(after.samples_over_0db > 0);
}

#[test]
fn drive_folds_instead_of_growing() {
    let mut s = Session::demo();
    s.dispatch(&Command::ClipLaunch {
        track: 2.into(),
        scene: 3.into(),
    })
    .expect("launch");
    let clean = analyze(&render_offline(s.project(), s.runtime(), SR, 48_000), SR);
    s.dispatch(&Command::tune(2, ParamId::DriveDb, 36.0))
        .expect("drive");
    let driven = analyze(&render_offline(s.project(), s.runtime(), SR, 48_000), SR);
    assert!(driven.peak_db.expect("sound") <= 0.001);
    assert!(driven.rms_db.expect("sound") > clean.rms_db.expect("sound") + 6.0);
    assert_eq!(driven.samples_over_0db, 0);
}

/// トラック 1 は共鳴するフィルターとサンプルホールドで状態をためる。トラック 2 は同じフィルターを通るが、
/// `second_note` がなければ入力が無音なので、自分の状態がまっさらなかぎり何も出さない。
fn ringing_then_quiet(second_note: bool) -> Session {
    let note = |track: usize, pitch: u8| Command::NoteAdd {
        track: track.into(),
        scene: 1.into(),
        pitch,
        start: 0.0,
        length: 4.0,
        velocity: 127,
    };
    let mut commands = vec![
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::TrackAdd {
            name: "Ringing".to_owned(),
        },
        Command::TrackAdd {
            name: "Quiet".to_owned(),
        },
    ];
    for track in [1, 2] {
        commands.extend([
            Command::ClipSet {
                track: track.into(),
                scene: 1.into(),
                name: "Clip".to_owned(),
            },
            Command::tune(track, ParamId::CrushRateHz, 3000.0),
            Command::tune(track, ParamId::Filter, Filter::Lowpass),
            Command::tune(track, ParamId::CutoffHz, 220.0),
            Command::tune(track, ParamId::Resonance, 1.0),
        ]);
    }
    commands.push(note(1, 45));
    if second_note {
        commands.push(note(2, 57));
    }
    commands.push(Command::SceneLaunch { scene: 1.into() });
    let mut s = Session::default();
    for c in commands {
        s.dispatch(&c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    }
    s
}

// 監査 (#15) の「DSP state の誤帰属」: 状態を並び順で持っていたので、トラック 1 を消すと、
// 元のトラック 2 がトラック 1 のフィルターとサンプルホールドの状態を引き継いでいた。
#[test]
fn removing_a_track_does_not_hand_its_filter_state_to_the_next_track() {
    let mut s = ringing_then_quiet(false);
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0f32; 8192];
    engine.render_project(Generation::FIRST, s.project(), s.runtime(), &mut out);
    assert!(
        analyze(&out, SR).peak_db.expect("sound") > -20.0,
        "トラック 1 が鳴って、フィルターに状態がたまっていること"
    );

    s.dispatch(&Command::TrackRemove { track: 1.into() })
        .expect("remove");
    engine.render_project(Generation::FIRST, s.project(), s.runtime(), &mut out);
    assert!(
        out.iter().all(|x| *x == 0.0),
        "残ったトラックの入力は無音なのに音が出ました (ピーク {:?} dB)。\
         消したトラックのフィルターの状態が、別のトラックに渡っています。\
         状態は並び順ではなく TrackId に結びつけてください (aoto-engine の Slot)",
        analyze(&out, SR).peak_db
    );
}

#[test]
fn a_track_keeps_its_own_filter_state_when_an_earlier_track_is_removed() {
    let mut s = ringing_then_quiet(true);
    let both = s.clone();
    s.dispatch(&Command::TrackRemove { track: 1.into() })
        .expect("remove");
    let alone = &s;

    // 途中でトラック 1 が消える再生と、最初からトラック 2 だけの再生。消えたあとの音は 1 ビットも違わない。
    let (mut removed, mut never_there) = (Engine::new(SR), Engine::new(SR));
    let (mut a, mut b) = (vec![0.0f32; 8192], vec![0.0f32; 8192]);
    render(&mut removed, &both, &mut a);
    render(&mut never_there, alone, &mut b);
    assert_ne!(a, b);
    for _ in 0..3 {
        render(&mut removed, alone, &mut a);
        render(&mut never_there, alone, &mut b);
        assert!(a.iter().any(|x| *x != 0.0));
        assert_eq!(a, b);
    }
}

/// `s` のいまの状態 (プロジェクトと、何が鳴っているか) で、次のブロックを書く。
fn render(engine: &mut Engine, s: &Session, out: &mut [f32]) {
    engine.render_project(Generation::FIRST, s.project(), s.runtime(), out);
}

/// 上限いっぱいのトラック。どれも同じノートを、共鳴するフィルターを通して鳴らす。
fn full_house() -> Session {
    let mut s = Session::default();
    s.dispatch(&Command::SceneAdd {
        name: "A".to_owned(),
    })
    .expect("scene");
    for _ in 0..aoto_core::MAX_TRACKS {
        add_voice(&mut s);
    }
    s
}

/// 末尾に、鳴っているトラックを 1 つ足す。
fn add_voice(s: &mut Session) {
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
        Command::tune(track, ParamId::Filter, Filter::Bandpass),
        Command::tune(track, ParamId::Resonance, 0.9),
        Command::tune(track, ParamId::GainDb, -30.0),
        Command::ClipLaunch {
            track: track.into(),
            scene: 1.into(),
        },
    ] {
        s.dispatch(&c).expect("voice");
    }
}

#[test]
fn a_full_project_has_room_for_the_track_that_replaces_a_removed_one() {
    let mut s = full_house();
    let full = s.clone();
    s.dispatch(&Command::TrackRemove { track: 1.into() })
        .expect("remove");
    let one_less = s.clone();
    add_voice(&mut s);
    let replaced = &s;
    assert_eq!(replaced.project().tracks.len(), aoto_core::MAX_TRACKS);

    // 置き場が上限ぶんしかなくても、消えたトラックのぶんが空いて、新しいトラックがまっさらな状態で鳴る。
    let (mut churned, mut reference) = (Engine::new(SR), Engine::new(SR));
    let (mut a, mut b) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
    render(&mut churned, &full, &mut a);
    render(&mut reference, &one_less, &mut b);
    assert_ne!(a, b);
    // 新しいトラックのノートは、次の回の頭 (4 拍 = 96000 フレーム) で発音する。そこを過ぎるまで鳴らす。
    let (mut a, mut b) = (vec![0.0f32; 200_000], vec![0.0f32; 200_000]);
    render(&mut churned, replaced, &mut a);
    render(&mut reference, replaced, &mut b);
    assert_eq!(a, b);

    // 新しいトラックが鳴っていること (置き場がなければ、63 トラックぶんの音になる)。
    let mut without = Engine::new(SR);
    let mut c = vec![0.0f32; 4096];
    render(&mut without, &one_less, &mut c);
    let mut c = vec![0.0f32; 200_000];
    render(&mut without, &one_less, &mut c);
    assert_ne!(a, c);
}

// 独立レビュー (#68): 別のプロジェクトを開いた直後に鳴らすと、同じ数の TrackId を持つトラックが、
// 前のプロジェクトのフィルターの状態を引き継いでいた (止まったブロックを 1 つも挟まないとき)。
#[test]
fn another_document_with_the_same_track_id_does_not_inherit_the_filter_state() {
    // 別々に作った 2 つのプロジェクト。ID は、どちらも同じ順に配られるので一致する。
    let ringing = ringing_then_quiet(true);
    let mut quiet = ringing_then_quiet(false);
    quiet
        .dispatch(&Command::TrackRemove { track: 1.into() })
        .expect("remove");
    assert_eq!(ringing.project().tracks[1].id, quiet.project().tracks[0].id);

    let mut engine = Engine::new(SR);
    let mut out = vec![0.0f32; 512];
    let first = Generation::FIRST;
    engine.render_project(first, ringing.project(), ringing.runtime(), &mut out);
    assert!(out.iter().any(|x| *x != 0.0));
    engine.render_project(first.next(), quiet.project(), quiet.runtime(), &mut out);
    assert!(
        out.iter().all(|x| *x == 0.0),
        "入力が無音のプロジェクトから音が出ました (ピーク {:?} dB)。\
         前のプロジェクトのフィルターの状態が残っています。\
         別の文書 (Generation が違う) に切り替わったら、Engine は状態を捨ててください",
        analyze(&out, SR).peak_db
    );
}

/// 状態を持つ処理 (フィルター・クラッシャー) を通した [`solo`]。どの高さで作っても、トラックとクリップの ID は同じ。
fn resonant_solo(pitch: u8) -> Session {
    let mut s = solo(Instrument::Saw, pitch);
    for c in [
        Command::tune(1, ParamId::Filter, Filter::Lowpass),
        Command::tune(1, ParamId::CutoffHz, 700.0),
        Command::tune(1, ParamId::Resonance, 0.9),
        Command::tune(1, ParamId::CrushRateHz, 5000.0),
    ] {
        s.dispatch(&c).expect("shape");
    }
    s
}

// 独立レビュー (#77): 別々の文書でも、トラックとクリップの ID は同じ順に配られるので一致する。
#[test]
fn another_document_with_the_same_ids_sounds_as_if_nothing_had_played_before() {
    const BEFORE: usize = 5000;
    // 次の回の頭 (4 拍 = 96000 フレーム) を過ぎるまで鳴らす。
    const AFTER: usize = 100_000;
    let (low, high) = (resonant_solo(36), resonant_solo(72));
    assert_eq!(low.runtime().playing(), high.runtime().playing());
    assert_ne!(low.project(), high.project());
    let second = Generation::FIRST.next();

    // 文書 low を鳴らしている途中で、文書 high に切り替える (世代が進む)。
    let mut engine = Engine::new(SR);
    let mut before = vec![0.0f32; BEFORE * 2];
    engine.render_project(Generation::FIRST, low.project(), low.runtime(), &mut before);
    assert!(before.iter().any(|x| *x != 0.0));
    let mut switched = vec![0.0f32; AFTER * 2];
    engine.render_project(second, high.project(), high.runtime(), &mut switched);

    // 何も鳴らしていないエンジンで、high を頭から鳴らしたとき (再生位置も、前の文書から引き継がない)。
    let mut fresh = Engine::new(SR);
    let mut expected = vec![0.0f32; AFTER * 2];
    fresh.render_project(second, high.project(), high.runtime(), &mut expected);
    assert!(expected.iter().any(|x| *x != 0.0));
    assert_eq!(
        switched, expected,
        "ID が同じ別の文書に、前の文書の音の状態 (発音・フィルター・クラッシャー) が残っています。\
         Generation が変わったら、Engine はトラックごとの状態をすべて捨ててください"
    );

    // 世代が同じなら、同じ ID は同じトラック: 状態は続くので、切り替えた直後の音は上と違う。
    let mut same = Engine::new(SR);
    same.render_project(Generation::FIRST, low.project(), low.runtime(), &mut before);
    let mut continued = vec![0.0f32; AFTER * 2];
    same.render_project(
        Generation::FIRST,
        high.project(),
        high.runtime(),
        &mut continued,
    );
    assert_ne!(continued, expected);
}

// 独立レビュー (#77): ブロックの切り方の検査は、再生の状態が変わらない場合だけだった。
#[test]
fn switching_the_runtime_at_the_same_frame_does_not_depend_on_block_size() {
    let mut scene_3 = shaped_demo();
    scene_3
        .dispatch(&Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        })
        .expect("quantize");
    let mut other = scene_3.clone();
    // 止まるトラック、クリップが替わるトラック、鳴り出すトラックがある切り替え。
    other
        .dispatch(&Command::SceneLaunch { scene: 1.into() })
        .expect("launch");
    other
        .dispatch(&Command::ClipLaunch {
            track: 2.into(),
            scene: 3.into(),
        })
        .expect("launch");
    assert_eq!(scene_3.project(), other.project());
    assert_ne!(scene_3.runtime(), other.runtime());
    let mut back = other.clone();
    back.dispatch(&Command::SceneLaunch { scene: 3.into() })
        .expect("launch");

    // フレーム 3001 で other に、フレーム 7500 で元の行を起動し直す。区間ごとのブロックの切り方だけを変える。
    let segments = [(&scene_3, 3001usize), (&other, 4499), (&back, 2500)];
    let render = |splits: [&[usize]; 3]| {
        let mut engine = Engine::new(SR);
        let mut out = Vec::new();
        for ((session, frames), blocks) in segments.iter().zip(splits) {
            assert_eq!(blocks.iter().sum::<usize>(), *frames);
            for block in blocks {
                let mut samples = vec![0.0f32; block * 2];
                engine.render_project(
                    Generation::FIRST,
                    session.project(),
                    session.runtime(),
                    &mut samples,
                );
                out.extend(samples);
            }
        }
        out
    };
    let whole = render([&[3001], &[4499], &[2500]]);
    assert_eq!(
        whole,
        render([&[1, 63, 937, 2000], &[64, 512, 1000, 2923], &[2499, 1]])
    );
    assert_eq!(whole, render([&[3000, 1], &[1, 4498], &[1250, 1250]]));

    // 切り替えが聞こえていること (切り替えなかったときと違う)。
    let unswitched = render_offline(scene_3.project(), scene_3.runtime(), SR, 10_000);
    assert_eq!(whole.len(), unswitched.len());
    assert_eq!(whole[..3001 * 2], unswitched[..3001 * 2]);
    assert_ne!(whole[3001 * 2..7500 * 2], unswitched[3001 * 2..7500 * 2]);
}

#[test]
fn a_runtime_that_points_at_clips_the_project_lacks_is_silent() {
    // エンジンは、渡された 2 つが食い違っていても鳴らさないだけで、止まらない。
    let playing = playing_demo();
    let mut emptied = playing.clone();
    for track in 1..=6usize {
        emptied
            .dispatch(&Command::ClipClear {
                track: track.into(),
                scene: 3.into(),
            })
            .expect("clear");
    }
    let out = render_offline(emptied.project(), playing.runtime(), SR, 4800);
    assert!(out.iter().all(|s| *s == 0.0));
}

/// 拍 1 から鳴るノート 1 つだけのプロジェクト (120 BPM) を鳴らしている状態。
fn one_note_at_beat_one() -> Session {
    let mut session = Session::default();
    for command in [
        Command::TrackAdd {
            name: "saw".to_owned(),
        },
        Command::SceneAdd {
            name: "scene".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "clip".to_owned(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: 8.0,
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 57,
            start: 1.0,
            length: 2.0,
            velocity: 100,
        },
        Command::TempoSet { bpm: 120.0 },
        Command::SceneLaunch { scene: 1.into() },
    ] {
        session.dispatch(&command).expect("build");
    }
    session
}

/// 別のサンプルレートのエンジンが止まった位置から続ける ([`Engine::resume`]): 止まる直前のフレームで発音した
/// ノートは、続きでは「もう鳴っているノート」で、頭から鳴らし直さない。続きの音は、新しいレートで頭から鳴らした
/// ものの、発音から 1 フレームたったところと同じ (発音からの時間で決まる音なので)。
#[test]
fn continuing_from_a_beat_position_does_not_fire_again_what_already_fired() {
    use aoto_core::SampleFrame;
    use aoto_engine::plan::RenderPlan;
    use aoto_engine::transport::Resume;

    let session = one_note_at_beat_one();
    let plan =
        |hz: u32| RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), hz);
    // 48 kHz で 24,001 フレーム: 拍 1 (24,000 フレーム) のノートが、最後のフレームで発音した。
    let mut old = Engine::new(48_000);
    assert_eq!(old.beat_position(), None);
    let mut heard = vec![0.0f32; 24_001 * 2];
    old.render(&plan(48_000), &mut heard);
    assert!(heard[..24_000 * 2].iter().all(|sample| *sample == 0.0));
    let from = old.resume_point().expect("a plan was applied");
    let stopped = from.position;
    assert_eq!(old.beat_position(), Some(stopped));
    assert_eq!(
        stopped.beats().ticks(),
        aoto_core::TICKS_PER_BEAT + aoto_core::TICKS_PER_BEAT / 24_000
    );

    // 44.1 kHz で続ける。まだ鳴らしていなくても、位置は、渡したもの。
    let mut new = Engine::new(44_100);
    new.resume(&Resume {
        frame: SampleFrame::new(22_051),
        ..from
    });
    assert_eq!(new.beat_position(), Some(stopped));
    let mut continued = vec![0.0f32; 64 * 2];
    new.render(&plan(44_100), &mut continued);

    // 頭から鳴らしたとき、拍 1 は 22,050 フレームめ。発音のフレーム (22,050) は 0 (立ち上がりの頭)。
    let mut fresh = vec![0.0f32; (22_050 + 65) * 2];
    Engine::new(44_100).render(&plan(44_100), &mut fresh);
    let onset = &fresh[22_050 * 2..];
    assert_eq!(onset[0], 0.0);
    assert_ne!(
        continued[0], 0.0,
        "発音し直した (立ち上がりの頭から鳴っている)"
    );
    assert_eq!(
        continued,
        onset[2..65 * 2],
        "発音から 1 フレームたったところから続く"
    );
    // 位置は、止まったところから 64 フレームぶん (44.1 kHz・120 BPM) 進んでいる。
    // 120 BPM では、1 拍が 48 kHz で 24,000 フレーム、44.1 kHz で 22,050 フレーム。
    let exact =
        (24_001 * 22_050 + 64 * 24_000) * u128::from(aoto_core::TICKS_PER_BEAT) / (24_000 * 22_050);
    let now = u128::from(new.beat_position().expect("a clock").beats().ticks());
    assert!(
        now <= exact && exact - now <= 1,
        "{now} tick、正確には {exact} tick"
    );

    // テンポが、続きの最初の render の前に変わっていても、位置は動かない。
    let mut session = session;
    session
        .dispatch(&Command::TempoSet { bpm: 60.0 })
        .expect("tempo");
    let slow = RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        44_100,
    );
    let mut retimed = Engine::new(44_100);
    retimed.resume(&Resume {
        frame: SampleFrame::new(5),
        ..from
    });
    retimed.render(&slow, &mut [0.0f32; 0]);
    assert_eq!(
        retimed.beat_position().map(aoto_core::BeatPosition::beats),
        Some(stopped.beats())
    );
    // 拍から決める位置づけ (`locate`) に戻せば、位置は、次の render のテンポで頭から数える。
    retimed.locate(SampleFrame::new(5));
    assert_eq!(retimed.beat_position(), None);
}
