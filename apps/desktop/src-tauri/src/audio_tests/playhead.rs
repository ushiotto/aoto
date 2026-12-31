//! 答えに添える再生位置と、その訂正。

use super::*;

// 位置の粒は、音声スレッドが最後に書いたブロックの長さ。数えた時刻が、どこまで信じられるかを決める (つまみの動きを書く)。
#[test]
fn the_grain_of_the_playhead_is_the_block_the_audio_thread_wrote() {
    let rig = Rig::playing(two_devices());
    let grain = |frames| {
        rig.mock.pump(frames).expect("a running stream");
        let app = rig.state.app();
        let audio = rig.state.audio.lock().expect("lock");
        audio.playhead(app.document()).expect("heard").grain_ms
    };
    assert_eq!(grain(480), 10);
    assert_eq!(grain(512), 11);
    assert_eq!(grain(4_800), 100);
}

// 再生位置は、答えに添える (位置のための通信は、それだけ)。音声の流れが動いていれば、コールバックが書いた位置と、
// 読んだ時刻。動いていなければ、最後に止まった流れの位置。1 度も動いていなければ、命じた位置 (時刻なし)。
#[test]
fn every_answer_carries_the_playhead_the_audio_thread_last_wrote() {
    let rig = Rig::stopped(two_devices(), Preferences::nowhere());
    let show = || handle(&rig.state, &Request::Show).expect("show").playhead;
    // 起動する前: 音声スレッドは、まだ何も書いていない。
    rig.edit(Command::TransportSeek {
        position: "2:3:0".parse().expect("position"),
    });
    let commanded = show();
    assert_eq!(
        (commanded.beats, commanded.rolling, commanded.at_ms),
        (6.0, false, None)
    );
    assert_eq!(commanded.position.to_string(), "2:3:0");

    rig.state.launch_audio();
    rig.edit(Command::SceneLaunch { scene: 3.into() });
    rig.after(250);
    // 起動は、直前の小節の頭 (4 拍め) へ戻って始まる。デモは 174 BPM。48 kHz で 1 秒 (48000 フレーム) 鳴らすと、2.9 拍進む。
    rig.mock.pump(48_000).expect("a running stream");
    let playhead = show();
    assert!(playhead.rolling && playhead.count_in_left.is_none());
    assert_eq!(playhead.at_ms, Some(250));
    assert!((playhead.beats - 6.9).abs() < 1e-6, "{playhead:?}");
    // 3/4 にすると、同じ拍が別の小節になる。
    rig.edit(Command::TimeSignatureSet {
        numerator: 3,
        denominator: 4,
    });
    assert_eq!(show().position.bar, 3);

    // 止める: 次のコールバックから、位置は動かない。
    rig.edit(Command::TransportStop);
    rig.mock.pump(480).expect("a running stream");
    let stopped = show();
    assert!(!stopped.rolling);
    rig.mock.pump(48_000).expect("a running stream");
    rig.after(1_000);
    let later = show();
    assert_eq!(later.beats, stopped.beats);
    assert_eq!(later.at_ms, Some(1_250));

    // 流れを立て直しても (別のデバイス、別のレート)、位置は続く。
    rig.set(AudioChange {
        device: Some(DeviceChoice::Id("mock:b".to_owned())),
        ..AudioChange::default()
    })
    .expect("switch");
    rig.mock.pump(441).expect("a running stream");
    let moved = show();
    assert!(!moved.rolling);
    assert!(
        (moved.beats - stopped.beats).abs() < 1e-3,
        "{moved:?} {stopped:?}"
    );
}

/// 鳴らした秒は、エンジンの秒の速さの LFO が数えているもの: 頭出しでも折り返しでも続き、止めれば止まり、始めるたびに、流れを開き直しても、0 から。
#[test]
fn the_seconds_played_go_on_over_a_seek_and_a_loop_and_start_again_with_the_song() {
    let rig = one_note_at_beat_one();
    let played = || {
        let playhead = handle(&rig.state, &Request::Show).expect("show").playhead;
        playhead.played_seconds.expect("seconds")
    };
    let pump = |frames| rig.mock.pump(frames).expect("a stream");
    let is = |seconds: f64| assert!((played() - seconds).abs() < 1e-9, "{} {seconds}", played());
    pump(480);
    let before = played();
    pump(24_000);
    is(before + 0.5);
    rig.edit(Command::TransportSeek {
        position: 8.0.into(),
    });
    pump(24_000);
    is(before + 1.0);
    rig.edit(Command::LoopSet {
        start: 8.0.into(),
        end: 9.0.into(),
    });
    rig.edit(Command::LoopSetEnabled { enabled: true });
    pump(96_000);
    is(before + 3.0);
    // 止めているあいだは、止めたところのまま。
    rig.edit(Command::TransportStop);
    pump(4_800);
    is(before + 3.0);
    rig.edit(Command::TransportStart);
    pump(4_800);
    is(0.1);
    // 次の流れは、数え直す。秒なので、レートによらない。
    rig.set(rate(44_100)).expect("44.1 kHz");
    pump(22_050);
    is(0.5);
}

/// 流れがないあいだの頭出しは、次の流れで効く (前の流れが止まった位置へ、戻らない)。
#[test]
fn a_seek_made_while_the_stream_was_gone_is_where_the_next_stream_starts() {
    let rig = one_note_at_beat_one();
    rig.mock.pump(24_000).expect("a stream");
    rig.edit(Command::TransportStop);
    rig.mock.pump(480).expect("a stream");
    rig.mock.unplug("mock:a");
    rig.after(50);
    assert!(rig.mock.pump(1).is_none(), "流れがない");
    rig.edit(Command::TransportSeek {
        position: 8.0.into(),
    });
    rig.mock.plug(AudioDevice {
        sample_rate: 44_100,
        ..device("mock:c")
    });
    rig.mock.set_default("mock:c");
    rig.ask(&Request::audio_restart()).expect("restart");
    rig.mock.pump(441).expect("a stream");
    assert_eq!(rig.heard_ticks(), 8 * TICKS_PER_BEAT);
}

