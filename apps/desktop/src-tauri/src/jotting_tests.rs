//! 弾いた鍵の印が、アプリ本体のつなぎ方のまま、制御側まで届くこと。コールバックの中身は `Mock::pump_out` が `assert_no_alloc` の中で呼ぶので、
//! 印を書く道が確保も解放もしないことも、ここで通る。

use aoto_core::{ClipId, MAX_NOTES_PER_CLIP};
use aoto_engine::jot::{Jot, Jotted, MAX_JOTS};

use super::*;

/// 1 拍 (120 BPM) のブロック数。
const BEAT: usize = 50;

impl Studio {
    /// トラック 2 がアームした音源のトラックで、シーン 1 に 4 拍のクリップがある。
    fn with_keys(name: &str) -> Self {
        let studio = Self::new(&format!("jotting-{name}"));
        studio.edit(Command::TrackAdd {
            name: "Lead".to_owned(),
        });
        studio.edit(Command::ClipSet {
            track: 2.into(),
            scene: 1.into(),
            name: "A".to_owned(),
        });
        studio.edit(Command::TrackSetArm {
            track: 2.into(),
            armed: true,
        });
        studio
    }

    fn key(&self, bytes: [u8; 3]) {
        self.run(&Request::MidiSend {
            bytes: bytes.to_vec(),
            refused: ANY,
        });
    }

    fn start_notes(&self, over: bool) -> Result<(), aoto_ipc::AudioRefusal> {
        let app = self.state.app();
        let document = app.document();
        let track = &document.session().project().tracks[1];
        let clip = track.clips[0].as_ref().map(|own| own.id);
        let into: Option<ClipId> = clip.filter(|_| over);
        let mut audio = self.state.audio.lock().expect("no panic");
        audio.start_notes(document, track.id, into)
    }

    fn with_audio<T>(&self, act: impl FnOnce(&mut Controller) -> T) -> T {
        act(&mut self.state.audio.lock().expect("no panic"))
    }

    fn noted(&self) -> Vec<Jot> {
        self.with_audio(Controller::noted)
    }
}

fn whats(jots: &[Jot]) -> Vec<Jotted> {
    jots.iter().map(|jot| jot.what).collect()
}

/// 押してから離すまでが、頼んだ順に、続けて 2 度、届く。
#[test]
fn keys_reach_the_control_side_and_the_queue_comes_back() {
    let mut studio = Studio::with_keys("keys");
    for round in 0..2 {
        studio.start_notes(false).expect("a running output");
        studio.edit(Command::TransportStart);
        studio.roll(BEAT);
        studio.key([0x90, 60, 90]);
        studio.roll(BEAT);
        studio.key([0x80, 60, 0]);
        studio.roll(BEAT);
        let mut found = studio.noted();
        studio.with_audio(Controller::stop_notes);
        studio.with_audio(Controller::stop_notes);
        studio.roll(BEAT * 5);
        found.extend(studio.noted());
        let all = whats(&found);
        let [Jotted::Opened { lap: None }, Jotted::Struck {
            key,
            pitch: 60,
            velocity: 90,
        }, Jotted::Let { key: left }, Jotted::Closed { whole: false }, Jotted::Ended(TakeEnd::Asked)] =
            all[..]
        else {
            panic!("{round}: {all:?}");
        };
        assert_eq!(key, left);
        assert!((1.0..1.1).contains(&found[1].at.to_f64()), "{found:?}");
        // 終わりは、小節の頭。
        assert_eq!(found[4].at.to_f64().to_bits(), 4.0_f64.to_bits());
        assert_eq!(studio.noted(), []);
        studio.edit(Command::TransportStop);
        studio.edit(Command::TransportSeek {
            position: aoto_core::SongPosition::Beats(0.0),
        });
        studio.roll(5);
    }
}

/// 終わりの印を書けないまま流れが壊れたら、最後に書いた位置で終わる。重ねているなら、拍は、クリップの頭から。
#[test]
fn a_lost_output_ends_at_the_beat_it_had_reached() {
    for over in [false, true] {
        let mut studio = Studio::with_keys(if over { "lost-over" } else { "lost" });
        // 曲の 4 拍めから鳴り始めたクリップに重ねる。
        studio.edit(Command::TransportStart);
        studio.roll(BEAT);
        studio.edit(Command::ClipLaunch {
            track: 2.into(),
            scene: 1.into(),
        });
        studio.roll(BEAT * 4);
        studio.start_notes(over).expect("a running output");
        studio.roll(BEAT * 4);
        studio.key([0x90, 60, 90]);
        studio.roll(BEAT);
        studio.run(&Request::audio_restart());
        let found = studio.noted();
        let last = found.last().expect("an end");
        assert_eq!(last.what, Jotted::Ended(TakeEnd::OutputLost), "{found:?}");
        assert!(
            matches!(found[1].what, Jotted::Struck { pitch: 60, .. }),
            "{found:?}"
        );
        let length = last.at.to_f64() - found[1].at.to_f64();
        assert!((length - 1.0).abs() < 0.05, "{over}: {found:?}");
        let end = if over { 6.0 } else { 10.0 };
        assert!((last.at.to_f64() - end).abs() < 0.05, "{over}: {found:?}");
        assert_eq!(studio.noted(), []);
        studio.start_notes(false).expect("the next one");
    }
}

