//! 検査と計測に使う、決まったプロジェクト。音の指紋 (`tests/golden_audio.rs`) と
//! 性能の計測 ([`crate::bench`]) が同じものを使う。

use std::cell::Cell;
use std::io::{BufReader, Read};

use aoto_core::{
    AnalogFilter, AnalogWave, ArpStyle, BandSwitch, ChainPlace, ClipParam, ClipRef, Command,
    CommandError, DelayMode, DelaySync, Detector, DeviceId, DeviceKind, DeviceSettings, Distortion,
    EnvelopePoint, EnvelopeTarget, Filter, FollowDeed, FollowUnit, Host, HostRef, Instrument,
    InvalidProject, LaunchQuantize, LfoRate, LfoShape, LineHome, MixParam, ParamHome, ParamId,
    ParamValue, PointShape, RackChainRef, RackRef, Ref, SampleMode, SatShape, ScaleRoot, ScaleType,
    Scaling, Session, SongPosition, Strip, WaveTable, MAX_CHAINS_PER_RACK, MAX_DEVICES_PER_TRACK,
    MAX_ENVELOPES_PER_CLIP, MAX_GROUP_DEPTH, MAX_NOTES_PER_CLIP, MAX_PLACEMENTS,
    MAX_RACKS_PER_HOST, MAX_RETURNS, MAX_TRACKS,
};
use aoto_engine::plan::Crowded;

use aoto_engine::voices::VOICES_PER_TRACK;

use crate::sounds::Sound;

mod synths;

pub use synths::{all_voices_synthesized, Synth};

/// 決まったプロジェクトを組み立てられなかった。コマンドや値の範囲が変わったときに起きる。
#[derive(Debug, Clone, PartialEq)]
pub enum BuildError {
    Command {
        command: Box<Command>,
        source: CommandError,
    },
    Invalid(InvalidProject),
    /// 組み立てた JSON が [`Session`] として読めなかった。プロジェクトの項目が変わったときに起きる。
    Json(String),
    /// 長い履歴が多すぎて、計画を作れなかった。
    Crowded(Crowded),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Command { command, source } => write!(f, "{command:?}: {source}"),
            Self::Invalid(source) => write!(f, "{source}"),
            Self::Crowded(source) => write!(f, "{source}"),
            Self::Json(message) => write!(f, "the stress project is not a session: {message}"),
        }
    }
}

impl std::error::Error for BuildError {}

fn session(mut session: Session, commands: &[Command]) -> Result<Session, BuildError> {
    for command in commands {
        session
            .dispatch(command)
            .map_err(|source| BuildError::Command {
                command: Box::new(command.clone()),
                source,
            })?;
    }
    Ok(session)
}

/// 1 トラックに 2 拍のノートを 1 つ置いて鳴らす (120 BPM なので 1 秒鳴って 1 秒休む)。
fn solo(instrument: Instrument, pitch: u8, shape: &[Command]) -> Result<Session, BuildError> {
    let mut commands = vec![
        Command::TrackAdd {
            name: "Solo".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "One".to_owned(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch,
            start: 0.0,
            length: 2.0,
            velocity: 127,
        },
        Command::tune(1, ParamId::Instrument, instrument),
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
    ];
    commands.extend_from_slice(shape);
    session(Session::default(), &commands)
}

/// 音の指紋を取るプロジェクト (を持つセッション)。音に関わる機能を足したら、それを通るものをここに足す。
///
/// # Errors
///
/// コマンドが断ったとき (コマンドや値の範囲を変えたら、ここも合わせる)。
pub fn golden() -> Result<Vec<(&'static str, Session)>, BuildError> {
    Ok(vec![
        (
            "demo_drop",
            session(Session::demo(), &[Command::SceneLaunch { scene: 3.into() }])?,
        ),
        (
            "demo_shaped",
            session(
                Session::demo(),
                &[
                    Command::SceneLaunch { scene: 3.into() },
                    Command::tune(1, ParamId::DriveDb, 18.0),
                    Command::tune(1, ParamId::Distortion, Distortion::Clip),
                    Command::tune(2, ParamId::CrushBits, 4),
                    Command::tune(2, ParamId::CrushRateHz, 6000.0),
                    Command::tune(3, ParamId::Filter, Filter::Lowpass),
                    Command::tune(3, ParamId::CutoffHz, 900.0),
                    Command::tune(3, ParamId::Resonance, 0.9),
                    Command::tune(5, ParamId::Filter, Filter::Highpass),
                    Command::tune(5, ParamId::CrushRateHz, 11025.0),
                    Command::tune(2, ParamId::GainDb, 12.0),
                    Command::TempoSet { bpm: 140.0 },
                ],
            )?,
        ),
        ("solo_saw", solo(Instrument::Saw, 45, &[])?),
        ("solo_kick", solo(Instrument::Kick, 33, &[])?),
        ("solo_hat", solo(Instrument::Hat, 60, &[])?),
        (
            "solo_saw_fold_bandpass",
            solo(
                Instrument::Saw,
                33,
                &[
                    Command::tune(1, ParamId::DriveDb, 30.0),
                    Command::tune(1, ParamId::Filter, Filter::Bandpass),
                    Command::tune(1, ParamId::CutoffHz, 1200.0),
                    Command::tune(1, ParamId::Resonance, 1.0),
                    Command::tune(1, ParamId::GainDb, 18.0),
                ],
            )?,
        ),
        (
            "solo_fm",
            solo(
                Instrument::Fm,
                36,
                &[
                    Command::tune(1, ParamId::FmRatio, 1.41),
                    Command::tune(1, ParamId::FmIndex, 12.0),
                    Command::tune(1, ParamId::FmDecayMs, 300.0),
                    Command::tune(1, ParamId::FmSustain, 0.2),
                    Command::tune(1, ParamId::SmpReleaseMs, 80.0),
                ],
            )?,
        ),
        (
            "solo_wavetable",
            solo(
                Instrument::Wavetable,
                36,
                &[
                    Command::tune(1, ParamId::WtTable, WaveTable::Sync),
                    Command::tune(1, ParamId::WtPosition, 0.1),
                    Command::tune(1, ParamId::WtWarp, 0.3),
                    Command::tune(1, ParamId::WtAmount, 0.8),
                    Command::tune(1, ParamId::WtDecayMs, 300.0),
                    Command::tune(1, ParamId::WtSustain, 0.2),
                    Command::tune(1, ParamId::SmpReleaseMs, 80.0),
                ],
            )?,
        ),
        (
            "solo_analog",
            solo(
                Instrument::Analog,
                36,
                &[
                    Command::tune(1, ParamId::AnWave2, AnalogWave::Pulse),
                    Command::tune(1, ParamId::AnWidth, 0.3),
                    Command::tune(1, ParamId::AnSemi2, -12.0),
                    Command::tune(1, ParamId::AnSub, 0.4),
                    Command::tune(1, ParamId::AnNoise, 0.1),
                    Command::tune(1, ParamId::AnFilter, AnalogFilter::Ladder),
                    Command::tune(1, ParamId::AnCutoffHz, 200.0),
                    Command::tune(1, ParamId::AnResonance, 0.6),
                    Command::tune(1, ParamId::AnDriveDb, 12.0),
                    Command::tune(1, ParamId::AnAmount, 48.0),
                    Command::tune(1, ParamId::AnDecayMs, 300.0),
                    Command::tune(1, ParamId::AnSustain, 0.2),
                    Command::tune(1, ParamId::SmpReleaseMs, 80.0),
                ],
            )?,
        ),
        ("demo_eq_saturator", equalized_and_saturated()?),
        ("demo_delay_reverb", echoing()?),
        ("demo_chorus", swaying()?),
        ("demo_compressor_limiter", ducked()?),
        ("demo_note_devices", arpeggiated()?),
        ("demo_master_chain", mastered()?),
        ("demo_envelopes", enveloped()?),
        ("demo_racks", racked()?),
        ("sampler_riff", sampled()?),
        ("drum_kit", drummed()?),
        ("drum_exits", drummed_apart()?),
        ("choked_hats", choked()?),
        ("audio_loops", looped()?),
        ("audio_warped", warped()?),
    ])
}

/// ラック 1 つ: 持ち主 (最後のトラックの次がマスター)、並びの何番めのデバイスから (0 始まり) か、チェーンごとのデバイスの数・音量・ミュート。
type RackShape<'a> = (usize, usize, &'a [(usize, f32, bool)]);

/// `session` のプロジェクトに `racks` を置いたもの。起動は残らないので、置いてから起動する。
///
/// デバイスの並びは、変わらない。
///
/// # Errors
///
/// コマンドが断ったとき。
fn with_racks(session: Session, racks: &[RackShape<'_>]) -> Result<Session, BuildError> {
    let tracks = session.project().tracks.len();
    let mut commands = Vec::new();
    for (at, (host, first, chains)) in racks.iter().enumerate() {
        let track: HostRef = if *host < tracks {
            (host + 1).into()
        } else {
            Host::Master
        };
        let before = racks.iter().take(at).filter(|(own, ..)| own == host);
        let rack = RackRef::from(before.count() + 1);
        let count: usize = chains.iter().map(|(count, ..)| count).sum();
        // ぜんぶを 1 本に入れてから、うしろのチェーンのものから順に、場所はそのままで移す。
        let mut last = first + count;
        commands.push(Command::RackGroup {
            track,
            first: (first + 1).into(),
            last: last.into(),
        });
        commands.extend(chains.iter().skip(1).map(|_| Command::RackChainAdd {
            track,
            rack,
            name: None,
        }));
        for (chain, (count, gain_db, muted)) in chains.iter().enumerate().rev() {
            let chain = RackChainRef::from(chain + 1);
            for position in (last - count + 1..=last).rev() {
                commands.push(Command::DeviceMove {
                    track,
                    device: position.into(),
                    position,
                    chain: Some(ChainPlace::Within { rack, chain }),
                });
            }
            last -= count;
            let (gain_db, muted) = (*gain_db, *muted);
            commands.push(Command::RackChainSetGain {
                track,
                rack,
                chain,
                gain_db,
            });
            commands.push(Command::RackChainSetMute {
                track,
                rack,
                chain,
                muted,
            });
        }
    }
    self::session(session, &commands)
}

/// 並列の道のあるデモのドロップ: 遅れの違う道 (サチュレーター・歪み・素通し) のラックのうしろに、もう 1 つのラック。マスターにも、
/// リバーブと圧縮を混ぜるラックと、ミュートしたまま時刻だけを決めるリミッターの道、合流のうしろのリミッター。
fn racked() -> Result<Session, BuildError> {
    let mut commands = vec![
        Command::tune(2, ParamId::DriveDb, 12.0),
        Command::tune(2, ParamId::CrushBits, 5),
        Command::tune(2, ParamId::Filter, Filter::Lowpass),
        Command::tune(2, ParamId::CutoffHz, 1_200.0),
        // はじめの並びの値を決めてから、挿す (`tune` は、はじめの並びの番号を使う)。
        Command::DeviceInsert {
            track: 2.into(),
            position: 2,
            kind: DeviceKind::Saturator,
            chain: None,
        },
        Command::DeviceSetParam {
            track: 2.into(),
            device: 2.into(),
            param: ParamId::SatDriveDb,
            value: 18.0.into(),
        },
    ];
    commands.extend(on_master(
        [
            DeviceKind::Reverb,
            DeviceKind::Compressor,
            DeviceKind::Limiter,
        ],
        &[
            (1, ParamId::ReverbMix, 1.0),
            (2, ParamId::CompThresholdDb, -30.0),
            (3, ParamId::LimInputDb, 6.0),
        ],
    ));
    commands.push(Command::DeviceInsert {
        track: Host::Master,
        position: 4,
        kind: DeviceKind::Limiter,
        chain: None,
    });
    let demo = session(Session::demo(), &commands)?;
    let master = demo.project().tracks.len();
    let racks: [RackShape<'_>; 3] = [
        (
            1,
            1,
            &[(1, -3.0, false), (1, -9.0, false), (0, -6.0, false)],
        ),
        (1, 3, &[(1, 0.0, false), (1, -4.0, false)]),
        (
            master,
            0,
            &[(1, -12.0, false), (1, 0.0, false), (1, 0.0, true)],
        ),
    ];
    let racked = with_racks(demo, &racks)?;
    session(racked, &[Command::SceneLaunch { scene: 3.into() }])
}

/// `to` を `points` で動かすエンベロープ。
fn envelope(
    track: usize,
    scene: impl Into<ClipRef>,
    to: &str,
    points: &str,
) -> Result<Command, BuildError> {
    let bad = |error: &dyn std::fmt::Display| BuildError::Json(format!("{to} {points}: {error}"));
    let points = points.split_whitespace().map(str::parse);
    Ok(Command::EnvelopeSet {
        track: track.into(),
        scene: LineHome::Clip(scene.into()),
        target: to.parse().map_err(|error| bad(&error))?,
        points: points
            .collect::<Result<_, _>>()
            .map_err(|error| bad(&error))?,
    })
}

/// デモのドロップの、クリップの中で値を動かしたもの: 遅れのあるサチュレーターのうしろのフィルターとフェーダー、リターンへのセンド、
/// 段で変わるビット数とフィルターの種類、EQ のゲイン、パン。
fn enveloped() -> Result<Session, BuildError> {
    let insert = |track, position, kind| Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    };
    let demo = Session::demo();
    let space = demo.project().tracks.len() + 1;
    let send = format!("send_level/{space}");
    let mut commands = vec![
        Command::SceneLaunch { scene: 3.into() },
        Command::ReturnAdd {
            name: "Space".to_owned(),
        },
        insert(space.into(), 1, DeviceKind::Reverb),
        insert(2.into(), 2, DeviceKind::Saturator),
        insert(3.into(), 6, DeviceKind::Eq),
        Command::SendSet {
            track: 2.into(),
            to: space.into(),
            level_db: -60.0,
        },
    ];
    for (track, to, points) in [
        (1, "device_param/2/drive_db", "0:0 2:18 4:0"),
        (2, "device_param/5/filter", "0:lowpass:hold 3:bandpass:hold"),
        (
            2,
            "device_param/5/cutoff_hz",
            "0:200 1:6000 1.5:300:hold 2:1200 4:200",
        ),
        (2, "track_mix/volume_db", "0:0 1.75:-6:hold 2:0"),
        (2, send.as_str(), "0:-60 2:-6:hold 3.5:-60:hold"),
        (
            3,
            "device_param/3/crush_bits",
            "0:16:hold 1:5:hold 1.5:16:hold",
        ),
        (3, "device_param/6/eq_bell1_db", "0:-12 2:12"),
        (3, "track_mix/pan", "0:-1 1:1 2:-1"),
        (5, "track_mix/volume_db", "0:-12 4:0"),
    ] {
        commands.push(envelope(track, 3, to, points)?);
    }
    session(demo, &commands)
}

