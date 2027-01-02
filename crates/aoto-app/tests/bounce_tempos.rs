//! テンポの途中で変わる曲のバウンス: 書いたテンポのままなら書いた音がそのまま鳴り、あとでテンポを変えれば、もとのトラックと同じ拍で鳴る。

#![cfg(test)]

use std::convert::Infallible;
use std::path::Path;

use aoto_app::{gather, App, SAMPLE_BUDGET_BYTES};
use aoto_core::{
    Beats, ClipRef, Command, Instrument, ParamId, ParamValue, Project, Runtime, Session,
    SongPosition,
};
use aoto_engine::{render_extent, Export, Extent, Piece, Play};
use aoto_ipc::{BounceOrder, BounceReport, BounceWhat, Expected, Request};
use proptest::prelude::*;

/// 曲の長さ (拍)。
const BEATS: u32 = 12;

fn run(session: &mut Session, commands: impl IntoIterator<Item = Command>) {
    for command in commands {
        let done = session.dispatch(&command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// 曲の頭のテンポと、変化 (拍とテンポ)。
type Tempos = (f64, Vec<(f64, f64)>);

/// キックが `notes` の拍ごとに鳴る、1 トラックの曲。
fn song((first, changes): &Tempos, notes: &[f64]) -> Session {
    let mut session = Session::default();
    let (track, scene) = (1.into(), aoto_core::SceneRef::from(1));
    run(
        &mut session,
        [
            Command::TempoSet { bpm: *first },
            Command::SceneAdd {
                name: "S".to_owned(),
            },
            Command::TrackAdd {
                name: "Kick".to_owned(),
            },
            Command::DeviceSetParam {
                track: aoto_core::Host::Track(track),
                device: 1.into(),
                param: ParamId::Instrument,
                value: ParamValue::Instrument(Instrument::Kick),
            },
            Command::ClipSet {
                track,
                scene,
                name: "C".to_owned(),
            },
            Command::ClipSetLength {
                track,
                scene: scene.into(),
                beats: f64::from(BEATS),
            },
        ],
    );
    run(
        &mut session,
        notes.iter().map(|start| Command::NoteAdd {
            track,
            scene: scene.into(),
            pitch: 36,
            start: *start,
            length: 0.01,
            velocity: 127,
        }),
    );
    run(
        &mut session,
        [Command::ArrangeAdd {
            track,
            scene: scene.into(),
            start: 0.0.into(),
            length: None,
        }],
    );
    run(&mut session, changes.iter().map(set));
    session
}

fn set((at, bpm): &(f64, f64)) -> Command {
    Command::TempoChangeSet {
        at: SongPosition::Beats(*at),
        bpm: *bpm,
    }
}

fn bounce(app: &mut App, rate: u32) -> BounceReport {
    let order = BounceOrder {
        track: 1.into(),
        what: BounceWhat::Song,
        replace: false,
        sample_rate: Some(rate),
    };
    let asked = Request::Bounce {
        order,
        expected: Expected::NOTHING,
    };
    let view = app.execute(&asked).expect("a bounce");
    *view.bounced.clone().expect("a report")
}

/// `track` 番のトラックだけの、曲の `from` フレームめからの音 (左)。
fn heard(app: &App, track: usize, rate: u32, (from, until): (usize, usize)) -> Vec<f32> {
    let view = app.view();
    let project: &Project = &view.project;
    let folder = view.asset_folder.as_deref().map(Path::new);
    let sounds = gather(project, folder, SAMPLE_BUDGET_BYTES);
    let id = project.tracks[track - 1].id;
    // チェーンを出たところの音。ミックスには入らない。
    let alone = project.up_to_chain(id);
    let at = alone.tracks.iter().position(|own| own.id == id);
    let export = Export {
        samples: sounds.samples(),
        play: Play::Song,
        stems: true,
        ..Export::PLAIN
    };
    let extent = Extent {
        from,
        ..Extent::whole(until)
    };
    let mut own = Vec::new();
    let Ok(_) = render_extent(&alone, &Runtime::default(), rate, extent, export, |piece| {
        match piece {
            Piece::Stem { index, samples } if Some(index) == at => {
                own.extend(samples.iter().step_by(2).map(|x| x + 0.0));
            }
            _ => {}
        }
        Ok::<_, Infallible>(())
    });
    own
}

/// 静かになったあとで、大きくなるフレーム: 打音の頭 (0.8)。遅くした音の、くり返される余韻は小さい。
fn strikes(sound: &[f32], rate: u32) -> Vec<usize> {
    let quiet = rate as usize / 64;
    let mut last = None;
    let mut all = Vec::new();
    for (n, x) in sound.iter().enumerate() {
        if x.abs() > 0.5 {
            if last.is_none_or(|last| n - last > quiet) {
                all.push(n);
            }
            last = Some(n);
        }
    }
    all
}

fn tempos(fast: f64) -> impl Strategy<Value = Tempos> {
    let change = (0.0625..4.0_f64, 60.0..fast);
    let changes = prop::collection::vec(change, 1..8);
    (60.0..fast, changes).prop_map(|(first, changes)| {
        let mut at = 0.0;
        let changes = changes.into_iter().map(|(gap, bpm)| {
            at += gap;
            (at, bpm)
        });
        let changes = changes.filter(|(at, _)| *at < f64::from(BEATS));
        (first, changes.collect())
    })
}

/// 曲の長さより長いフレーム数。
fn whole(rate: u32) -> usize {
    (rate * (BEATS + 1)) as usize
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..aoto_cases::usual(24) })]

    /// テンポが書いたときのままなら、どこから鳴らしても、ワープを切ったときと 1 ビットも違わない: 書いた音が、そのまま鳴る。
    #[test]
    fn a_bounce_sounds_as_written_while_the_tempos_stay(
        own in tempos(400.0),
        notes in prop::collection::vec(0.0..11.9_f64, 1..12),
        rate in prop_oneof![Just(22_050_u32), Just(44_100), Just(48_000)],
        from in any::<prop::sample::Index>(),
    ) {
        let folder = aoto_cases::Folder::new("bounce-tempos");
        let mut app = App::with_recovery(song(&own, &notes), &folder.join("recovery"), |_| {});
        let report = bounce(&mut app, rate);
        prop_assert!(report.follows_tempo || own.1.len() > 1, "{:?}", own);
        if !report.follows_tempo {
            return Ok(());
        }
        let length = usize::try_from(report.frames).expect("short");
        let from = from.index(length);
        let through = heard(&app, 2, rate, (0, length));
        prop_assert!(!strikes(&through, rate).is_empty());
        let inside = heard(&app, 2, rate, (from, length));
        let placed = app.view().project.tracks[1].song[0].clip.id;
        let off = Command::ClipSetWarp {
            track: 2.into(),
            scene: ClipRef::from(placed),
            enabled: false,
        };
        app.execute(&Request::dispatch(off)).expect("no warp");
        let plain = heard(&app, 2, rate, (0, length));
        let first = through.iter().zip(&plain).position(|(a, b)| a.to_bits() != b.to_bits());
        prop_assert_eq!(first, None);
        let plain = heard(&app, 2, rate, (from, length));
        let first = inside.iter().zip(&plain).position(|(a, b)| a.to_bits() != b.to_bits());
        prop_assert_eq!(first, None);
    }

    /// テンポをあとで変えても (途中の 1 つの速さ、場所、消す、足す、曲の頭)、どの打音も、もとのトラックと同じところで鳴る。
    ///
    /// 書いた音の打音は、書いたときのフレームへ丸めてあり (半フレーム)、マーカーも、変化から少しずれる (となりとの比が R なら
    /// (R - 1) / (R + 1) フレームまで)。遅くすれば、どちらも、遅くした比だけ伸びる。ほかに、もとのトラックの丸め (半フレーム) と、伸び縮みする
    /// 音の打音の置き方 (1 フレーム) があるだけ: 曲の後ろへ行っても、溜まらない。
    #[test]
    fn a_bounce_follows_later_edits_of_the_tempos(
        own in tempos(200.0),
        edit in 0..5,
        which in any::<prop::sample::Index>(),
        (bpm, at) in (60.0..200.0_f64, 0.1..11.5_f64),
    ) {
        let rate = 48_000;
        let notes: Vec<f64> = (0..BEATS).map(f64::from).collect();
        let (place, _) = own.1[which.index(own.1.len())];
        let place = SongPosition::Beats(place);
        let edit = match edit {
            0 => Command::TempoChangeSet { at: place, bpm },
            1 => Command::TempoChangeMove { from: place, to: SongPosition::Beats(at) },
            2 => Command::TempoChangeRemove { at: place },
            3 => set(&(at, bpm)),
            _ => Command::TempoSet { bpm },
        };
        let folder = aoto_cases::Folder::new("bounce-tempos");
        let mut app = App::with_recovery(song(&own, &notes), &folder.join("recovery"), |_| {});
        let report = bounce(&mut app, rate);
        let written = app.view().project.song_tempo();
        // 近すぎる変化は断られる。
        if !report.follows_tempo || app.execute(&Request::dispatch(edit)).is_err() {
            return Ok(());
        }
        let after = strikes(&heard(&app, 2, rate, (0, whole(rate))), rate);
        let unmuted = Command::TrackSetOff { track: 1.into(), off: false };
        app.execute(&Request::dispatch(unmuted)).expect("heard again");
        let before = strikes(&heard(&app, 1, rate, (0, whole(rate))), rate);
        prop_assert_eq!(before.len(), notes.len());
        prop_assert_eq!(after.len(), before.len(), "{:?} {:?}", before, after);
        let now = app.view().project.song_tempo();
        for ((one, other), beat) in before.iter().zip(&after).zip(&notes) {
            let at = Beats::from_f64(*beat).expect("beats");
            let slower = written.at(at).get() / now.at(at).get();
            let gap = one.abs_diff(*other) as f64;
            let steepest = 200.0 / 60.0;
            let off = 0.5 + (steepest - 1.0) / (steepest + 1.0);
            prop_assert!(gap <= 1.5 + off * slower, "{} {}: {:?} {:?}", beat, slower, before, after);
        }
    }
}

