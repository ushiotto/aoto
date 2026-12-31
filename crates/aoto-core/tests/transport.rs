//! トランスポートの設定と状態 (`aoto_core::transport`) の契約: 位置の書き方、拍子と小節、ループとパンチの範囲、
//! メトロノーム、再生のコマンドの意味。
//!
//! どのコマンドも、失敗したら何も変えないこと・Undo で戻ることは、性質テスト (`tests/properties.rs`、`tests/history.rs`、
//! `tests/runtime.rs`) が、ほかのコマンドと一緒に確かめる。ここは、値の意味を 1 つずつ見る。

#![cfg(test)]

use aoto_core::{
    BarBeatTick, Beats, Bpm, Command, Meter, PunchWindow, SampleFrame, SampleRate, Session,
    SongPosition, TempoClock, TimeSignature, TransportSettings, TICKS_PER_BEAT,
};

fn signature(numerator: u8, denominator: u8) -> TimeSignature {
    TimeSignature::new(numerator, denominator).expect("signature")
}

fn bar(bar: u32, beat: u32, tick: u32) -> SongPosition {
    SongPosition::Bar { bar, beat, tick }
}

fn beats(value: f64) -> Beats {
    Beats::from_f64(value).expect("beats")
}

fn session(commands: &[Command]) -> Session {
    let mut session = Session::demo();
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error:?}"));
    }
    session
}