/// デモのドロップに、EQ とサチュレーターを挿したもの。EQ のバンドも、サチュレーターの形も、どれも 1 度は通る。
/// 最後のトラックのサチュレーターは、バイパスしてある (遅れだけが残る)。
fn equalized_and_saturated() -> Result<Session, BuildError> {
    let mut commands = vec![Command::SceneLaunch { scene: 3.into() }];
    let settings: [(SatShape, f32, f32, f32, f32); 4] = [
        (SatShape::Hard, 24.0, -6.0, 1.0, 60.0),
        (SatShape::Diode, 18.0, -3.0, 0.8, 220.0),
        (SatShape::Sine, 15.0, -3.0, 0.6, 400.0),
        (SatShape::Tanh, 30.0, -6.0, 1.0, 900.0),
    ];
    for (track, (shape, drive, output, mix, bell_hz)) in (1..).zip(settings) {
        for kind in [DeviceKind::Saturator, DeviceKind::Eq] {
            commands.push(Command::DeviceInsert {
                track: track.into(),
                position: 2,
                kind,
                chain: None,
            });
        }
        let values: [(usize, ParamId, ParamValue); 16] = [
            (2, ParamId::EqLowCut, BandSwitch::Enabled.into()),
            (2, ParamId::EqLowCutHz, (bell_hz / 2.0).into()),
            (2, ParamId::EqLowShelfDb, 4.0.into()),
            (2, ParamId::EqBell1Hz, bell_hz.into()),
            (2, ParamId::EqBell1Db, 12.0.into()),
            (2, ParamId::EqBell1Q, 4.0.into()),
            (2, ParamId::EqBell2Hz, 3_000.0.into()),
            (2, ParamId::EqBell2Db, (-9.0).into()),
            (2, ParamId::EqHighShelfDb, 5.0.into()),
            (2, ParamId::EqHighCut, BandSwitch::Enabled.into()),
            (2, ParamId::EqHighCutHz, 14_000.0.into()),
            (2, ParamId::EqHighCutQ, 2.0.into()),
            (3, ParamId::SatShape, shape.into()),
            (3, ParamId::SatDriveDb, drive.into()),
            (3, ParamId::SatOutputDb, output.into()),
            (3, ParamId::SatMix, mix.into()),
        ];
        commands.extend(
            values
                .into_iter()
                .map(|(device, param, value)| Command::DeviceSetParam {
                    track: track.into(),
                    device: device.into(),
                    param,
                    value,
                }),
        );
    }
    commands.push(Command::DeviceSetBypass {
        track: 4.into(),
        device: 3.into(),
        bypassed: true,
    });
    session(Session::demo(), &commands)
}

/// デモのドロップの、キックのほかのトラックに、ノートを加工するデバイスを挿したもの: くじのアルペジオを A マイナーへそろえる・
/// 和音を足す・足した和音を 2 オクターブ上って下りる。
fn arpeggiated() -> Result<Session, BuildError> {
    let insert = |track: usize, position, kind| Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    };
    let set = |track: usize, device: usize, param, value: ParamValue| Command::DeviceSetParam {
        track: track.into(),
        device: device.into(),
        param,
        value,
    };
    let commands = [
        Command::SceneLaunch { scene: 3.into() },
        insert(2, 1, DeviceKind::Arpeggiator),
        set(2, 1, ParamId::ArpStyle, ArpStyle::Random.into()),
        set(2, 1, ParamId::ArpOctaves, 3.0.into()),
        set(2, 1, ParamId::ArpSeed, 24.0.into()),
        insert(2, 2, DeviceKind::Scale),
        set(2, 2, ParamId::ScaleRoot, ScaleRoot::A.into()),
        set(2, 2, ParamId::ScaleType, ScaleType::Minor.into()),
        insert(3, 1, DeviceKind::Chord),
        set(3, 1, ParamId::Chord1, 7.0.into()),
        set(3, 1, ParamId::Chord1Vel, 0.5.into()),
        insert(4, 1, DeviceKind::Chord),
        set(4, 1, ParamId::Chord1, 3.0.into()),
        set(4, 1, ParamId::Chord2, 7.0.into()),
        insert(4, 2, DeviceKind::Arpeggiator),
        set(4, 2, ParamId::ArpRate, DelaySync::SixteenthTriplet.into()),
        set(4, 2, ParamId::ArpStyle, ArpStyle::UpDown.into()),
        set(4, 2, ParamId::ArpOctaves, 2.0.into()),
        set(4, 2, ParamId::ArpHold, BandSwitch::Enabled.into()),
    ];
    session(Session::demo(), &commands)
}

/// デモのドロップの、キックのほかのトラックを、キックを鍵にするコンプレッサーで下げ (ピークと二乗平均、先読み、鍵のフィルター、
/// 割合を 1 つずつ)、キックは自分の入力で潰してから、リミッターの天井に当てたもの。
fn ducked() -> Result<Session, BuildError> {
    let set = |track: usize, param, value: ParamValue| Command::DeviceSetParam {
        track: track.into(),
        device: 2.into(),
        param,
        value,
    };
    let insert = |track: usize, kind| Command::DeviceInsert {
        track: track.into(),
        position: 2,
        kind,
        chain: None,
    };
    let mut commands = vec![
        Command::SceneLaunch { scene: 3.into() },
        insert(1, DeviceKind::Limiter),
        set(1, ParamId::LimInputDb, 9.0.into()),
        set(1, ParamId::LimCeilingDb, (-3.0).into()),
        insert(1, DeviceKind::Compressor),
        set(1, ParamId::CompMakeupDb, 4.0.into()),
        set(1, ParamId::CompMix, 0.5.into()),
    ];
    let settings: [(Detector, f32, f32, f32); 3] = [
        (Detector::Peak, 8.0, 0.0, 0.5),
        (Detector::Rms, 4.0, 1.5, 5.0),
        (Detector::Peak, 100.0, 0.7, 0.05),
    ];
    for (track, (detector, ratio, lookahead, attack)) in (2..).zip(settings) {
        commands.extend([
            insert(track, DeviceKind::Compressor),
            Command::DeviceSetKey {
                track: track.into(),
                device: 2.into(),
                source: Some(1.into()),
            },
            set(track, ParamId::CompThresholdDb, (-30.0).into()),
            set(track, ParamId::CompRatio, ratio.into()),
            set(track, ParamId::CompDetector, detector.into()),
            set(track, ParamId::CompLookaheadMs, lookahead.into()),
            set(track, ParamId::CompAttackMs, attack.into()),
            set(track, ParamId::CompKeyHighCut, BandSwitch::Enabled.into()),
        ]);
    }
    session(Session::demo(), &commands)
}

/// マスターに、`kinds` を並べて挿し、値を決める。
fn on_master(kinds: [DeviceKind; 3], values: &[(usize, ParamId, f32)]) -> Vec<Command> {
    let kinds = (1..)
        .zip(kinds)
        .map(|(position, kind)| Command::DeviceInsert {
            track: Host::Master,
            position,
            kind,
            chain: None,
        });
    let values = values
        .iter()
        .map(|(device, param, value)| Command::DeviceSetParam {
            track: Host::Master,
            device: (*device).into(),
            param: *param,
            value: (*value).into(),
        });
    kinds.chain(values).collect()
}

/// デモのドロップのマスターに、キックで下がるコンプレッサー、薄いリバーブ、最後に、よく当たるリミッターを挿したもの。
fn mastered() -> Result<Session, BuildError> {
    let mut commands = vec![
        Command::SceneLaunch { scene: 3.into() },
        Command::MasterSetVolume { volume_db: 3.0 },
    ];
    commands.extend(on_master(
        [
            DeviceKind::Compressor,
            DeviceKind::Reverb,
            DeviceKind::Limiter,
        ],
        &[
            (1, ParamId::CompThresholdDb, -24.0),
            (2, ParamId::ReverbMix, 0.15),
            (3, ParamId::LimInputDb, 6.0),
            (3, ParamId::LimCeilingDb, -1.0),
        ],
    ));
    commands.push(Command::DeviceSetKey {
        track: Host::Master,
        device: 1.into(),
        source: Some(1.into()),
    });
    session(Session::demo(), &commands)
}

/// デモのドロップの、ベースに揺れた声だけのビブラート (低音は揺らさない)、その次のトラックに 4 声の広いコーラス、リターンに速くて浅い、
/// 左右の同じ 3 声の、低音まで揺らすコーラスを挿したもの。
fn swaying() -> Result<Session, BuildError> {
    let demo = Session::demo();
    let wide = demo.project().tracks.len() + 1;
    let mut commands = vec![
        Command::SceneLaunch { scene: 3.into() },
        Command::ReturnAdd {
            name: "Wide".to_owned(),
        },
    ];
    for (track, position, rate, depth, voices, spread, dry_below, mix) in [
        (2, 2, 5.0, 0.6, 1.0, 0.0, 90.0, 1.0),
        (3, 2, 0.35, 4.0, 4.0, 1.0, 150.0, 0.5),
        (wide, 1, 2.3, 1.2, 3.0, 0.0, 0.0, 1.0),
    ] {
        commands.push(Command::DeviceInsert {
            track: track.into(),
            position,
            kind: DeviceKind::Chorus,
            chain: None,
        });
        for (param, value) in [
            (ParamId::ChorusRateHz, rate),
            (ParamId::ChorusDepthMs, depth),
            (ParamId::ChorusVoices, voices),
            (ParamId::ChorusSpread, spread),
            (ParamId::ChorusDryBelowHz, dry_below),
            (ParamId::ChorusMix, mix),
        ] {
            commands.push(Command::DeviceSetParam {
                track: track.into(),
                device: position.into(),
                param,
                value: ParamValue::Number(value),
            });
        }
    }
    commands.push(Command::SendSet {
        track: 5.into(),
        to: wide.into(),
        level_db: -6.0,
    });
    session(demo, &commands)
}