/// 数えている途中で流れを開き直しても、残りを数えてから始まる。
#[test]
fn a_count_in_goes_on_across_a_reopen() {
    let rig = one_note_at_beat_one();
    let show = || handle(&rig.state, &Request::Show).expect("show").playhead;
    rig.edit(Command::TransportStop);
    rig.edit(Command::CountInSet { bars: 1 });
    rig.mock.pump(480).expect("a stream");
    rig.edit(Command::TransportStart);
    // 4 拍のうちの 1 拍ぶんを数えた。
    rig.mock.pump(24_000).expect("a stream");
    assert_eq!(show().count_in_left, Some(3.0));
    rig.set(rate(44_100)).expect("44.1 kHz");
    rig.mock.pump(22_050).expect("a stream");
    let counting = show();
    assert!(!counting.rolling);
    assert!((counting.count_in_left.expect("counting") - 2.0).abs() < 1e-3);
    rig.mock.pump(2 * 22_050 + 1).expect("a stream");
    assert!(show().rolling);
}

/// 計画がまだ音声スレッドに届いていないあいだの答えは、位置が変更の前のものだと言う。
#[test]
fn an_answer_says_when_its_position_is_from_before_the_change() {
    let rig = one_note_at_beat_one();
    rig.mock.pump(480).expect("a stream");
    let ask = |command: Option<Command>| {
        let request = command.map_or(Request::Show, |command| Request::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture: None,
        });
        let view = handle(&rig.state, &request).expect("request");
        serde_json::to_value(view.playhead).expect("json")
    };
    assert_eq!(ask(None)["pending"], serde_json::Value::Null);
    let sought = ask(Some(Command::TransportSeek {
        position: 6.0.into(),
    }));
    assert_eq!(sought["pending"], serde_json::json!(true));
    rig.mock.pump(480).expect("a stream");
    assert_eq!(ask(None)["pending"], serde_json::Value::Null);
}

/// 位置の訂正は、位置に関わる変更が音声スレッドに当たったあとで、1 度だけ。待っているあいだも、動いているあいだも、
/// 位置に関わらない編集のあとも、知らせない。
#[test]
fn a_change_of_the_transport_is_told_once_after_it_took_effect() {
    let rig = one_note_at_beat_one();
    let told = || rig.state.tick_audio();
    rig.mock.pump(480).expect("a stream");
    assert!(told().is_some(), "流れを開いたあと");
    assert!(told().is_none());

    rig.edit(Command::TransportSeek {
        position: 6.0.into(),
    });
    assert!(told().is_none(), "まだ当たっていない");
    rig.mock.pump(480).expect("a stream");
    let moved = told().expect("the seek took effect");
    let shown = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(
        (moved.document, moved.sequence),
        (shown.document, shown.sequence)
    );
    assert!(moved.playhead.rolling && !moved.playhead.pending);
    assert_eq!(moved.playhead.beats, 6.0 + 480.0 / 24_000.0);

    // 鳴り続けても、位置に関わらない編集をしても、知らせない。
    for db in [-3.0, -6.0] {
        rig.mock.pump(4_800).expect("a stream");
        assert!(told().is_none());
        rig.edit(Command::MetronomeSetLevel { db });
    }
    rig.mock.pump(480).expect("a stream");
    assert!(told().is_none());

    // 止めたら、止まった位置で。
    rig.edit(Command::TransportStop);
    rig.mock.pump(480).expect("a stream");
    let stopped = told().expect("the stop took effect");
    assert!(!stopped.playhead.rolling);
    assert!(told().is_none());
}

/// 流れを開き直しても、最初のコールバックのあとで 1 度。流れがなくなったときも 1 度 (曲は動いていない)。
#[test]
fn a_reopened_stream_tells_its_position_once() {
    let rig = one_note_at_beat_one();
    let told = || rig.state.tick_audio();
    rig.mock.pump(24_000).expect("a stream");
    assert!(told().is_some());
    rig.set(rate(44_100)).expect("44.1 kHz");
    assert!(told().is_none(), "新しい流れは、まだ 1 度も鳴らしていない");
    rig.mock.pump(441).expect("a stream");
    let reopened = told().expect("reopened").playhead;
    assert!(reopened.rolling);
    assert!((reopened.beats - (1.0 + 441.0 / 22_050.0)).abs() < 1e-3);
    assert!(told().is_none());

    rig.mock.unplug("mock:a");
    let gone = (0..4).find_map(|_| rig.state.tick_audio()).expect("gone");
    assert!(!gone.playhead.rolling);
}

/// 進み具合は、書いている途中に読んでも、別々のコールバックの数が混ざらない。
#[test]
fn progress_is_read_as_one_set_while_it_is_being_written() {
    use crate::audio::{Board, Words};
    const WORDS: usize = size_of::<Words>() / size_of::<u64>();
    let board = Board::default();
    assert_eq!(board.read(), None);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for round in 1..=200_000u64 {
                board.write(&[round; WORDS]);
            }
        });
        let mut last = 0;
        while last < 200_000 {
            let Some(words) = board.read() else { continue };
            assert!(words.iter().all(|word| *word == words[0]), "{words:?}");
            assert!(words[0] >= last);
            last = words[0];
        }
    });
}
