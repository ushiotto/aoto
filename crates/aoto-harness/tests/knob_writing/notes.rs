//! 手で弾いた音をノートに録る (#374): 置いたクリップは、弾いたときと同じ音を出す。途中で落ちても、最後の下書きまでは残る。

use std::time::Duration;

use aoto_core::{LaunchQuantize, NewNote};
use aoto_engine::live::{LiveDeed, LiveSource};
use aoto_ipc::{RecoveredNotes, SlotRef};

use super::rig::*;

pub const STOP: Request = Request::RecordStop {
    take: None,
    expected: Expected::NOTHING,
};

pub fn start(scene: usize) -> Request {
    Request::RecordStart {
        slot: SlotRef {
            track: 1.into(),
            scene: scene.into(),
        },
        quantize: None,
        expected: Expected::NOTHING,
    }
}

/// アームしたトラックが 1 本、空のシーンが 1 つ。
pub fn session(tempo: f64) -> Session {
    let mut session = Session::default();
    let quantize = LaunchQuantize::Bar;
    for command in [
        Command::TempoSet { bpm: tempo },
        Command::LaunchSetQuantize { quantize },
        Command::SceneAdd { name: "A".into() },
        Command::TrackAdd { name: "T".into() },
        Command::TrackSetArm {
            track: 1.into(),
            armed: true,
        },
    ] {
        session.dispatch(&command).expect("setup");
    }
    session
}

pub fn key(frame: u64, key: u8, velocity: Option<u8>) -> (u64, LiveDeed) {
    let message = match velocity {
        Some(velocity) => MidiMessage::NoteOn {
            channel: 0,
            key,
            velocity,
        },
        None => MidiMessage::NoteOff { channel: 0, key },
    };
    let source = LiveSource(1);
    (frame, LiveDeed::Message { source, message })
}

/// 弾くものを、いつ届くか (頭からのフレーム) の順に渡す。
pub fn hand_over(rig: &Rig, mut keys: Vec<(u64, LiveDeed)>) {
    keys.sort_by_key(|(frame, _)| *frame);
    rig.deck.0.lock().expect("stage").keys = keys.into();
}

/// 始めて、`keys` を弾き、1 小節めのうちに終えるよう頼んで、次の小節で終わるまで。
fn recorded(tempo: f64, keys: Vec<(u64, LiveDeed)>) -> Rig {
    let mut rig = Rig::of(session(tempo));
    hand_over(&rig, keys);
    rig.app.execute(&start(1)).expect("started");
    rig.run(Command::TransportStart);
    rig.play(100);
    rig.app.execute(&STOP).expect("stopping");
    // いちばん遅いテンポでも、1 小節より長い。
    rig.play(3_500);
    assert!(rig.app.view().note_recording.is_none());
    rig
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 弾いたときの音と、置いたクリップを頭から鳴らした音は、クリップの終わりまで、1 フレームも違わない。
    #[test]
    fn a_settled_clip_sounds_exactly_as_it_was_played(
        // 1,000 分の 1 BPM
        tempo in 80_000_u64..180_000,
        // (前の鍵からのフレーム、押さえるフレーム、高さ、強さ)
        presses in prop::collection::vec((1_u64..12_000, 1_u64..30_000, 36_u8..84, 1_u8..=127), 1..10),
    ) {
        let mut keys = Vec::new();
        let mut now = 0;
        let mut free = [0_u64; 128];
        let bar = 240 * 1_000 * u64::from(RATE) / tempo;
        let tempo = u32::try_from(tempo).map(f64::from).expect("small") / 1_000.0;
        for (gap, held, pitch, velocity) in presses {
            now += gap;
            // 同じ鍵は、離してからでないと押せない。終わりの境のすぐ手前で押した鍵は、置いた長さが 1 フレームに満たない。
            let own = &mut free[usize::from(pitch)];
            if now + 2 < bar && now > *own {
                *own = now + held;
                keys.push(key(now, pitch, Some(velocity)));
                keys.push(key(now + held, pitch, None));
            }
        }
        prop_assume!(!keys.is_empty());
        let struck = keys.len() / 2;
        let live = recorded(tempo, keys);
        let clip = live.clip(0);
        prop_assert_eq!((clip.notes().len(), clip.length_beats), (struck, 4.0));

        let mut again = Rig::of(live.app.document().session().clone());
        again.run(Command::TransportStop);
        again.run(Command::TransportSeek { position: aoto_core::SongPosition::Beats(0.0) });
        again.run(Command::ClipLaunch { track: 1.into(), scene: 1.into() });
        again.run(Command::TransportStart);
        again.play(3_200);
        let frames = usize::try_from(bar).expect("small") * 2;
        let [played, clip] = [&live, &again].map(|rig| rig.deck.0.lock().expect("stage").out[..frames].to_vec());
        prop_assert!(played.iter().any(|own| own.abs() > 1e-4), "nothing sounded");
        let apart = played.iter().zip(&clip).position(|(a, b)| a.to_bits() != b.to_bits());
        prop_assert_eq!(apart.map(|at| at / 2), None);
    }
}

