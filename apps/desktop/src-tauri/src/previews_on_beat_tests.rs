//! 曲に合わせる試し聞きが、曲の境界から鳴り始めること。境界のフレームそのものの確かめは `aoto-engine/tests/boundary.rs`。

use aoto_core::{BarBeatTick, LaunchQuantize, SongPosition};

use super::*;

/// はじめの曲 (120 BPM、4/4) の 1 拍。
const BEAT: usize = RATE as usize / 2;
const BAR: usize = BEAT * 4;

fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: ANY,
        gesture: None,
    }
}

fn waiting_at(bar: u32, beat: u32) -> PreviewState {
    let at = BarBeatTick { bar, beat, tick: 0 };
    PreviewState::Waiting { at }
}

/// 曲に合わせるようにして、曲を鳴らし始めたアプリ。
fn rolling() -> Rig {
    let rig = Rig::new();
    rig.run(&Request::SoundPlaySet {
        change: PreviewChange {
            follow_tempo: Some(true),
            ..PreviewChange::default()
        },
    });
    rig.run(&dispatch(Command::TransportStart));
    rig
}

/// テンポの分かる音と、分からない音。
fn two_sounds(rig: &Rig) -> (PathBuf, PathBuf) {
    let sound = |name| rig.sound(name, RATE, &[(4_800, 0.5)]);
    (sound("Loop 120bpm.wav"), sound("Hit.wav"))
}

/// `frames` だけ鳴らして、はじめて音が出たフレームを返す。刻みも進める。
fn first(rig: &Rig, frames: usize) -> Option<usize> {
    let mut out = Vec::new();
    while out.len() < frames {
        out.extend(rig.pump(BLOCK.min(frames - out.len())));
        rig.tick(10);
    }
    out.iter().position(|value| *value != 0.0)
}

/// テンポの分かる音は、起動と同じ境界から。分からない音は、次の拍から。待っているあいだは、そのことと、場所を言う。
#[test]
fn a_sound_starts_on_the_next_boundary_of_the_song() {
    for (known, quantize, starts, shown) in [
        (true, LaunchQuantize::Bar, BAR, waiting_at(2, 1)),
        (true, LaunchQuantize::Half, BEAT * 2, waiting_at(1, 3)),
        (true, LaunchQuantize::TwoBars, BAR * 2, waiting_at(3, 1)),
        (false, LaunchQuantize::Bar, BEAT, waiting_at(1, 2)),
        (false, LaunchQuantize::Quarter, BEAT, waiting_at(1, 2)),
    ] {
        let rig = rolling();
        rig.run(&dispatch(Command::LaunchSetQuantize { quantize }));
        assert_eq!(first(&rig, BLOCK), None);
        let (loops, hit) = two_sounds(&rig);
        rig.play_and_read(if known { &loops } else { &hit });
        assert_eq!(rig.sound_now().state, PreviewState::Reading);
        rig.pump(BLOCK);
        rig.tick(10);
        assert_eq!(rig.sound_now().state, shown, "{quantize:?}");
        let rest = first(&rig, starts - BLOCK * 2 + 1);
        assert_eq!(rest, Some(starts - BLOCK * 2), "{quantize:?}");
        assert_eq!(rig.sound_now().state, PreviewState::Playing);
        first(&rig, BEAT);
        assert_eq!(rig.sound_now().state, PreviewState::Ended);
    }
}

/// 起動が待たない曲と、止まっている曲と、合わせないときは、いままでどおり、すぐに鳴る。
#[test]
fn nothing_waits_when_there_is_nothing_to_wait_for() {
    for way in 0..3 {
        let rig = rolling();
        rig.run(&match way {
            0 => dispatch(Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            }),
            1 => dispatch(Command::TransportStop),
            _ => Request::SoundPlaySet {
                change: PreviewChange {
                    follow_tempo: Some(false),
                    ..PreviewChange::default()
                },
            },
        });
        first(&rig, BLOCK);
        let (loops, hit) = two_sounds(&rig);
        for sound in [&loops, &hit] {
            rig.play_and_read(sound);
            assert_eq!(first(&rig, BLOCK), Some(0), "{way}");
            first(&rig, BEAT / 2);
        }
    }
}