#[test]
fn a_position_is_written_as_beats_or_as_bar_beat_tick() {
    let parse = |text: &str| text.parse::<SongPosition>();
    assert_eq!(parse("9.5"), Ok(SongPosition::Beats(9.5)));
    assert_eq!(parse("0"), Ok(SongPosition::Beats(0.0)));
    assert_eq!(parse("3:2:120"), Ok(bar(3, 2, 120)));
    assert_eq!(parse("3:2"), Ok(bar(3, 2, 0)));
    for wrong in [
        "", "a", "3:", ":2", "3:2:1:0", "-1:1", "1:1:-1", "1.5:1", "3:2:1.5", "nan", "inf",
    ] {
        assert!(parse(wrong).is_err(), "{wrong:?} を受け付けました");
    }
    // 書いたものを読むと、同じ位置。
    for position in [SongPosition::Beats(9.5), bar(3, 2, 120), bar(1, 1, 0)] {
        assert_eq!(parse(&position.to_string()), Ok(position));
    }
    // JSON では、数か、小節・拍・tick。
    let json = |position: SongPosition| serde_json::to_string(&position).expect("json");
    assert_eq!(json(SongPosition::Beats(9.5)), "9.5");
    assert_eq!(json(bar(3, 2, 0)), r#"{"bar":3,"beat":2,"tick":0}"#);
    assert_eq!(
        serde_json::from_str::<SongPosition>(r#"{"bar":3,"beat":2,"tick":0}"#).expect("json"),
        bar(3, 2, 0)
    );
}

#[test]
fn the_time_signature_decides_what_a_bar_and_a_beat_are() {
    let resolve = |position: SongPosition, signature| {
        position
            .resolve(&Meter::constant(signature))
            .map(Beats::to_f64)
    };
    // 4/4: 1 小節は 4 拍。3 小節めの 2 拍めは、曲の頭から 9 拍。
    assert_eq!(resolve(bar(3, 2, 0), signature(4, 4)), Ok(9.0));
    // 3/4: 1 小節は 3 拍。
    assert_eq!(resolve(bar(3, 2, 0), signature(3, 4)), Ok(7.0));
    // 6/8: 1 小節は 8 分音符 6 つ (3 拍)。「拍」は 8 分音符 (半拍)。
    assert_eq!(resolve(bar(3, 2, 0), signature(6, 8)), Ok(6.5));
    // 7/8、tick は 4 分音符の 480 分の 1。
    assert_eq!(resolve(bar(2, 1, 120), signature(7, 8)), Ok(3.75));
    assert_eq!(resolve(bar(1, 1, 0), signature(5, 2)), Ok(0.0));
    // 拍で書いた位置は、拍子によらない。
    assert_eq!(resolve(SongPosition::Beats(9.5), signature(7, 8)), Ok(9.5));

    // 小節・拍は 1 始まり。拍は拍子の分子まで、tick は 1 拍の中だけ。
    for (position, signature) in [
        (bar(0, 1, 0), signature(4, 4)),
        (bar(1, 0, 0), signature(4, 4)),
        (bar(1, 5, 0), signature(4, 4)),
        (bar(1, 4, 0), signature(3, 4)),
        (bar(1, 1, 480), signature(4, 4)),
        (bar(1, 1, 240), signature(6, 8)),
        (bar(u32::MAX, 1, 0), signature(4, 4)),
        (SongPosition::Beats(-0.5), signature(4, 4)),
        (SongPosition::Beats(f64::NAN), signature(4, 4)),
        (SongPosition::Beats(1_000_000.5), signature(4, 4)),
    ] {
        assert!(
            resolve(position, signature).is_err(),
            "{position:?} {signature}"
        );
    }

    // 表示は、逆向き: 拍を、いまの拍子の小節・拍・tick に。
    let shown = |value: f64, signature| {
        BarBeatTick::of(beats(value), &Meter::constant(signature)).to_string()
    };
    assert_eq!(shown(0.0, signature(4, 4)), "1:1:0");
    assert_eq!(shown(9.0, signature(4, 4)), "3:2:0");
    assert_eq!(shown(9.0, signature(3, 4)), "4:1:0");
    assert_eq!(shown(6.5, signature(6, 8)), "3:2:0");
    assert_eq!(shown(3.75, signature(7, 8)), "2:1:120");
    // tick に満たない端数は、切り捨てる (まだ着いていない位置を見せない)。
    assert_eq!(shown(3.999_999, signature(4, 4)), "1:4:479");
    for (value, signature) in [
        (9.0, signature(4, 4)),
        (6.5, signature(6, 8)),
        (123.25, signature(7, 8)),
    ] {
        let shown: SongPosition = shown(value, signature).parse().expect("position");
        assert_eq!(resolve(shown, signature), Ok(value));
    }
}

#[test]
fn a_bar_position_is_resolved_with_the_signature_of_the_moment_and_stored_as_beats() {
    let mut session = session(&[
        Command::TimeSignatureSet {
            numerator: 3,
            denominator: 4,
        },
        Command::LoopSet {
            start: bar(2, 1, 0),
            end: bar(4, 1, 0),
        },
    ]);
    let range = session.project().transport.loop_range;
    assert_eq!((range.start, range.end), (3.0, 9.0));
    // 拍子を変えても、範囲は拍のまま (小節の線のほうが動く)。
    session
        .dispatch(&Command::TimeSignatureSet {
            numerator: 4,
            denominator: 4,
        })
        .expect("signature");
    let range = session.project().transport.loop_range;
    assert_eq!((range.start, range.end), (3.0, 9.0));
    session
        .dispatch(&Command::TransportSeek {
            position: bar(2, 1, 0),
        })
        .expect("seek");
    assert_eq!(session.runtime().transport().position(), beats(4.0));
}

#[test]
fn a_range_that_is_empty_backwards_too_short_or_out_of_the_song_is_refused() {
    let mut session = session(&[]);
    let before = session.clone();
    let range = |start: f64, end: f64| (SongPosition::Beats(start), SongPosition::Beats(end));
    for (start, end) in [
        range(4.0, 4.0),
        range(4.0, 2.0),
        range(0.0, 0.125),
        range(1.0, 1.249),
        range(0.0, 1_000_000.5),
        range(-1.0, 4.0),
        range(f64::NAN, 4.0),
        range(0.0, f64::INFINITY),
        (bar(2, 1, 0), bar(1, 1, 0)),
        (bar(1, 5, 0), bar(3, 1, 0)),
    ] {
        for command in [
            Command::LoopSet { start, end },
            Command::PunchSet { start, end },
        ] {
            assert!(session.dispatch(&command).is_err(), "{command:?}");
            assert_eq!(
                session, before,
                "{command:?} が、断られたのに状態を変えました"
            );
        }
    }
    // いちばん短い範囲と、いちばん長い範囲は通る。
    for (start, end) in [range(1.0, 1.25), range(0.0, 1_000_000.0)] {
        session
            .dispatch(&Command::LoopSet { start, end })
            .expect("loop");
        session
            .dispatch(&Command::PunchSet { start, end })
            .expect("punch");
    }
    // 切ってある範囲は、使われない (覚えてはいる)。
    let transport = session.project().transport;
    assert!(transport.loop_range.active().is_none() && transport.loop_range.beats().is_some());
    session
        .dispatch(&Command::LoopSetEnabled { enabled: true })
        .expect("enable");
    assert!(session.project().transport.loop_range.active().is_some());
}

#[test]
fn settings_out_of_range_are_refused_and_change_nothing() {
    let mut session = session(&[]);
    let before = session.clone();
    for command in [
        Command::TimeSignatureSet {
            numerator: 0,
            denominator: 4,
        },
        Command::TimeSignatureSet {
            numerator: 65,
            denominator: 4,
        },
        Command::TimeSignatureSet {
            numerator: 4,
            denominator: 3,
        },
        Command::TimeSignatureSet {
            numerator: 4,
            denominator: 0,
        },
        Command::TimeSignatureSet {
            numerator: 4,
            denominator: 128,
        },
        Command::MetronomeSetLevel { db: 6.5 },
        Command::MetronomeSetLevel { db: -60.5 },
        Command::MetronomeSetLevel { db: f64::NAN },
        Command::CountInSet { bars: 5 },
        Command::TransportSeek {
            position: SongPosition::Beats(-1.0),
        },
        Command::TransportSeek {
            position: bar(1, 5, 0),
        },
    ] {
        assert!(session.dispatch(&command).is_err(), "{command:?}");
        assert_eq!(
            session, before,
            "{command:?} が、断られたのに状態を変えました"
        );
    }
    for command in [
        Command::TimeSignatureSet {
            numerator: 64,
            denominator: 64,
        },
        Command::TimeSignatureSet {
            numerator: 1,
            denominator: 1,
        },
        Command::MetronomeSetLevel { db: 6.0 },
        Command::MetronomeSetLevel { db: -60.0 },
        Command::CountInSet { bars: 4 },
        Command::CountInSet { bars: 0 },
    ] {
        session.dispatch(&command).expect("in range");
    }
}

#[test]
fn the_punch_window_takes_its_in_point_and_leaves_out_its_out_point() {
    let session = session(&[Command::PunchSet {
        start: SongPosition::Beats(2.0),
        end: SongPosition::Beats(6.0),
    }]);
    // 切ってあるあいだは、窓がない。
    assert_eq!(PunchWindow::of(&session.project().transport), None);
    let mut settings = session.project().transport;
    settings.punch.enabled = true;
    let window = PunchWindow::of(&settings).expect("window");
    let tick = Beats::from_ticks(1);
    let (start, end) = (beats(2.0), beats(6.0));
    assert!(!window.contains(start.checked_sub(tick).expect("before")));
    assert!(window.contains(start));
    assert!(window.contains(end.checked_sub(tick).expect("inside")));
    assert!(!window.contains(end));
    assert!(!window.contains(end.saturating_add(tick)));

    // フレームで: 入りの拍を含むフレームから、出の拍を含むフレームの手前まで。
    // 120 BPM、48 kHz: 2 拍 = 48000 フレーム、6 拍 = 144000 フレーム。
    let clock = TempoClock::constant(
        Bpm::new(120.0).expect("bpm"),
        SampleRate::new(48_000).expect("rate"),
    );
    let frame = SampleFrame::new;
    assert!(!window.contains_frame(&clock, frame(47_999)));
    assert!(window.contains_frame(&clock, frame(48_000)));
    assert!(window.contains_frame(&clock, frame(143_999)));
    assert!(!window.contains_frame(&clock, frame(144_000)));
    // 割り切れないテンポでも、フレームの窓は、拍の窓を含むフレームちょうど。
    let clock = TempoClock::constant(
        Bpm::new(133.7).expect("bpm"),
        SampleRate::new(44_100).expect("rate"),
    );
    let (first, past) = (clock.frame_at(start), clock.frame_at(end));
    assert!(window.contains_frame(&clock, first) && !window.contains_frame(&clock, past));
    assert!(clock.beats_at(first) <= start && start < clock.beats_at(first.saturating_add(1)));
    let before = SampleFrame::new(first.get() - 1);
    assert!(!window.contains_frame(&clock, before));
    assert!(window.contains_frame(&clock, SampleFrame::new(past.get() - 1)));
}

#[test]
fn start_stop_and_seek_mean_what_the_design_says() {
    let mut session = session(&[]);
    let state = |session: &Session| *session.runtime().transport();
    let run = |session: &mut Session, command: Command| {
        session.dispatch(&command).expect("runtime command");
    };
    assert!(!state(&session).playing());

    // クリップの起動は、止まっているトランスポートを始める。再生中の起動は、鳴らし直さない (開始の世代が進まない)。
    run(
        &mut session,
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
    );
    let launched = state(&session);
    assert!(launched.playing() && launched.starts() == 1 && !launched.counted_in());
    run(&mut session, Command::SceneLaunch { scene: 2.into() });
    assert_eq!(state(&session), launched);
    // 起動の世代は、起動のたびに進む (同じクリップの起動し直しが分かる)。
    let launch_of =
        |session: &Session| session.runtime().playing().first().expect("playing").launch;
    let first = launch_of(&session);
    run(
        &mut session,
        Command::ClipLaunch {
            track: 1.into(),
            scene: 2.into(),
        },
    );
    assert!(launch_of(&session) > first);

    let launched_tracks = session.runtime().playing().len();
    assert!(launched_tracks > 1);

    // 再生中の開始は、鳴らし直し。
    run(&mut session, Command::TransportStart);
    assert_eq!(state(&session).starts(), 2);

    // 頭出しは、位置と世代。同じ位置でも世代は進む。
    run(
        &mut session,
        Command::TransportSeek {
            position: SongPosition::Beats(6.0),
        },
    );
    run(
        &mut session,
        Command::TransportSeek {
            position: SongPosition::Beats(6.0),
        },
    );
    assert_eq!(
        (state(&session).position(), state(&session).seeks()),
        (beats(6.0), 2)
    );

    // 停止: 位置は残り、クリップは起動したまま。止まっているときの停止は、頭に戻す。
    run(&mut session, Command::TransportStop);
    let stopped = state(&session);
    assert!(!stopped.playing() && stopped.position() == beats(6.0));
    assert_eq!(session.runtime().playing().len(), launched_tracks);
    run(&mut session, Command::TransportStop);
    assert_eq!(
        (state(&session).position(), state(&session).seeks()),
        (Beats::ZERO, 3)
    );

    // カウントインつきなのは、止まっているところからの開始で、小節数が 1 以上のときだけ。止めれば、消える。
    run(&mut session, Command::TransportStart);
    assert!(!state(&session).counted_in());
    let stops = state(&session).stops();
    run(&mut session, Command::TransportStop);
    assert_eq!(state(&session).stops(), stops + 1);
    session
        .dispatch(&Command::CountInSet { bars: 2 })
        .expect("count-in");
    run(&mut session, Command::TransportStart);
    assert!(state(&session).counted_in());
    run(&mut session, Command::TransportStart);
    assert!(state(&session).counted_in());
    // 止めたトラックだけが止まる (トランスポートは動いたまま)。
    run(&mut session, Command::TrackStop { track: 1.into() });
    assert!(state(&session).playing());
}

#[test]
fn transport_commands_are_runtime_and_settings_are_edits() {
    let mut session = session(&[]);
    let revision = session.revision();
    let saved = serde_json::to_value(session.project()).expect("json");
    for command in [
        Command::TransportStart,
        Command::TransportSeek {
            position: bar(3, 1, 0),
        },
        Command::TransportStop,
    ] {
        let runtime = session.runtime().revision();
        session.dispatch(&command).expect("runtime command");
        assert!(session.runtime().revision() > runtime);
    }
    // 再生のコマンドは、プロジェクトも、その revision も、Undo の履歴も変えない。
    assert_eq!(session.revision(), revision);
    assert_eq!(
        serde_json::to_value(session.project()).expect("json"),
        saved
    );
    assert!(session.dispatch(&Command::Undo).is_err());

    // 設定は編集: revision が進み、Undo で戻り、再生の状態には触らない。
    let runtime = session.runtime().clone();
    session
        .dispatch(&Command::MetronomeSetEnabled { enabled: true })
        .expect("edit");
    assert!(session.revision() > revision);
    assert!(session.project().transport.metronome.enabled);
    assert_eq!(session.runtime(), &runtime);
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(session.project().transport, TransportSettings::default());
    assert_eq!(
        TICKS_PER_BEAT % 480,
        0,
        "表示の tick は、内部の tick を割り切る"
    );
}

/// 範囲の長さは、時計の tick (整数) で比べる: 小数の拍の引き算の誤差で、ちょうど 1/4 拍の範囲を断らない。
#[test]
fn a_range_of_exactly_a_quarter_beat_is_accepted_wherever_it_starts() {
    let mut session = session(&[]);
    for tick in 0..=360 {
        let (start, end) = (
            bar(1, 1, tick),
            bar(1, 1 + (tick + 120) / 480, (tick + 120) % 480),
        );
        for command in [
            Command::LoopSet { start, end },
            Command::PunchSet { start, end },
        ] {
            session
                .dispatch(&command)
                .unwrap_or_else(|error| panic!("{command:?}: {error}"));
        }
        // 1 tick でも短ければ、断る。
        let short = bar(1, 1, tick + 119);
        if tick + 119 < 480 {
            for command in [
                Command::LoopSet { start, end: short },
                Command::PunchSet { start, end: short },
            ] {
                assert!(session.dispatch(&command).is_err(), "{command:?}");
            }
        }
    }
}
