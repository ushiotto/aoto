//! 曲の時間の線 (`Track::lines`): 書けるところと書けないところ、配置を動かしても動かないこと、先と一緒に消えて戻ること、Undo が
//! 違う点だけを持つこと。線の値の決まりは、クリップの線と同じ (`envelopes.rs`)。

#![cfg(test)]

use aoto_core::{
    Automated, Automation, Command, CommandError, DeviceKind, Envelope, EnvelopeError,
    EnvelopePoint, Host, HostRef, LineHome, LineHomeRef, Master, MixParam, ParamId, ParamValue,
    PlacementRef, PointShape, Session, SongPosition, MAX_ENVELOPES_PER_CLIP, MAX_ENVELOPE_POINTS,
    MAX_PARTS, MAX_SONG_BEATS,
};
use proptest::prelude::*;

const VOLUME: &str = "track_mix/volume_db";
const PAN: &str = "track_mix/pan";
const SONG: LineHomeRef = LineHome::Song;

fn points(text: &str) -> Vec<EnvelopePoint> {
    let words = text.split_whitespace();
    words.map(|own| own.parse().unwrap()).collect()
}

fn set(track: usize, scene: LineHomeRef, to: &str, at: &str) -> Command {
    Command::EnvelopeSet {
        track: track.into(),
        scene,
        target: to.parse().unwrap(),
        points: points(at),
    }
}

/// マスターの線。
fn master(scene: LineHomeRef, to: &str, at: &str) -> Command {
    Command::EnvelopeSet {
        track: HostRef::Master,
        scene,
        target: to.parse().unwrap(),
        points: points(at),
    }
}

/// マスターにない先 (番号ではなく ID で指したもの)。
fn not_there(target: Automated) -> EnvelopeError {
    EnvelopeError::NotOnMaster {
        target: target.into(),
    }
}

fn clear(track: usize, to: &str) -> Command {
    Command::EnvelopeClear {
        track: track.into(),
        scene: SONG,
        target: to.parse().unwrap(),
    }
}

/// トラック 1 (音源のあるトラック。リターンへ送る)、トラック 2 (リターン)、トラック 3 (グループ)。シーン 1 に、4 拍のクリップ。
fn session() -> Session {
    let mut session = Session::default();
    let steps = [
        Command::TrackAdd { name: "a".into() },
        Command::ReturnAdd { name: "r".into() },
        Command::GroupAdd { name: "g".into() },
        Command::SceneAdd { name: "s".into() },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "c".into(),
        },
        Command::SendSet {
            track: 1.into(),
            to: 2.into(),
            level_db: -6.0,
        },
    ];
    for step in &steps {
        session.dispatch(step).unwrap();
    }
    session
}

/// トラック `track` の曲の線: 先と、点の拍。
fn lines(session: &Session, track: usize) -> Vec<(String, Vec<f64>)> {
    let own = session.project().tracks[track - 1].lines.iter();
    own.map(|line| {
        let beats = line.points.iter().map(|point| point.beat);
        (line.target.to_string(), beats.collect())
    })
    .collect()
}

fn why(session: &mut Session, command: &Command) -> CommandError {
    let before = session.project().clone();
    let revision = session.revision();
    let error = session.dispatch(command).unwrap_err();
    assert_eq!(*session.project(), before);
    assert_eq!(session.revision(), revision);
    error
}

/// どのトラックの音の道にも書ける。クリップの線とは別のもので、互いに触らない。
#[test]
fn a_track_a_return_and_a_group_have_lines_of_their_own_along_the_song() {
    let mut s = session();
    for track in 1..=3 {
        s.dispatch(&set(track, SONG, VOLUME, "0:-60 2000:0"))
            .unwrap();
    }
    s.dispatch(&set(1, 1.into(), VOLUME, "1:-3")).unwrap();
    s.dispatch(&set(1, SONG, "send_level/2", "8:-12:hold"))
        .unwrap();
    let volume = || (VOLUME.to_owned(), vec![0.0, 2000.0]);
    let to = s.project().tracks[1].id;
    assert_eq!(
        lines(&s, 1),
        [volume(), (format!("send_level/{to}"), vec![8.0])]
    );
    assert_eq!(
        [lines(&s, 2), lines(&s, 3)],
        [vec![volume()], vec![volume()]]
    );
    let clip = s.project().tracks[0].clips[0].as_ref().unwrap();
    assert_eq!(clip.envelopes[0].points[0].beat, 1.0);

    s.dispatch(&clear(1, VOLUME)).unwrap();
    assert_eq!(lines(&s, 1).len(), 1);
    let clip = s.project().tracks[0].clips[0].as_ref().unwrap();
    assert_eq!(clip.envelopes.len(), 1);
}