/// 合わせない音は、曲が動いていても、読み終わるのを待たない: 列に入りきらない長さでも、鳴り始める。
#[test]
fn a_long_sound_that_does_not_follow_starts_while_it_is_read() {
    let mut rig = rolling();
    rig.with_thread();
    rig.run(&Request::SoundPlaySet {
        change: PreviewChange {
            follow_tempo: Some(false),
            ..PreviewChange::default()
        },
    });
    let long = rig.sound("Long 120bpm.wav", RATE, &[(RATE as usize * 5, 0.5)]);
    rig.play(&long);
    rig.wait(|rig| {
        rig.pump(BLOCK);
        rig.tick(5);
        rig.sound_now().state == PreviewState::Playing
    });
    rig.run(&Request::SoundStop);
}

/// 読んでいる途中で止めた音は、そのあとでテンポが分かっても、鳴らない。
#[test]
fn a_sound_stopped_while_it_is_read_stays_silent() {
    let rig = rolling();
    first(&rig, BLOCK);
    rig.play(&two_sounds(&rig).1);
    let turn = rig.errand().expect("an errand").turn;
    let begun = rig.state.audio().begin_preview(turn);
    let Begin::Go(mut pourer) = begun else {
        panic!("読み始められません");
    };
    pourer.start(RATE);
    assert!(pourer.hear(&vec![[0.5; 2]; 4_800]));
    rig.run(&Request::SoundStop);
    let own = PreviewTempo::Own {
        why: aoto_ipc::OwnSpeed::TooLong,
    };
    rig.state.audio().preview_paced(turn, (own, 0));
    assert_eq!(first(&rig, BAR), None);
    assert_eq!(rig.sound_now().state, PreviewState::Ended);
}

/// 待っている音は、やめれば 1 フレームも鳴らない。曲を止めても、別の文書にしても、そこで終わる。読んでいる途中でも同じ。
#[test]
fn a_waiting_sound_ends_silently_when_it_is_taken_back() {
    let ways = [
        Request::SoundStop,
        dispatch(Command::TransportStop),
        dispatch(Command::TransportToggle),
        Request::New { expected: ANY },
    ];
    for way in &ways {
        for is_read in [false, true] {
            let rig = rolling();
            first(&rig, BLOCK);
            let loops = two_sounds(&rig).0;
            rig.play(&loops);
            let errand = rig.errand().expect("an errand");
            let read = |rig: &Rig, errand| preview_through(&rig.state.audio, errand);
            let mut errand = Some(errand);
            if is_read {
                read(&rig, errand.take().expect("once"));
                first(&rig, BLOCK);
                assert_eq!(rig.sound_now().state, waiting_at(2, 1));
            }
            rig.run(way);
            assert_eq!(rig.sound_now().state, PreviewState::Ended, "{way:?}");
            if let Some(errand) = errand {
                read(&rig, errand);
            }
            // 曲がまた動いても、鳴り出さない。
            if !matches!(way, Request::SoundStop) {
                rig.run(&dispatch(Command::TransportStart));
            }
            assert_eq!(first(&rig, BAR * 2), None, "{way:?}");
            assert_eq!(rig.sound_now().state, PreviewState::Ended);
        }
    }
}

/// 待っているあいだにほかの音を頼めば、前の音は 1 フレームも鳴らず、後の音だけが、自分の境界から鳴る。
#[test]
fn another_sound_takes_the_place_of_the_waiting_one() {
    let rig = rolling();
    first(&rig, BLOCK);
    let (loops, hit) = two_sounds(&rig);
    rig.play_and_read(&loops);
    first(&rig, BLOCK);
    rig.play_and_read(&hit);
    // 後の音の拍で、1 度だけ鳴り、前の音の小節では、もう鳴らない。
    assert_eq!(first(&rig, BEAT), Some(BEAT - BLOCK * 2));
    first(&rig, BEAT);
    assert_eq!(first(&rig, BAR), None);
}