/// となりのテンポとの比が大きすぎて合わせきれない曲も、断らずに書き、書いたとおりに鳴る。ついていかないことは、答えが言う。
#[test]
fn a_song_too_steep_to_follow_is_bounced_as_it_sounds_and_says_so() {
    let steep: Vec<(f64, f64)> = (1..30_u32)
        .map(|n| (f64::from(n) * 0.371, if n % 2 == 0 { 40.0 } else { 800.0 }))
        .collect();
    let notes: Vec<f64> = (0..BEATS).map(f64::from).collect();
    let (rate, gentle) = (48_000, (100.0, vec![(3.3, 130.0), (7.1, 90.0)]));
    for (own, follows) in [((40.0, steep), false), (gentle, true)] {
        let folder = aoto_cases::Folder::new("bounce-tempos");
        let mut app = App::with_recovery(song(&own, &notes), &folder.join("recovery"), |_| {});
        let before = heard(&app, 1, rate, (0, whole(rate)));
        let report = bounce(&mut app, rate);
        assert_eq!((report.follows_tempo, report.tempo), (follows, None));
        let after = heard(&app, 2, rate, (0, whole(rate)));
        assert_ne!(strikes(&before, rate), [0; 0]);
        assert_eq!(before.len(), after.len());
        let gap = before.iter().zip(&after).map(|(a, b)| (a - b).abs());
        assert!(gap.fold(0.0, f32::max) < 1e-7, "{follows}");
    }
}
