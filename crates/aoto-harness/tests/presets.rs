//! プリセットの音。保存したチェーンを当て直すと、前と 1 ビットも違わない音が出ることと、
//! aoto に入っているプリセットが、鳴り、壊れた値を出さないこと。

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use aoto_app::{gather, App, LibraryHome, SAMPLE_BUDGET_BYTES};
use aoto_core::strategies::{param_value, rack, RackSeed};
use aoto_core::{
    Automation, ChainPart, Command, Device, DeviceKind, EnvelopeTargetRef, HostRef, Instrument,
    LfoRate, LfoShape, MixParam, ParamHome, ParamId, ParamValue, Project, Rack, RackPlan, Session,
};
use aoto_engine::{render_blocks, Export};
use aoto_ipc::{Expected, PresetState, Request, View};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;

const SAMPLE_RATE: u32 = 48_000;
/// どのトラックにもクリップがあるシーン。
const SCENE: usize = 3;
/// 音程のあるクリップが並ぶトラック。
const TRACK: usize = 2;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoto-preset-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        Self(dir)
    }

    /// デモのプロジェクトを開いたアプリ。ライブラリは、このフォルダの中。
    fn app(&self, recovery: &str) -> App {
        App::with_recovery(Session::demo(), &self.0.join(recovery), |_| {})
            .with_library(Ok(LibraryHome::at(self.0.join("library"))))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

fn dispatch(app: &mut App, command: Command) -> View {
    run(app, &Request::dispatch(command))
}

fn save(name: &str, track: HostRef) -> Request {
    Request::PresetSave {
        name: name.to_owned(),
        track,
        device: None,
        rack: None,
        overwrite: None,
        expected: Expected::NOTHING,
    }
}

fn load(name: &str, track: HostRef) -> Request {
    Request::PresetLoad {
        name: name.to_owned(),
        track,
        position: None,
        replaces: None,
        expected: Expected::NOTHING,
        chain: None,
        replaces_rack: None,
    }
}

/// いまのプロジェクトの `SCENE` を、頭から `frames` フレーム書き出す。
fn heard(app: &mut App, frames: usize) -> Vec<f32> {
    let view = run(app, &Request::Show);
    let mut session = app.document().session().clone();
    let scene = SCENE.into();
    session
        .dispatch(&Command::SceneLaunch { scene })
        .expect("launch");
    let sounds = gather(
        &view.project,
        view.asset_folder.as_deref().map(Path::new),
        SAMPLE_BUDGET_BYTES,
    );
    let export = Export {
        samples: sounds.samples(),
        ..Export::PLAIN
    };
    let mut out = Vec::new();
    let runtime = session.runtime();
    let Ok(_) = render_blocks(
        &view.project,
        runtime,
        SAMPLE_RATE,
        frames,
        export,
        |block| {
            out.extend_from_slice(block);
            Ok::<_, std::convert::Infallible>(())
        },
    );
    out
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|x| x.to_bits()).collect()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak: f32, x| peak.max(x.abs()))
}

/// `TRACK` に、エフェクトを挿していない音源だけを残す。
fn bare(app: &mut App) {
    let devices = app.document().session().project().tracks[TRACK - 1]
        .devices
        .clone();
    for device in devices {
        if device.kind() != DeviceKind::Instrument {
            let device = device.id.into();
            let track = TRACK.into();
            dispatch(app, Command::DeviceRemove { track, device });
        }
    }
}