/// デモのドロップに、ディレイ (拍とミリ秒、左右の行き来、100 % を超えるフィードバック) と、リターンのリバーブを足したもの。
fn echoing() -> Result<Session, BuildError> {
    let set = |track: usize, device: usize, param, value: ParamValue| Command::DeviceSetParam {
        track: track.into(),
        device: device.into(),
        param,
        value,
    };
    let demo = Session::demo();
    let room = demo.project().tracks.len() + 1;
    let mut commands = vec![
        Command::SceneLaunch { scene: 3.into() },
        Command::ReturnAdd {
            name: "Room".to_owned(),
        },
        Command::DeviceInsert {
            track: room.into(),
            position: 1,
            kind: DeviceKind::Reverb,
            chain: None,
        },
        set(room, 1, ParamId::ReverbMix, 1.0.into()),
        set(room, 1, ParamId::ReverbDecayS, 4.0.into()),
        set(room, 1, ParamId::ReverbPreDelayMs, 20.0.into()),
    ];
    let delays = [
        (DelaySync::SixteenthDotted, DelayMode::PingPong, 0.6, 0.0),
        (DelaySync::Free, DelayMode::Stereo, 1.1, 12.0),
        (DelaySync::EighthTriplet, DelayMode::Stereo, 0.4, -20.0),
    ];
    for (track, (sync, mode, feedback, offset)) in (1..).zip(delays) {
        commands.extend([
            Command::DeviceInsert {
                track: track.into(),
                position: 2,
                kind: DeviceKind::Delay,
                chain: None,
            },
            set(track, 2, ParamId::DelaySync, sync.into()),
            set(track, 2, ParamId::DelayTimeMs, 87.0.into()),
            set(track, 2, ParamId::DelayMode, mode.into()),
            set(track, 2, ParamId::DelayFeedback, feedback.into()),
            set(track, 2, ParamId::DelayOffsetMs, offset.into()),
            Command::SendSet {
                track: track.into(),
                to: room.into(),
                level_db: -6.0,
            },
        ]);
    }
    session(demo, &commands)
}

/// [`sampled`] のトラック 1 つ: 名前、アセットの番号、ノート (高さ、始まり、長さ)、設定。
type Part<'a> = (
    &'a str,
    usize,
    &'a [(u8, f64, f64)],
    Vec<(ParamId, ParamValue)>,
);

/// サンプラー 3 トラック: 音程を変えてループで伸ばす音 (和音つき)、打楽器の一発 (逆再生も)、区間を切り出して短く離す音。
/// サンプルは [`Sound`]。
fn sampled() -> Result<Session, BuildError> {
    let mut commands = Sound::ALL
        .map(|sound| Command::AssetAdd {
            source: Box::new(sound.source()),
        })
        .to_vec();
    commands.push(Command::SceneAdd {
        name: "A".to_owned(),
    });
    let riff = [
        (60, 0.0, 1.5),
        (64, 0.5, 1.0),
        (48, 1.5, 1.0),
        (79, 2.5, 0.25),
        (84, 3.0, 0.75),
    ];
    let beats = [
        (60, 0.0, 0.1),
        (67, 1.0, 0.1),
        (55, 2.5, 0.1),
        (60, 3.0, 1.0),
    ];
    let chops = [
        (60, 0.25, 0.2),
        (62, 1.25, 0.2),
        (72, 2.25, 0.2),
        (36, 3.25, 0.5),
    ];
    let parts: [Part<'_>; 3] = [
        (
            "Pad",
            1,
            &riff,
            vec![
                (ParamId::SmpLoop, BandSwitch::Enabled.into()),
                (ParamId::SmpLoopStart, 0.2.into()),
                (ParamId::SmpLoopEnd, 0.45.into()),
                (ParamId::SmpLoopFadeMs, 30.0.into()),
                (ParamId::SmpAttackMs, 15.0.into()),
                (ParamId::SmpDecayMs, 200.0.into()),
                (ParamId::SmpSustain, 0.6.into()),
                (ParamId::SmpReleaseMs, 150.0.into()),
            ],
        ),
        (
            "Hits",
            2,
            &beats,
            vec![
                (ParamId::SmpMode, SampleMode::OneShot.into()),
                (ParamId::SmpReverse, BandSwitch::Enabled.into()),
                (ParamId::SmpGainDb, (-3.0).into()),
            ],
        ),
        (
            "Chops",
            1,
            &chops,
            vec![
                (ParamId::SmpStart, 0.3.into()),
                (ParamId::SmpEnd, 0.7.into()),
                (ParamId::SmpRoot, 62.0.into()),
                (ParamId::SmpFine, (-35.0).into()),
            ],
        ),
    ];
    for (track, (name, asset, notes, settings)) in (1..).zip(parts) {
        commands.extend([
            Command::TrackAdd {
                name: name.to_owned(),
            },
            Command::ClipSet {
                track: track.into(),
                scene: 1.into(),
                name: name.to_owned(),
            },
            Command::TrackSetSample {
                track: track.into(),
                asset: asset.into(),
            },
        ]);
        let notes = notes
            .iter()
            .map(|&(pitch, start, length)| Command::NoteAdd {
                track: track.into(),
                scene: 1.into(),
                pitch,
                start,
                length,
                velocity: 110,
            });
        commands.extend(notes);
        let settings = settings.into_iter();
        commands.extend(settings.map(|(param, value)| Command::tune(track, param, value)));
    }
    commands.push(Command::SceneLaunch { scene: 1.into() });
    session(Session::default(), &commands)
}

/// [`drummed`] のキットの、音源のすぐうしろに、歪み・遅れのあるサチュレーター・空の 3 本のチェーンのラックを置き、パッドを分けたもの。
/// 名指しのないパッドは、だれも名指ししないチェーンだけに入る。
fn drummed_apart() -> Result<Session, BuildError> {
    let track = HostRef::Track(1.into());
    let pads = drummed()?
        .project()
        .tracks
        .first()
        .map_or(0, |own| own.pads.len());
    let into = |chain: usize| {
        Some(ChainPlace::Within {
            rack: 1.into(),
            chain: chain.into(),
        })
    };
    let insert = |position, kind, chain| Command::DeviceInsert {
        track,
        position,
        kind,
        chain,
    };
    let mut commands = vec![
        insert(2, DeviceKind::Drive, None),
        Command::RackGroup {
            track,
            first: 2.into(),
            last: 2.into(),
        },
    ];
    commands.extend((0..2).map(|_| Command::RackChainAdd {
        track,
        rack: 1.into(),
        name: None,
    }));
    commands.extend((2..=3).map(|chain| Command::RackChainSetMute {
        track,
        rack: 1.into(),
        chain: chain.into(),
        muted: false,
    }));
    commands.push(insert(3, DeviceKind::Saturator, into(2)));
    commands.extend((1..=pads).map(|pad| Command::PadSetChain {
        track: 1.into(),
        pad: pad.into(),
        chain: match pad % 3 {
            1 => Some(2.into()),
            2 => Some(3.into()),
            _ => None,
        },
    }));
    session(drummed()?, &commands)
}

/// ドラム 1 トラック: 強さで替わる 2 枚、左右に振った 2 枚、高さと区間を変えたもの、押さえているあいだだけループで伸びるもの、ミュートしたもの。
fn drummed() -> Result<Session, BuildError> {
    let mut commands = Sound::ALL
        .map(|sound| Command::AssetAdd {
            source: Box::new(sound.source()),
        })
        .to_vec();
    commands.extend([
        Command::TrackAdd {
            name: "Kit".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Beat".to_owned(),
        },
    ]);
    // ノート、強さの範囲、音。
    let pads = [
        (36, (1, 90), 2),
        (36, (91, 127), 2),
        (38, (1, 127), 2),
        (42, (1, 127), 1),
        (46, (1, 127), 1),
        (49, (1, 127), 2),
    ];
    commands.extend(pads.map(|(note, (low, high), asset)| Command::PadAdd {
        track: 1.into(),
        note,
        asset: Some(asset.into()),
        low: Some(low),
        high: Some(high),
        name: None,
    }));
    let turns: [(usize, ParamId, ParamValue); 13] = [
        (1, ParamId::SmpGainDb, (-6.0).into()),
        (1, ParamId::SmpRoot, 67.0.into()),
        (2, ParamId::SmpRoot, 65.0.into()),
        (3, ParamId::PadPan, (-0.6).into()),
        (3, ParamId::SmpReverse, BandSwitch::Enabled.into()),
        (4, ParamId::PadPan, 0.8.into()),
        (4, ParamId::SmpStart, 0.3.into()),
        (4, ParamId::SmpEnd, 0.4.into()),
        (4, ParamId::SmpRoot, 48.0.into()),
        (5, ParamId::SmpMode, SampleMode::Gated.into()),
        (5, ParamId::SmpLoop, BandSwitch::Enabled.into()),
        (5, ParamId::SmpReleaseMs, 80.0.into()),
        (6, ParamId::PadMute, BandSwitch::Enabled.into()),
    ];
    commands.extend(turns.map(|(pad, param, value)| Command::DeviceSetParam {
        track: 1.into(),
        device: ParamHome::Pad { pad: pad.into() },
        param,
        value,
    }));
    let hits = [
        (36, 0.0, 120),
        (42, 0.5, 90),
        (38, 1.0, 110),
        (49, 1.0, 127),
        (42, 1.5, 60),
        (36, 2.0, 80),
        (46, 2.25, 100),
        (38, 3.0, 127),
        (36, 3.5, 100),
    ];
    commands.extend(hits.map(|(pitch, start, velocity)| Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch,
        start,
        length: 0.5,
        velocity,
    }));
    commands.push(Command::SceneLaunch { scene: 1.into() });
    session(Session::default(), &commands)
}

/// ドラム 1 トラック: 開いたハイハットを、閉じたものが止める。同じフレームで弾いたもの、もう離したもの、別の組と、組のないもの。
fn choked() -> Result<Session, BuildError> {
    let track = || 1.into();
    let mut commands = Sound::ALL
        .map(|sound| Command::AssetAdd {
            source: Box::new(sound.source()),
        })
        .to_vec();
    commands.extend([
        Command::TrackAdd {
            name: "Kit".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: track(),
            scene: 1.into(),
            name: "Hats".to_owned(),
        },
    ]);
    // ノート、音、組。
    let pads = [(36, 2, 0), (42, 1, 1), (46, 2, 1), (49, 2, 2)];
    for (pad, (note, asset, group)) in (1..).zip(pads) {
        let turn = |param, value| Command::DeviceSetParam {
            track: 1.into(),
            device: ParamHome::Pad { pad: pad.into() },
            param,
            value,
        };
        commands.extend([
            Command::PadAdd {
                track: track(),
                note,
                asset: Some(asset.into()),
                low: None,
                high: None,
                name: None,
            },
            turn(ParamId::PadChoke, group.into()),
        ]);
        if note == 46 {
            commands.extend([
                turn(ParamId::SmpMode, SampleMode::Gated.into()),
                turn(ParamId::SmpLoop, BandSwitch::Enabled.into()),
                turn(ParamId::SmpReleaseMs, 900.0.into()),
            ]);
        }
    }
    let hits = [
        (46, 0.0, 0.25, 110),
        (49, 0.25, 0.25, 70),
        (42, 0.5, 0.25, 90),
        (36, 1.0, 0.25, 110),
        (46, 1.0, 1.0, 100),
        (42, 1.0 + 1.0 / 3.0, 0.25, 80),
        (42, 2.0, 0.25, 100),
        (46, 2.0, 0.5, 100),
        (46, 2.75, 0.25, 90),
        (42, 3.0, 0.25, 90),
        (42, 3.25, 0.25, 60),
    ];
    commands.extend(
        hits.map(|(pitch, start, length, velocity)| Command::NoteAdd {
            track: track(),
            scene: 1.into(),
            pitch,
            start,
            length,
            velocity,
        }),
    );
    commands.push(Command::SceneLaunch { scene: 1.into() });
    session(Session::default(), &commands)
}