#[test]
fn what_a_line_along_the_song_cannot_be_is_refused_and_changes_nothing() {
    let mut s = session();
    let missing = EnvelopeError::NoEnvelope {
        target: Automated::TrackMix {
            param: MixParam::VolumeDb,
        }
        .into(),
    };
    let late = EnvelopeError::OutOfTime {
        found: MAX_SONG_BEATS + 1.0,
        last: MAX_SONG_BEATS,
    };
    let at = |beat: f64| set(1, SONG, VOLUME, &format!("{beat}:0"));
    for (command, error) in [
        (master(1.into(), VOLUME, "0:0"), EnvelopeError::OnMaster),
        (
            master(SONG, PAN, "0:0"),
            not_there(Automated::TrackMix {
                param: MixParam::Pan,
            }),
        ),
        (clear(1, VOLUME), missing),
        (at(MAX_SONG_BEATS + 1.0), late),
        (set(1, SONG, VOLUME, ""), EnvelopeError::NoPoints),
    ] {
        assert_eq!(why(&mut s, &command), CommandError::Envelope(error));
    }
    let to = s.project().tracks[1].id;
    let sent = not_there(Automated::SendLevel { to });
    assert_eq!(
        why(&mut s, &master(SONG, "send_level/2", "0:0")),
        CommandError::Envelope(sent)
    );
    s.dispatch(&at(MAX_SONG_BEATS)).unwrap();
    // 送っていないセンドも、クリップの長さの外も。
    why(&mut s, &set(2, SONG, "send_level/2", "0:0"));
    why(&mut s, &set(1, 1.into(), VOLUME, "2000:0"));
}

/// 点を足す・動かす・消すのも、クリップの線と同じ番号の数え方。
#[test]
fn points_are_added_moved_and_removed_by_their_numbers() {
    let mut s = session();
    let (track, scene, target) = (HostRef::from(1), SONG, VOLUME.parse().unwrap());
    for beat in [8.0, 0.0, 4.0] {
        let point = format!("{beat}:-6").parse().unwrap();
        let add = Command::EnvelopeSetPoint {
            track,
            scene,
            target,
            point,
        };
        s.dispatch(&add).unwrap();
    }
    let moved = Command::EnvelopeMovePoint {
        track,
        scene,
        target,
        point: 1,
        beat: 6.0,
        value: ParamValue::Number(-9.0),
    };
    s.dispatch(&moved).unwrap();
    assert_eq!(lines(&s, 1), [(VOLUME.to_owned(), vec![4.0, 6.0, 8.0])]);
    let remove = |point| Command::EnvelopeRemovePoint {
        track,
        scene,
        target,
        point,
    };
    s.dispatch(&remove(2)).unwrap();
    s.dispatch(&remove(2)).unwrap();
    assert_eq!(lines(&s, 1), [(VOLUME.to_owned(), vec![4.0])]);
    why(&mut s, &remove(1));
}

/// 線は、曲の時間のもの: 配置を動かしても、切っても、写しても、消しても、そのまま。
#[test]
fn the_lines_stay_with_the_time_when_placements_change() {
    let mut s = session();
    s.dispatch(&set(1, SONG, PAN, "0:-1 5:1 9:0")).unwrap();
    let own = lines(&s, 1);
    let at = |beat| SongPosition::Beats(beat);
    let steps = [
        Command::ArrangeAdd {
            track: 1.into(),
            scene: 1.into(),
            start: at(0.0),
            length: Some(8.0),
        },
        Command::ArrangeSplit {
            track: 1.into(),
            placement: 1.into(),
            at: at(5.0),
        },
        Command::ArrangeMove {
            track: 1.into(),
            placement: 2.into(),
            start: at(20.0),
            to_track: None,
        },
        Command::ArrangeRemove {
            track: 1.into(),
            placement: PlacementRef::Position(1),
        },
    ];
    for step in &steps {
        s.dispatch(step).unwrap();
        assert_eq!(lines(&s, 1), own, "{step:?}");
    }
}

