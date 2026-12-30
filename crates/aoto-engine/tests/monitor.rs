//! 入力の音を、エンジンのどこに・いつ足すか (`Engine::render_heard`)。

#![cfg(test)]

use aoto_core::{Command, DeviceKind, Generation, MixParam, Monitor, ParamId, Session};
use aoto_engine::monitor::{monitor, Shape};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
/// 門が開ききるまで。
const RAMP: usize = 240;

fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        RATE,
    )
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn set(track: usize, monitor: Monitor) -> Command {
    Command::TrackSetMonitor {
        track: track.into(),
        monitor,
    }
}

fn arm(track: usize, armed: bool) -> Command {
    Command::TrackSetArm {
        track: track.into(),
        armed,
    }
}

/// オーディオトラックが 1 本。
fn audio() -> Session {
    let mut session = Session::default();
    run(
        &mut session,
        &[Command::AudioTrackAdd {
            name: "Mic".to_owned(),
        }],
    );
    session
}

/// 入力の音: 左右も、どの値も違う。
fn input(frames: usize) -> Vec<[f64; 2]> {
    let value = |n: usize| ((n * 7_919) % 4_001) as f32 / 8_192.0 - 0.25;
    (0..frames)
        .map(|n| [f64::from(value(n)), f64::from(value(n + 1_000))])
        .collect()
}

/// `heard` を聞きながら、`sizes` を繰り返したブロックで鳴らす。確保も解放もしない。
fn listen(engine: &mut Engine, plan: &RenderPlan, heard: &[[f64; 2]], sizes: &[usize]) -> Vec<f32> {
    let mut out = vec![0.0; heard.len() * 2];
    let (mut at, mut sizes) = (0, sizes.iter().cycle());
    while at < heard.len() {
        let end = (at + sizes.next().expect("a size")).min(heard.len());
        assert_no_alloc(|| {
            engine.render_heard(plan, &[], &heard[at..end], &mut out[at * 2..end * 2]);
        });
        at = end;
    }
    out
}

fn is_silent(out: &[f32]) -> bool {
    out.iter().all(|x| *x == 0.0)
}

/// 何も挿していない 0 dB のトラックなら、開ききったあとは、入力の値がそのまま出る。止まっている曲でも。
#[test]
fn an_open_track_passes_the_input_through_bit_for_bit() {
    let mut session = audio();
    run(&mut session, &[set(1, Monitor::In)]);
    let heard = input(4_000);
    let out = listen(&mut Engine::new(RATE), &plan(&session), &heard, &[256]);
    for (frame, (out, heard)) in out
        .as_chunks::<2>()
        .0
        .iter()
        .zip(&heard)
        .enumerate()
        .skip(RAMP)
    {
        assert_eq!(out.map(f64::from), *heard, "frame {frame}");
    }
    // 開くときは、上げながら。
    assert!(out[0].abs() < 0.002 && out[1].abs() < 0.002);
}

/// 既定は、聞かない。入力が開いていなければ、どの設定でも、何も出ない。
#[test]
fn nothing_is_heard_by_default_nor_without_an_input() {
    let heard = input(2_000);
    let out = listen(&mut Engine::new(RATE), &plan(&audio()), &heard, &[256]);
    assert!(is_silent(&out));
    for monitor in [Monitor::Auto, Monitor::In] {
        let mut session = audio();
        run(&mut session, &[arm(1, true), set(1, monitor)]);
        let mut out = vec![1.0; 4_000];
        Engine::new(RATE).render_live(&plan(&session), &[], &mut out);
        assert!(is_silent(&out), "{monitor}");
    }
}

/// `auto` は、録音の対象のときだけ。`in` は、対象でなくても。
#[test]
fn auto_listens_only_while_armed() {
    let heard = input(1_000);
    for (monitor, armed, wanted) in [
        (Monitor::Off, true, false),
        (Monitor::Auto, false, false),
        (Monitor::Auto, true, true),
        (Monitor::In, false, true),
    ] {
        let mut session = audio();
        run(&mut session, &[arm(1, armed), set(1, monitor)]);
        let out = listen(&mut Engine::new(RATE), &plan(&session), &heard, &[256]);
        assert_eq!(!is_silent(&out), wanted, "{monitor}, armed: {armed}");
    }
}