/// オーディオクリップ 3 本: 途中から始めてループで回し続けるもの、2 オクターブ下げてフェードで出入りするもの、短い長さで何度も
/// 頭に戻るもの (音の途中で切る)。サンプルは [`Sound`]。
fn looped() -> Result<Session, BuildError> {
    let mut commands = Sound::ALL
        .map(|sound| Command::AssetAdd {
            source: Box::new(sound.source()),
        })
        .to_vec();
    commands.push(Command::SceneAdd {
        name: "A".to_owned(),
    });
    let place = |track: usize, asset: usize, beats: f64| {
        [
            Command::AudioTrackAdd {
                name: format!("Loop {track}"),
            },
            Command::ClipSetAudio {
                track: track.into(),
                scene: 1.into(),
                asset: asset.into(),
                name: None,
            },
            Command::ClipSetLength {
                track: track.into(),
                scene: 1.into(),
                beats,
            },
        ]
    };
    let sound = |track: usize, param, value| Command::ClipSetSound {
        track: track.into(),
        scene: 1.into(),
        param,
        value,
    };
    let (track, scene) = (|n: usize| n.into(), || ClipRef::from(1));
    commands.extend(place(1, 1, 3.0));
    commands.extend([
        Command::ClipSetStart {
            track: track(1),
            scene: scene(),
            frame: 5_000,
        },
        Command::ClipSetLoop {
            track: track(1),
            scene: scene(),
            start: 9_000,
            end: 17_000,
        },
        Command::ClipSetLoopEnabled {
            track: track(1),
            scene: scene(),
            enabled: true,
        },
        sound(1, ClipParam::Transpose, 5.0),
        sound(1, ClipParam::Fine, 20.0),
        sound(1, ClipParam::LoopFadeMs, 40.0),
    ]);
    commands.extend(place(2, 2, 4.0));
    commands.extend([
        Command::ClipSetRegion {
            track: track(2),
            scene: scene(),
            start: 200,
            end: 20_000,
        },
        sound(2, ClipParam::Transpose, -24.0),
        sound(2, ClipParam::FadeInMs, 60.0),
        sound(2, ClipParam::FadeOutMs, 300.0),
        sound(2, ClipParam::GainDb, 4.0),
    ]);
    commands.extend(place(3, 2, 0.4));
    commands.push(Command::SceneLaunch { scene: 1.into() });
    session(Session::default(), &commands)
}

/// テンポに合わせて伸び縮みするオーディオクリップ 3 本: 半分ほどに縮めてループで回し続けるもの、2 倍に伸ばして 1 オクターブ下げたもの、
/// マーカーで拍を前後にずらして 7 半音上げたもの。サンプルは [`Sound`]。
fn warped() -> Result<Session, BuildError> {
    let mut commands = Sound::ALL
        .map(|sound| Command::AssetAdd {
            source: Box::new(sound.source()),
        })
        .to_vec();
    commands.push(Command::SceneAdd {
        name: "A".to_owned(),
    });
    let scene = || ClipRef::from(1);
    for (track, asset, beats, bpm, semitones) in [
        (1_usize, 1_usize, 4.0, 70.0, 0.0),
        (2, 2, 4.0, 240.0, -12.0),
        (3, 1, 2.0, 120.0, 7.0),
    ] {
        let track = track.into();
        commands.extend([
            Command::AudioTrackAdd {
                name: "Warp".to_owned(),
            },
            Command::ClipSetAudio {
                track,
                scene: 1.into(),
                asset: asset.into(),
                name: None,
            },
            Command::ClipSetLength {
                track,
                scene: scene(),
                beats,
            },
            Command::ClipSetWarpTempo {
                track,
                scene: scene(),
                bpm,
            },
            Command::ClipSetSound {
                track,
                scene: scene(),
                param: ClipParam::Transpose,
                value: semitones,
            },
        ]);
    }
    commands.push(Command::ClipSetLoopEnabled {
        track: 1.into(),
        scene: scene(),
        enabled: true,
    });
    for (frame, beat) in [(4_000, 0.25), (9_000, 0.75)] {
        commands.push(Command::WarpMarkerAdd {
            track: 3.into(),
            scene: scene(),
            frame,
            beat: Some(beat),
        });
    }
    commands.push(Command::SceneLaunch { scene: 1.into() });
    session(Session::default(), &commands)
}

/// [`all_tracks_looping_audio`] のクリップを、どれも 2 倍に伸ばしたもの。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_warped_audio(semitones: f32) -> Result<Session, BuildError> {
    let session = all_tracks_with_audio(semitones, true)?;
    let warp = |track: usize| Command::ClipSetWarpTempo {
        track: track.into(),
        scene: ClipRef::from(1),
        bpm: session.project().tempo * 2.0,
    };
    let mut commands: Vec<Command> = (1..=MAX_TRACKS).map(warp).collect();
    commands.push(Command::SceneLaunch { scene: 1.into() });
    self::session(session, &commands)
}

/// オーディオクリップでいちばん重い状態: 上限の数のトラックすべてで、ステレオのクリップが `semitones` だけ上げて、ループで鳴り続ける。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_looping_audio(semitones: f32) -> Result<Session, BuildError> {
    session(
        all_tracks_with_audio(semitones, true)?,
        &[Command::SceneLaunch { scene: 1.into() }],
    )
}

/// オーディオクリップの交代がいちばん多い状態: 上限の数のトラックすべてで、ステレオのクリップが 4 オクターブ上で、いちばん短い長さ
/// (999 BPM・1/480 拍 = 48 kHz で 6 フレーム) ごとに頭へ戻り続ける。いつも 2 つの音を混ぜている。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_restarting_audio() -> Result<Session, BuildError> {
    let mut commands = vec![Command::TempoSet { bpm: 999.0 }];
    commands.extend((1..=MAX_TRACKS).map(|track| Command::ClipSetLength {
        track: track.into(),
        scene: ClipRef::from(1),
        beats: 1.0 / 480.0,
    }));
    commands.push(Command::SceneLaunch { scene: 1.into() });
    session(all_tracks_with_audio(48.0, false)?, &commands)
}

fn all_tracks_with_audio(semitones: f32, looping: bool) -> Result<Session, BuildError> {
    let mut commands = vec![
        Command::AssetAdd {
            source: Box::new(Sound::Hit.source()),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
    ];
    for track in 1..=MAX_TRACKS {
        let (track, scene) = (track.into(), ClipRef::from(1));
        commands.extend([
            Command::AudioTrackAdd {
                name: "Loop".to_owned(),
            },
            Command::ClipSetAudio {
                track,
                scene: 1.into(),
                asset: 1.into(),
                name: None,
            },
            Command::ClipSetLoopEnabled {
                track,
                scene,
                enabled: looping,
            },
            Command::ClipSetSound {
                track,
                scene,
                param: ClipParam::Transpose,
                value: semitones,
            },
        ]);
    }
    session(Session::default(), &commands)
}

const INSTRUMENTS: [Instrument; 3] = [Instrument::Saw, Instrument::Kick, Instrument::Hat];
const FILTERS: [Filter; 3] = [Filter::Lowpass, Filter::Highpass, Filter::Bandpass];
const DISTORTIONS: [Distortion; 2] = [Distortion::Fold, Distortion::Clip];
/// 計測用のクリップの長さ (拍)。
const STRESS_CLIP_BEATS: f64 = 4.0;

/// 計測用のプロジェクトの形。
#[derive(Debug, Clone, Copy)]
struct Stress {
    tempo: f64,
    tracks: usize,
    clip_beats: f64,
}

impl Stress {
    /// 上限の数のトラックで、[`STRESS_CLIP_BEATS`] のクリップを鳴らす。
    const FULL: Self = Self {
        tempo: 174.0,
        tracks: MAX_TRACKS,
        clip_beats: STRESS_CLIP_BEATS,
    };
}

/// 計測用のノート 1 つ (ID は組み立てるときに振る)。
#[derive(Debug, Clone, Copy)]
struct Tone {
    pitch: u8,
    start: f64,
    length: f64,
    velocity: u8,
}

/// 文字列のかたまりを、つなげた 1 本のテキストとして読ませる。
/// 上限いっぱいのプロジェクトの JSON (十数 MB) を、まとめてメモリに置かないためのもの
/// (計測はプロセスの最大メモリも測る)。
struct Chunks<I> {
    rest: I,
    current: Vec<u8>,
    at: usize,
}

impl<I: Iterator<Item = String>> Read for Chunks<I> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let rest = self.current.get(self.at..).unwrap_or_default();
            if !rest.is_empty() {
                let n = rest.len().min(out.len());
                for (to, from) in out.iter_mut().zip(rest) {
                    *to = *from;
                }
                self.at += n;
                return Ok(n);
            }
            match self.rest.next() {
                Some(chunk) => {
                    self.current = chunk.into_bytes();
                    self.at = 0;
                }
                None => return Ok(0),
            }
        }
    }
}

/// 項目の値を JSON にする (列挙の書き方を `aoto-core` の serde に任せる)。
fn json(value: &impl serde::Serialize) -> Result<String, BuildError> {
    serde_json::to_string(value).map_err(|e| BuildError::Json(e.to_string()))
}

