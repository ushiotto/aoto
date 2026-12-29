//! トラックを動かす・複製する (#369) とき、音も、トラックごとに出しているもの (メーター、演奏の印、録音の境、弾いた音、パッド、
//! 聞いている入力) も、変わらない。エンジンは、トラックを場所ではなく ID で覚え、ID の順に足し合わせる (`src/route.rs`)。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう道具で、ここでは使わないものがある"
)]
mod sampler_support;

use aoto_core::{
    ClipRef, Command, DeviceKind, FollowDeed, FollowUnit, Generation, Grid, LaunchQuantize,
    MidiMessage, Monitor, ParamId, SongPosition, TrackId, TrackRef,
};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::meters::Board;
use aoto_engine::record::{AskedAt, RecordOrder};
use aoto_engine::{Engine, Play};
use proptest::prelude::*;
use sampler_support::*;

const BEAT: usize = 24_000;
/// 仕事を区切るフレーム数。ここで、メーターと印を読む。
const BLOCK: usize = 1_000;
const BLOCKS: usize = 5 * BEAT / BLOCK;

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: ClipRef::from(scene),
    }
}

/// 1 ノコギリ波 (グループ 5 の中、弾く先)、2 音声 (5 の中)、3 リターン、4 ノコギリ波 (1 を鍵にする)、5 グループ、6 ドラムのパッド、
/// 7 入力を聞く音声、8 グループ (5 を入れる)。1・2・6 は 3 へ送る。クリップは、名指しで移り続ける。
fn studio(song: bool) -> Studio {
    let mut studio = Studio::new(2.0, &[(45, 0.0, 1.9, 100), (57, 0.5, 0.4, 90)]);
    let name = || "x".to_owned();
    studio.run(&[
        Command::AudioTrackAdd { name: name() },
        Command::ReturnAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::GroupAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::AudioTrackAdd { name: name() },
        Command::GroupAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::Quarter,
        },
    ]);
    let wave = |cycles: f64| {
        let frame = |n: u32| 0.4 * (std::f64::consts::TAU * cycles * f64::from(n)).sin();
        sound(SR, &[(0..96_000).map(frame).collect()])
    };
    for (scene, cycles) in [(1_usize, 0.0021), (2, 0.0034)] {
        let asset = studio.add(wave(cycles)).into();
        studio.run(&[Command::ClipSetAudio {
            track: 2.into(),
            scene: scene.into(),
            asset,
            name: None,
        }]);
    }
    for (track, scene, pitch) in [(1_usize, 2_usize, 52), (4, 1, 40), (4, 2, 43)] {
        studio.run(&[
            Command::ClipSet {
                track: track.into(),
                scene: scene.into(),
                name: name(),
            },
            Command::NoteAdd {
                track: track.into(),
                scene: ClipRef::from(scene),
                pitch,
                start: 0.0,
                length: 1.5,
                velocity: 100,
            },
        ]);
    }
    let pad = studio.add(wave(0.0055)).into();
    studio.run(&[
        Command::PadAdd {
            track: 6.into(),
            note: 42,
            asset: Some(pad),
            low: None,
            high: None,
            name: None,
        },
        Command::DeviceInsert {
            track: TrackRef::from(4).into(),
            position: 6,
            kind: DeviceKind::Compressor,
            chain: None,
        },
        Command::DeviceSetKey {
            track: TrackRef::from(4).into(),
            device: 6.into(),
            source: Some(1.into()),
        },
        Command::tune(4, ParamId::DriveDb, 6.0),
        Command::TrackSetArm {
            track: 1.into(),
            armed: true,
        },
        Command::TrackSetMonitor {
            track: 7.into(),
            monitor: Monitor::In,
        },
    ]);
    for (track, group) in [(1_usize, 5_usize), (2, 5), (5, 8)] {
        studio.run(&[Command::TrackSetOutput {
            track: track.into(),
            group: Some(group.into()),
        }]);
    }
    for (track, level_db) in [(1_usize, -7.0), (2, -11.0), (6, -3.0)] {
        studio.run(&[Command::SendSet {
            track: track.into(),
            to: 3.into(),
            level_db,
        }]);
    }
    for track in [1_usize, 2, 4] {
        for (scene, other) in [(1_usize, 2_usize), (2, 1)] {
            studio.run(&[Command::ClipSetFollow {
                track: track.into(),
                scene: ClipRef::from(scene),
                count: 1,
                unit: FollowUnit::Beats,
                a: FollowDeed::Clip {
                    clip: ClipRef::from(other),
                },
                chance_a: 60,
                b: FollowDeed::Again,
                chance_b: 40,
            }]);
        }
    }
    if song {
        studio.run(&[Command::ArrangeAdd {
            track: 4.into(),
            scene: ClipRef::from(1),
            start: SongPosition::Beats(0.0),
            length: Some(8.0),
        }]);
    }
    studio
}