/// 先が消える編集は、線も同じ段で消し、Undo 1 回で、先も線も同じ ID で戻る。
#[test]
fn a_line_goes_and_comes_back_with_what_it_moves() {
    let mut s = session();
    let insert = Command::DeviceInsert {
        track: Host::Track(1.into()),
        position: 2,
        kind: DeviceKind::Gain,
        chain: None,
    };
    s.dispatch(&insert).unwrap();
    for (to, at) in [
        ("device_param/2/gain_db", "0:-3 4:3"),
        ("send_level/2", "0:-3 4:3"),
        (VOLUME, "0:-3 4:3"),
    ] {
        s.dispatch(&set(1, SONG, to, at)).unwrap();
    }
    let steps = [
        Command::DeviceRemove {
            track: Host::Track(1.into()),
            device: 2.into(),
        },
        Command::SendRemove {
            track: 1.into(),
            to: 2.into(),
        },
    ];
    for step in &steps {
        let before = s.project().clone();
        s.dispatch(step).unwrap();
        let after = s.project().clone();
        assert_eq!(after.tracks[0].lines.len(), 2, "{step:?}");
        s.dispatch(&Command::Undo).unwrap();
        assert_eq!(*s.project(), before);
        s.dispatch(&Command::Redo).unwrap();
        assert_eq!(*s.project(), after);
        s.dispatch(&Command::Undo).unwrap();
    }
    // 並べ替えても、先は同じデバイス。
    let own = lines(&s, 1);
    s.dispatch(&Command::DeviceMove {
        track: Host::Track(1.into()),
        device: 2.into(),
        position: 3,
        chain: None,
    })
    .unwrap();
    assert_eq!(lines(&s, 1), own);
}

/// マスターの音量とデバイスも、曲の時間の線で動く。デバイスを消せば、その線も同じ段で消え、Undo で、どちらも同じ ID で戻る。
#[test]
fn the_volume_and_the_devices_of_the_master_have_lines_that_go_and_come_back_with_them() {
    let mut s = session();
    let insert = Command::DeviceInsert {
        track: Host::Master,
        position: 1,
        kind: DeviceKind::Gain,
        chain: None,
    };
    for step in [
        insert,
        master(SONG, VOLUME, "0:0 64:-60"),
        master(SONG, "device_param/1/gain_db", "0:-3 4:3"),
    ] {
        s.dispatch(&step).unwrap();
    }
    let gain = s.project().master.devices[0].id;
    let targets = |s: &Session| {
        let own = s.project().master.lines.iter();
        own.map(|line| line.target.to_string()).collect::<Vec<_>>()
    };
    let both = [format!("device_param/{gain}/gain_db"), VOLUME.to_owned()];
    assert_eq!(targets(&s), both);
    // トラックの線とは、別のもの。
    assert!(s.project().tracks.iter().all(|own| own.lines.is_empty()));
    let before = s.project().clone();
    let remove = Command::DeviceRemove {
        track: Host::Master,
        device: 1.into(),
    };
    s.dispatch(&remove).unwrap();
    assert_eq!(targets(&s), [VOLUME]);
    s.dispatch(&Command::Undo).unwrap();
    assert_eq!(*s.project(), before);
    // 消して、足して、線を引き直すまでを、1 つの段で。戻すときは、デバイスが先に要る。
    let again = [
        remove,
        Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Gain,
            chain: None,
        },
        master(SONG, "device_param/1/gain_db", "8:0"),
    ];
    s.transact(&again, None, None).unwrap();
    assert_eq!(s.unjoined_steps(), 0);
    let after = s.project().clone();
    s.dispatch(&Command::Undo).unwrap();
    assert_eq!(*s.project(), before);
    s.dispatch(&Command::Redo).unwrap();
    assert_eq!(*s.project(), after);
}