/// 間に合わなかった音は、遅れて鳴らず、次の境界を待つ。
#[test]
fn a_sound_read_after_the_boundary_takes_the_next_one() {
    let rig = rolling();
    first(&rig, BLOCK);
    rig.play(&two_sounds(&rig).0);
    let errand = rig.errand().expect("an errand");
    assert_eq!(first(&rig, BAR), None);
    preview_through(&rig.state.audio, errand);
    first(&rig, BLOCK);
    assert_eq!(rig.sound_now().state, waiting_at(3, 1));
    assert_eq!(first(&rig, BAR), Some(BAR - BLOCK * 2));
}

/// 頭出しとループで、境界は動き、言う場所も動く。テンポは [`a_sound_is_made_again_when_the_tempo_changes_while_it_waits`]。
#[test]
fn the_boundary_moves_with_the_song() {
    let at = SongPosition::Beats;
    let seek = |beats| Command::TransportSeek {
        position: at(beats),
    };
    let turning = Command::LoopSet {
        start: at(1.0),
        end: at(3.0),
    };
    for (commands, shown, starts) in [
        (vec![seek(6.0)], waiting_at(3, 1), BEAT * 2),
        (
            vec![
                turning,
                Command::LoopSetEnabled { enabled: true },
                seek(2.0),
            ],
            waiting_at(1, 2),
            BEAT,
        ),
    ] {
        let rig = rolling();
        first(&rig, BLOCK);
        rig.play_and_read(&two_sounds(&rig).0);
        first(&rig, BLOCK);
        for command in &commands {
            rig.run(&dispatch(command.clone()));
        }
        // 変更が音声スレッドに届いたあとのブロックから、新しい場所。
        assert_eq!(first(&rig, BLOCK * 2), None);
        assert_eq!(rig.sound_now().state, shown, "{commands:?}");
        let heard = first(&rig, BAR);
        assert_eq!(heard, Some(starts - BLOCK * 2), "{commands:?}");
    }
}

/// カウントインは待ち、曲の動き出しが、はじめの境界。
#[test]
fn a_count_in_is_waited_for() {
    let rig = rolling();
    rig.run(&dispatch(Command::TransportStop));
    rig.run(&dispatch(Command::CountInSet { bars: 1 }));
    rig.run(&dispatch(Command::TransportStart));
    rig.pump(BLOCK);
    rig.play_and_read(&two_sounds(&rig).0);
    for _ in 0..(BAR / BLOCK - 1) {
        rig.pump(BLOCK);
        rig.tick(10);
        assert_eq!(rig.sound_now().state, waiting_at(1, 1));
    }
    rig.pump(BLOCK);
    rig.tick(10);
    assert_eq!(rig.sound_now().state, PreviewState::Playing);
}

/// 読めなかった音は、境界を待たずに、わけを言う。
#[test]
fn a_sound_that_cannot_be_read_says_so_at_once() {
    let rig = rolling();
    first(&rig, BLOCK);
    let broken = rig.dir.join("Broken 120bpm.wav");
    std::fs::write(&broken, b"no sound").expect("a file");
    rig.play_and_read(&broken);
    first(&rig, BLOCK);
    let state = rig.sound_now().state;
    assert!(matches!(state, PreviewState::Failed { .. }), "{state:?}");
}

/// 1 拍めの 1 つ前から始まる、150 BPM の太鼓を 9 小節。
fn upbeat(rig: &Rig) -> PathBuf {
    let drums = aoto_cases::drums(RATE, RATE as usize * 60 / 150, 9, 3);
    let parts: Vec<_> = drums.into_iter().map(|value| (1, value)).collect();
    rig.sound("Upbeat 150bpm.wav", RATE, &parts)
}

/// 列に入りきらない音を頼み、鳴らせるだけ読めるまで待つ。そのあいだ、曲は進まない。
fn play_long(rig: &mut Rig, path: &Path) {
    rig.with_thread();
    rig.play(path);
    // 列は 2 秒。その半分が入れば、鳴らせる。
    rig.wait(|rig| rig.sound_now().tempo.is_some());
    rig.wait(|rig| {
        let audio = &mut rig.state.audio();
        let now = audio.previews().0.now.as_ref();
        let dial = now.and_then(|now| now.dial.as_ref());
        dial.is_some_and(|(dial, _)| dial.seen() > 0.0)
    });
    std::thread::sleep(Duration::from_millis(50));
}

