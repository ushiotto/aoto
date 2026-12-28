//! 曲を書き出すあいだ、エンジンは確保も解放もしないか。

use aoto_core::{Command, DeviceKind, Session, SongPosition};
use assert_no_alloc::assert_no_alloc;

use super::Play;
use crate::{Export, Offline};

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    assert!(done.is_ok(), "{command:?}: {done:?}");
}

/// 入場、途中からの入場、終わり、空白、声の続く境、線だけが替わる境を、エフェクトとアルペジエーターのあるトラックで、トラックごとに
/// ずらして通る。
#[test]
fn a_song_crosses_its_boundaries_without_allocating_or_freeing() {
    let mut song = Session::demo();
    let insert = |track: usize, position, kind| Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
    };
    run(&mut song, &insert(2, 1, DeviceKind::Arpeggiator));
    run(&mut song, &insert(3, 4, DeviceKind::Delay));
    for track in 1..=song.project().tracks.len() {
        let slots = &song.project().tracks[track - 1].clips;
        if slots.get(2).is_none_or(Option::is_none) {
            continue;
        }
        let own = track.into();
        let shift = f64::from(u32::try_from(track).expect("a track")) / 100.0;
        let points = |points: &str| -> Vec<_> {
            let all = points.split(' ').map(|own| own.parse().expect("a point"));
            all.collect()
        };
        let target = "track_mix/pan".parse().expect("a target");
        let add = |start: f64, length: f64| Command::ArrangeAdd {
            track: own,
            scene: 3.into(),
            start: SongPosition::Beats(start + shift),
            length: Some(length),
        };
        let cut = |placement: usize, at: f64| Command::ArrangeSplit {
            track: own,
            placement: placement.into(),
            at: SongPosition::Beats(at + shift),
        };
        for command in [
            Command::EnvelopeSet {
                track: own,
                scene: 3.into(),
                target,
                points: points("0:-1 2:1"),
            },
            add(0.0, 2.0),
            add(2.0, 0.5),
            add(3.0, 2.0),
            cut(1, 0.7),
            cut(1, 0.3),
        ] {
            run(&mut song, &command);
        }
        let right = song.project().tracks[track - 1].song[2].clip.id;
        run(
            &mut song,
            &Command::EnvelopeSet {
                track: own,
                scene: right.into(),
                target,
                points: points("0:1 2:-1"),
            },
        );
    }
    let export = Export {
        play: Play::Song,
        ..Export::PLAIN
    };
    let mut own = Offline::new(song.project(), song.runtime(), 48_000, export);
    let mut out = vec![0.0f32; 2 * 128];
    let (mut heard, mut crossed) = (0, 0);
    for _ in 0..1_000 {
        assert_no_alloc(|| own.fill(&mut out));
        heard += usize::from(out.iter().any(|x| *x != 0.0));
        crossed += own.engine().work().placements;
    }
    assert!(heard > 500 && crossed > 20, "{heard} {crossed}");
}