/// バウンスで鳴らす写し (チェーンを出たところまで) には、マスターの線も残らない。
#[test]
fn the_copy_that_a_bounce_plays_has_no_line_of_the_master() {
    let mut s = session();
    s.dispatch(&master(SONG, VOLUME, "0:0 64:-60")).unwrap();
    let copy = s.project().up_to_chain(s.project().tracks[0].id);
    assert_eq!(copy.master, Master::default());
    copy.validate().unwrap();
}

/// 線の数と点の数の上限。どちらも、消せばまた書ける。
#[test]
fn the_number_of_lines_and_points_is_limited() {
    let mut s = session();
    let many = |count: usize| {
        let words = (0..count).map(|step| format!("{step}:0"));
        set(1, SONG, PAN, &words.collect::<Vec<_>>().join(" "))
    };
    s.dispatch(&many(MAX_ENVELOPE_POINTS)).unwrap();
    let found = MAX_ENVELOPE_POINTS + 1;
    assert_eq!(
        why(&mut s, &many(found)),
        CommandError::Envelope(EnvelopeError::TooManyPoints { found })
    );
    for kind in [DeviceKind::Eq, DeviceKind::Compressor, DeviceKind::Limiter] {
        s.dispatch(&Command::DeviceInsert {
            track: Host::Track(1.into()),
            position: 2,
            kind,
            chain: None,
        })
        .unwrap();
    }
    let devices = s.project().tracks[0].devices.clone();
    let targets = (1..).zip(&devices).flat_map(|(place, device)| {
        let own = ParamId::all().filter(|own| own.device() == device.kind());
        let own = own.filter(|own| own.descriptor().automation != Automation::Never);
        own.map(move |param| (place, param))
    });
    let mut lines = targets.map(|(place, param): (usize, ParamId)| Command::EnvelopeSet {
        track: 1.into(),
        scene: SONG,
        target: format!("device_param/{place}/{}", param.name())
            .parse()
            .unwrap(),
        points: vec![EnvelopePoint {
            beat: 0.0,
            value: param.descriptor().default,
            shape: PointShape::Hold,
        }],
    });
    for line in lines.by_ref().take(MAX_ENVELOPES_PER_CLIP - 1) {
        s.dispatch(&line).unwrap();
    }
    let found = MAX_ENVELOPES_PER_CLIP + 1;
    let last = lines.next().unwrap();
    assert_eq!(
        why(&mut s, &last),
        CommandError::Envelope(EnvelopeError::TooManyEnvelopes { found })
    );
    s.dispatch(&clear(1, PAN)).unwrap();
    s.dispatch(&last).unwrap();
}

/// JSON のバイト数で見る、履歴の大きさ。
fn history_bytes(session: &Session) -> usize {
    let text = serde_json::to_value(session).unwrap();
    text["history"].to_string().len()
}

/// いっぱいの線の 1 点を動かす段は、線の写しを持たない。続けて同じ点を動かした段は、1 つにまとまる。
#[test]
fn moving_one_point_of_a_full_line_remembers_only_that_point() {
    let mut s = session();
    let words = (0..MAX_ENVELOPE_POINTS).map(|step| format!("{step}:0"));
    let words = words.collect::<Vec<_>>().join(" ");
    s.dispatch(&set(1, SONG, PAN, &words)).unwrap();
    let before = (s.project().clone(), history_bytes(&s));
    let turn = |point: usize, value: f32| Command::EnvelopeMovePoint {
        track: 1.into(),
        scene: SONG,
        target: PAN.parse().unwrap(),
        point,
        beat: (point - 1) as f64,
        value: ParamValue::Number(value),
    };
    let depth = s.undo_depth();
    for value in [0.1, 0.2, 0.3] {
        s.dispatch_with(&turn(2_000, value), None, Some("keys"))
            .unwrap();
    }
    assert_eq!(s.undo_depth(), depth + 1);
    assert!(history_bytes(&s) < before.1 + 1_000);
    // 離れた点は、違うノートと同じで、違う段。
    s.dispatch_with(&turn(9, 0.5), None, Some("keys")).unwrap();
    assert_eq!(s.undo_depth(), depth + 2);
    s.dispatch(&Command::Undo).unwrap();
    s.dispatch(&Command::Undo).unwrap();
    assert_eq!(*s.project(), before.0);
}