/// いま終えたら、そこまでが返り、あとからは何も来ず、列が返ってきてから次を頼める。
#[test]
fn ending_now_returns_what_was_played() {
    let mut studio = Studio::with_keys("now");
    studio.start_notes(false).expect("a running output");
    assert_eq!(
        studio.start_notes(false).expect_err("one at a time").reason,
        AudioRefusalReason::NotPlaying
    );
    studio.edit(Command::TransportStart);
    studio.key([0x90, 60, 90]);
    studio.roll(BEAT);
    let found = studio.with_audio(|audio| audio.end_notes(TakeEnd::Quit));
    let last = found.last().expect("an end");
    assert_eq!(last.what, Jotted::Ended(TakeEnd::Quit));
    assert!((last.at.to_f64() - 1.0).abs() < 0.05, "{found:?}");
    studio.roll(5);
    assert_eq!(studio.noted(), []);
    studio.start_notes(false).expect("the next one");
}

/// 読まれないまま列がいっぱいになったら、最後の 1 つは終わりの印。待たず、黙って落とさない。
#[test]
fn a_queue_nobody_reads_ends_loudly() {
    let mut studio = Studio::with_keys("full");
    studio.start_notes(false).expect("a running output");
    studio.edit(Command::TransportStart);
    studio.roll(1);
    let most = MAX_NOTES_PER_CLIP * 2 + MAX_JOTS;
    // 1 ブロックに 100 個ずつ。
    for _ in 0..=most / 100 {
        for _ in 0..50 {
            studio.key([0x90, 60, 90]);
            studio.key([0x80, 60, 0]);
        }
        studio.pump(BLOCK);
    }
    let found = studio.noted();
    assert_eq!(found.len(), most);
    let last = found.last().expect("an end");
    assert_eq!(last.what, Jotted::Ended(TakeEnd::Crowded));
}

/// 依頼だけで録る: 弾いた鍵がクリップになり、始まりと終わりが画面に知らされ、Undo 1 回で消える。
#[test]
fn a_recording_asked_for_becomes_a_clip_and_the_window_is_told() {
    let mut studio = Studio::with_keys("asked");
    let slot = SlotRef {
        track: 2.into(),
        scene: 2.into(),
    };
    studio.edit(Command::SceneAdd {
        name: "B".to_owned(),
    });
    let start = Request::RecordStart {
        slot,
        quantize: None,
        expected: ANY,
    };
    studio.run(&start);
    studio.edit(Command::TransportStart);
    let mut told = Vec::new();
    let mut go = |studio: &mut Studio, blocks: usize| {
        for _ in 0..blocks / 5 {
            studio.roll(5);
            let views = studio.state.tend_performance().views;
            told.extend(views.into_iter().map(|(_, request)| request));
        }
    };
    go(&mut studio, BEAT);
    studio.key([0x90, 60, 90]);
    go(&mut studio, BEAT);
    studio.key([0x80, 60, 0]);
    let view = studio.run(&Request::RecordStop {
        take: None,
        expected: ANY,
    });
    assert!(view.note_recording.expect("notes").stopping);
    go(&mut studio, BEAT * 3);
    let [Request::RecordStart { .. }, Request::RecordStop {
        take: Some(take), ..
    }] = told.as_slice()
    else {
        panic!("{told:?}");
    };
    let view = studio.run(&Request::Show);
    let result = view.note_recorded.expect("a result");
    assert_eq!((&result.take, result.notes, result.lost), (take, 1, 0));
    let clip = |view: &View| view.project.tracks[1].clips[1].clone();
    let own = clip(&studio.run(&Request::Show)).expect("a clip");
    assert_eq!((own.length_beats, own.notes().len()), (4.0, 1));
    assert!((1.0..1.1).contains(&own.notes()[0].start), "{own:?}");
    studio.edit(Command::Undo);
    assert!(clip(&studio.run(&Request::Show)).is_none());
}

/// 重ねて弾いた音は、録り終える前に、次の周のデバイスの出力から聞こえる。文書は変わらない。
#[test]
fn an_overdub_reaches_the_output_in_the_next_lap() {
    let mut studio = Studio::with_keys("dub");
    let (track, scene) = (2.into(), 1.into());
    studio.edit(Command::ClipLaunch { track, scene });
    let slot = SlotRef {
        track,
        scene: 1.into(),
    };
    studio.run(&Request::RecordStart {
        slot,
        quantize: None,
        expected: ANY,
    });
    studio.edit(Command::TransportStart);
    // `blocks` のうちに、音が出たか。
    let go = |studio: &mut Studio, blocks: usize| {
        let mut sounds = false;
        for block in 1..=blocks {
            let out = studio.pump(BLOCK).unwrap_or_default();
            sounds |= out.iter().any(|own| *own != 0.0);
            if block % 5 == 0 {
                studio.state.tick_audio();
                studio.state.tend_performance();
            }
        }
        sounds
    };
    let before = studio.run(&Request::Show).project;
    assert!(!go(&mut studio, BEAT), "空のクリップ");
    studio.key([0x90, 60, 90]);
    assert!(go(&mut studio, BEAT / 2), "手");
    studio.key([0x80, 60, 0]);
    go(&mut studio, BEAT);
    // 次の周の、同じ拍の手前まで。
    assert!(!go(&mut studio, BEAT * 2), "まだ");
    assert!(go(&mut studio, BEAT), "次の周");
    assert_eq!(studio.run(&Request::Show).project, before);
    // 画面が開き直して頼めば、聞こえているものが、すべて届く。頼まなければ、もう何も。
    assert_eq!(studio.state.tend_performance().overdub, None);
    studio.state.want_the_performance();
    let told = studio.state.tend_performance().overdub.expect("notes");
    assert!(told.whole);
    assert_eq!(told.notes.len(), 1);
    // 流れを開き直すと、録音は終わって、置かれる。
    studio.run(&Request::AudioRestart { refused: ANY });
    go(&mut studio, BEAT);
    let view = studio.run(&Request::Show);
    assert_eq!(view.note_recorded.expect("a result").notes, 1);
    assert!(go(&mut studio, BEAT * 4), "置いたあと");
}
