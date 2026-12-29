//! 書き出しの範囲と余韻 (`aoto_engine::render_extent`)。期待する音は、どれも、ほかの鳴らし方で作る: 範囲は全体の切り出し、
//! 終わりの止め方はアプリの `track-stop-now`。

#![cfg(test)]

use aoto_core::{
    Command, DelaySync, DeviceKind, Generation, ParamId, ParamValue, Session, SongPosition,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{frame_of, render_extent, Engine, Export, Extent, Offline, Piece, Play, Tail};
use aoto_harness::{projects, sounds};
use proptest::prelude::*;

const SR: u32 = 48_000;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn export(play: Play) -> Export<'static> {
    Export {
        samples: sounds::samples(),
        play,
        ..Export::PLAIN
    }
}

/// `extent` を書き出した音と、手前で捨てたフレーム数。
fn cut(session: &Session, play: Play, extent: Extent) -> (Vec<f32>, usize) {
    let (mut out, mut passed) = (Vec::new(), 0);
    let emit = |piece: Piece<'_>| {
        match piece {
            Piece::Passed(frames) => passed += frames,
            Piece::Heard(samples) => out.extend_from_slice(samples),
            Piece::Stem { .. } => unreachable!("頼んでいない"),
        }
        Ok::<_, std::convert::Infallible>(())
    };
    let (project, runtime) = (session.project(), session.runtime());
    let Ok(stats) = render_extent(project, runtime, SR, extent, export(play), emit);
    assert_eq!(
        stats,
        aoto_engine::analyze(&out, SR),
        "渡したものだけを測る"
    );
    (out, passed)
}

fn assert_same(name: &str, own: &[f32], expected: &[f32]) {
    assert_eq!(own.len(), expected.len(), "{name}");
    let first = own
        .iter()
        .zip(expected)
        .position(|(a, b)| a.to_bits() != b.to_bits());
    assert_eq!(first.map(|at| at / 2), None, "{name}: ここから違う");
}

/// 起動した素材 (音の指紋のプロジェクトすべて) と、それを 2 か所に、すき間なく置いた曲。
fn materials() -> Vec<(String, Session, Play)> {
    let golden = projects::golden().expect("the golden projects");
    let mut all: Vec<(String, Session, Play)> = Vec::new();
    for (name, launched) in golden {
        let mut song = launched.clone();
        let tracks = launched.project().tracks.len();
        for (track, scene) in
            (1..=tracks).flat_map(|track| (1..=8).map(move |scene| (track, scene)))
        {
            // 空のスロットと、もう置いてあるところは、断られる。
            for start in [0.0, 1.5] {
                let _ = song.dispatch(&Command::ArrangeAdd {
                    track: track.into(),
                    scene: scene.into(),
                    start: SongPosition::Beats(start),
                    length: Some(1.5),
                });
            }
        }
        all.push((format!("{name} (起動)"), launched, Play::Launched));
        if aoto_engine::song_end(song.project()).is_some() {
            all.push((format!("{name} (曲)"), song, Play::Song));
        }
    }
    assert!(all.iter().filter(|own| own.2 == Play::Song).count() > 5);
    all
}

/// 途中からの書き出しは、全体を切り出したものと 1 ビットも違わない。範囲のあとに余韻がなければ、何も止めない。
#[test]
fn a_range_is_cut_out_of_the_whole() {
    let mut heard = 0;
    for (name, session, play) in materials() {
        let (whole, _) = cut(&session, play, Extent::whole(60_000));
        for (from, until) in [(0, 31_111), (17_003, 60_000), (59_999, 60_000)] {
            let extent = Extent {
                from,
                until,
                ..Extent::whole(until)
            };
            let (part, passed) = cut(&session, play, extent);
            assert_eq!(passed, from);
            assert_same(&name, &part, &whole[from * 2..until * 2]);
            heard += usize::from(part.iter().any(|x| *x != 0.0));
        }
    }
    assert!(heard > 30, "ほとんどが無音: {heard}");
}

/// `stop` フレームで終わらせた書き出し。同じ曲を進めているアプリのエンジンで、すべてのトラックに `track-stop-now` を当てたのと、
/// 1 ビットも違わないことを確かめてから返す。
fn stopped_as_the_app(name: &str, session: &Session, play: Play, stop: usize) -> Vec<f32> {
    let mut own = Offline::stopping(
        session.project(),
        session.runtime(),
        SR,
        export(play),
        Some(stop as u64),
    );
    let mut exported = vec![0.0f32; 60_000 * 2];
    own.fill(&mut exported);

    // アプリの計画。曲の書き出しは、起動も保存されたループも使わない。
    let mut app = session.clone();
    if play == Play::Song {
        let back = Command::ArrangeReturn {
            track: None,
            now: true,
        };
        run(&mut app, &[back]);
        let _ = app.dispatch(&Command::LoopSetEnabled { enabled: false });
    }
    let _ = app.dispatch(&Command::MetronomeSetEnabled { enabled: false });
    let mut stopped = app.clone();
    for track in 1..=stopped.project().tracks.len() {
        // グループとリターンは、止めるものがないので断られる。
        let _ = stopped.dispatch(&Command::TrackStopNow {
            track: track.into(),
        });
    }
    let compile = |session: &Session| {
        let samples = sounds::samples();
        let (project, runtime) = (session.project(), session.runtime());
        RenderPlan::with_samples(Generation::FIRST, project, runtime, samples, SR)
    };
    let first = compile(&app).for_export(false);
    let late = first.latency_frames() as usize;
    let mut engine = Engine::playing(SR, play);
    let mut heard = vec![0.0f32; (60_000 + late) * 2];
    let (before, after) = heard.split_at_mut(stop * 2);
    engine.render(&first, before);
    engine.render(&compile(&stopped), after);
    assert_same(name, &exported, &heard[late * 2..]);
    exported
}