/// 種類と、その設定値。
fn device() -> impl Strategy<Value = (DeviceKind, Vec<ParamValue>)> {
    prop::sample::select(DeviceKind::ALL.to_vec()).prop_flat_map(|kind| {
        let values: Vec<_> = kind
            .params()
            .iter()
            .map(|param| param_value(*param))
            .collect();
        (Just(kind), values)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn a_loaded_chain_renders_bit_for_bit_like_the_one_it_was_saved_from(
        chain in prop::collection::vec(device(), 1..6),
    ) {
        let folder = Folder::new();
        let mut app = folder.app("recovery");
        bare(&mut app);
        for (kind, values) in chain {
            let track = HostRef::from(TRACK);
            let position = {
                let devices = &app.document().session().project().tracks[TRACK - 1].devices;
                let at = |part| devices.iter().position(|own| own.kind().part() == part);
                match kind.part() {
                    ChainPart::Notes => 1,
                    ChainPart::Instrument => at(ChainPart::Instrument).expect("instrument") + 1,
                    ChainPart::Audio => devices.len() + 1,
                }
            };
            if kind != DeviceKind::Instrument {
                dispatch(&mut app, Command::DeviceInsert { track, position, kind, chain: None });
            }
            for (param, value) in kind.params().iter().zip(values) {
                // ドラムは、まだプリセットに入らない (保存は断られる: `aoto-app/tests/presets.rs`)。
                if value == ParamValue::Instrument(Instrument::Drums) {
                    continue;
                }
                // 範囲の外の値は断られる。
                let _ = app.execute(&Request::dispatch(Command::DeviceSetParam {
                    track,
                    device: position.into(),
                    param: *param,
                    value,
                }));
            }
        }
        let before = heard(&mut app, 24_000);
        run(&mut app, &save("chain", TRACK.into()));
        // 別のチェーンにしてから、戻す。
        run(&mut app, &load("factory:Acid Saw", TRACK.into()));
        run(&mut app, &load("chain", TRACK.into()));
        let after = heard(&mut app, 24_000);
        prop_assert!(bits(&before) == bits(&after));
    }
}

/// エフェクトだけのチェーンに、でたらめなラックを `seeds` の分だけ試しに置いたもの。`TRACK` とマスターのどちらにも。
fn racked(effects: &[(DeviceKind, Vec<ParamValue>)], seeds: &[RackSeed]) -> Session {
    let mut session = Session::demo();
    let tracks = session.project().tracks.len();
    let own = session.project().tracks[TRACK - 1].devices.clone();
    for device in own
        .iter()
        .filter(|own| own.kind() != DeviceKind::Instrument)
    {
        let (track, device) = (TRACK.into(), device.id.into());
        let gone = Command::DeviceRemove { track, device };
        session.dispatch(&gone).expect("remove");
    }
    for (track, before) in [(HostRef::from(TRACK), 1), (HostRef::Master, 0)] {
        for (at, (kind, values)) in effects.iter().enumerate() {
            let (kind, position) = (*kind, before + at + 1);
            let insert = Command::DeviceInsert {
                track,
                position,
                kind,
                chain: None,
            };
            session.dispatch(&insert).expect("insert");
            for (param, value) in kind.params().iter().zip(values) {
                // 範囲の外の値は断られる。
                let _ = session.dispatch(&Command::DeviceSetParam {
                    track,
                    device: position.into(),
                    param: *param,
                    value: *value,
                });
            }
        }
    }
    for seed in seeds {
        for host in [TRACK - 1, tracks] {
            // 並びに合わないものは断られる。
            let _ = seed.clone().on(host).place(&mut session);
        }
    }
    session
}

/// 並びと表の、ID を除いた姿。
fn chain(
    project: &Project,
    track: HostRef,
) -> (Vec<(bool, aoto_core::DeviceSettings)>, Vec<RackPlan>) {
    let look = |devices: &[Device], racks: &[Rack]| {
        let own = devices.iter().map(|own| (own.bypassed, own.settings));
        (own.collect(), RackPlan::of(devices, racks))
    };
    if track == HostRef::Master {
        return look(&project.master.devices, &project.master.racks);
    }
    let own = &project.tracks[TRACK - 1];
    look(&own.devices, &own.racks)
}

fn effect() -> impl Strategy<Value = (DeviceKind, Vec<ParamValue>)> {
    device().prop_filter("an effect", |(kind, _)| kind.part() == ChainPart::Audio)
}

/// ラックのマクロの先の数と、そのうち、マクロの置くところとずれているもの、逆向きのもの。
fn turned(project: &Project) -> [usize; 3] {
    let tracks = project.tracks.iter().map(|own| (&own.devices, &own.racks));
    let hosts = tracks.chain([(&project.master.devices, &project.master.racks)]);
    let mut met = [0; 3];
    for (devices, racks) in hosts {
        for own in racks.iter().flat_map(|own| &own.macros) {
            for aim in &own.targets {
                let device = devices.iter().find(|own| own.id == aim.device);
                let now = device.and_then(|own| own.settings.get(aim.param));
                let off = now != Some(ParamValue::Number(aim.at(own.value)));
                let counted = [true, off, aim.from > aim.to];
                for (count, own) in met.iter_mut().zip(counted) {
                    *count += usize::from(own);
                }
            }
        }
    }
    met
}

/// ラックごと別のプロジェクトに当てて、表も音も同じ。マスターも。マクロも、先とずれたまま。
#[test]
fn racks_loaded_into_another_project_render_bit_for_bit_the_same() {
    let cases = (
        prop::collection::vec(effect(), 2..7),
        prop::collection::vec(rack(), 1..12),
    );
    let met = std::cell::Cell::new([0; 3]);
    let mut runner = TestRunner::new(ProptestConfig::with_cases(24));
    let done = runner.run(&cases, |(effects, seeds)| {
        let folder = Folder::new();
        let library = || Ok(LibraryHome::at(folder.0.join("library")));
        let session = racked(&effects, &seeds);
        let own = turned(session.project());
        let mut app =
            App::with_recovery(session, &folder.0.join("first"), |_| {}).with_library(library());
        let hosts = [("track", HostRef::from(TRACK)), ("master", HostRef::Master)];
        for (name, host) in hosts {
            run(&mut app, &save(name, host));
        }
        let mut other = folder.app("second");
        for (name, host) in hosts {
            run(&mut other, &load(name, host));
            let now = chain(other.document().session().project(), host);
            prop_assert_eq!(now, chain(app.document().session().project(), host));
        }
        prop_assert!(bits(&heard(&mut app, 24_000)) == bits(&heard(&mut other, 24_000)));
        let mut all = met.get();
        for (all, own) in all.iter_mut().zip(own) {
            *all += own;
        }
        met.set(all);
        Ok(())
    });
    done.unwrap_or_else(|error| panic!("{error}"));
    println!("targets, off, reversed = {:?}", met.get());
    assert!(met.get().iter().all(|count| *count > 0), "{:?}", met.get());
}

/// `TRACK` のラック 1 を動かす LFO を 1 つ足す。パンも一緒に動かす。中に線の引けるつまみがなければ、パンだけ。
fn sway(session: &mut Session, param: usize) {
    let own = &session.project().tracks[TRACK - 1];
    let inside: Vec<_> = own.racks[0].devices().collect();
    let held = own.devices.iter().filter(|own| inside.contains(&own.id));
    let linear = held.flat_map(|own| {
        let params = own.kind().params().iter();
        let params = params.filter(|own| own.descriptor().automation == Automation::Linear);
        params.map(|param| EnvelopeTargetRef::DeviceParam {
            device: own.id.into(),
            param: *param,
        })
    });
    let linear: Vec<_> = linear.collect();
    let track = TRACK.into();
    let (shape, rate) = (LfoShape::Triangle, LfoRate::Hz(7.0));
    let pan = EnvelopeTargetRef::TrackMix {
        param: MixParam::Pan,
    };
    let targets = linear.get(param % linear.len().max(1)).copied();
    let mut commands = vec![Command::LfoAdd { track, shape, rate }];
    commands.extend(
        [pan]
            .into_iter()
            .chain(targets)
            .map(|target| Command::LfoSetDepth {
                track,
                lfo: 1.into(),
                target,
                depth: 0.5,
            }),
    );
    for command in commands {
        session.dispatch(&command).expect("an LFO");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// ラックを 1 つずつ保存して、それ自身と入れ替えると、ID だけが新しくなり、音は 1 ビットも変わらない。別のものと入れ替えてから戻しても同じ。
    #[test]
    fn a_rack_put_back_from_its_preset_renders_bit_for_bit_the_same(
        effects in prop::collection::vec(effect(), 2..7),
        seeds in prop::collection::vec(rack(), 1..12),
        param in 0_usize..64,
    ) {
        let mut session = racked(&effects, &seeds);
        let found = |session: &Session| session.project().tracks[TRACK - 1].racks.len();
        if found(&session) == 0 {
            // どの種も置けなかった。
            RackSeed::of(TRACK - 1, 0, &[1, 1]).place(&mut session).expect("a rack");
        }
        sway(&mut session, param);
        let racks = found(&session);
        let folder = Folder::new();
        let library = || Ok(LibraryHome::at(folder.0.join("library")));
        let mut app = App::with_recovery(session, &folder.0.join("first"), |_| {})
            .with_library(library());
        let track = HostRef::from(TRACK);
        let before = heard(&mut app, 24_000);
        let looks = chain(app.document().session().project(), track);
        let old = app.document().session().project().tracks[TRACK - 1].racks.clone();
        for rack in 1..=racks {
            let mut request = save(&format!("rack {rack}"), track);
            if let Request::PresetSave { rack: own, .. } = &mut request {
                *own = Some(rack.into());
            }
            run(&mut app, &request);
        }
        let put = |name: usize, place: usize| {
            let mut request = load(&format!("rack {name}"), track);
            if let Request::PresetLoad { replaces_rack, .. } = &mut request {
                *replaces_rack = Some(place.into());
            }
            request
        };
        for rack in 1..=racks {
            // となりのラックは大きすぎて入らないことがある。そのときは、何も変わらない。
            let _ = app.execute(&put(rack % racks + 1, rack));
            run(&mut app, &put(rack, rack));
        }
        let project = app.document().session().project().clone();
        prop_assert_eq!(chain(&project, track), looks);
        let now = &project.tracks[TRACK - 1].racks;
        prop_assert!(now.iter().all(|own| old.iter().all(|old| old.id != own.id)));
        prop_assert!(bits(&heard(&mut app, 24_000)) == bits(&before));
    }
}

/// 16 bit モノラル 48 kHz、0.25 秒ののこぎり波。
fn wav() -> Vec<u8> {
    let frames = 12_000_u16;
    let size = u32::from(frames) * 2;
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend(SAMPLE_RATE.to_le_bytes());
    out.extend((SAMPLE_RATE * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend((0..frames).flat_map(|i| (i % 200 * 100).to_le_bytes()));
    out
}

/// サンプラーの音は、もとの音声ファイルがなくなっても、別のプロジェクトで同じに鳴る。
#[test]
fn a_sampler_preset_sounds_the_same_in_another_project() {
    let folder = Folder::new();
    let mut first = folder.app("first");
    let silent = heard(&mut first, 24_000);
    let path = folder.0.join("tone.wav");
    std::fs::write(&path, wav()).expect("wav");
    run(
        &mut first,
        &Request::AssetImport {
            path: path.clone(),
            into: None,
            seen: None,
            expected: Expected::NOTHING,
        },
    );
    let (track, asset) = (TRACK.into(), 1.into());
    dispatch(&mut first, Command::TrackSetSample { track, asset });
    let before = heard(&mut first, 24_000);
    assert_ne!(bits(&silent), bits(&before), "the sample is heard");
    run(&mut first, &save("sampled", TRACK.into()));
    std::fs::remove_file(&path).expect("remove");
    drop(first);
    std::fs::remove_dir_all(folder.0.join("first")).expect("remove");

    let mut second = folder.app("second");
    run(&mut second, &load("sampled", TRACK.into()));
    assert_eq!(bits(&heard(&mut second, 24_000)), bits(&before));
}

/// キットも同じ。シーンのクリップのノートごとに、値の違うパッドを置く。
#[test]
fn a_kit_sounds_the_same_in_another_project() {
    let folder = Folder::new();
    let mut first = folder.app("first");
    let path = folder.0.join("tone.wav");
    std::fs::write(&path, wav()).expect("wav");
    let import = Request::AssetImport {
        path: path.clone(),
        into: None,
        seen: None,
        expected: Expected::NOTHING,
    };
    run(&mut first, &import);
    let keys = [36, 38, 42];
    let play = |app: &mut App| {
        for (at, pitch) in (0_u8..).zip(keys) {
            let (track, scene) = (TRACK.into(), SCENE.into());
            let note = Command::NoteAdd {
                track,
                scene,
                pitch,
                start: f64::from(at) * 0.25,
                length: 0.2,
                velocity: 100,
            };
            dispatch(app, note);
        }
    };
    play(&mut first);
    for (number, note) in (1_u8..).zip(keys) {
        let (track, pad) = (TRACK.into(), usize::from(number).into());
        let (asset, low, high) = (Some(1.into()), None, None);
        dispatch(
            &mut first,
            Command::PadAdd {
                track,
                note,
                asset,
                low,
                high,
                name: None,
            },
        );
        for (param, value) in [
            (ParamId::SmpStart, f32::from(number) * 0.05),
            (ParamId::SmpGainDb, -f32::from(number)),
            (ParamId::PadPan, 0.1 * f32::from(number)),
        ] {
            let set = Command::DeviceSetParam {
                track: track.into(),
                device: ParamHome::Pad { pad },
                param,
                value: ParamValue::Number(value),
            };
            dispatch(&mut first, set);
        }
    }
    let before = heard(&mut first, 48_000);
    run(&mut first, &save("kit", TRACK.into()));
    std::fs::remove_file(&path).expect("remove");
    drop(first);
    std::fs::remove_dir_all(folder.0.join("first")).expect("remove");

    let mut second = folder.app("second");
    play(&mut second);
    assert_ne!(bits(&heard(&mut second, 48_000)), bits(&before));
    run(&mut second, &load("kit", TRACK.into()));
    assert_eq!(bits(&heard(&mut second, 48_000)), bits(&before));
}

/// aoto に入っているプリセットは、どれも鳴り、値が壊れず、度を越して大きくない。
#[test]
fn every_factory_preset_sounds_and_stays_in_bounds() {
    let folder = Folder::new();
    let list = run(&mut folder.app("list"), &Request::PresetList);
    let presets = list.presets.expect("a report").presets.expect("a list");
    assert!((1..=12).contains(&presets.len()));
    for preset in presets {
        assert_eq!(preset.state, PresetState::Ready, "{}", preset.name);
        let mut app = folder.app(&preset.name);
        for track in 1..=6 {
            let muted = track != TRACK;
            let track = track.into();
            dispatch(&mut app, Command::TrackSetMute { track, muted });
        }
        bare(&mut app);
        let dry = heard(&mut app, 96_000);
        run(&mut app, &load(&preset.name, TRACK.into()));
        let wet = heard(&mut app, 96_000);
        assert!(wet.iter().all(|x| x.is_finite()), "{}", preset.name);
        let peak = peak(&wet);
        assert!((0.01..=2.0).contains(&peak), "{}: {peak}", preset.name);
        assert_ne!(bits(&dry), bits(&wet), "{} changes nothing", preset.name);
    }
    assert!(
        !folder.0.join("library").exists(),
        "loading them makes no folder"
    );
}