/// `stress.tracks` 個のトラックが、歪み・ビットクラッシャー・フィルターをすべて使い、
/// 1 シーンのクリップを鳴らしているセッション。クリップの中身は `tones` (トラック番号を受け取る) が決める。
///
/// コマンドを 1 つずつ通すと、上限のノート数では履歴の複製だけで数分かかる。ID は数から作れないので、
/// プロジェクトファイルと同じ入口 (JSON) から読み込み、コマンドと同じ範囲の検査
/// ([`aoto_core::Project::validate`]、[`Session::validate_counters`]、[`Session::validate_ids_of`]) を通す。
/// ID は 1 から順に振る (シーン、続けてトラックごとにトラック・デバイス 5 つ・クリップ・ノート)。
/// ファイルの検査 (`aoto_file::validation::validate`) をすべて通ることは、下のテストで確かめる。
fn every_track_playing(
    stress: Stress,
    tones: impl Fn(usize) -> Vec<Tone>,
) -> Result<Session, BuildError> {
    const SCENE_ID: u64 = 1;
    let Stress {
        tempo,
        tracks: count,
        clip_beats,
    } = stress;
    // 次に振る ID。JSON を先頭から読ませながら進め、最後に `next_id` として書く。
    let next_id = Cell::new(SCENE_ID + 1);
    let take_id = || next_id.replace(next_id.get() + 1);
    // ストリップは、コアが書くまま: 項目が増えても、ここは変わらない。
    let strip = serde_json::to_string(&Strip::default())
        .map_err(|error| BuildError::Json(error.to_string()))?;
    let mut heads = Vec::with_capacity(count);
    let shapes = (0..count)
        .zip(INSTRUMENTS.iter().cycle())
        .zip(FILTERS.iter().cycle())
        .zip(DISTORTIONS.iter().cycle());
    for (((index, instrument), filter), distortion) in shapes {
        // gain は、足し合わせても桁があふれない大きさにする (処理の重さは変わらない)。
        let mut source = DeviceSettings::default_of(DeviceKind::Instrument);
        // 音源の種類は、どの音源のデバイスも持つ。
        let _ = source.set(ParamId::Instrument, (*instrument).into());
        let source = json(&source)?;
        heads.push((
            index + 1,
            // デバイスの項目 (ID とバイパス) と並べるので、外側の括弧を外す。
            source.trim_matches(['{', '}']).to_owned(),
            json(distortion)?,
            json(filter)?,
        ));
    }

    let transport = json(&aoto_core::TransportSettings::default())?;
    let launch = json(&aoto_core::LaunchSettings::default())?;
    let clip_launch = json(&aoto_core::ClipLaunchSettings::default())?;
    let before = format!(
        r#"{{"revision":0,"history":{{"base":0,"undo":[],"redo":[],"next_position":1}},"project":{{"tempo":{tempo:?},"transport":{transport},"launch":{launch},"master":{{"volume_db":0.0,"devices":[]}},"scenes":[{{"id":{SCENE_ID},"name":"A"}}],"tracks":["#
    );
    let tracks = heads.into_iter().enumerate().flat_map(|(index, head)| {
        let separator = if index == 0 { "" } else { "," };
        let (number, instrument, distortion, filter) = head;
        let track_id = take_id();
        // チェーンは、新しいトラックと同じ並び (音源、歪み、クラッシャー、フィルター、音量)。
        let device = |settings: String| {
            let id = take_id();
            format!(r#"{{"id":{id},"bypassed":false,{settings}}}"#)
        };
        let devices = [
            device(instrument),
            device(format!(
                r#""kind":"drive","drive_db":12.0,"distortion":{distortion}"#
            )),
            device(r#""kind":"crush","crush_bits":8,"crush_rate_hz":12000.0"#.to_owned()),
            device(format!(
                r#""kind":"filter","filter":{filter},"cutoff_hz":1200.0,"resonance":0.5"#
            )),
            device(r#""kind":"gain","gain_db":-48.0"#.to_owned()),
        ]
        .join(",");
        let clip_id = take_id();
        let open = format!(
            r#"{separator}{{"id":{track_id},"name":"T{number}","role":"track","output":null,"sends":[],"devices":[{devices}],"strip":{strip},"clips":[{{"id":{clip_id},"name":"Stress","length_beats":{clip_beats:?},"launch":{clip_launch},"notes":["#
        );
        let notes = tones(index).into_iter().enumerate().map(|(nth, tone)| {
            let Tone {
                pitch,
                start,
                length,
                velocity,
            } = tone;
            let separator = if nth == 0 { "" } else { "," };
            let id = take_id();
            format!(
                r#"{separator}{{"id":{id},"pitch":{pitch},"start":{start:?},"length":{length:?},"velocity":{velocity}}}"#
            )
        });
        std::iter::once(open)
            .chain(notes)
            .chain(std::iter::once("]}]}".to_owned()))
    });
    let after = std::iter::once_with(|| format!(r#"]}},"next_id":{}}}"#, next_id.get()));
    let reader = BufReader::new(Chunks {
        rest: std::iter::once(before).chain(tracks).chain(after),
        current: Vec::new(),
        at: 0,
    });
    let stopped: Session =
        serde_json::from_reader(reader).map_err(|e| BuildError::Json(e.to_string()))?;
    stopped
        .project()
        .validate()
        .and_then(|()| stopped.validate_counters())
        .and_then(|()| stopped.validate_ids_of(stopped.project()))
        .map_err(BuildError::Invalid)?;
    // 何が鳴っているかはファイル (JSON) に入らないので、読んだあとで起動する。
    session(stopped, &[Command::SceneLaunch { scene: 1.into() }])
}

/// MIDI のノート番号は 0..=127。`index` をその範囲に折りたたむ。
fn pitch_of(index: usize) -> u8 {
    u8::try_from(index % 128).unwrap_or(0)
}

/// 曲として作りうる重い状態: 上限の数のトラックすべてが、16 分音符で 4 音の和音を鳴らし続ける
/// (どの瞬間も 1 トラックあたり 4 音、全体で `MAX_TRACKS * 4` 音)。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_busy() -> Result<Session, BuildError> {
    every_track_playing(Stress::FULL, busy_tones)
}

/// 16 分音符で、4 音の和音を鳴らし続ける。
fn busy_tones(track: usize) -> Vec<Tone> {
    (0..16u8)
        .flat_map(|step| {
            [0usize, 4, 7, 11].into_iter().map(move |interval| Tone {
                pitch: pitch_of(36 + track % 36 + interval),
                start: f64::from(step) * 0.25,
                length: 0.25,
                velocity: 100,
            })
        })
        .collect()
}

/// コマンドが許すいちばん重い状態: 上限の数のトラックすべてで、上限 ([`MAX_NOTES_PER_CLIP`]) の数の
/// ノートが同時に鳴り続ける。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_notes_sounding() -> Result<Session, BuildError> {
    every_track_playing(Stress::FULL, |track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Tone {
                pitch: pitch_of(track + index),
                start: 0.0,
                length: STRESS_CLIP_BEATS,
                velocity: 127,
            })
            .collect()
    })
}

/// サンプラーでいちばん重い状態: 上限の数のトラックすべてで、上限の数の発音が、ステレオのサンプルをループで読み続ける。
/// `pitch` は、すべてのノートの高さ (元の高さは 60。高いほど、1 フレームに読むサンプルが増える)。`loop_end` は、ループの終わり
/// (ファイルの長さに対する割合。短いほど、折り返しが増える)。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_voices_sampled(pitch: u8, loop_end: f32) -> Result<Session, BuildError> {
    let stress = every_track_playing(Stress::FULL, |_| {
        let tone = Tone {
            pitch,
            start: 0.0,
            length: STRESS_CLIP_BEATS,
            velocity: 100,
        };
        vec![tone; VOICES_PER_TRACK]
    })?;
    let mut commands = vec![Command::AssetAdd {
        source: Box::new(Sound::Hit.source()),
    }];
    for track in 1..=MAX_TRACKS {
        commands.push(Command::TrackSetSample {
            track: track.into(),
            asset: 1.into(),
        });
        commands.push(Command::tune(track, ParamId::SmpLoop, BandSwitch::Enabled));
        commands.push(Command::tune(track, ParamId::SmpLoopEnd, loop_end));
    }
    session(stress, &commands)
}

/// 上限の数のドラムのトラックが、1/8 拍ごとに、同じフレームで、[`VOICES_PER_TRACK`] 枚の別のパッドを打つもの。どのパッドも、
/// 自分の前の打音を消すので、止めあうかどうかを、鳴っている音のすべてと、弾いた音のすべてについて見る。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_striking_pads() -> Result<Session, BuildError> {
    let step = 0.125;
    let stress = every_track_playing(Stress::FULL, |_| {
        let strikes = std::iter::successors(Some(0.0), |start| Some(start + step));
        let strikes = strikes.take_while(|start| *start < STRESS_CLIP_BEATS);
        let crowd = |start| {
            let pitches = (0_u8..).take(VOICES_PER_TRACK);
            pitches.map(move |pitch| Tone {
                pitch,
                start,
                length: step,
                velocity: 100,
            })
        };
        strikes.flat_map(crowd).collect()
    })?;
    let mut commands = vec![Command::AssetAdd {
        source: Box::new(Sound::Hit.source()),
    }];
    for track in 1..=MAX_TRACKS {
        let notes = (0_u8..).take(VOICES_PER_TRACK);
        commands.extend(notes.map(|note| Command::PadAdd {
            track: track.into(),
            note,
            asset: Some(1.into()),
            low: None,
            high: None,
            name: None,
        }));
    }
    session(stress, &commands)
}

/// [`all_tracks_striking_pads`] の音源のすぐうしろに、上限の本数のチェーンのラックを置いたもの。中は、いちばん軽いデバイスを 1 つずつ:
/// 重いデバイスでは、その仕事に隠れて、道の値段が見えない。`apart` なら、
/// どのパッドも、4 本のどれかを名指しする: 差が、出口を分ける値段。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_striking_racked_pads(apart: bool) -> Result<Session, BuildError> {
    let mut commands = Vec::new();
    for own in 1..=MAX_TRACKS {
        let track = HostRef::Track(own.into());
        let insert = |position, chain| Command::DeviceInsert {
            track,
            position,
            kind: DeviceKind::Gain,
            chain,
        };
        commands.extend([
            insert(2, None),
            Command::RackGroup {
                track,
                first: 2.into(),
                last: 2.into(),
            },
        ]);
        for chain in 2..=MAX_CHAINS_PER_RACK {
            commands.push(Command::RackChainAdd {
                track,
                rack: 1.into(),
                name: None,
            });
            let place = ChainPlace::Within {
                rack: 1.into(),
                chain: chain.into(),
            };
            commands.push(insert(chain + 1, Some(place)));
            commands.push(Command::RackChainSetMute {
                track,
                rack: 1.into(),
                chain: chain.into(),
                muted: false,
            });
        }
        let pads = (1..=VOICES_PER_TRACK).filter(|_| apart);
        commands.extend(pads.map(|pad| Command::PadSetChain {
            track: own.into(),
            pad: pad.into(),
            chain: Some((pad % MAX_CHAINS_PER_RACK + 1).into()),
        }));
    }
    session(all_tracks_striking_pads()?, &commands)
}

/// [`all_tracks_busy`] の、上限の数のトラックすべてに、EQ (6 バンドすべてが効く) とサチュレーターを 1 つずつ足したもの。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_equalized_and_saturated() -> Result<Session, BuildError> {
    let mut commands = Vec::new();
    for track in 1..=MAX_TRACKS {
        for kind in [DeviceKind::Saturator, DeviceKind::Eq] {
            commands.push(Command::DeviceInsert {
                track: track.into(),
                position: 2,
                kind,
                chain: None,
            });
        }
        let values: [(usize, ParamId, ParamValue); 7] = [
            (2, ParamId::EqLowCut, BandSwitch::Enabled.into()),
            (2, ParamId::EqLowShelfDb, 3.0.into()),
            (2, ParamId::EqBell1Db, 3.0.into()),
            (2, ParamId::EqBell2Db, (-3.0).into()),
            (2, ParamId::EqHighShelfDb, 3.0.into()),
            (2, ParamId::EqHighCut, BandSwitch::Enabled.into()),
            (3, ParamId::SatDriveDb, 12.0.into()),
        ];
        commands.extend(
            values
                .into_iter()
                .map(|(device, param, value)| Command::DeviceSetParam {
                    track: track.into(),
                    device: device.into(),
                    param,
                    value,
                }),
        );
    }
    session(all_tracks_busy()?, &commands)
}

/// [`all_tracks_equalized_and_saturated`] の 6 つのエフェクトを、どのトラックでも上限の数のラックとチェーンに分けたもの。デバイスの仕事は
/// 同じなので、差が並列の値段。はじめのラックは、道の遅れが違う (EQ とサチュレーター)。
///
/// # Errors
///
/// コマンドが断ったとき。
pub fn all_tracks_racked() -> Result<Session, BuildError> {
    const EMPTY: (usize, f32, bool) = (0, -20.0, false);
    const ONE: (usize, f32, bool) = (1, -6.0, false);
    let serial = all_tracks_equalized_and_saturated()?;
    let each = (0..MAX_TRACKS).flat_map(|track| -> [RackShape<'_>; MAX_RACKS_PER_HOST] {
        [
            (track, 1, &[ONE, ONE, EMPTY, EMPTY]),
            (track, 3, &[ONE, EMPTY, EMPTY, EMPTY]),
            (track, 4, &[ONE, EMPTY, EMPTY, EMPTY]),
            (track, 5, &[ONE, ONE, EMPTY, EMPTY]),
        ]
    });
    let racks: Vec<_> = each.collect();
    let racked = with_racks(serial, &racks)?;
    session(racked, &[Command::SceneLaunch { scene: 1.into() }])
}

