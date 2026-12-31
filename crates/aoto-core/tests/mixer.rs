//! ミキサーの状態 (トラックのストリップとマスター): 取れる値、断り方、Undo / Redo、ジェスチャー。
//! どのコマンドの並びでも成り立つ性質は `tests/history.rs` と `tests/properties.rs` (`strategies::edit` が全部作る)。

#![cfg(test)]

use aoto_core::{Command, CommandError, MixParam, Monitor, Session, Strip};

fn mix(track: usize, param: MixParam, value: f32) -> Command {
    Command::TrackSetMix {
        track: track.into(),
        param,
        value,
    }
}

fn json(session: &Session) -> String {
    serde_json::to_string(session).expect("json")
}

/// 端の値は通り、すぐ外と数でないものは断る。断ったら、履歴も revision も含めて何も変わらない。
#[test]
fn every_mix_value_accepts_its_range_and_refuses_the_rest_without_changing_anything() {
    let mut s = Session::demo();
    for param in MixParam::ALL {
        let d = param.descriptor();
        for value in [d.min, d.max, d.default] {
            s.dispatch(&mix(1, param, value)).expect("in range");
            assert_eq!(s.project().tracks[0].strip.get(param), value);
        }
        for value in [d.min - 0.01, d.max + 0.01, f32::NAN, f32::INFINITY] {
            let before = json(&s);
            let error = s.dispatch(&mix(1, param, value)).expect_err("out of range");
            assert!(matches!(error, CommandError::InvalidMix(_)), "{error}");
            assert!(error.to_string().contains(&d.allowed()), "{error}");
            assert_eq!(json(&s), before);
        }
    }
    let master = MixParam::VolumeDb.descriptor();
    for volume_db in [master.min - 0.01, master.max + 0.01, f32::NAN] {
        let before = json(&s);
        s.dispatch(&Command::MasterSetVolume { volume_db })
            .expect_err("out of range");
        assert_eq!(json(&s), before);
    }
    for missing in [
        mix(99, MixParam::Pan, 0.0),
        Command::TrackSetMute {
            track: 99.into(),
            muted: true,
        },
        Command::TrackSetSolo {
            track: 0.into(),
            soloed: true,
        },
        Command::TrackSetArm {
            track: 99.into(),
            armed: true,
        },
    ] {
        let before = json(&s);
        s.dispatch(&missing).expect_err("no such track");
        assert_eq!(json(&s), before);
    }
}

/// ミュート・ソロ・アームも、音量・パン・マスターも、1 段ずつ戻り、やり直せる。ほかのトラックは変わらない。
#[test]
fn mixer_edits_undo_and_redo_one_by_one() {
    let mut s = Session::demo();
    let start = s.project().clone();
    let track = 2.into();
    let edits = [
        mix(2, MixParam::VolumeDb, -6.0),
        mix(2, MixParam::Pan, 0.5),
        Command::TrackSetMute { track, muted: true },
        Command::TrackSetSolo {
            track,
            soloed: true,
        },
        Command::TrackSetArm { track, armed: true },
        Command::MasterSetVolume { volume_db: -3.0 },
    ];
    let mut states = vec![start.clone()];
    for edit in &edits {
        s.dispatch(edit).expect("edit");
        states.push(s.project().clone());
    }
    let last = s.project();
    assert_eq!(
        last.tracks[1].strip,
        Strip {
            volume_db: -6.0,
            pan: 0.5,
            muted: true,
            soloed: true,
            armed: true,
            monitor: Monitor::Off,
            off: false,
        }
    );
    assert_eq!(last.master.volume_db, -3.0);
    assert!(last.any_solo());
    assert_eq!(last.tracks[0], start.tracks[0]);
    for state in states.iter().rev().skip(1) {
        s.dispatch(&Command::Undo).expect("undo");
        assert_eq!(s.project(), state);
    }
    for state in states.iter().skip(1) {
        s.dispatch(&Command::Redo).expect("redo");
        assert_eq!(s.project(), state);
    }
}

/// つまみを続けて動かした分は 1 段。音量とパン、別のトラック、マスターは、合言葉が同じでも別の段。
/// 切り替えも、合言葉が同じなら、同じスイッチだけがまとまる (画面は、切り替えに合言葉を付けない)。
#[test]
fn a_gesture_merges_steps_of_one_fader_only() {
    let mut s = Session::demo();
    let mut depths = Vec::new();
    let master = |volume_db| Command::MasterSetVolume { volume_db };
    let mute = |muted| Command::TrackSetMute {
        track: 1.into(),
        muted,
    };
    for command in [
        mix(1, MixParam::VolumeDb, -1.0),
        mix(1, MixParam::VolumeDb, -2.0),
        mix(1, MixParam::Pan, 0.1),
        mix(1, MixParam::Pan, 0.2),
        mix(2, MixParam::Pan, 0.2),
        master(-1.0),
        master(-2.0),
        mute(true),
        mute(false),
        Command::TrackSetSolo {
            track: 1.into(),
            soloed: true,
        },
    ] {
        s.dispatch_with(&command, None, Some("k")).expect("edit");
        depths.push(s.undo_depth());
    }
    assert_eq!(depths, [1, 1, 2, 2, 3, 4, 4, 5, 5, 6]);
}

/// 入力を聞くかは、オーディオトラックにだけある。1 回が Undo の 1 段で、録音の対象とは別。
#[test]
fn only_an_audio_track_can_be_monitored() {
    let mut s = Session::demo();
    let monitor = |track: usize, monitor| Command::TrackSetMonitor {
        track: track.into(),
        monitor,
    };
    let before = s.project().clone();
    let refused = s.dispatch(&monitor(1, Monitor::Auto));
    assert!(matches!(
        refused,
        Err(CommandError::NothingToMonitor { .. })
    ));
    assert_eq!(*s.project(), before);
    s.dispatch(&Command::AudioTrackAdd {
        name: "Voice".to_owned(),
    })
    .expect("add");
    let voice = s.project().tracks.len();
    let strip = |s: &Session| s.project().tracks[voice - 1].strip;
    assert_eq!(strip(&s).monitor, Monitor::Off);
    for (to, unarmed, armed) in [
        (Monitor::Auto, false, true),
        (Monitor::In, true, true),
        (Monitor::Off, false, false),
    ] {
        s.dispatch(&monitor(voice, to)).expect("set");
        assert_eq!((strip(&s).monitor, strip(&s).armed), (to, false));
        assert_eq!((to.listens(false), to.listens(true)), (unarmed, armed));
    }
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(strip(&s).monitor, Monitor::In);
    s.dispatch(&Command::Undo).expect("undo");
    s.dispatch(&Command::Redo).expect("redo");
    assert_eq!(strip(&s).monitor, Monitor::In);
}