/// どこでブロックを切っても、同じ音。開け閉めの途中でも、余韻の途中でも。
#[test]
fn the_cut_of_the_blocks_changes_nothing() {
    let mut session = audio();
    run(
        &mut session,
        &[
            set(1, Monitor::In),
            Command::DeviceInsert {
                track: 1.into(),
                kind: DeviceKind::Delay,
                position: 1,
                chain: None,
            },
        ],
    );
    let open = plan(&session);
    run(&mut session, &[set(1, Monitor::Off)]);
    let shut = plan(&session);
    let heard = input(9_000);
    let all = |sizes: &[usize]| {
        let mut engine = Engine::new(RATE);
        let mut out = listen(&mut engine, &open.clone(), &heard, sizes);
        out.extend(listen(&mut engine, &shut.clone(), &heard, sizes));
        out
    };
    let whole = all(&[9_000]);
    assert!(
        !is_silent(&whole[18_000 + RAMP * 2..]),
        "the echoes ring on"
    );
    for sizes in [&[1, 7, 64, 333][..], &[256], &[511, 3]] {
        assert!(all(sizes) == whole, "{sizes:?}");
    }
}

/// 閉じるときも、入力がなくなったときも、開けるときも、音は飛ばない。
#[test]
fn opening_and_closing_never_jump() {
    let mut session = audio();
    let off = plan(&session);
    run(&mut session, &[set(1, Monitor::In)]);
    let on = plan(&session);
    let mut engine = Engine::new(RATE);
    let heard = vec![[1.0; 2]; 1_000];
    let mut out = Vec::new();
    for plan in [&off, &on, &off.clone(), &on.clone()] {
        out.extend(listen(&mut engine, plan, &heard, &[100]));
    }
    let left: Vec<f32> = out.as_chunks::<2>().0.iter().map(|it| it[0]).collect();
    let steepest = left
        .windows(2)
        .map(|it| (it[1] - it[0]).abs())
        .fold(0.0, f32::max);
    assert!(steepest <= 1.01 / RAMP as f32, "{steepest}");
    assert_eq!(
        (left[999], left[1_999], left[2_999], left[3_999]),
        (0.0, 1.0, 0.0, 1.0)
    );
}

/// ストリップもチェーンも、録ったものを鳴らすときと同じに効く。
#[test]
fn the_strip_and_the_chain_of_the_track_apply() {
    let heard = vec![[0.5; 2]; 9_600];
    let level = |commands: &[Command]| {
        let mut session = audio();
        run(&mut session, &[set(1, Monitor::In)]);
        run(&mut session, commands);
        let out = listen(&mut Engine::new(RATE), &plan(&session), &heard, &[256]);
        [out[out.len() - 2], out[out.len() - 1]]
    };
    let mix = |param, value| Command::TrackSetMix {
        track: 1.into(),
        param,
        value,
    };
    assert_eq!(
        level(&[Command::TrackSetMute {
            track: 1.into(),
            muted: true
        }]),
        [0.0; 2]
    );
    assert_eq!(level(&[mix(MixParam::Pan, 1.0)]), [0.0, 0.5]);
    let [quiet, _] = level(&[mix(MixParam::VolumeDb, -20.0)]);
    assert!((quiet - 0.05).abs() < 1e-6, "{quiet}");
    let cut = level(&[
        Command::DeviceInsert {
            track: 1.into(),
            kind: DeviceKind::Eq,
            position: 1,
            chain: None,
        },
        Command::DeviceSetParam {
            track: 1.into(),
            device: 1.into(),
            param: ParamId::EqLowCut,
            value: aoto_core::BandSwitch::Enabled.into(),
        },
    ]);
    assert!(
        cut[0].abs() < 0.01,
        "a low cut takes away a constant: {cut:?}"
    );
}