/// 小節の途中で 2 度テンポの変わる曲に録る。鍵は、聞こえたところの拍に置かれ、置いたクリップを同じところで鳴らすと、弾いたときと同じ音がする。
#[test]
fn notes_played_over_changes_of_tempo_land_on_the_beats_that_sounded() {
    let mut song = session(120.0);
    for (at, bpm) in [(1.5, 60.0), (2.5, 240.0)] {
        let change = Command::TempoChangeSet { at: at.into(), bpm };
        song.dispatch(&change).expect("a change");
    }
    let mut rig = Rig::of(song);
    // 1 拍は、24,000、48,000、12,000 フレーム: 変わるのは 36,000 と 84,000 フレームめ、小節の終わりは 102,000。
    let keys = [
        (30_000, 40_000, 60),
        (80_000, 90_000, 64),
        (96_000, 99_000, 67),
    ];
    let pressed = keys
        .iter()
        .flat_map(|(from, to, pitch)| [key(*from, *pitch, Some(90)), key(*to, *pitch, None)]);
    hand_over(&rig, pressed.collect());
    rig.app.execute(&start(1)).expect("started");
    rig.run(Command::TransportStart);
    rig.play(100);
    rig.app.execute(&STOP).expect("stopping");
    rig.play(3_500);
    assert!(rig.app.view().note_recording.is_none());
    let clip = rig.clip(0);
    assert_eq!(clip.length_beats, 4.0);
    let wanted = [
        (1.25, 1.5 + 4.0 / 48.0),
        (1.5 + 44.0 / 48.0, 3.0),
        (3.5, 3.75),
    ];
    assert_eq!(clip.notes().len(), wanted.len());
    for (note, (start, end)) in clip.notes().iter().zip(wanted) {
        let told = (note.start, note.start + note.length);
        assert!(
            (told.0 - start).abs() < 1e-4 && (told.1 - end).abs() < 1e-4,
            "{told:?} is not {start} to {end}"
        );
    }

    let mut again = Rig::of(rig.app.document().session().clone());
    again.run(Command::TransportStop);
    again.run(Command::TransportSeek {
        position: aoto_core::SongPosition::Beats(0.0),
    });
    again.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    again.run(Command::TransportStart);
    again.play(2_200);
    let [played, clip] =
        [&rig, &again].map(|rig| rig.deck.0.lock().expect("stage").out[..102_000 * 2].to_vec());
    assert!(played.iter().any(|own| own.abs() > 1e-4), "nothing sounded");
    let apart = played
        .iter()
        .zip(&clip)
        .position(|(a, b)| a.to_bits() != b.to_bits());
    assert_eq!(apart.map(|at| at / 2), None);
}

/// 重ねると、鳴っているクリップの、弾いたところに入る。何周めで弾いても。
#[test]
fn an_overdub_lands_where_the_clip_was_when_it_was_played() {
    let mut rig = Rig::new(2.0);
    rig.run(Command::TempoSet { bpm: 120.0 });
    rig.run(Command::TrackSetArm {
        track: 1.into(),
        armed: true,
    });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.app.execute(&start(1)).expect("started");
    // 1 拍は 24,000 フレーム。2 周めの、頭から半拍。
    hand_over(&rig, vec![key(60_000, 72, Some(90)), key(66_000, 72, None)]);
    rig.play(1_500);
    let view = rig.app.execute(&STOP).expect("stopping");
    assert!(view.note_recording.expect("recording").over);
    rig.play(100);
    let result = rig.app.view().note_recorded.expect("a result");
    assert_eq!((result.notes, result.end), (1, TakeEnd::Asked));
    let clip = rig.clip(0);
    let found: Vec<_> = clip.notes().iter().filter(|own| own.pitch == 72).collect();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].start, found[0].length), (0.5, 0.25));
    assert_eq!((clip.notes().len(), clip.length_beats), (2, 2.0));
}

