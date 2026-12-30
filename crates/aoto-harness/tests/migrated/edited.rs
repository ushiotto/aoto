//! 鳴らしながら編集したチェーンの音。エフェクトの種類ごとに、同じ 10 の場面を鳴らす。
//!
//! 音の指紋のプロジェクトは、鳴っているあいだ変わらない。バイパスのつなぎ、並べ替え、挿す・抜く、余韻、動く値は、
//! 「音を飛ばさない」ことを `aoto-engine/tests/devices.rs` が見るが、ビットは見ない。それをここで記録する。

use aoto_core::{
    BandSwitch, ChainPart, Command, DelayMode, DelaySync, Detector, DeviceId, DeviceKind,
    EnvelopeTarget, Filter, Generation, LfoRate, LfoShape, ParamId, ParamValue, Ref, SatShape,
    Session,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;

use super::SAMPLE_RATE;

/// 1 つの段の長さ。つなぎ (5 ms) と、値の動き (長くて 50 ms ほど) が着くまでより長い。
const STEP: usize = 6_000;
/// 前のつなぎが終わらないうちの、次の編集まで。
const HURRY: usize = 100;
/// どの余韻も終わる長さ。
const LONG: usize = 200_000;
/// 調べるデバイスの番号。1 は音源、次は、入れ替えると音の変わる相手 (粗いクラッシャー)。
const DEVICE: usize = 2;

fn run(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

fn set(device: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: device.into(),
        param,
        value: value.into(),
    }
}

fn insert(kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: 1.into(),
        position: DEVICE,
        kind,
        chain: None,
    }
}

fn remove() -> Command {
    Command::DeviceRemove {
        track: 1.into(),
        device: DEVICE.into(),
    }
}

/// `length` 拍のノコギリ波の和音が鳴っている、音源とクラッシャーだけのトラック。
fn playing(length: f64) -> Session {
    let (track, scene) = (1.into(), 1.into());
    let note = |pitch, velocity| Command::NoteAdd {
        track,
        scene: 1.into(),
        pitch,
        start: 0.0,
        length,
        velocity,
    };
    let mut commands = vec![
        Command::TrackAdd {
            name: "Voice".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track,
            scene,
            name: "Clip".to_owned(),
        },
        note(45, 110),
        note(52, 90),
    ];
    commands.extend([remove(), remove(), remove(), remove()]);
    commands.extend([
        insert(DeviceKind::Crush),
        set(DEVICE, ParamId::CrushBits, 6),
        Command::ClipLaunch {
            track,
            scene: 1.into(),
        },
    ]);
    run(&Session::default(), &commands)
}

/// `kind` がはっきり聞こえる値と、鳴らしながら移る先の値と、LFO で揺らす値。
fn knobs(kind: DeviceKind) -> (Vec<Command>, Vec<Command>, ParamId) {
    use ParamId as P;
    let on = |param, value: f32| set(DEVICE, param, value);
    let pick = |param, value: ParamValue| set(DEVICE, param, value);
    match kind {
        DeviceKind::Drive => (
            vec![on(P::DriveDb, 12.0)],
            vec![on(P::DriveDb, 24.0)],
            P::DriveDb,
        ),
        DeviceKind::Crush => (
            vec![set(DEVICE, P::CrushBits, 4), on(P::CrushRateHz, 7_000.0)],
            vec![set(DEVICE, P::CrushBits, 8), on(P::CrushRateHz, 3_000.0)],
            P::CrushRateHz,
        ),
        DeviceKind::Filter => (
            vec![
                pick(P::Filter, Filter::Lowpass.into()),
                on(P::CutoffHz, 600.0),
                on(P::Resonance, 0.8),
            ],
            vec![
                pick(P::Filter, Filter::Highpass.into()),
                on(P::CutoffHz, 1_500.0),
                on(P::Resonance, 0.3),
            ],
            P::CutoffHz,
        ),
        DeviceKind::Gain => (
            vec![on(P::GainDb, 6.0)],
            vec![on(P::GainDb, -9.0)],
            P::GainDb,
        ),
        DeviceKind::Eq => (
            vec![
                pick(P::EqLowCut, BandSwitch::Enabled.into()),
                on(P::EqLowCutHz, 120.0),
                on(P::EqBell1Hz, 400.0),
                on(P::EqBell1Db, 15.0),
                on(P::EqHighShelfDb, -8.0),
            ],
            vec![
                pick(P::EqLowCut, BandSwitch::Disabled.into()),
                on(P::EqBell1Hz, 1_800.0),
                on(P::EqBell1Q, 4.0),
                on(P::EqHighShelfDb, 6.0),
            ],
            P::EqBell1Hz,
        ),
        DeviceKind::Saturator => (
            vec![on(P::SatDriveDb, 18.0), on(P::SatMix, 0.8)],
            vec![
                pick(P::SatShape, SatShape::Diode.into()),
                on(P::SatDriveDb, 6.0),
                on(P::SatMix, 0.4),
            ],
            P::SatDriveDb,
        ),
        DeviceKind::Delay => (
            vec![
                pick(P::DelaySync, DelaySync::Free.into()),
                on(P::DelayTimeMs, 23.0),
                on(P::DelayFeedback, 0.6),
                on(P::DelayMix, 0.6),
            ],
            vec![
                pick(P::DelayMode, DelayMode::PingPong.into()),
                on(P::DelayTimeMs, 31.0),
                on(P::DelayFeedback, 0.3),
            ],
            P::DelayMix,
        ),
        DeviceKind::Reverb => (
            vec![
                on(P::ReverbPreDelayMs, 5.0),
                on(P::ReverbDecayS, 0.6),
                on(P::ReverbMix, 0.7),
            ],
            vec![
                on(P::ReverbSize, 0.2),
                on(P::ReverbDecayS, 1.5),
                on(P::ReverbMix, 0.4),
            ],
            P::ReverbMix,
        ),
        DeviceKind::Chorus => (
            vec![on(P::ChorusDepthMs, 3.0), on(P::ChorusMix, 0.8)],
            vec![on(P::ChorusRateHz, 2.0), on(P::ChorusMix, 0.4)],
            P::ChorusMix,
        ),
        DeviceKind::Compressor => (
            vec![on(P::CompThresholdDb, -30.0), on(P::CompRatio, 6.0)],
            vec![
                pick(P::CompDetector, Detector::Rms.into()),
                on(P::CompThresholdDb, -18.0),
                on(P::CompMakeupDb, 6.0),
            ],
            P::CompThresholdDb,
        ),
        DeviceKind::Limiter => (
            vec![on(P::LimInputDb, 9.0), on(P::LimCeilingDb, -12.0)],
            vec![on(P::LimInputDb, 3.0), on(P::LimCeilingDb, -20.0)],
            P::LimInputDb,
        ),
        DeviceKind::Instrument
        | DeviceKind::Scale
        | DeviceKind::Chord
        | DeviceKind::Arpeggiator => panic!("{kind:?} は音を通さない"),
    }
}