/// 音の道の上限: 全部で [`MAX_TRACKS`] 本のストリップのうち、[`MAX_GROUP_DEPTH`] 段のグループと [`MAX_RETURNS`] 本のリターンを除いた
/// すべてが、いちばん深いグループで 4 和音を鳴らし続け、輪にならないすべてのセンドを送る。どのストリップにも EQ とサチュレーターが
/// 1 つずつあるので、道ごとに遅れが違い、ほとんどの道に、そろえるための遅れが入る。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_strips_routed() -> Result<Session, BuildError> {
    let voices = MAX_TRACKS - MAX_GROUP_DEPTH - MAX_RETURNS;
    let (group, first_return) = (voices + 1, voices + MAX_GROUP_DEPTH + 1);
    let name = || "Bus".to_owned();
    let mut commands = Vec::new();
    commands.extend((0..MAX_GROUP_DEPTH).map(|_| Command::GroupAdd { name: name() }));
    commands.extend((0..MAX_RETURNS).map(|_| Command::ReturnAdd { name: name() }));
    for own in 1..first_return - 1 {
        // グループは、内側から順に次のグループへ。トラックは、いちばん内側へ。
        let to = if own < group { group } else { own + 1 };
        commands.push(Command::TrackSetOutput {
            track: own.into(),
            group: Some(to.into()),
        });
    }
    for own in 1..=MAX_TRACKS {
        for to in first_return.max(own + 1)..=MAX_TRACKS {
            commands.push(Command::SendSet {
                track: own.into(),
                to: to.into(),
                level_db: -36.0,
            });
        }
        let position = if own < group { 2 } else { 1 };
        for kind in [DeviceKind::Saturator, DeviceKind::Eq] {
            commands.push(Command::DeviceInsert {
                track: own.into(),
                position,
                kind,
                chain: None,
            });
        }
        for param in [ParamId::EqBell1Db, ParamId::EqBell2Db] {
            commands.push(Command::DeviceSetParam {
                track: own.into(),
                device: position.into(),
                param,
                value: 3.0.into(),
            });
        }
    }
    let stress = Stress {
        tracks: voices,
        ..Stress::FULL
    };
    session(every_track_playing(stress, busy_tones)?, &commands)
}

/// 長い履歴を持つデバイスの重さ: 上限の数のストリップすべてにディレイ (行き来、左右のずれ) が 1 つずつ、上限の数のリターンすべてに
/// リバーブが 1 つずつある。リターンでないトラックは 4 和音を鳴らし続け、すべてのリターンへ送る。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_strips_echoing() -> Result<Session, BuildError> {
    let voices = MAX_TRACKS - MAX_RETURNS;
    let mut commands: Vec<Command> = (0..MAX_RETURNS)
        .map(|_| Command::ReturnAdd {
            name: "Room".to_owned(),
        })
        .collect();
    for own in 1..=MAX_TRACKS {
        let track = own.into();
        let position = if own <= voices { 2 } else { 1 };
        let set = |param, value: ParamValue| Command::DeviceSetParam {
            track,
            device: position.into(),
            param,
            value,
        };
        if own > voices {
            commands.push(Command::DeviceInsert {
                track,
                position,
                kind: DeviceKind::Reverb,
                chain: None,
            });
            commands.push(set(ParamId::ReverbSize, 1.0.into()));
        } else {
            commands.extend((voices + 1..=MAX_TRACKS).map(|to| Command::SendSet {
                track: own.into(),
                to: to.into(),
                level_db: -36.0,
            }));
        }
        commands.push(Command::DeviceInsert {
            track,
            position,
            kind: DeviceKind::Delay,
            chain: None,
        });
        commands.push(set(ParamId::DelayMode, DelayMode::PingPong.into()));
        commands.push(set(ParamId::DelayOffsetMs, 7.0.into()));
    }
    let stress = Stress {
        tracks: voices,
        ..Stress::FULL
    };
    session(every_track_playing(stress, busy_tones)?, &commands)
}

/// [`all_tracks_busy`] のマスターに、リバーブ、コンプレッサー、リミッターを挿したもの。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_mastered() -> Result<Session, BuildError> {
    let commands = on_master(
        [
            DeviceKind::Reverb,
            DeviceKind::Compressor,
            DeviceKind::Limiter,
        ],
        &[
            (2, ParamId::CompThresholdDb, -30.0),
            (3, ParamId::LimInputDb, 12.0),
        ],
    );
    session(all_tracks_busy()?, &commands)
}

/// 上限の数のトラックすべてに、1 つ前のトラックを鍵にするコンプレッサーを `per_strip` 個ずつ挿したもの (先頭のトラックだけは、
/// 自分の入力)。鍵が端まで数珠つなぎになるので、トラックごとに遅れが違い、鍵にも音にも、そろえるための遅れが入る。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_strips_keyed(per_strip: usize) -> Result<Session, BuildError> {
    let mut commands = Vec::new();
    for own in 1..=MAX_TRACKS {
        for _ in 0..per_strip {
            commands.push(Command::DeviceInsert {
                track: own.into(),
                position: 2,
                kind: DeviceKind::Compressor,
                chain: None,
            });
            commands.extend((own > 1).then(|| Command::DeviceSetKey {
                track: own.into(),
                device: 2.into(),
                source: Some((own - 1).into()),
            }));
            let values: [(ParamId, ParamValue); 4] = [
                (ParamId::CompThresholdDb, (-40.0).into()),
                (ParamId::CompDetector, Detector::Rms.into()),
                (ParamId::CompKeyLowCut, BandSwitch::Enabled.into()),
                (ParamId::CompKeyHighCut, BandSwitch::Enabled.into()),
            ];
            commands.extend(values.map(|(param, value)| Command::DeviceSetParam {
                track: own.into(),
                device: 2.into(),
                param,
                value,
            }));
        }
    }
    session(all_tracks_busy()?, &commands)
}

/// [`all_tracks_busy`] の、すべてのトラックに、EQ (6 バンドすべてが効く) とサチュレーターを、上限の数まで交互に挿したもの。
/// 先頭の EQ は、60 Hz で長く共振する: 止めたあとも、余韻がチェーンのすべてのデバイスを通り続ける。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_full_of_resonance() -> Result<Session, BuildError> {
    let mut commands = Vec::new();
    let busy = all_tracks_busy()?;
    for (track, own) in (1..).zip(&busy.project().tracks) {
        let set = |device: usize, param, value: ParamValue| Command::DeviceSetParam {
            track: track.into(),
            device: device.into(),
            param,
            value,
        };
        commands.extend(own.devices.iter().skip(1).map(|_| Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        }));
        for device in 2..=MAX_DEVICES_PER_TRACK {
            let kind = if device % 2 == 0 {
                DeviceKind::Eq
            } else {
                DeviceKind::Saturator
            };
            commands.push(Command::DeviceInsert {
                track: track.into(),
                position: device,
                kind,
                chain: None,
            });
            if kind == DeviceKind::Eq {
                commands.extend([
                    set(device, ParamId::EqLowCut, BandSwitch::Enabled.into()),
                    set(device, ParamId::EqLowShelfDb, 1.0.into()),
                    set(device, ParamId::EqBell1Db, 1.0.into()),
                    set(device, ParamId::EqBell2Db, (-1.0).into()),
                    set(device, ParamId::EqHighShelfDb, 1.0.into()),
                    set(device, ParamId::EqHighCut, BandSwitch::Enabled.into()),
                ]);
            }
        }
        commands.extend([
            set(2, ParamId::EqBell1Hz, 60.0.into()),
            set(2, ParamId::EqBell1Q, 20.0.into()),
            set(2, ParamId::EqBell1Db, 24.0.into()),
        ]);
    }
    session(busy, &commands)
}

/// `session` を止めたもの。
///
/// # Errors
///
/// 止めるコマンドが通らなかったとき。
pub fn stopped(session: &Session) -> Result<Session, BuildError> {
    self::session(session.clone(), &[Command::TransportStop])
}

/// `session` ([`all_tracks_equalized_and_saturated`]) の、すべてのトラックの EQ の全バンドの周波数・Q・ゲインを動かしたもの。
/// 2 つの計画を交互に鳴らすと、どのバンドの値も、いつも向かう途中になる。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn equalizers_moved(session: &Session) -> Result<Session, BuildError> {
    let mut commands = Vec::new();
    for track in 1..=session.project().tracks.len() {
        for param in DeviceKind::Eq.params() {
            let ParamValue::Number(default) = param.descriptor().default else {
                continue;
            };
            // 既定値も、上の例の値 (±3 dB) も動く。ゲインは 0 dB のまわり、ほかは既定値の 1.5 倍。
            let value = if default == 0.0 { 6.0 } else { default * 1.5 };
            commands.push(Command::DeviceSetParam {
                track: track.into(),
                device: 2.into(),
                param: *param,
                value: value.into(),
            });
        }
    }
    self::session(session.clone(), &commands)
}

/// [`all_tracks_equalized_and_saturated`] の、すべてのトラックの EQ の全バンドの周波数・Q・ゲインを、`beats` 拍のクリップの
/// エンベロープ (`points` 個の点。上下に往復する) で動かしたもの。どのバンドの値も、線 (`Linear`) なら毎フレーム変わり、段
/// (`Hold`) なら点のたびに飛ぶ。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_enveloped(
    points: usize,
    shape: PointShape,
    beats: f64,
) -> Result<Session, BuildError> {
    let busy = all_tracks_equalized_and_saturated()?;
    let mut commands = Vec::new();
    for (index, track) in busy.project().tracks.iter().enumerate() {
        let Some(eq) = track.devices.get(1) else {
            continue;
        };
        commands.push(Command::ClipSetLength {
            track: (index + 1).into(),
            scene: 1.into(),
            beats,
        });
        let numbers = DeviceKind::Eq.params().iter();
        commands
            .extend(numbers.filter_map(|param| {
                to_and_fro((index + 1, eq.id, *param), (points, shape), beats)
            }));
    }
    session(busy, &commands)
}

/// `param` を、もとの値と少し上のあいだで往復させる線。数でない値にはない。
fn to_and_fro(
    (track, device, param): (usize, DeviceId, ParamId),
    (points, shape): (usize, PointShape),
    beats: f64,
) -> Option<Command> {
    let ParamValue::Number(default) = param.descriptor().default else {
        return None;
    };
    let up = if default == 0.0 { 6.0 } else { default * 1.5 };
    let points = (0..points).map(|at| EnvelopePoint {
        beat: beats * at as f64 / points as f64,
        value: if at % 2 == 0 { default } else { up }.into(),
        shape,
    });
    Some(Command::EnvelopeSet {
        track: track.into(),
        scene: 1.into(),
        target: EnvelopeTarget::DeviceParam {
            device: Ref::Id { id: device },
            param,
        },
        points: points.collect(),
    })
}

/// [`all_tracks_busy`] のすべてのトラックに EQ を 5 つずつ挿し、対数の目盛りの値 (周波数と Q) を、クリップの線の上限の数だけ、
/// ゆっくりのエンベロープで動かしたもの (#178)。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_with_the_most_eq_lines() -> Result<Session, BuildError> {
    let mut busy = all_tracks_busy()?;
    let inserts = (1..=MAX_TRACKS).flat_map(|track| {
        std::iter::repeat_n(track, 5).map(|track| Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Eq,
            chain: None,
        })
    });
    busy = session(busy, &inserts.collect::<Vec<_>>())?;
    let mut commands = Vec::new();
    for (index, track) in busy.project().tracks.iter().enumerate() {
        // どの EQ にも、同じ数だけ散らす。
        let curved = DeviceKind::Eq.params().iter();
        let lines = curved
            .filter(|own| own.descriptor().scaling == Scaling::Logarithmic)
            .flat_map(|param| {
                let eqs = track.devices.iter();
                let eqs = eqs.filter(|own| own.kind() == DeviceKind::Eq);
                eqs.filter_map(|eq| {
                    let line = (2, PointShape::Linear);
                    to_and_fro((index + 1, eq.id, *param), line, STRESS_CLIP_BEATS)
                })
            });
        commands.extend(lines.take(MAX_ENVELOPES_PER_CLIP));
    }
    session(busy, &commands)
}

/// [`all_tracks_equalized_and_saturated`] の、すべてのトラックのフィルターのカットオフと、EQ の 8 つの値 (4 つのバンドの周波数と
/// ゲイン) を、LFO 2 つ (拍のものと Hz のもの) で `depth` だけ揺らしたもの。どの値も、毎フレーム変わる。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_swaying(depth: f32) -> Result<Session, BuildError> {
    let busy = all_tracks_equalized_and_saturated()?;
    let knobs = [
        ParamId::EqLowShelfHz,
        ParamId::EqLowShelfDb,
        ParamId::EqBell1Hz,
        ParamId::EqBell1Db,
        ParamId::EqBell2Hz,
        ParamId::EqBell2Db,
        ParamId::EqHighShelfHz,
        ParamId::EqHighShelfDb,
    ];
    let mut commands = Vec::new();
    for (index, own) in busy.project().tracks.iter().enumerate() {
        let track = (index + 1).into();
        let find = |kind| own.devices.iter().find(|own| own.kind() == kind);
        let (Some(filter), Some(eq)) = (find(DeviceKind::Filter), find(DeviceKind::Eq)) else {
            continue;
        };
        let aims = std::iter::once((1usize, filter.id, ParamId::CutoffHz))
            .chain(knobs.into_iter().map(|param| (2, eq.id, param)));
        for rate in [LfoRate::Beats(1.0), LfoRate::Hz(3.0)] {
            let shape = LfoShape::Sine;
            commands.push(Command::LfoAdd { track, shape, rate });
        }
        commands.extend(aims.map(|(lfo, id, param)| Command::LfoSetDepth {
            track,
            lfo: lfo.into(),
            target: EnvelopeTarget::DeviceParam {
                device: Ref::Id { id },
                param,
            },
            depth,
        }));
    }
    session(busy, &commands)
}