/// 聞いている音も、グループ・センド・ソロを通る。入力を渡さない書き出しには、どの設定でも、1 ビットも入らない。
#[test]
fn what_is_heard_goes_through_groups_sends_and_solo_but_never_into_an_export() {
    let heard = vec![[0.25; 2]; 2_000];
    let end = |session: &Session| {
        let out = listen(&mut Engine::new(RATE), &plan(session), &heard, &[256]);
        out[3_998]
    };
    let mut session = audio();
    let track = 1.into();
    run(
        &mut session,
        &[
            set(1, Monitor::In),
            Command::GroupAdd {
                name: "Bus".to_owned(),
            },
            Command::ReturnAdd {
                name: "Back".to_owned(),
            },
            Command::AudioTrackAdd {
                name: "Other".to_owned(),
            },
        ],
    );
    assert_eq!(end(&session), 0.25);
    run(
        &mut session,
        &[Command::SendSet {
            track,
            to: 3.into(),
            level_db: 0.0,
        }],
    );
    assert!((end(&session) - 0.5).abs() < 1e-6);
    run(
        &mut session,
        &[
            Command::TrackSetOutput {
                track,
                group: Some(2.into()),
            },
            Command::TrackSetMute {
                track: 2.into(),
                muted: true,
            },
        ],
    );
    assert!(
        (end(&session) - 0.25).abs() < 1e-6,
        "グループを消すと、センドだけ"
    );
    run(
        &mut session,
        &[Command::TrackSetSolo {
            track: 4.into(),
            soloed: true,
        }],
    );
    assert_eq!(end(&session), 0.0, "ほかのトラックのソロで消える");
    let mut out = vec![1.0; 4_000];
    Engine::new(RATE).render(&plan(&session), &mut out);
    assert!(is_silent(&out));
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "入力の音は 32-bit float で届く"
)]
/// `hz` のサイン波を、`input` Hz の入力から `output` Hz の出力へ聞かせたときの大きさ (dB)。出力で表せない高さなら、折り返した音の。
fn converted(hz: f64, input: u32, output: u32) -> f64 {
    let (mut feed, mut ear, _) = monitor(Shape {
        channels: 1,
        first: 0,
        count: 1,
        input_rate: input,
        output_rate: output,
    });
    let (mut sent, mut out) = (0_u32, Vec::new());
    // 10 ms ずつ、2 秒。
    for _ in 0..200 {
        let turn = |n: u32| (hz * f64::from(n) / f64::from(input)).fract() as f32;
        let block = (sent..sent + input / 100).map(|n| (std::f32::consts::TAU * turn(n)).sin());
        let block: Vec<f32> = block.collect();
        sent += input / 100;
        feed.fill(&block, 0);
        let mut heard = vec![[0.0; 2]; output as usize / 100];
        ear.begin(heard.len(), None);
        ear.read(&mut heard);
        out.extend(heard.iter().map(|frame| frame[0]));
    }
    let settled = &out[out.len() / 2..];
    let power = settled.iter().map(|x| x * x).sum::<f64>() / settled.len() as f64;
    10.0 * (2.0 * power).max(1e-20).log10()
}

/// 入力と出力のレートが違うときの、聞こえる帯域の端の落ち込みと、折り返しの大きさ。いまの値を、許すと決めた (#183): 192 kHz から
/// 44.1 kHz で、15 kHz まではそのまま、20 kHz は 5.2 dB 下がり、24 kHz は -55 dB で折り返す。
#[test]
fn the_band_of_a_converted_input_stays_as_it_was_accepted() {
    for (hz, input, output, level, slack) in [
        (1_000.0, 192_000, 44_100, 0.0, 0.05),
        (15_000.0, 192_000, 44_100, 0.0, 0.05),
        (18_000.0, 192_000, 44_100, -0.64, 0.1),
        (20_000.0, 192_000, 44_100, -5.24, 0.1),
        (24_000.0, 192_000, 44_100, -54.6, 1.0),
        (1_000.0, 44_100, 192_000, 0.0, 0.05),
        (20_000.0, 44_100, 192_000, -0.91, 0.1),
    ] {
        let heard = converted(hz, input, output);
        println!("{input} -> {output} Hz, {hz} Hz: {heard:.2} dB");
        assert!(
            (heard - level).abs() <= slack,
            "{input} -> {output}, {hz} Hz: {heard:.2} dB"
        );
    }
    let folded = converted(32_000.0, 192_000, 44_100);
    assert!(folded < -100.0, "{folded:.1} dB");
}