/// 線 1 つを、どう書き換えるか。
#[derive(Debug, Clone)]
enum Deed {
    Set(Vec<(u8, u8)>),
    Point(u8, u8),
    Move(usize, u8, u8),
    Remove(usize),
    Clear,
}

fn deed() -> impl Strategy<Value = Deed> {
    let point = || (0u8..16, 0u8..3);
    prop_oneof![
        2 => prop::collection::vec(point(), 1..8).prop_map(Deed::Set),
        4 => point().prop_map(|(beat, value)| Deed::Point(beat, value)),
        4 => (1usize..8, 0u8..16, 0u8..3).prop_map(|(at, beat, value)| Deed::Move(at, beat, value)),
        2 => (1usize..8).prop_map(Deed::Remove),
        1 => Just(Deed::Clear),
    ]
}

/// `scene` の線への、その書き換え。
fn command(deed: &Deed, scene: LineHomeRef) -> Command {
    let (track, target) = (1.into(), PAN.parse().unwrap());
    let value = |own: u8| f32::from(own) / 2.0;
    let point = |beat: u8, own: u8| format!("{beat}:{}", value(own)).parse().unwrap();
    match deed {
        Deed::Set(own) => {
            let mut own = own.clone();
            own.sort_unstable();
            own.dedup_by_key(|own| own.0);
            Command::EnvelopeSet {
                track,
                scene,
                target,
                points: own.iter().map(|own| point(own.0, own.1)).collect(),
            }
        }
        Deed::Point(beat, value) => Command::EnvelopeSetPoint {
            track,
            scene,
            target,
            point: point(*beat, *value),
        },
        Deed::Move(at, beat, to) => Command::EnvelopeMovePoint {
            track,
            scene,
            target,
            point: *at,
            beat: f64::from(*beat),
            value: ParamValue::Number(value(*to)),
        },
        Deed::Remove(point) => Command::EnvelopeRemovePoint {
            track,
            scene,
            target,
            point: *point,
        },
        Deed::Clear => Command::EnvelopeClear {
            track,
            scene,
            target,
        },
    }
}

fn song_line(session: &Session) -> Option<Envelope> {
    session.project().tracks[0].lines.first().cloned()
}

fn clip_line(session: &Session) -> Option<Envelope> {
    let clip = session.project().tracks[0].clips[0].as_ref().unwrap();
    clip.envelopes.first().cloned()
}

proptest! {
    #![proptest_config(aoto_cases::usual(600))]

    /// 違いだけを持つ曲の線は、丸ごと取り替えるクリップの線と、いつも同じになる: 通る・断るも、あとの点も、Undo と Redo の先も
    /// (`==` は、小数をビットまで見る)。合言葉があっても、1 つずつでも、まとめて実行しても、戻る先は 1 つも失われない。
    #[test]
    fn the_differences_equal_the_whole_replacement(
        runs in prop::collection::vec((prop::collection::vec(deed(), 1..5), 0u8..3), 1..8),
    ) {
        let (mut song, mut clip) = (session(), session());
        let (start, depth) = (song.project().clone(), song.undo_depth());
        let mut seen = vec![None];
        for (deeds, how) in &runs {
            let of = |scene: LineHomeRef| deeds.iter().map(move |own| command(own, scene));
            let ours: Vec<Command> = of(SONG).collect();
            let whole: Vec<Command> = of(1.into()).collect();
            if *how == 0 {
                prop_assert_eq!(song.transact(&ours, None, None).is_ok(), clip.transact(&whole, None, None).is_ok());
                seen.push(song_line(&song));
            } else {
                for (own, whole) in ours.iter().zip(&whole) {
                    let run = |s: &mut Session, own: &Command| match how {
                        1 => s.dispatch(own),
                        _ => s.dispatch_with(own, None, Some("run")),
                    };
                    let ours = run(&mut song, own).is_ok();
                    prop_assert_eq!(ours, run(&mut clip, whole).is_ok());
                    seen.push(song_line(&song));
                }
            }
            prop_assert_eq!(song_line(&song), clip_line(&clip));
        }
        prop_assert_eq!(song.unjoined_steps(), 0);
        // 読み直しても、同じ履歴。戻る先は、どれも途中で見た姿。
        let text = serde_json::to_string(&song).unwrap();
        let mut song: Session = serde_json::from_str(&text).unwrap();
        let end = song.project().clone();
        let mut back = Vec::new();
        while song.undo_depth() > depth {
            back.push(song.project().clone());
            song.dispatch(&Command::Undo).unwrap();
            prop_assert!(seen.contains(&song_line(&song)));
        }
        prop_assert_eq!(song.project(), &start);
        for state in back.iter().rev() {
            song.dispatch(&Command::Redo).unwrap();
            prop_assert_eq!(song.project(), state);
        }
        prop_assert_eq!(song.project(), &end);
    }
}

