//! 曲を書き出すあいだ、エンジンは確保も解放もしないか。

use aoto_core::{Command, DeviceKind, Generation, LineHome, Session, SongPosition};
use assert_no_alloc::assert_no_alloc;

use super::Play;
use crate::plan::Planner;
use crate::{Engine, Export, Offline};

fn run(session: &mut Session, command: &Command) {
    let done = session.dispatch(command);
    assert!(done.is_ok(), "{command:?}: {done:?}");
}

/// エフェクトとアルペジエーターのあるトラックに、続くもの・線の替わるもの・空白のあとのものを、トラックごとにずらして置いた曲。
#[expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "テストの材料を作るだけ"
)]
fn crossing() -> Session {
    let mut song = Session::demo();
    let insert = |track: usize, position, kind| Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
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
                track: own.into(),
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
                track: own.into(),
                scene: right.into(),
                target,
                points: points("0:1 2:-1"),
            },
        );
        // 配置の線と同じ先と、曲の線だけが動かす先。
        for (to, line) in [
            ("track_mix/pan", "0:1 5:-1"),
            ("track_mix/volume_db", "0:-12 1.3:0 1.31:-6:hold 4:0"),
        ] {
            let along = Command::EnvelopeSet {
                track: own.into(),
                scene: LineHome::Song,
                target: to.parse().expect("a target"),
                points: points(line),
            };
            run(&mut song, &along);
        }
    }
    song
}

/// 入場、途中からの入場、終わり、空白、声の続く境、線だけが替わる境を、エフェクトとアルペジエーターのあるトラックで、トラックごとに
/// ずらして通り、止まる。
#[test]
fn a_song_crosses_its_boundaries_without_allocating_or_freeing() {
    let song = crossing();
    let export = Export {
        play: Play::Song,
        ..Export::PLAIN
    };
    // 終わりで、ブロックの途中から、すべてのトラックを止める。
    let (project, runtime) = (song.project(), song.runtime());
    let mut own = Offline::stopping(project, runtime, 48_000, export, Some(120_001));
    let mut out = vec![0.0f32; 2 * 128];
    let (mut heard, mut crossed) = (0, 0);
    for _ in 0..1_000 {
        assert_no_alloc(|| own.fill(&mut out));
        heard += usize::from(out.iter().any(|x| *x != 0.0));
        crossed += own.engine().work().placements;
    }
    assert!(heard > 500 && crossed > 20, "{heard} {crossed}");
}

/// 鳴らしながら、折り返し、頭出しをし、分け方の違う計画に替え、起動して、止める。
#[test]
fn a_song_is_edited_and_wrapped_without_allocating_or_freeing() {
    let mut song = crossing();
    let track = song
        .project()
        .tracks
        .iter()
        .position(|own| !own.song.is_empty());
    let track = track.expect("a track with a song") + 1;
    let at = SongPosition::Beats;
    let (start, end) = (at(0.4), at(3.6));
    let cut = Command::ArrangeSplit {
        track: track.into(),
        placement: 5.into(),
        at: at(4.0),
    };
    let first = Command::ArrangeRemove {
        track: track.into(),
        placement: 1.into(),
    };
    run(&mut song, &Command::LoopSet { start, end });
    run(&mut song, &Command::LoopSetEnabled { enabled: true });
    run(&mut song, &Command::TransportStart);
    let edits = [
        cut,
        Command::Undo,
        first,
        Command::Undo,
        Command::TransportSeek { position: at(1.0) },
        Command::SceneLaunch { scene: 3.into() },
        Command::TrackStop {
            track: track.into(),
        },
    ];
    let mut planner = Planner::new(48_000);
    let mut plans = Vec::new();
    for edit in std::iter::once(None).chain(edits.iter().map(Some)) {
        if let Some(edit) = edit {
            run(&mut song, edit);
        }
        let made = planner.plan(Generation::FIRST, song.project(), song.runtime());
        plans.push(made.expect("a plan"));
    }
    let mut engine = Engine::playing(48_000, Play::Song);
    let mut out = vec![0.0f32; 2 * 128];
    let mut crossed = 0;
    for plan in &plans {
        for _ in 0..700 {
            assert_no_alloc(|| engine.render(plan, &mut out));
            crossed += engine.work().placements;
        }
    }
    assert!(crossed > 20, "{crossed}");
}