/// 聞こえたものと、トラックごとに出したもの。
#[derive(Default)]
struct Told {
    sound: Vec<f32>,
    /// 起きた順の、メーター・印・録音の境。
    lines: Vec<String>,
}

/// すべてを同時に動かして鳴らす。`edits` は、何番めの区切りの前にするか。番号で指す起動は、はじめにまとめてする。
fn perform(mut studio: Studio, edits: &[(usize, Command)]) -> Told {
    let ids: Vec<TrackId> = studio
        .session
        .project()
        .tracks
        .iter()
        .map(|own| own.id)
        .collect();
    let pad = studio.session.project().tracks[5].pads[0].id;
    let floor = studio.session.undo_depth();
    studio.run(&[Command::TransportStart, launch(1, 1), launch(2, 1)]);
    let mut engine = Engine::playing(SR, Play::Song);
    let transport = studio.session.runtime().transport();
    let asked = AskedAt {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
    };
    engine.mark_played(asked);
    engine.record(RecordOrder {
        document: asked.document,
        starts: asked.starts,
        seeks: asked.seeks,
        stops: asked.stops,
        start: Grid::Quarter,
        stop: Grid::Quarter,
        punch: None,
    });
    let board = Board::default();
    let mut told = Told::default();
    let mut edits = edits.iter().peekable();
    for block in 0..BLOCKS {
        while let Some((_, edit)) = edits.next_if(|(at, _)| *at <= block) {
            if *edit != Command::Undo || studio.session.undo_depth() > floor {
                // 並びの外の番号は、断られてよい。
                let _ = studio.session.dispatch(edit);
            }
        }
        let message = |message| LiveDeed::Message {
            source: LiveSource(1),
            message,
        };
        let deed = match block % 24 {
            3 => Some(message(MidiMessage::NoteOn {
                channel: 0,
                key: 64,
                velocity: 90,
            })),
            17 => Some(message(MidiMessage::NoteOff {
                channel: 0,
                key: 64,
            })),
            9 => Some(LiveDeed::Pad {
                track: ids[5],
                pad,
                velocity: 100,
            }),
            _ => None,
        };
        let events: Vec<LiveEvent> = deed
            .into_iter()
            .map(|deed| LiveEvent { offset: 77, deed })
            .collect();
        let heard: Vec<[f64; 2]> = (0..BLOCK)
            .map(|n| [0.2 * ((block * BLOCK + n) as f64 * 0.031).sin(); 2])
            .collect();
        let mut out = vec![0.0; BLOCK * 2];
        engine.render_heard(&studio.plan(), &events, &heard, &mut out);
        told.sound.extend(out);
        engine.publish_meters(&board);
        let reading = board.read().expect("published");
        for id in &ids {
            told.lines
                .push(format!("{block} {id} {:?}", reading.track(*id)));
        }
        let marks = engine.played_marks().iter();
        told.lines.extend(marks.map(|own| format!("{own:?}")));
        let edges = engine.record_edges();
        told.lines.extend(edges.map(|own| format!("{own:?}")));
    }
    told
}

#[track_caller]
fn assert_same(told: &Told, expected: &Told) {
    let pairs = told.sound.iter().zip(&expected.sound);
    let differs = pairs
        .enumerate()
        .find(|(_, (a, b))| a.to_bits() != b.to_bits());
    assert_eq!(differs, None);
    let pairs = told.lines.iter().zip(&expected.lines);
    assert_eq!(pairs.into_iter().find(|(a, b)| a != b), None);
    assert_eq!(told.lines.len(), expected.lines.len());
}

/// 印と録音の境は同じで、音は、丸めの違いのほかは同じ。
///
/// 写しも同じリターンへ送り、同じグループに入るので、そのリターンとグループは写しを待ってから足され、足し合わせる順が変わる。
/// 新しいトラックをつないだときと同じ ([`connecting_a_silent_track_only_rounds_differently`])。
#[track_caller]
fn assert_close(told: &Told, expected: &Told) {
    assert_eq!(told.sound.len(), expected.sound.len());
    let pairs = told.sound.iter().zip(&expected.sound);
    let worst = pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 5e-7, "{worst}");
    let marks = |told: &Told| -> Vec<String> {
        let own = told.lines.iter().filter(|own| !own.contains("rms"));
        own.cloned().collect()
    };
    assert_eq!(marks(told), marks(expected));
}