/// 線の点も、文書の中身の数に入る。数は、曲の線だけで上限まで埋めても、1 点も超えない。
#[test]
fn the_points_along_the_song_count_as_parts_of_the_document() {
    let mut s = Session::default();
    let points = |count: usize| {
        let at = (0..count).map(|step| EnvelopePoint {
            beat: step as f64,
            value: ParamValue::Number(0.0),
            shape: PointShape::Hold,
        });
        at.collect::<Vec<_>>()
    };
    let line = |track: usize, to: &str, count: usize| Command::EnvelopeSet {
        track: track.into(),
        scene: SONG,
        target: to.parse().unwrap(),
        points: points(count),
    };
    // 2 本ずつ、4,000 点。トラック 50 本で、ちょうど上限。
    let tracks = MAX_PARTS / 8_000;
    assert_eq!(tracks * 8_000, MAX_PARTS);
    for track in 1..=tracks {
        s.dispatch(&Command::TrackAdd { name: "t".into() }).unwrap();
        s.dispatch(&line(track, PAN, 4_000)).unwrap();
        s.dispatch(&line(track, VOLUME, 4_000)).unwrap();
    }
    let found = MAX_PARTS + 1;
    assert_eq!(
        why(&mut s, &line(1, PAN, 4_001)),
        CommandError::TooManyParts { found }
    );
    // マスターの線の点も、同じ数に入る。
    assert_eq!(
        why(&mut s, &master(SONG, VOLUME, "0:0")),
        CommandError::TooManyParts { found }
    );
}

/// まとめて実行した段は、同じ線に何度触っても、線 1 つにつき、前から後への違い 1 つだけを覚える: 作る・直す・消すのどれでも。
#[test]
fn a_batch_remembers_one_difference_for_each_line() {
    let mut s = session();
    let changes = |s: &Session| {
        let json = serde_json::to_value(s).unwrap();
        let steps = json["history"]["undo"].as_array().unwrap();
        let own = steps.last().unwrap()["changes"].as_array().unwrap();
        own.iter()
            .map(|own| own["type"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let batches = [
        // 作る。途中だけの点は残らない。
        vec![
            set(1, SONG, PAN, "0:0 4:1"),
            set(1, SONG, PAN, "0:0 8:1"),
            set(1, SONG, VOLUME, "0:0"),
        ],
        // 直す。
        vec![
            set(1, SONG, PAN, "0:0 8:0.5"),
            set(1, SONG, PAN, "0:0.5 8:0.5"),
            set(1, SONG, VOLUME, "0:-6"),
        ],
        // 直してから消す。
        vec![set(1, SONG, PAN, "0:1"), clear(1, PAN), clear(1, VOLUME)],
    ];
    for batch in batches {
        let before = s.project().clone();
        s.transact(&batch, None, None).unwrap();
        assert_eq!(changes(&s), ["song_line", "song_line"]);
        assert_eq!(s.unjoined_steps(), 0);
        let after = s.project().clone();
        s.dispatch(&Command::Undo).unwrap();
        assert_eq!(s.project(), &before);
        s.dispatch(&Command::Redo).unwrap();
        assert_eq!(s.project(), &after);
    }
    assert_eq!(lines(&s, 1), []);
}
