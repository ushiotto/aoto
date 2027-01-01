use aoto_core::{
    AssetSource, ClipId, Command, HostRef, Identity, LineHome, NewNote, PlacementRef, Session,
    SongPosition,
};
use proptest::prelude::*;

use super::*;

/// 音程・始まり・長さ (拍)。
type Written = (u8, f64, f64);

const EIGHTH: u64 = PPQ as u64 / 2;

#[expect(
    clippy::needless_pass_by_value,
    reason = "呼ぶ側が、その場で作って渡す"
)]
fn run(session: &mut Session, command: Command) {
    session
        .dispatch(&command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

/// トラック 1 のシーン 1 に、長さ `beats` 拍の、`notes` のクリップ。
fn session_of(notes: &[Written], beats: f64) -> Session {
    let mut session = Session::default();
    let (track, scene, name) = (1.into(), 1.into(), || "Bass".to_owned());
    let new = |&(pitch, start, length): &Written| NewNote {
        pitch,
        start,
        length,
        velocity: 90,
    };
    for command in [
        Command::SceneAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::ClipSet {
            track,
            scene,
            name: name(),
        },
        Command::ClipSetLength {
            track,
            scene: 1.into(),
            beats,
        },
        Command::NotesAdd {
            track,
            scene: 1.into(),
            notes: notes.iter().map(new).collect(),
        },
    ] {
        run(&mut session, command);
    }
    session
}

fn place(session: &mut Session, start: f64, length: f64) -> ClipId {
    run(
        session,
        Command::ArrangeAdd {
            track: 1.into(),
            scene: 1.into(),
            start: SongPosition::Beats(start),
            length: Some(length),
        },
    );
    let song = &session.project().tracks[0].song;
    let own = song
        .iter()
        .find(|own| own.start.to_f64().to_bits() == start.to_bits());
    own.expect("placed").clip.id
}

fn offset(session: &mut Session, clip: ClipId, offset: f64) {
    run(
        session,
        Command::ArrangeOffset {
            track: 1.into(),
            placement: PlacementRef::Clip { clip },
            beats: offset,
        },
    );
}

/// 書いて、読み直した、曲の 1 つめのトラックのノート: 音程・始まり・終わり (8 分音符の数)。
fn heard(session: &Session) -> Vec<(u8, u64, u64)> {
    let (file, _) = song_file(session.project()).expect("a song");
    let mut content = Vec::new();
    smf::write(&mut content, &file, true).expect("written");
    let file = smf::read(content.as_slice()).expect("read");
    let mut notes: Vec<_> = file.tracks[1]
        .notes()
        .iter()
        .map(|own| (own.key, own.start_tick, own.start_tick + own.length_ticks))
        .inspect(|(_, on, off)| assert_eq!((on % EIGHTH, off % EIGHTH), (0, 0)))
        .map(|(key, on, off)| (key, on / EIGHTH, off / EIGHTH))
        .collect();
    notes.sort_unstable();
    notes
}

#[test]
fn a_placement_repeats_its_clip_and_cuts_at_the_loop_and_at_its_end() {
    // 2 拍のクリップ。2 つめのノートは、周の終わりをはみ出す。
    let mut session = session_of(&[(40, 0.0, 0.5), (50, 1.0, 4.0)], 2.0);
    place(&mut session, 4.0, 3.5);
    let wanted = [(40, 8, 9), (40, 12, 13), (50, 10, 12), (50, 14, 15)];
    assert_eq!(heard(&session), wanted);
}

#[test]
fn a_note_that_already_rings_starts_once_where_the_placement_starts() {
    let mut session = session_of(&[(40, 0.0, 0.5), (50, 0.0, 2.0)], 2.0);
    let own = place(&mut session, 4.0, 2.0);
    offset(&mut session, own, 1.0);
    assert_eq!(heard(&session), [(40, 10, 11), (50, 8, 10), (50, 10, 12)]);
}

#[test]
fn what_cannot_be_written_is_refused_or_told() {
    let empty = Session::default();
    assert!(matches!(
        song_file(empty.project()),
        Err(MidiExportError::Nothing)
    ));
    // 長いノートの中の、同じ高さの短いノート。
    let mut session = session_of(&[(40, 0.0, 2.0), (40, 0.5, 0.5), (50, 0.5, 0.5)], 4.0);
    let project = session.project();
    let clip = project.tracks[0].clips[0].as_ref().expect("a clip");
    let (_, told) = clip_file(project, clip).expect("a file");
    assert_eq!((told.tracks, told.notes, told.nested), (1, 3, 1));
    // 1/480 拍のクリップを、長く回す。
    run(
        &mut session,
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: 1.0 / 480.0,
        },
    );
    place(&mut session, 0.0, 3_000.0);
    assert!(matches!(
        song_file(session.project()),
        Err(MidiExportError::TooMany)
    ));
}

/// トラック `track` のシーン 1 のクリップを、曲の頭に置く。
fn place_first(session: &mut Session, track: usize) {
    run(
        session,
        Command::ArrangeAdd {
            track: track.into(),
            scene: 1.into(),
            start: SongPosition::Beats(0.0),
            length: None,
        },
    );
}

/// 逆だと、読む側は、打ち直したノートをすぐに切る。
#[test]
fn a_note_ends_before_the_next_one_of_its_pitch_starts() {
    // 周いっぱいに伸びるノートは、周ごとに、同じ tick で終わって始まる。
    let mut session = session_of(&[(40, 0.0, 1.0)], 1.0);
    place(&mut session, 0.0, 3.0);
    let (file, _) = song_file(session.project()).expect("a song");
    let order: Vec<_> = file.tracks[1]
        .events
        .iter()
        .filter_map(|own| match own.kind {
            Kind::NoteOn { .. } => Some((own.tick, "on")),
            Kind::NoteOff { .. } => Some((own.tick, "off")),
            _ => None,
        })
        .collect();
    let wanted = [
        (0, "on"),
        (960, "off"),
        (960, "on"),
        (1_920, "off"),
        (1_920, "on"),
        (2_880, "off"),
    ];
    assert_eq!(order, wanted);
}

#[test]
fn what_is_left_out_is_counted() {
    let mut session = session_of(&[(40, 0.0, 1.0)], 4.0);
    let line = |scene| Command::EnvelopeSet {
        track: HostRef::Track(1.into()),
        scene,
        target: "track_mix/volume_db".parse().expect("a target"),
        points: vec!["0:-6".parse().expect("a point")],
    };
    let source = AssetSource {
        name: "loop.wav".to_owned(),
        content: Identity::from_digest(1 << 20, [1; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: 48_000,
    };
    let audio = [
        Command::AssetAdd {
            source: Box::new(source),
        },
        Command::AudioTrackAdd {
            name: "Loop".to_owned(),
        },
        Command::ClipSetAudio {
            track: 2.into(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        },
        line(LineHome::Clip(1.into())),
    ];
    for command in audio {
        run(&mut session, command);
    }
    let project = session.project();
    let own = |track: usize| project.tracks[track].clips[0].as_ref().expect("a clip");
    let (_, told) = clip_file(project, own(0)).expect("a file");
    assert_eq!((told.sounds, told.envelopes), (0, 1));
    let sound = clip_file(project, own(1));
    assert!(matches!(sound, Err(MidiExportError::NoNotes)));
    // 曲では、置いたクリップの線と、曲の時間の線の両方。
    place_first(&mut session, 1);
    place_first(&mut session, 2);
    run(&mut session, line(LineHome::Song));
    let (_, told) = song_file(session.project()).expect("a song");
    assert_eq!((told.tracks, told.sounds, told.envelopes), (1, 1, 2));
}

#[test]
fn the_first_track_holds_the_tempo_and_the_meter() {
    let mut session = session_of(&[(40, 0.0, 1.0)], 4.0);
    run(&mut session, Command::TempoSet { bpm: 174.0 });
    place(&mut session, 0.0, 4.0);
    let (file, told) = song_file(session.project()).expect("a song");
    assert_eq!(
        (file.format, file.tracks.len(), told.tracks),
        (Format::Parallel, 2, 1)
    );
    assert_eq!(
        file.tempo_map().into_iter().collect::<Vec<_>>(),
        [(0, 344_828)]
    );
    let meter = file.time_signature_map()[&0];
    assert_eq!((meter.numerator, meter.denominator_power), (4, 2));
}

/// 曲のファイルには、途中の拍子の変化が全部入る。クリップのファイルは、曲の頭の拍子だけ。
#[test]
fn a_song_file_holds_every_change_of_the_signature() {
    let mut session = session_of(&[(40, 0.0, 1.0)], 4.0);
    place(&mut session, 0.0, 16.0);
    let change = |ticks, numerator, denominator| Command::SignatureChangeSet {
        at: Beats::from_ticks(ticks).to_f64().into(),
        numerator,
        denominator,
    };
    let beat = TICKS_PER_BEAT;
    // 3 つめと 4 つめは、ファイルでは同じ tick になる: あとのものが残る。
    let changes = vec![
        change(4 * beat, 3, 4),
        change(10 * beat, 7, 8),
        change(13 * beat, 5, 16),
        change(13 * beat + 1, 2, 2),
    ];
    for change in &changes {
        session.dispatch(change).expect("a change");
    }
    let (file, _) = song_file(session.project()).expect("a song");
    let told = |file: &MidiFile| {
        let map = file.time_signature_map().into_iter();
        let one =
            |(tick, own): (u64, smf::TimeSignature)| (tick, own.numerator, own.denominator_power);
        map.map(one).collect::<Vec<_>>()
    };
    let ppq = u64::from(PPQ);
    let wanted = [
        (0, 4, 2),
        (4 * ppq, 3, 2),
        (10 * ppq, 7, 3),
        (13 * ppq, 2, 1),
    ];
    assert_eq!(told(&file), wanted);
    let mut bytes = Vec::new();
    smf::write(&mut bytes, &file, false).expect("written");
    let again = smf::read(bytes.as_slice()).expect("read");
    assert_eq!(told(&again), wanted);
    let clip = session.project().tracks[0].clips[0].as_ref().expect("clip");
    let (alone, _) = clip_file(session.project(), clip).expect("a clip");
    assert_eq!(told(&alone), [(0, 4, 2)]);
}

/// 曲のファイルには、途中のテンポの変化が、拍子の変化と混ざって、全部入る。クリップのファイルは、曲の頭のテンポだけ。
#[test]
fn a_song_file_holds_every_change_of_the_tempo() {
    let mut session = session_of(&[(40, 0.0, 1.0)], 4.0);
    place(&mut session, 0.0, 16.0);
    let tempo = |at: f64, bpm| Command::TempoChangeSet { at: at.into(), bpm };
    let signature = |at: f64| Command::SignatureChangeSet {
        at: at.into(),
        numerator: 3,
        denominator: 4,
    };
    for change in [
        tempo(4.0, 60.0),
        tempo(9.5, 999.0),
        tempo(9.5625, 20.0),
        signature(4.0),
        signature(7.0),
    ] {
        session.dispatch(&change).expect("a change");
    }
    let told = |file: &MidiFile| file.tempo_map().into_iter().collect::<Vec<_>>();
    let (file, _) = song_file(session.project()).expect("a song");
    let ppq = u64::from(PPQ);
    let wanted = [
        (0, 500_000),
        (4 * ppq, 1_000_000),
        (19 * ppq / 2, 60_060),
        (153 * ppq / 16, 3_000_000),
    ];
    let mut bytes = Vec::new();
    smf::write(&mut bytes, &file, false).expect("written");
    let again = smf::read(bytes.as_slice()).expect("read");
    for file in [&file, &again] {
        assert_eq!(told(file), wanted);
        let meters: Vec<_> = file.time_signature_map().into_keys().collect();
        assert_eq!(meters, [0, 4 * ppq, 7 * ppq]);
    }
    let clip = session.project().tracks[0].clips[0].as_ref().expect("clip");
    let (alone, _) = clip_file(session.project(), clip).expect("a clip");
    assert_eq!(told(&alone), [(0, 500_000)]);
}

#[test]
fn a_rest_longer_than_a_file_can_say_is_refused() {
    // 4 バイトで書ける、いちばん長い間は、279620.26 拍。
    for (start, is_refused) in [(279_620.0, false), (279_621.0, true)] {
        let mut session = session_of(&[(40, 0.0, 1.0)], 4.0);
        place(&mut session, start, 4.0);
        let made = song_file(session.project());
        assert_eq!(matches!(made, Err(MidiExportError::LongRest)), is_refused);
        if let Ok((file, _)) = made {
            smf::write(Vec::new(), &file, true).expect("written");
        }
    }
}

/// 高さごとに 1 つのノート (同じ高さが重なると、ファイルには書けない)。8 分音符の格子の上。
fn notes() -> impl Strategy<Value = Vec<Written>> {
    prop::collection::vec((0_u8..8, 1_u8..12), 1..5).prop_map(|own| {
        let own = own.into_iter().zip(40..);
        own.map(|((start, length), key)| (key, f64::from(start) / 2.0, f64::from(length) / 2.0))
            .collect()
    })
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// 8 分音符ごとに、契約のとおりに 1 つずつ見たものと同じ音が、同じところで始まり、鳴っている。
    #[test]
    fn a_song_holds_what_the_contract_says(
        notes in notes(),
        long in 1_u8..9,
        start in 0_u8..6,
        length in 1_u8..30,
        from in 0_u8..20,
    ) {
        let kept: Vec<_> = notes.iter().copied().filter(|own| own.1 < f64::from(long) / 2.0).collect();
        prop_assume!(!kept.is_empty());
        let mut session = session_of(&kept, f64::from(long) / 2.0);
        let own = place(&mut session, f64::from(start) / 2.0, f64::from(length) / 2.0);
        offset(&mut session, own, f64::from(from) / 2.0);
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "小さい正の数")]
        let eighths = |beats: f64| (beats * 2.0) as u64;
        let (long, start, length, from) = (u64::from(long), u64::from(start), u64::from(length), u64::from(from));
        let mut wanted = Vec::new();
        for &(key, at, lasts) in &kept {
            let (at, end) = (eighths(at), (eighths(at) + eighths(lasts)).min(long));
            let mut open = None;
            for step in 0..length {
                let place = (from + step) % long;
                let rings = (at..end).contains(&place);
                // 鳴っていないか、打ち直すところで、前のものを閉じる。
                if !rings || place == at {
                    wanted.extend(open.take().map(|on| (key, on, start + step)));
                }
                if rings && open.is_none() {
                    open = Some(start + step);
                }
            }
            wanted.extend(open.map(|on| (key, on, start + length)));
        }
        wanted.sort_unstable();
        if wanted.is_empty() {
            prop_assert!(matches!(song_file(session.project()), Err(MidiExportError::Nothing)));
        } else {
            prop_assert_eq!(heard(&session), wanted);
        }
    }

    /// 配置を分けても、書くものは変わらない。
    #[test]
    fn splitting_a_placement_changes_nothing(
        notes in notes(),
        from in 0_u8..8,
        cuts in prop::collection::btree_set(1_u8..23, 1..4),
    ) {
        let mut session = session_of(&notes, 4.0);
        let own = place(&mut session, 0.0, 12.0);
        offset(&mut session, own, f64::from(from) / 2.0);
        let before = song_file(session.project()).expect("a song");
        for cut in cuts.into_iter().rev() {
            run(&mut session, Command::ArrangeSplit {
                track: 1.into(),
                placement: PlacementRef::Clip { clip: own },
                at: SongPosition::Beats(f64::from(cut) / 2.0),
            });
        }
        prop_assert!(session.project().tracks[0].song.len() > 1);
        prop_assert_eq!(song_file(session.project()).expect("a song"), before);
    }
}