/// `steps` (状態と、鳴らすフレーム数) を、1 つのエンジンで順に鳴らす。
fn heard(steps: &[(&Session, usize)]) -> Vec<f32> {
    let mut engine = Engine::new(SAMPLE_RATE);
    let mut out = Vec::new();
    for (session, frames) in steps {
        let mut block = vec![0.0; frames * 2];
        let (project, runtime) = (session.project(), session.runtime());
        let plan = RenderPlan::new(Generation::FIRST, project, runtime, SAMPLE_RATE);
        engine.render(&plan, &mut block);
        out.append(&mut block);
    }
    out
}

/// どの状態も、[`STEP`] ずつ鳴らす。
fn calmly<'a>(sessions: &[&'a Session]) -> Vec<(&'a Session, usize)> {
    sessions.iter().map(|session| (*session, STEP)).collect()
}

fn id_of(session: &Session) -> DeviceId {
    session.project().tracks[0].devices[DEVICE - 1].id
}

/// (`edited-<種類>/<場面>`, 音)。`edited-none` は、何も挿していないもの。
pub(super) fn cases() -> Vec<(String, Vec<f32>)> {
    let bare = playing(3.5);
    let mut cases = vec![("edited-none/plain".to_owned(), heard(&calmly(&[&bare; 3])))];
    let kinds = DeviceKind::ALL
        .into_iter()
        .filter(|kind| kind.part() == ChainPart::Audio);
    for kind in kinds {
        let (audible, turned, swayed) = knobs(kind);
        let with = |bare: &Session| run(&run(bare, &[insert(kind)]), &audible);
        let on = with(&bare);
        let off = run(
            &on,
            &[Command::DeviceSetBypass {
                track: 1.into(),
                device: DEVICE.into(),
                bypassed: true,
            }],
        );
        let moved = run(
            &on,
            &[Command::DeviceMove {
                track: 1.into(),
                device: DEVICE.into(),
                position: DEVICE + 1,
                chain: None,
            }],
        );
        let gone = run(&on, &[remove()]);
        let short = with(&playing(0.1));
        let later = run(&on, &turned);
        let sway = [
            Command::LfoAdd {
                track: 1.into(),
                shape: LfoShape::Sine,
                rate: LfoRate::Hz(7.0),
            },
            Command::LfoSetDepth {
                track: 1.into(),
                lfo: 1.into(),
                target: EnvelopeTarget::DeviceParam {
                    device: Ref::Id { id: id_of(&on) },
                    param: swayed,
                },
                depth: 0.2,
            },
        ];
        let swaying = run(&on, &sway);
        let name = format!("{kind:?}").to_lowercase();
        let stopped = run(&on, &[Command::TrackStop { track: 1.into() }]);
        let again = run(
            &stopped,
            &[Command::ClipLaunch {
                track: 1.into(),
                scene: 1.into(),
            }],
        );
        // 前のつなぎ (5 ms) が終わらないうちの編集。遅れのあるデバイスも、そのあいだに挿す。
        let later_still = run(&moved, &[insert(DeviceKind::Saturator)]);
        let hurried = [
            &on,
            &moved,
            &on,
            &later_still,
            &gone,
            &on,
            &later_still,
            &moved,
        ];
        let scenes: [(&str, &[&Session]); 8] = [
            ("plain", &[&on, &on, &on]),
            ("bypassed", &[&on, &off, &on]),
            ("moved", &[&on, &moved, &on]),
            ("inserted", &[&bare, &on, &on]),
            ("removed", &[&on, &gone, &gone]),
            ("tail", &[&short, &short, &short]),
            ("turned", &[&on, &later, &on]),
            ("swayed", &[&swaying, &swaying, &swaying]),
        ];
        let mut scenes = scenes.map(|(scene, steps)| (scene, calmly(steps))).to_vec();
        let mut hurry = vec![(&on, STEP)];
        hurry.extend(hurried.map(|session| (session, HURRY)));
        hurry.push((&on, STEP));
        scenes.push(("hurried", hurry));
        // 余韻のあるうちに鳴らし直し、余韻が終わってから、もう 1 度。
        let relaunched = [
            (&on, STEP),
            (&stopped, 900),
            (&again, STEP),
            (&stopped, LONG),
            (&again, STEP),
        ];
        scenes.push(("relaunched", relaunched.into()));
        cases.extend(
            scenes
                .iter()
                .map(|(scene, steps)| (format!("edited-{name}/{scene}"), heard(steps))),
        );
    }
    cases
}