/// [`all_tracks_busy`] と同じ音の `tracks` 本で、トラックごとに LFO 1 つが、カットオフ (`cutoff`。フィルターはどれもローパス) か、
/// ストリップの音量を揺らしたもの。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn tracks_with_one_lfo(tracks: usize, cutoff: bool) -> Result<Session, BuildError> {
    let stress = Stress {
        tracks,
        ..Stress::FULL
    };
    let busy = every_track_playing(stress, busy_tones)?;
    let mut commands = Vec::new();
    for (index, own) in busy.project().tracks.iter().enumerate() {
        let track = (index + 1).into();
        let filter = own
            .devices
            .iter()
            .find(|own| own.kind() == DeviceKind::Filter);
        let Some(filter) = filter else { continue };
        let device = Ref::Id { id: filter.id };
        commands.push(Command::DeviceSetParam {
            track: (index + 1).into(),
            device: device.into(),
            param: ParamId::Filter,
            value: Filter::Lowpass.into(),
        });
        let (shape, rate) = (LfoShape::Sine, LfoRate::Beats(1.0));
        commands.push(Command::LfoAdd { track, shape, rate });
        let param = ParamId::CutoffHz;
        commands.push(Command::LfoSetDepth {
            track,
            lfo: 1.into(),
            target: if cutoff {
                EnvelopeTarget::DeviceParam { device, param }
            } else {
                EnvelopeTarget::TrackMix {
                    param: MixParam::VolumeDb,
                }
            },
            depth: 0.1,
        });
    }
    session(busy, &commands)
}

/// `busy` の、すべてのトラックに、6 つの音を足すコードと、いちばん速い (32 分 3 連) アルペジエーターを挿したもの。
/// どのステップでも、押さえている音のすべてを鳴らし直す。
fn arpeggiated_everywhere(busy: Session) -> Result<Session, BuildError> {
    let mut commands = Vec::new();
    for track in 1..=busy.project().tracks.len() {
        let insert = |position, kind| Command::DeviceInsert {
            track: track.into(),
            position,
            kind,
            chain: None,
        };
        let set = |device: usize, param, value: ParamValue| Command::DeviceSetParam {
            track: track.into(),
            device: device.into(),
            param,
            value,
        };
        commands.extend([
            insert(1, DeviceKind::Chord),
            set(1, ParamId::Chord1, 3.0.into()),
            set(1, ParamId::Chord2, 7.0.into()),
            set(1, ParamId::Chord3, 12.0.into()),
            set(1, ParamId::Chord4, 15.0.into()),
            set(1, ParamId::Chord5, 19.0.into()),
            set(1, ParamId::Chord6, 24.0.into()),
            insert(2, DeviceKind::Arpeggiator),
            set(2, ParamId::ArpRate, DelaySync::ThirtySecondTriplet.into()),
            set(2, ParamId::ArpStyle, ArpStyle::Chord.into()),
            set(2, ParamId::ArpOctaves, 4.0.into()),
        ]);
    }
    session(busy, &commands)
}

/// 高さの違う 32 個のノートが鳴り続けるすべてのトラックに、コードといちばん速いアルペジエーターを挿し、テンポも上限にしたもの。
/// アルペジエーターが持てる数も、1 ステップで並べる音の数も、上限になる ([`all_notes_arpeggiated`] は、同じ高さが多いので、ならない)。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_pitches_arpeggiated() -> Result<Session, BuildError> {
    let busy = every_track_playing(Stress::FULL, |_| {
        (36..68)
            .map(|pitch| Tone {
                pitch,
                start: 0.0,
                length: STRESS_CLIP_BEATS,
                velocity: 127,
            })
            .collect()
    })?;
    let fast = Command::TempoSet {
        bpm: aoto_core::MAX_BPM,
    };
    session(arpeggiated_everywhere(busy)?, &[fast])
}

/// 曲として作りうる重い状態 ([`all_tracks_busy`]) に、コードといちばん速いアルペジエーター。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_arpeggiated() -> Result<Session, BuildError> {
    arpeggiated_everywhere(all_tracks_busy()?)
}

/// コマンドが許すいちばん重い状態 ([`all_notes_sounding`]) に、コードといちばん速いアルペジエーターを挿し、テンポも上限にしたもの。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_notes_arpeggiated() -> Result<Session, BuildError> {
    let fast = Command::TempoSet {
        bpm: aoto_core::MAX_BPM,
    };
    session(arpeggiated_everywhere(all_notes_sounding()?)?, &[fast])
}

/// `session` ([`all_strips_keyed`]) の、すべてのトラックの先頭のコンプレッサーのしきい値を動かしたもの。2 つの計画を交互に
/// 鳴らすと、どのブロックでも、鍵のある計画を受け取り、値が向かう途中になる。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn compressors_moved(session: &Session) -> Result<Session, BuildError> {
    let tracks = 1..=session.project().tracks.len();
    let commands: Vec<Command> = tracks
        .map(|track| Command::DeviceSetParam {
            track: track.into(),
            device: 2.into(),
            param: ParamId::CompThresholdDb,
            value: (-30.0).into(),
        })
        .collect();
    self::session(session.clone(), &commands)
}

/// [`all_tracks_busy`] の、すべてのトラックにリバーブを挿した状態。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_reverberating() -> Result<Session, BuildError> {
    let busy = all_tracks_busy()?;
    let commands: Vec<Command> = (1..=busy.project().tracks.len())
        .map(|track| Command::DeviceInsert {
            track: track.into(),
            position: 2,
            kind: DeviceKind::Reverb,
            chain: None,
        })
        .collect();
    session(busy, &commands)
}

/// `session` ([`all_tracks_reverberating`]) の、すべてのリバーブの残響時間を、既定値から離した状態。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn reverbs_moved(session: &Session) -> Result<Session, BuildError> {
    let commands: Vec<Command> = (1..=session.project().tracks.len())
        .map(|track| Command::DeviceSetParam {
            track: track.into(),
            device: 2.into(),
            param: ParamId::ReverbDecayS,
            value: 8.0.into(),
        })
        .collect();
    self::session(session.clone(), &commands)
}

/// [`all_notes_looping`] のループの終わり (拍)。コマンドが許すいちばん短い範囲 (`aoto_core::MIN_LOOP_BEATS`)。
pub const LOOPING_END_BEATS: f64 = aoto_core::MIN_LOOP_BEATS;

/// トランスポートのループを、いちばん短い間隔で折り返し続ける状態: [`all_notes_sounding`] に、いちばん短いループ
/// (曲の頭から [`LOOPING_END_BEATS`] 拍) を入れたもの。折り返すたびに、ブロックを切り、すべてのトラックでクリップの頭を動かす
/// (発音は離さず、鳴らし直しもしない)。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_notes_looping() -> Result<Session, BuildError> {
    session(
        all_notes_sounding()?,
        &[
            Command::LoopSet {
                start: 0.0.into(),
                end: LOOPING_END_BEATS.into(),
            },
            Command::LoopSetEnabled { enabled: true },
        ],
    )
}

/// [`all_notes_looping`] を、折り返しが続けて来る速さ (300 BPM。1/4 拍 = 2,400 フレーム) にしたもの。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_notes_looping_fast() -> Result<Session, BuildError> {
    session(all_notes_looping()?, &[Command::TempoSet { bpm: 300.0 }])
}

/// 待っていた起動が、すべてのトラックで同じフレームに起きる状態: [`all_notes_sounding`] を鳴らしながら、同じシーンを次の拍で
/// 起動し直す。そのフレームで、押さえている発音をすべて離し、すべてのトラックで上限の数のノートを頭から鳴らす。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_launched() -> Result<Session, BuildError> {
    session(
        all_notes_sounding()?,
        &[
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::Quarter,
            },
            Command::SceneLaunch { scene: 1.into() },
        ],
    )
}

/// フォローアクションが、いちばん混み合う状態: [`all_notes_sounding`] のすべてのトラックが、999 BPM で、下限 (1/4 拍) を少しずつ
/// 超えた長さごとに頭からやり直す。長さがトラックごとに違うので、どのブロックでも、あちこちのフレームで起きる。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_following() -> Result<Session, BuildError> {
    let mut commands = vec![Command::TempoSet { bpm: 999.0 }];
    for (track, step) in (1..=MAX_TRACKS).zip(1u16..) {
        commands.push(Command::ClipSetLength {
            track: track.into(),
            scene: 1.into(),
            beats: 0.25 + f64::from(step) / 1024.0,
        });
        commands.push(Command::ClipSetFollow {
            track: track.into(),
            scene: 1.into(),
            count: 1,
            unit: FollowUnit::Loops,
            a: FollowDeed::Again,
            chance_a: 100,
            b: FollowDeed::Nothing,
            chance_b: 0,
        });
    }
    session(all_notes_sounding()?, &commands)
}

/// 曲の境が、いちばん混み合う状態: [`all_tracks_following`] と同じく上限の数の発音が鳴り続け、すべてのトラックに、1/4 拍を少しずつ超えた長さの別々の
/// クリップが、すき間なく並ぶ。最初の境は、トラックごとに 1 フレームほどずつずれる。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_in_a_song() -> Result<Session, BuildError> {
    let mut commands = vec![Command::TempoSet { bpm: 999.0 }];
    for (track, step) in (1..=MAX_TRACKS).zip(1u16..) {
        // 999 BPM・48 kHz で、1 フレームは 1/2,883 拍。
        let length = 0.25 + f64::from(step) / 2_883.0;
        commands.extend((0..PLACEMENTS_IN_A_SONG).map(|nth| Command::ArrangeAdd {
            track: track.into(),
            scene: 1.into(),
            start: SongPosition::Beats(f64::from(nth) * length),
            length: Some(length),
        }));
    }
    // すべての配置とスロットのノートを合わせて、文書の上限 (400,000) に収まる数。発音の上限よりは多いので、鳴る数は変わらない。
    let own = every_track_playing(Stress::FULL, |track| {
        let tones = (0..400).map(|index| Tone {
            pitch: pitch_of(track + index),
            start: 0.0,
            length: STRESS_CLIP_BEATS,
            velocity: 127,
        });
        tones.collect()
    });
    session(own?, &commands)
}

/// 上限の数の配置が、`tracks` 本のトラックに、同じ数ずつ並ぶ曲。1 つのクリップは 64 ノート。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn a_full_song(tracks: usize) -> Result<Session, BuildError> {
    let named = |name: &str| name.to_owned();
    let mut commands = vec![Command::SceneAdd { name: named("A") }];
    for track in 1..=tracks {
        commands.push(Command::TrackAdd { name: named("T") });
        commands.push(Command::ClipSet {
            track: track.into(),
            scene: 1.into(),
            name: named("C"),
        });
        commands.extend((0..64u8).map(|note| Command::NoteAdd {
            track: track.into(),
            scene: 1.into(),
            pitch: 32 + note,
            start: f64::from(note) / 16.0,
            length: 0.05,
            velocity: 100,
        }));
        let each = u32::try_from(MAX_PLACEMENTS / tracks.max(1)).unwrap_or(0);
        commands.extend((0..each).map(|nth| Command::ArrangeAdd {
            track: track.into(),
            scene: 1.into(),
            start: SongPosition::Beats(f64::from(nth) * 4.0),
            length: Some(4.0),
        }));
    }
    session(Session::default(), &commands)
}