/// `frames` だけ鳴らしたもの。刻みも進める。
fn sounding(rig: &Rig, frames: usize) -> Vec<f32> {
    let mut out = Vec::new();
    while out.len() < frames {
        out.extend(rig.pump(BLOCK));
        rig.tick(10);
    }
    out
}

/// 鳴り始めと、はじめの 1 拍め (いちばん強い音) のフレーム。
fn beats(out: &[f32]) -> (usize, usize) {
    let most = out.iter().copied().fold(0.0, f32::max);
    let at = |size: f32| out.iter().position(|value| value.abs() > size);
    (
        at(most * 0.02).expect("heard"),
        at(most * 0.5).expect("loud"),
    )
}

/// 弱起の音は、1 拍めが小節の頭に来るように、その前から鳴る。言う場所は、小節の頭。
#[test]
fn the_first_beat_of_the_sound_lands_on_the_bar() {
    let mut rig = rolling();
    first(&rig, BLOCK);
    let sound = upbeat(&rig);
    play_long(&mut rig, &sound);
    first(&rig, BLOCK);
    assert_eq!(rig.sound_now().state, waiting_at(2, 1));
    let (starts, strong) = beats(&sounding(&rig, BAR + BEAT));
    let done = BLOCK * 2;
    assert!((starts + done).abs_diff(BAR - BEAT) < 150, "{starts}");
    assert!((strong + done).abs_diff(BAR) < 150, "{strong}");
}

/// 弱起より境界が近ければ、途中から鳴らさずに、次の小節に合わせる。
#[test]
fn a_bar_nearer_than_the_upbeat_is_let_go() {
    let mut rig = rolling();
    first(&rig, BAR - BEAT / 2);
    let sound = upbeat(&rig);
    play_long(&mut rig, &sound);
    first(&rig, BLOCK);
    assert_eq!(rig.sound_now().state, waiting_at(3, 1));
    let (_, strong) = beats(&sounding(&rig, BAR * 2));
    let done = BAR - BEAT / 2 + BLOCK;
    assert!((strong + done).abs_diff(BAR * 2) < 150, "{strong}");
}

/// 待っているあいだにテンポが変わったら、新しいテンポで作り直して、間に合う境界から鳴る。「合わせる」を切っても、頼んだときのまま。
#[test]
fn a_sound_is_made_again_when_the_tempo_changes_while_it_waits() {
    for is_read in [false, true] {
        let rig = rolling();
        first(&rig, BLOCK);
        rig.play(&two_sounds(&rig).0);
        if is_read {
            rig.read();
            first(&rig, BLOCK);
            assert_eq!(rig.sound_now().state, waiting_at(2, 1));
        }
        rig.run(&Request::SoundPlaySet {
            change: PreviewChange {
                follow_tempo: Some(false),
                ..PreviewChange::default()
            },
        });
        rig.run(&dispatch(Command::TempoSet { bpm: 90.0 }));
        assert_eq!(rig.sound_now().state, PreviewState::Reading);
        rig.read();
        // はじめのブロックは、前の声が終わるのに使う。
        first(&rig, BLOCK * 2);
        assert_eq!(rig.sound_now().state, waiting_at(2, 1));
        let told = rig.sound_now().tempo;
        let fits =
            |told| matches!(told, Some(PreviewTempo::Followed { song, .. }) if song.get() == 90.0);
        assert!(fits(told), "{told:?}");
        assert!(rig.errand().is_none(), "もう合っている");
        assert!(first(&rig, BAR * 2).expect("heard") > BEAT * 3);
        // 鳴り始めたら、もう変えない。
        rig.run(&dispatch(Command::TempoSet { bpm: 140.0 }));
        assert!(rig.errand().is_none());
        assert!(fits(rig.sound_now().tempo));
    }
}