/// 黙っているトラックを足してつなぐだけでも、丸めは変わりうる。変わるのは、そこまで。
#[test]
fn connecting_a_silent_track_only_rounds_differently() {
    let name = "new".to_owned();
    let connect = [
        (0, Command::TrackAdd { name }),
        (
            0,
            Command::SendSet {
                track: 9.into(),
                to: 3.into(),
                level_db: 0.0,
            },
        ),
    ];
    let still = perform(studio(false), &[]);
    let connected = perform(studio(false), &connect);
    let mut pairs = connected.sound.iter().zip(&still.sound);
    assert!(pairs.any(|(a, b)| a.to_bits() != b.to_bits()));
    assert_close(&connected, &still);
}

/// 支度が、本当にどれも動かしていること。
#[test]
fn everything_runs_at_once() {
    let studio = studio(true);
    let ids: Vec<TrackId> = studio
        .session
        .project()
        .tracks
        .iter()
        .map(|own| own.id)
        .collect();
    let told = perform(studio, &[]);
    let has = |what: &str| told.lines.iter().filter(|own| own.contains(what)).count();
    assert!(has("Source") > 4 && has("Began") == 1 && has("RecordEdge") > 0);
    let silent = format!("{:?}", aoto_engine::meters::Level::default());
    for id in ids {
        let own = told
            .lines
            .iter()
            .filter(|own| own.contains(&format!(" {id} ")));
        let loud = own.filter(|own| !own.ends_with(&silent)).count();
        assert!(loud > 5, "{id}: {loud}");
    }
}

/// 足し合わせる順は、場所によらない: 1 つずつ端から端へ動かしても。
#[test]
fn any_single_move_changes_nothing() {
    let still = perform(studio(true), &[]);
    for track in 1..=8_usize {
        for position in [1_usize, 8, 5] {
            let edit = Command::TrackMove {
                track: track.into(),
                position,
            };
            assert_same(&perform(studio(true), &[(50, edit)]), &still);
        }
    }
}

/// 動かす編集と、その Undo と Redo。`copies` なら、複製も。
fn edits(copies: bool) -> impl Strategy<Value = Vec<(usize, Command)>> {
    let edit = prop_oneof![
        6 => (1_usize..10, 1_usize..10).prop_map(|(track, position)| Command::TrackMove {
            track: track.into(),
            position,
        }),
        u32::from(copies) * 3 => (1_usize..10).prop_map(|track| Command::TrackDuplicate {
            track: track.into(),
        }),
        2 => Just(Command::Undo),
        1 => Just(Command::Redo),
    ];
    let edits = prop::collection::vec((0..BLOCKS, edit), 1..12);
    edits.prop_map(|mut edits| {
        edits.sort_by_key(|(at, _)| *at);
        edits
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn moving_tracks_changes_no_sound_and_nothing_told(edits in edits(false)) {
        assert_same(&perform(studio(true), &edits), &perform(studio(true), &[]));
    }

    /// 曲に置いたものがなければ、写しは黙っている。もとのトラックには、触らない。
    #[test]
    fn a_copy_without_a_song_is_silent(edits in edits(true)) {
        assert_close(&perform(studio(false), &edits), &perform(studio(false), &[]));
    }
}

/// 写しだけを起動すると、もとだけを起動したのと同じ音。グループの中身の鍵も、写しどうしでつながる。
#[test]
fn a_copy_sounds_like_the_original() {
    let play = |copied: bool, launches: &[Command]| {
        let mut studio = studio(false);
        studio.run(&[
            Command::TrackSetOutput {
                track: 4.into(),
                group: Some(5.into()),
            },
            Command::ClipClearFollow {
                track: 1.into(),
                scene: ClipRef::from(1),
            },
            Command::ClipClearFollow {
                track: 4.into(),
                scene: ClipRef::from(1),
            },
        ]);
        if copied {
            studio.run(&[Command::TrackDuplicate { track: 5.into() }]);
        }
        studio.run(launches);
        let mut out = vec![0.0_f32; 6 * BEAT];
        Engine::new(SR).render(&studio.plan(), &mut out);
        out
    };
    // 5 の中身は 1・2・4。写しは 6 から 9 (1・2・4・5 の写し)。
    let original = play(false, &[launch(1, 1), launch(4, 1)]);
    let copy = play(true, &[launch(6, 1), launch(8, 1)]);
    assert!(original.iter().any(|x| x.abs() > 0.05));
    let unkeyed = play(true, &[launch(8, 1)]);
    let differs = |one: &[f32], other: &[f32]| {
        let mut pairs = one.iter().zip(other);
        pairs.position(|(a, b)| a.to_bits() != b.to_bits())
    };
    assert_eq!(differs(&copy, &original), None);
    assert!(differs(&unkeyed, &original).is_some());
}