/// 録っている途中で落ちたら、最後の下書きまでを、Undo 1 段の編集として取り戻す。2 度は置かない。
#[test]
fn the_notes_played_before_a_crash_come_back() {
    let shelf = aoto_cases::Folder::new("notes-crash");
    let folder = shelf.join("recovery");
    let mut rig = Rig::kept_in(session(120.0), Some(&folder));
    let before = rig.project();
    let mut now = Duration::ZERO;
    let mut draft = |rig: &mut Rig| {
        now += Duration::from_secs(1_000);
        rig.app.draft_notes(now);
    };
    let journals = || {
        std::fs::read_dir(&folder).map_or(0, |own| {
            let names = own.map(|own| own.expect("an entry").path());
            names
                .filter(|own| own.extension().is_some_and(|own| own == "journal"))
                .count()
        })
    };
    rig.app.execute(&start(1)).expect("started");
    hand_over(
        &rig,
        vec![
            key(12_000, 60, Some(90)),
            key(24_000, 60, None),
            key(36_000, 64, Some(90)),
            key(90_000, 67, Some(90)),
        ],
    );
    draft(&mut rig);
    rig.run(Command::TransportStart);
    rig.play(100);
    draft(&mut rig);
    assert_eq!(journals(), 0, "まだ、何も弾いていない");
    rig.play(900);
    draft(&mut rig);
    assert_eq!(journals(), 1);
    // このあとで弾いたものは、下書きに入らない。
    rig.play(1_000);
    drop(rig);

    let mut next = App::with_recovery(Session::default(), &folder, |_| {});
    let journal = next.view().recovery[0].journal;
    let recover = Request::Recover {
        journal,
        force: false,
        expected: Expected::NOTHING,
    };
    let view = next.execute(&recover).expect("recovered");
    let own = view.recovered.expect("work");
    let expected = RecoveredNotes {
        notes: 2,
        scene: Some(1),
        problem: None,
        why: None,
    };
    assert_eq!((own.entries, own.notes), (0, Some(expected)));
    assert!(view.dirty);
    let clip = view.project.tracks[0].clips[0].clone().expect("a clip");
    let notes = clip.notes().iter();
    let notes: Vec<_> = notes
        .map(|own| (own.pitch, own.start, own.length))
        .collect();
    assert_eq!(notes, [(60, 0.5, 0.5), (64, 1.5, 0.5)]);
    next.execute(&dispatch(Command::Undo)).expect("undo");
    assert_eq!(next.document().session().project(), &before);
}

/// 置いたあとで落ちたら、置いたものだけ。下書きは、もう 1 度は置かれない。
#[test]
fn settled_notes_are_not_placed_again_after_a_crash() {
    let shelf = aoto_cases::Folder::new("notes-settled");
    let folder = shelf.join("recovery");
    let mut rig = Rig::kept_in(session(120.0), Some(&folder));
    hand_over(&rig, vec![key(12_000, 60, Some(90)), key(24_000, 60, None)]);
    rig.app.execute(&start(1)).expect("started");
    rig.run(Command::TransportStart);
    rig.play(1_000);
    rig.app.draft_notes(Duration::from_secs(1_000));
    rig.app.execute(&STOP).expect("stopping");
    rig.play(1_500);
    let settled = rig.project();
    assert!(settled.tracks[0].clips[0].is_some());
    // 置いたあとの編集も、置いたものの上に当て直される。
    rig.run(Command::NotesAdd {
        track: 1.into(),
        scene: 1.into(),
        notes: vec![NewNote {
            pitch: 40,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        }],
    });
    let last = rig.project();
    drop(rig);
    let journal = std::fs::read_dir(&folder).expect("a folder");
    let mut journals = journal.map(|own| own.expect("an entry").path());
    let journal = journals.find(|own| own.extension().is_some_and(|own| own == "journal"));
    let read = aoto_file::recovery::read(&journal.expect("a journal")).expect("read");
    assert_eq!((read.session.project(), read.notes), (&last, None));
}