/// 終わりの止め方は、アプリと同じ: トラックの余韻も、ディレイも、揺れも、同じに進む。
#[test]
fn the_end_stops_every_track_as_the_app_does() {
    let stop = 33_333;
    let mut rang = 0;
    for (name, session, play) in materials() {
        let exported = stopped_as_the_app(&name, &session, play, stop);
        let after = &exported[(stop + 480) * 2..];
        rang += usize::from(after.iter().any(|x| x.abs() > 1e-4));
    }
    assert!(rang > 3, "余韻の残る素材がない: {rang}");
}

/// プロジェクトのループが何度折り返したあとでも、止めるのは、曲の拍ではなく、書いた長さで。
#[test]
fn a_loop_does_not_move_the_end() {
    let mut turned = 0;
    for (name, session, play) in materials() {
        if play == Play::Song {
            continue;
        }
        let mut looped = session.clone();
        let at = SongPosition::Beats;
        let (start, end) = (at(0.0), at(0.25));
        let commands = [
            Command::LoopSet { start, end },
            Command::LoopSetEnabled { enabled: true },
        ];
        run(&mut looped, &commands);
        let stop = 33_333;
        // どのテンポでも、終わりまでに何度も折り返す。
        let end = aoto_core::Beats::whole(1);
        let beat = usize::try_from(frame_of(looped.project(), end, SR)).expect("frames");
        assert!(stop > beat / 2, "{name}: 折り返さない");
        let exported = stopped_as_the_app(&name, &looped, play, stop);
        let tail = Tail::Silent {
            limit: 60 * SR as usize,
        };
        let extent = Extent {
            tail,
            ..Extent::whole(stop)
        };
        let (rung, _) = cut(&looped, play, extent);
        let both = rung.len().min(exported.len());
        assert_same(&name, &rung[..both], &exported[..both]);
        assert!(exported[both..].iter().all(|x| *x == 0.0), "{name}");
        turned += usize::from(exported != stopped_as_the_app(&name, &session, play, stop));
    }
    // クリップは自分の時計で続くので、音が変わるのは、曲の位置で動くものだけ。
    assert!(turned > 0, "ループの効く素材がない");
}

/// 鳴り終わるまでの書き出しは、止めたあとを長く書いたものの頭と同じで、そこから先は、ちょうど 0。早すぎも、長すぎもしない。
#[test]
fn the_tail_ends_where_only_zeros_follow() {
    const LIMIT: usize = SR as usize * 60;
    let mut lengths = Vec::new();
    for (name, session, play) in materials() {
        let extent = |tail| Extent {
            tail,
            ..Extent::whole(20_000)
        };
        let (rung, _) = cut(&session, play, extent(Tail::Silent { limit: LIMIT }));
        let tail = rung.len() / 2 - 20_000;
        assert!(tail < LIMIT, "{name}: 鳴りやまない");
        assert_eq!(tail % 512, 0);
        // やまびこの間のように、1 度静かになってまた鳴るものでもない。
        let after = Tail::Frames(tail + 2 * SR as usize);
        let (long, _) = cut(&session, play, extent(after));
        let (own, rest) = long.split_at(rung.len());
        assert_same(&name, &rung, own);
        assert!(rest.iter().all(|x| *x == 0.0), "{name}: まだ鳴っている");
        lengths.push(tail);
    }
    lengths.sort_unstable();
    assert!(
        lengths[0] <= 1_024 && lengths[lengths.len() - 1] > 24_000,
        "{lengths:?}"
    );
}

/// フィードバック 100 % 以上のディレイ 1 つ。
fn endless() -> Session {
    let mut session = projects::golden().expect("golden").swap_remove(0).1;
    let set = |param, value: ParamValue| Command::DeviceSetParam {
        track: 1.into(),
        device: 2.into(),
        param,
        value,
    };
    let delay = Command::DeviceInsert {
        track: 1.into(),
        position: 2,
        kind: DeviceKind::Delay,
        chain: None,
    };
    let commands = [
        delay,
        set(ParamId::DelaySync, DelaySync::Sixteenth.into()),
        set(ParamId::DelayFeedback, 1.1.into()),
    ];
    run(&mut session, &commands);
    session
}