/// 書き出す 8,192 フレーム (999 BPM で 2.8 拍) を覆う数。
const PLACEMENTS_IN_A_SONG: u16 = 12;

/// [`Session::demo`] のドロップを並べた曲 (174 BPM の 4.5 拍。書き出す 2 秒は 5.8 拍): 頭から鳴るもの、途中から入るもの、空白、分けて片方の線を
/// 変えたもの、ノートの途中で終わるもの。
///
/// # Errors
///
/// コマンドが通らなかったとき。
pub fn demo_song() -> Result<Session, BuildError> {
    let add = |track: usize, start: f64, length: f64| Command::ArrangeAdd {
        track: track.into(),
        scene: 3.into(),
        start: SongPosition::Beats(start),
        length: Some(length),
    };
    let trim = |track: usize, start: f64, end: f64| Command::ArrangeTrim {
        track: track.into(),
        placement: 1.into(),
        start: SongPosition::Beats(start),
        end: SongPosition::Beats(end),
    };
    let commands = [
        add(1, 0.0, 1.5),
        add(1, 2.0, 2.0),
        add(2, 0.0, 4.0),
        trim(2, 0.63, 3.3),
        add(3, 0.5, 4.0),
        Command::ArrangeSplit {
            track: 3.into(),
            placement: 1.into(),
            at: SongPosition::Beats(1.9),
        },
    ];
    let song = session(Session::demo(), &commands)?;
    let right = song.project().tracks.get(2).and_then(|own| own.song.get(1));
    let line = right.map(|own| envelope(3, own.clip.id, "track_mix/pan", "0:-1 1:1 2:-0.5"));
    let line = line.transpose()?;
    session(song, line.as_slice())
}

/// [`demo_song`] に、曲の時間の線を足したもの: 配置のないところもまたぐ音量、配置の線と同じ先のパン、フィルター、リターンのディレイの深さ。
///
/// # Errors
///
/// コマンドが通らなかったとき。
pub fn demo_song_with_lines() -> Result<Session, BuildError> {
    let song = demo_song()?;
    let back = song.project().tracks.len() + 1;
    let along = |track: usize, to: &str, points: &str| {
        let mut own = envelope(track, 1, to, points)?;
        if let Command::EnvelopeSet { scene, .. } = &mut own {
            *scene = LineHome::Song;
        }
        Ok::<_, BuildError>(own)
    };
    let commands = [
        Command::ReturnAdd { name: "R".into() },
        Command::DeviceInsert {
            track: back.into(),
            position: 1,
            kind: DeviceKind::Delay,
            chain: None,
        },
        Command::SendSet {
            track: 1.into(),
            to: back.into(),
            level_db: -6.0,
        },
        along(1, "track_mix/volume_db", "0:-24 1.8:0 3:-12:hold 3.5:0")?,
        along(2, "track_mix/pan", "0:-1 3:1")?,
        along(3, "track_mix/pan", "0:1:hold 1:-1")?,
        along(back, "device_param/1/delay_feedback", "0:0.1 4:0.8")?,
        along(back, "track_mix/volume_db", "1:-30 2.5:0")?,
    ];
    session(song, &commands)
}

/// [`demo_song`] のマスターを、曲の時間の線で動かしたもの: 頭のフェードインと終わりのフェードアウト、フィルターの開閉。フィルターの前に、
/// 先読みするリミッターがある。
///
/// # Errors
///
/// コマンドが通らなかったとき。
pub fn demo_song_with_a_moving_master() -> Result<Session, BuildError> {
    let along = |to: &str, points: &str| {
        let mut own = envelope(1, 1, to, points)?;
        if let Command::EnvelopeSet { track, scene, .. } = &mut own {
            (*track, *scene) = (Host::Master, LineHome::Song);
        }
        Ok::<_, BuildError>(own)
    };
    let insert = |position, kind| Command::DeviceInsert {
        track: Host::Master,
        position,
        kind,
        chain: None,
    };
    let commands = [
        insert(1, DeviceKind::Limiter),
        insert(2, DeviceKind::Filter),
        Command::DeviceSetParam {
            track: Host::Master,
            device: 2.into(),
            param: ParamId::Filter,
            value: Filter::Lowpass.into(),
        },
        along("track_mix/volume_db", "0:-40 1.5:0:hold 3:0 4:-30")?,
        along(
            "device_param/2/cutoff_hz",
            "0:300 2:9000 3:9000:hold 3.5:800",
        )?,
    ];
    session(demo_song()?, &commands)
}

/// [`all_tracks_mastered`] のマスターの、音量とデバイスの 7 つの値を、曲の時間の線で動かし続けるもの。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_mastered_along_the_song() -> Result<Session, BuildError> {
    let targets = [
        ("track_mix/volume_db", -6.0, 0.0),
        ("device_param/1/reverb_mix", 0.1, 0.6),
        ("device_param/2/comp_threshold_db", -40.0, -10.0),
        ("device_param/2/comp_ratio", 2.0, 8.0),
        ("device_param/2/comp_makeup_db", 0.0, 6.0),
        ("device_param/2/comp_mix", 0.5, 1.0),
        ("device_param/3/lim_input_db", 0.0, 12.0),
        ("device_param/3/lim_ceiling_db", -6.0, 0.0),
    ];
    let commands: Result<Vec<Command>, BuildError> = targets
        .into_iter()
        .map(|(to, low, high)| {
            let points: Vec<String> = (0..64)
                .map(|at| format!("{at}:{}", if at % 2 == 0 { low } else { high }))
                .collect();
            let mut own = envelope(1, 1, to, &points.join(" "))?;
            if let Command::EnvelopeSet { track, scene, .. } = &mut own {
                (*track, *scene) = (Host::Master, LineHome::Song);
            }
            Ok(own)
        })
        .collect();
    session(all_tracks_mastered()?, &commands?)
}

/// ノートが始まるまでの拍 ([`all_notes_waiting`])。
pub const WAITING_BEATS: f64 = 3.0;

/// 鳴っていないノートを数えるだけの重さ: 上限の数のトラックすべてで、上限の数のノートが
/// [`WAITING_BEATS`] 拍めから始まる。それまでは無音で、エンジンの仕事は「いま鳴るノートがあるか」を調べることだけ。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_notes_waiting() -> Result<Session, BuildError> {
    every_track_playing(Stress::FULL, |track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Tone {
                pitch: pitch_of(track + index),
                start: WAITING_BEATS,
                length: STRESS_CLIP_BEATS - WAITING_BEATS,
                velocity: 127,
            })
            .collect()
    })
}

/// 1 フレームも鳴らないノートの洪水: 上限のテンポ (999 BPM) で、1/480 拍 (48 kHz で約 6 フレーム) のクリップが回り、
/// 上限の数のノートがすべてループの頭で始まって、同じフレームの中で終わる。
/// 128 フレームのブロックに、発音と消音が 17 万個以上来るが、音は出ない。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_notes_unheard() -> Result<Session, BuildError> {
    let stress = Stress {
        tempo: 999.0,
        tracks: 1,
        clip_beats: 1.0 / 480.0,
    };
    every_track_playing(stress, |track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Tone {
                pitch: pitch_of(track + index),
                start: 0.0,
                length: 1e-7,
                velocity: 127,
            })
            .collect()
    })
}

/// フレームの境をまたぐ短いノートの洪水: [`all_notes_unheard`] と同じ速いループに、1 フレームに満たない長さ
/// (48 kHz で約 0.87 フレーム) のノートが、上限の数だけ少しずつずれて並ぶ。多くがフレームの境をまたいで、
/// 1 フレームだけ鳴って、余韻に入る。毎フレーム、発音と消音が何百も起きて、発音の置き場の横取りが続く。
/// イベントを取り出す走査と、発音の置き場の重さを測る。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn short_notes_crossing() -> Result<Session, BuildError> {
    let stress = Stress {
        tempo: 999.0,
        tracks: 1,
        clip_beats: 1.0 / 480.0,
    };
    every_track_playing(stress, |track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Tone {
                pitch: pitch_of(track + index),
                start: index as f64 / MAX_NOTES_PER_CLIP as f64 / 480.0,
                length: 0.000_3,
                velocity: 20,
            })
            .collect()
    })
}

/// 1 フレームに集まった短いノート: 上限の数のトラックすべてで、上限の数の、1 フレームより短いノートが、同じ 1 フレームで
/// 鳴り始め、すぐ次のフレームの境をまたいで止まる。クリップは 128 フレームのループなので、128 フレームのブロックごとに 1 度起きる。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn short_notes_on_one_frame() -> Result<Session, BuildError> {
    // 46.875 BPM の 1/480 拍は、48 kHz の 128 フレーム。
    let frame = 1.0 / 480.0 / 128.0;
    let stress = Stress {
        tempo: 46.875,
        clip_beats: 1.0 / 480.0,
        ..Stress::FULL
    };
    every_track_playing(stress, |track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Tone {
                pitch: pitch_of(track + index),
                start: 20.5 * frame,
                length: 0.8 * frame,
                velocity: 20,
            })
            .collect()
    })
}

/// 計画を作る重さを見るもの: 上限の数のトラックすべてで、上限の数のノートが、4 拍のクリップにばらばらの順で
/// 散らばる (`index` 番めのノートは `index * 2053 mod 4096` 番めの位置。並べ直しが、いちばん仕事になる)。
/// ノートの長さは、どれも `length` 拍。120 BPM。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_notes_scattered(length: f64) -> Result<Session, BuildError> {
    let stress = Stress {
        tempo: 120.0,
        ..Stress::FULL
    };
    every_track_playing(stress, |track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Tone {
                pitch: pitch_of(track + index),
                start: (index * 2053 % MAX_NOTES_PER_CLIP) as f64 / MAX_NOTES_PER_CLIP as f64
                    * STRESS_CLIP_BEATS,
                length,
                velocity: 100,
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worst_case_sits_exactly_at_the_limits_commands_enforce() {
        let mut session = all_notes_sounding().expect("build");
        // 手で組み立てたものが、プロジェクトファイルとして受け付けられる (ID が重ならない、など)。
        aoto_file::validation::validate(&session).expect("a valid file");
        aoto_file::validation::validate(&all_tracks_busy().expect("build")).expect("a valid file");
        aoto_file::validation::validate(&all_notes_waiting().expect("build"))
            .expect("a valid file");
        aoto_file::validation::validate(&all_notes_unheard().expect("build"))
            .expect("a valid file");
        aoto_file::validation::validate(&short_notes_crossing().expect("build"))
            .expect("a valid file");
        aoto_file::validation::validate(&all_notes_scattered(0.000_8).expect("build"))
            .expect("a valid file");
        let project = session.project().clone();
        assert_eq!(project.tracks.len(), MAX_TRACKS);
        assert!(project.tracks.iter().all(|track| {
            session.runtime().playing_clip(track) == track.clips[0].as_ref()
                && track.clips[0]
                    .as_ref()
                    .is_some_and(|clip| clip.notes().len() == MAX_NOTES_PER_CLIP)
        }));

        // 上限ちょうどなので、コマンドではこれ以上足せない。
        assert!(session
            .dispatch(&Command::TrackAdd {
                name: "One more".to_owned()
            })
            .is_err());
        assert!(session
            .dispatch(&Command::NoteAdd {
                track: MAX_TRACKS.into(),
                scene: 1.into(),
                pitch: 60,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            })
            .is_err());
        // 上限の内側の編集は通る (コマンドが扱える状態である)。
        session
            .dispatch(&Command::NoteRemove {
                track: 1.into(),
                scene: 1.into(),
                note: 1.into(),
            })
            .expect("remove a note");
    }

    #[test]
    fn the_busy_project_keeps_four_notes_sounding_on_every_track() {
        let session = all_tracks_busy().expect("build");
        assert_eq!(session.project().tracks.len(), MAX_TRACKS);
        for track in &session.project().tracks {
            let clip = track.clips[0].as_ref().expect("clip");
            for step in 0..16 {
                let at = f64::from(step) * 0.25 + 0.1;
                let sounding = clip
                    .notes()
                    .iter()
                    .filter(|note| note.start <= at && at < note.start + note.length)
                    .count();
                assert_eq!(sounding, 4);
            }
        }
    }
}