/// 曲の途中でテンポが変わるなら、鳴り始めるところのテンポで作る。頭出しで鳴り始めるところが替われば、作り直す。
#[test]
fn a_sound_is_made_for_the_tempo_where_it_starts() {
    let rig = rolling();
    let at = SongPosition::Beats;
    for (beat, bpm) in [(4.0, 100.0), (8.0, 80.0)] {
        rig.run(&dispatch(Command::TempoChangeSet { at: at(beat), bpm }));
    }
    first(&rig, BLOCK);
    let song = |rig: &Rig| match rig.sound_now().tempo {
        Some(PreviewTempo::Followed { song, .. }) => song.get(),
        other => panic!("{other:?}"),
    };
    rig.play_and_read(&two_sounds(&rig).0);
    first(&rig, BLOCK);
    assert!(rig.errand().is_none(), "はじめから合っている");
    assert_eq!(song(&rig), 100.0);
    rig.run(&dispatch(Command::TransportSeek { position: at(6.0) }));
    first(&rig, BLOCK * 2);
    rig.read();
    first(&rig, BLOCK * 2);
    assert_eq!(rig.sound_now().state, waiting_at(3, 1));
    assert_eq!(song(&rig), 80.0);
}

/// 鳴り始めたことを、制御側がまだ見ていなくても、鳴っている音を切って作り直さない。
#[test]
fn a_sound_that_has_just_begun_is_not_made_again() {
    let rig = rolling();
    first(&rig, BLOCK);
    rig.play_and_read(&two_sounds(&rig).0);
    first(&rig, BLOCK);
    // 刻みなしで、境界を少し過ぎるまで。
    for _ in 2..=BAR / BLOCK {
        rig.pump(BLOCK);
    }
    assert_eq!(rig.sound_now().state, waiting_at(2, 1), "まだ見ていない");
    rig.run(&dispatch(Command::TempoSet { bpm: 90.0 }));
    assert!(rig.errand().is_none());
    let rest: Vec<f32> = (0..5).flat_map(|_| rig.pump(BLOCK)).collect();
    assert!(rest.iter().all(|value| *value != 0.0), "途切れない");
}

/// もとの速さで鳴る音は、テンポが変わっても作り直さない。そのまま、次の拍を待つ。
#[test]
fn a_sound_at_its_own_speed_is_not_made_again() {
    let rig = rolling();
    first(&rig, BLOCK);
    rig.play_and_read(&two_sounds(&rig).1);
    first(&rig, BLOCK);
    assert_eq!(rig.sound_now().state, waiting_at(1, 2));
    rig.run(&dispatch(Command::TempoSet { bpm: 90.0 }));
    assert!(rig.errand().is_none());
    assert_eq!(rig.sound_now().state, waiting_at(1, 2));
}

/// 0 dBFS を超えても鳴らすと頼んだことは、作り直しても残る。
#[test]
fn a_sound_made_again_is_still_allowed_to_be_loud() {
    let rig = rolling();
    first(&rig, BLOCK);
    rig.run(&play_over(&rig.sound(
        "Loud 120bpm.wav",
        RATE,
        &[(4_800, 8.0)],
    )));
    rig.read();
    first(&rig, BLOCK);
    rig.run(&dispatch(Command::TempoSet { bpm: 90.0 }));
    rig.read();
    assert!(first(&rig, BAR * 2).is_some());
    let state = rig.sound_now().state;
    assert!(state != PreviewState::TooLoud, "{state:?}");
}

/// 読むのがいつも境界に遅れ、小節ごとにテンポが違っても、作り直しは終わり、音は鳴る。
#[test]
fn making_a_sound_again_comes_to_an_end() {
    let rig = rolling();
    for bar in 1..30_u32 {
        let at = SongPosition::Beats(f64::from(bar * 4));
        let bpm = 100.0 + f64::from(bar);
        rig.run(&dispatch(Command::TempoChangeSet { at, bpm }));
    }
    rig.play(&two_sounds(&rig).0);
    let mut made = 0;
    let mut heard = false;
    for _ in 0..16 {
        // どのテンポでも、1 小節より長い。
        heard |= first(&rig, BAR * 5 / 4).is_some();
        if let Some(errand) = rig.errand() {
            preview_through(&rig.state.audio, errand);
            made += 1;
        }
    }
    assert_eq!(made, 1 + usize::from(MOST_REMADE));
    assert!(heard);
}