/// 鳴りやまない設定は、頼んだ上限ちょうどで切れる。上限が、トラックの余韻の上限 (30 秒) より長ければ、そこで消えて終わる。
#[test]
fn a_tail_that_never_dies_stops_at_the_limit() {
    let session = endless();
    let render = |limit| {
        let tail = Tail::Silent { limit };
        cut(
            &session,
            Play::Launched,
            Extent {
                tail,
                ..Extent::whole(20_000)
            },
        )
        .0
    };
    let short = render(9_999);
    assert_eq!(short.len(), (20_000 + 9_999) * 2);
    assert!(short[short.len() - 480..].iter().any(|x| x.abs() > 0.001));
    let whole = render(60 * SR as usize).len() / 2 - 20_000;
    let bound = 31 * SR as usize;
    assert!((30 * SR as usize..bound).contains(&whole), "{whole}");
}

/// 終わりの拍に始まるノートも、折り返した次の回も、次の配置も、メトロノームの次の拍も、余韻には入らない。
#[test]
fn nothing_begins_after_the_end() {
    let mut session = Session::default();
    let note = |start| Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 45,
        start,
        length: 0.25,
        velocity: 110,
    };
    let name = || "A".to_owned();
    let clip = Command::ClipSet {
        track: 1.into(),
        scene: 1.into(),
        name: name(),
    };
    let place = |start| Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: SongPosition::Beats(start),
        length: Some(4.0),
    };
    let commands = [
        Command::TrackAdd { name: name() },
        Command::SceneAdd { name: name() },
        clip,
        note(0.0),
        note(3.0),
        place(0.0),
        place(4.0),
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
        // 1 拍が 23,225.8 フレーム: 終わりは、フレームの途中に来る。
        Command::TempoSet { bpm: 124.0 },
    ];
    run(&mut session, &commands);
    for (play, beat) in [
        (Play::Launched, 4),
        (Play::Song, 4),
        (Play::Song, 3),
        (Play::Song, 7),
    ] {
        let end = aoto_core::Beats::whole(beat);
        let stop = usize::try_from(frame_of(session.project(), end, SR)).expect("frames");
        for until in [stop, stop + 1] {
            let extent = Extent {
                from: 0,
                until,
                stop,
                tail: Tail::Silent { limit: SR as usize },
            };
            for click in [false, true] {
                let export = Export {
                    click,
                    ..export(play)
                };
                let mut own = Vec::new();
                let emit = |piece: Piece<'_>| {
                    if let Piece::Heard(samples) = piece {
                        own.extend_from_slice(samples);
                    }
                    Ok::<_, std::convert::Infallible>(())
                };
                let (project, runtime) = (session.project(), session.runtime());
                let Ok(_) = render_extent(project, runtime, SR, extent, export, emit);
                // どのノートも、終わりの半拍より前に離れて、消えている。
                let after = &own[stop * 2..];
                assert!(
                    after.iter().all(|x| *x == 0.0),
                    "{play:?} {beat} 拍、クリック {click}: 終わりのあとで鳴る"
                );
                assert!(own.iter().any(|x| *x != 0.0));
            }
        }
    }
}

/// 終わりの直前で打ったクリックは、終わりで飛ばずに、5 ms で消える。
#[test]
fn a_click_before_the_end_fades_out() {
    let mut session = Session::default();
    let name = "T".to_owned();
    run(&mut session, &[Command::TrackAdd { name }]);
    // 120 BPM の 2 拍めは 24,000 フレーム。
    let mut own = Vec::new();
    let extent = Extent {
        tail: Tail::Silent { limit: SR as usize },
        ..Extent::whole(24_010)
    };
    let export = Export {
        click: true,
        ..Export::PLAIN
    };
    let emit = |piece: Piece<'_>| {
        if let Piece::Heard(samples) = piece {
            own.extend_from_slice(samples);
        }
        Ok::<_, std::convert::Infallible>(())
    };
    let Ok(_) = render_extent(
        session.project(),
        session.runtime(),
        SR,
        extent,
        export,
        emit,
    );
    let last = own.iter().rposition(|x| *x != 0.0).expect("a click") / 2;
    assert!((24_200..24_010 + 240).contains(&last), "{last}");
    assert!(
        own[last * 2].abs() < 0.01,
        "飛んで消える: {}",
        own[last * 2]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// 止めるフレームがブロックの途中に来ても、どう切っても、同じ音。
    #[test]
    fn the_end_does_not_depend_on_how_the_blocks_are_cut(
        which in any::<prop::sample::Index>(),
        stop in 0u64..12_000,
        sizes in prop::collection::vec(1usize..3_000, 1..6),
    ) {
        let all = materials();
        let (name, session, play) = which.get(&all);
        let render = |sizes: &[usize]| {
            let (project, runtime) = (session.project(), session.runtime());
            let mut own = Offline::stopping(project, runtime, SR, export(*play), Some(stop));
            let mut out = vec![0.0f32; 20_000 * 2];
            let mut rest = &mut out[..];
            for size in sizes.iter().cycle() {
                let (block, later) = rest.split_at_mut((size * 2).min(rest.len()));
                own.fill(block);
                rest = later;
                if rest.is_empty() {
                    break;
                }
            }
            out
        };
        assert_same(name, &render(&sizes), &render(&[20_000]));
    }
}
