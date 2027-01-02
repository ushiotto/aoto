//! 画面のスクリーンショット (apps/desktop/visual) が使う台本を、実際のモデルから作る。
//!
//! 台本 (apps/desktop/visual/scripts/*.ts) は「最初のプロジェクト (と revision、再生の状態)」と「この `Command` を送るとこうなる」の並び。
//! ブラウザの中の偽の API (apps/desktop/visual/fakeApi.ts) は、送られた `Command` に台本の結果を返すだけで、
//! モデルを TypeScript で作り直さない。台本の手は、画面が送るのと同じ形で書く: 対象は、番号ではなく ID で指す
//! (番号は、CLI や Undo で並びが変わると別のものを指す)。結果はここで `Session::dispatch` が出したものなので、
//! モデルを変えると台本が合わなくなり、このテストが落ちる。直すには `scripts/update-visual.sh`。

#![cfg(test)]

use std::path::PathBuf;

use aoto_core::{
    driven_values, Aftermath, ArpStyle, AssetSource, BandSwitch, ChainPlace, Command, DelayMode,
    DelaySync, DeviceId, DeviceKind, Distortion, Filter, FollowDeed, FollowUnit, Generation, Host,
    HostRef, Instrument, LaunchQuantize, LfoRate, LfoShape, LfoStart, LineHome, MacroRef,
    MapControl, MapSource, MapTarget, MapTargetRef, MixParam, Override, ParamId, ParamValue,
    Project, RackChainRef, RackRef, Revision, SampleRate, SatShape, ScaleRoot, ScaleType,
    SceneDeed, SceneFollowUnit, Session, SlotPhase, SlotState, SongPosition, SourceKind, Track,
    TrackRef, TrackSource, MAX_DEVICES_PER_TRACK, MAX_GROUP_DEPTH, MAX_MACROS_PER_RACK,
    MAX_RETURNS, MAX_TRACKS,
};
use aoto_engine::loudness::heard::Loud;
use aoto_engine::meters::{Board, Level};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{Engine, Play};
use aoto_ipc::{Changes, Heard, Playhead, ProjectSummary, Writing};
use serde_json::{json, Value};

const UPDATE_ENV: &str = "AOTO_UPDATE_GUI_SCRIPTS";

/// 音声の台本。`apps/desktop/src-tauri/src/audio_tests.rs` が、同じ決まり (モデルから作る。手で書き換えない) で作り、検査する。
const AUDIO_SCRIPT: &str = "audio.ts";
/// 保存の競合と、前の起動が残した作業の台本。`gui_dialogs.rs` が、本物の `aoto_app::App` の答えから作る。
const DIALOG_SCRIPT: &str = "dialogs.ts";

/// 画面の操作 1 つ。そのときのプロジェクトを見て、画面が送る `Command` (対象は ID で指す) を作る。
type Step = Box<dyn Fn(&Project) -> Command>;

/// 1 つの台本。`setup` を済ませた状態から始まり、`steps` を順に送る。
struct Script {
    name: &'static str,
    start: Session,
    setup: Vec<Command>,
    steps: Vec<Step>,
    /// 音声の流れがあるアプリの答えにするなら、準備のあとと、1 手ごとに、エンジンが鳴らすフレーム数 (48 kHz)。
    heard: Option<usize>,
    /// メーターに、マスターの聞こえる大きさも入れるか (入れなければ、画面に出ない)。
    loud: bool,
}

fn script(name: &'static str, start: Session) -> Script {
    Script {
        name,
        start,
        setup: Vec::new(),
        steps: Vec::new(),
        heard: None,
        loud: false,
    }
}

impl Script {
    fn setup(mut self, commands: Vec<Command>) -> Self {
        self.setup = commands;
        self
    }

    fn steps(mut self, steps: Vec<Step>) -> Self {
        self.steps = steps;
        self
    }

    fn heard(mut self, frames: usize) -> Self {
        self.heard = Some(frames);
        self
    }

    fn loud(mut self) -> Self {
        self.loud = true;
        self
    }
}

/// 音声スレッドが起動を受け取るだけの長さ (フレーム)。受け取るまでは「待っている」と見えるので、鳴っている画面を撮る台本は、
/// これだけ聞かせる (画面の位置の表示は、まだ動かない)。
const TAKEN: usize = 1;

/// クリップのスロットを押す: `track` 番めのトラックの、`scene` 番めのシーンにあるクリップを鳴らす
/// (番号は、台本を読みやすくするためのもの。送るのは、そのトラックとクリップの ID)。
fn click_clip(track: usize, scene: usize) -> Step {
    Box::new(move |project| {
        let track = &project.tracks[track - 1];
        let clip = track.clips[scene - 1].as_ref().expect("a clip in the slot");
        Command::ClipLaunch {
            track: track.id.into(),
            scene: clip.id.into(),
        }
    })
}

/// 鳴っているトラックの、空のスロットを押す: `track` 番めのトラックを止める。
fn click_empty(track: usize) -> Step {
    Box::new(move |project| Command::TrackStop {
        track: project.tracks[track - 1].id.into(),
    })
}

/// シーンのボタンを押す: `scene` 番めのシーンを鳴らす (送るのは、そのシーンの ID)。
fn click_scene(scene: usize) -> Step {
    Box::new(move |project| Command::SceneLaunch {
        scene: project.scenes[scene - 1].id.into(),
    })
}

/// テンポの ＋ を押す: いまのテンポより 1 速くする。
fn tempo_up() -> Step {
    Box::new(|project| Command::TempoSet {
        bpm: project.tempo_at_start() + 1.0,
    })
}

/// トランスポートの帯の「Play」を押す。
fn press_play() -> Step {
    Box::new(|_| Command::TransportStart)
}

/// トランスポートの帯の「Loop」を押す: ループの入・切を、いまの逆にする。
fn toggle_loop() -> Step {
    Box::new(|project| Command::LoopSetEnabled {
        enabled: !project.transport.loop_range.enabled,
    })
}

/// トランスポートの帯の「Click」を押す: メトロノームの入・切を、いまの逆にする。
fn toggle_click() -> Step {
    Box::new(|project| Command::MetronomeSetEnabled {
        enabled: !project.transport.metronome.enabled,
    })
}

/// メトロノームの設定の欄の、カウントインの ＋ を押す。
fn count_in_up() -> Step {
    Box::new(|project| Command::CountInSet {
        bars: project.transport.metronome.count_in_bars + 1,
    })
}

/// メトロノームの設定の欄の、音量の ＋ を押す。
fn click_level_up() -> Step {
    Box::new(|project| Command::MetronomeSetLevel {
        db: project.transport.metronome.level_db + 1.0,
    })
}

/// ソロのボタンを押す: `track` 番めのトラックのソロを裏返す。
fn toggle_solo(track: usize) -> Step {
    Box::new(move |project| {
        let track = &project.tracks[track - 1];
        Command::TrackSetSolo {
            track: track.id.into(),
            soloed: !track.strip.soloed,
        }
    })
}

/// 拍子とループの範囲を決めてある状態 (7/8、2 小節めの頭から 4 小節めの頭まで)。
fn transport_setup() -> Vec<Command> {
    vec![
        Command::TimeSignatureSet {
            numerator: 7,
            denominator: 8,
        },
        Command::LoopSet {
            start: "2:1".parse().expect("position"),
            end: "4:1".parse().expect("position"),
        },
        Command::TransportSeek {
            position: "2:4:60".parse().expect("position"),
        },
    ]
}

/// デモのミキサーを、ひと通り動かす。マスターを上げてあるので、鳴らすと 0 dB を超える。
fn mixer() -> Vec<Command> {
    let mix = |track: usize, param, value| Command::TrackSetMix {
        track: track.into(),
        param,
        value,
    };
    vec![
        mix(1, MixParam::VolumeDb, 3.0),
        mix(2, MixParam::VolumeDb, -4.0),
        mix(2, MixParam::Pan, -0.5),
        mix(3, MixParam::Pan, 1.0),
        mix(4, MixParam::VolumeDb, -12.0),
        Command::TrackSetSolo {
            track: 1.into(),
            soloed: true,
        },
        Command::TrackSetSolo {
            track: 2.into(),
            soloed: true,
        },
        Command::TrackSetMute {
            track: 5.into(),
            muted: true,
        },
        Command::TrackSetArm {
            track: 4.into(),
            armed: true,
        },
        Command::TrackSetOff {
            track: 6.into(),
            off: true,
        },
        Command::MasterSetVolume { volume_db: 6.0 },
    ]
}

/// `session` を頭から 0.5 秒鳴らしたときのメーター (`aoto_ipc::Meters` と同じ形)。
/// 画像と台本が OS による最下位ビットの違いで変わらないよう、dB は整数に丸める。
fn meters(session: &Session, loud: bool) -> Value {
    let plan = RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        48_000,
    );
    let mut engine = Engine::playing(48_000, Play::Song).with_loudness();
    engine.render(&plan, &mut vec![0.0; 48_000]);
    let board = Board::default();
    engine.publish_meters(&board);
    let reading = board.read().expect("written");
    let meter = |level: Level| {
        let db = |side: f32| (side > 0.0).then(|| (20.0 * side.log10()).round());
        json!({"peak_db": level.peak.map(db), "rms_db": level.rms.map(db), "samples_over_0db": level.over, "samples_not_finite": level.non_finite})
    };
    let tracks = session.project().tracks.iter();
    let tracks: Vec<Value> = tracks
        .map(|track| json!({"id": track.id, "meter": meter(reading.track(track.id))}))
        .collect();
    let devices = session.project().tracks.iter().flat_map(|own| &own.devices);
    let rate = SampleRate::clamped(48_000);
    let waits = aoto_engine::route::key_waits(session.project(), rate);
    let reductions: Vec<Value> = devices
        .filter(|own| matches!(own.kind(), DeviceKind::Compressor | DeviceKind::Limiter))
        .map(|own| {
            let wait = waits.iter().find(|(id, _)| *id == own.id);
            json!({
                "device": own.id,
                "reduction_db": reading.reduction_db(own.id).round(),
                "key_wait_frames": wait.map_or(0, |(_, wait)| *wait),
            })
        })
        .collect();
    let mut told =
        json!({"tracks": tracks, "master": meter(reading.master()), "reductions": reductions});
    if loud {
        let mut heard = Loud::default();
        for hop in engine.loudness_hops() {
            heard.add(hop);
        }
        let heard = heard.of(Generation::FIRST).expect("measured");
        told["loudness"] = json!({
            "momentary_lufs": heard.momentary.map(f64::round),
            "short_term_lufs": heard.short_term.map(f64::round),
            "integrated_lufs": heard.integrated.map(f64::round),
            "true_peak_db": heard.true_peak.map(f64::round),
            "missing_ms": heard.missed * 100,
        });
    }
    told
}

fn track_add(name: &str) -> Command {
    Command::TrackAdd {
        name: name.to_owned(),
    }
}

fn scene_add(name: &str) -> Command {
    Command::SceneAdd {
        name: name.to_owned(),
    }
}

fn clip_set(track: usize, scene: usize, name: &str) -> Command {
    Command::ClipSet {
        track: track.into(),
        scene: scene.into(),
        name: name.to_owned(),
    }
}

fn note_add(track: usize, scene: usize, pitch: u8, start: f64, length: f64) -> Command {
    Command::NoteAdd {
        track: track.into(),
        scene: scene.into(),
        pitch,
        start,
        length,
        velocity: 100,
    }
}

/// デモに 10 トラック足して 16 トラックにする (横にあふれる)。音作りの値もいくつか動かしておく。
fn many_tracks() -> Vec<Command> {
    let mut commands: Vec<Command> = (7..=16).map(|n| track_add(&format!("Track {n}"))).collect();
    commands.extend([
        Command::tune(7, ParamId::GainDb, 6.0),
        Command::tune(8, ParamId::DriveDb, 24.0),
        Command::tune(9, ParamId::Instrument, Instrument::Hat),
        Command::tune(10, ParamId::CrushBits, 4),
        clip_set(12, 2, "Clip 2"),
        clip_set(16, 6, "Clip 6"),
    ]);
    commands
}

/// 名前が欄に収まらないとき。
fn long_names() -> Vec<Command> {
    vec![
        track_add("Sub Bass With A Very Long Descriptive Name"),
        track_add("とても長い名前のトラックその二番目"),
        track_add("X"),
        scene_add("Introduction Before The First Drop"),
        scene_add("ブレイクのあとの長い長いビルドアップ"),
        scene_add("B"),
        clip_set(1, 1, "Reese Fold Variation 12 (resampled, bounced)"),
        clip_set(2, 2, "グラニュラーで引き伸ばしたパッドの素材"),
        clip_set(3, 3, "C"),
        note_add(1, 1, 36, 0.0, 1.0),
        note_add(1, 1, 43, 1.5, 0.5),
        Command::ClipLaunch {
            track: 2.into(),
            scene: 2.into(),
        },
        // A も B も、長い名前のシーンを名指しする。
        Command::SceneSetFollow {
            scene: 2.into(),
            count: 1_024,
            unit: SceneFollowUnit::Bars,
            a: SceneDeed::Scene { scene: 1.into() },
            chance_a: 100,
            b: SceneDeed::Scene { scene: 2.into() },
            chance_b: 0,
        },
    ]
}

/// [`long_names`] で、MIDI の割り当てが 4 つあるトラックを消したところ。
fn mappings_lost() -> Vec<Command> {
    let mut commands = long_names();
    let targets = [
        "track_mix/1/volume_db",
        "track_mix/1/pan",
        "track_mute/1",
        "track_solo/1",
    ];
    commands.extend(targets.iter().enumerate().map(|(index, target)| {
        let (source, target) = (format!("1/cc/{}", 20 + index), target.parse());
        Command::MappingAdd {
            source: source.parse().expect("a source"),
            target: target.expect("a target"),
        }
    }));
    commands.push(Command::TrackRemove { track: 1.into() });
    commands
}

/// `track` 番めのトラックの `scene` 番めのクリップを、曲の `start` 拍から `length` 拍ぶん置く。
fn arrange(track: usize, scene: usize, start: f64, length: f64) -> Command {
    Command::ArrangeAdd {
        track: track.into(),
        scene: scene.into(),
        start: SongPosition::Beats(start),
        length: Some(length),
    }
}

/// 曲を鳴らしている: 1 本は起動したクリップを鳴らしていて、次の小節で曲に戻る。1 本は止めてある。
fn song() -> Vec<Command> {
    let mut commands = vec![
        clip_set(1, 1, "Kick Intro"),
        clip_set(2, 1, "Sub"),
        clip_set(3, 1, "A Lead With A Very Long Descriptive Name"),
        clip_set(4, 1, "Hats"),
        Command::LoopSet {
            start: 16.0.into(),
            end: 32.0.into(),
        },
        Command::LoopSetEnabled { enabled: true },
    ];
    commands.extend((0..8_u8).map(|n| arrange(1, 1, f64::from(n) * 8.0, 8.0)));
    commands.extend([
        arrange(2, 1, 16.0, 16.0),
        arrange(2, 1, 40.0, 24.0),
        arrange(3, 1, 0.0, 12.0),
        arrange(3, 1, 32.0, 32.0),
        arrange(4, 1, 8.0, 56.0),
        Command::ClipLaunch {
            track: 3.into(),
            scene: 1.into(),
        },
        Command::TrackStopNow { track: 4.into() },
        Command::ArrangeReturn {
            track: Some(3.into()),
            now: false,
        },
    ]);
    commands
}

/// `track` 番めのトラックの、曲の時間の線。書き方は [`envelope`] と同じ。
fn song_line(track: usize, target: &str, points: &str) -> Command {
    Command::EnvelopeSet {
        track: track.into(),
        scene: LineHome::Song,
        target: target.parse().expect("a target"),
        points: points
            .split_whitespace()
            .map(|point| point.parse().expect("a point"))
            .collect(),
    }
}

/// [`song`] に、曲の時間の線: 手で上書きした、曲がった線のある音量 (1 本め)、線と段のある音量 (2 本め)、曲から離れているトラックのパン (3 本め)。
fn song_lines() -> Vec<Command> {
    let mut commands = song();
    commands.extend([
        song_line(1, "track_mix/volume_db", "0:-18:0.5 16:0 48:0 64:-24"),
        song_line(
            2,
            "track_mix/volume_db",
            "8:-24 24:-3 32:-12:hold 44:0:hold 48:-6 60:-30",
        ),
        song_line(3, "track_mix/pan", "0:-0.6 32:0.6 64:-0.6"),
        Command::TrackSetMix {
            track: 1.into(),
            param: MixParam::VolumeDb,
            value: -9.0,
        },
    ]);
    commands
}

/// [`song_lines`] に、マスターの線: 上がって始まり、消えて終わる音量と、開いていくフィルター。フィルターを回すマクロの線もあり、先の 1 つは、自分の
/// 線のほうが先。
fn song_lines_master() -> Vec<Command> {
    let on_master = |target: &str, points: &str| {
        let mut line = song_line(1, target, points);
        if let Command::EnvelopeSet { track, .. } = &mut line {
            *track = Host::Master;
        }
        line
    };
    let mut commands = song_lines();
    commands.extend([
        Command::DeviceInsert {
            track: Host::Master,
            position: 1,
            kind: DeviceKind::Filter,
            chain: None,
        },
        on_master("track_mix/volume_db", "0:-60 8:0 48:0 64:-60"),
        on_master("device_param/1/cutoff_hz", "0:200 32:9000"),
    ]);
    commands.extend(racked(Host::Master, 1, (1, 1), 1));
    commands.extend(macro_of(
        Host::Master,
        1,
        (1, "Bloom", 0.5),
        &[
            (1, ParamId::CutoffHz, 200.0, 9_000.0),
            (1, ParamId::Resonance, 0.0, 0.8),
        ],
    ));
    commands.push(on_master("macro/1.1", "0:0.1 24:0.9:0.5 40:0.4 64:0.1"));
    commands
}

/// 全体を見せると、短い配置が 1 つずつは見えない曲: 続いている 200 個、すき間のある 100 個、同じ長さの 1 個。
/// 右の端に足したトラックには、両端にフェードの付いた音が 1 つ。
fn song_long() -> Vec<Command> {
    let mut commands = vec![
        clip_set(1, 1, "One"),
        clip_set(2, 1, "Touching"),
        clip_set(3, 1, "Apart"),
        arrange(1, 1, 0.0, 400.0),
        arrange(1, 1, 1600.0, 400.0),
    ];
    commands.extend((0..200_u32).map(|n| arrange(2, 1, f64::from(n) * 2.0, 2.0)));
    commands.extend((0..100_u32).map(|n| arrange(3, 1, f64::from(n) * 12.0, 2.0)));
    let source = AssetSource {
        name: "swell.wav".to_owned(),
        content: format!("sha256:{:064x}:2000000", 1)
            .parse()
            .expect("content"),
        channels: 1,
        sample_rate: 48_000,
        frames: 480_000,
    };
    let sounds = Session::demo().project().tracks.len() + 1;
    commands.extend([
        Command::AudioTrackAdd {
            name: "Swell".to_owned(),
        },
        Command::AssetAdd {
            source: Box::new(source),
        },
        Command::ClipSetAudio {
            track: sounds.into(),
            scene: 1.into(),
            asset: 1.into(),
            name: Some("Swell".to_owned()),
        },
        arrange(sounds, 1, 400.0, 1200.0),
        Command::ArrangeFade {
            track: sounds.into(),
            placement: 1.into(),
            fade_in: Some(400.0),
            fade_out: Some(200.0),
        },
    ]);
    // 拍子の変化。あとの 2 つは近くて、前のほうの旗には、字が入らない。
    commands.extend([(400.0, 7, 8), (1200.0, 3, 4), (1212.0, 4, 4)].map(
        |(at, numerator, denominator)| Command::SignatureChangeSet {
            at: at.into(),
            numerator,
            denominator,
        },
    ));
    // テンポの変化も、あとの 2 つは近い。
    commands.extend(
        [(200.0, 92.5), (1200.0, 174.0), (1216.0, 120.0)]
            .map(|(at, bpm)| Command::TempoChangeSet { at: at.into(), bpm }),
    );
    commands
}

/// 32 トラック × 32 シーン (縦にも横にもあふれる)。四隅と対角にクリップを置き、端のトラックを鳴らしておく。
fn grid_32x32() -> Vec<Command> {
    let mut commands: Vec<Command> = (1..=32).map(|n| track_add(&format!("Track {n}"))).collect();
    commands.extend((1..=32).map(|n| scene_add(&format!("Scene {n}"))));
    commands.extend((1..=32).map(|n| clip_set(n, n, &format!("Clip {n}"))));
    commands.extend([
        clip_set(1, 32, "Bottom Left"),
        clip_set(32, 1, "Top Right"),
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
        Command::ClipLaunch {
            track: 32.into(),
            scene: 32.into(),
        },
    ]);
    commands
}

/// `track` 番めのトラックの、`position` 番めに `kind` を挿す。
fn insert(track: usize, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    }
}

/// `track` 番めのトラックの、`device` 番めのデバイスの値を決める。
fn set(track: usize, device: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: track.into(),
        device: device.into(),
        param,
        value: value.into(),
    }
}

/// `device` 番めの EQ の、6 つのバンドをすべて入れて、曲線に形を付ける。
fn shaped_eq(track: usize, device: usize) -> Vec<Command> {
    let on = BandSwitch::Enabled;
    vec![
        set(track, device, ParamId::EqLowCut, on),
        set(track, device, ParamId::EqLowCutHz, 40.0),
        set(track, device, ParamId::EqLowShelfHz, 150.0),
        set(track, device, ParamId::EqLowShelfDb, 6.0),
        set(track, device, ParamId::EqBell1Db, -9.5),
        set(track, device, ParamId::EqBell1Q, 4.0),
        set(track, device, ParamId::EqBell2Db, 8.0),
        set(track, device, ParamId::EqHighShelfDb, -4.0),
        set(track, device, ParamId::EqHighCut, on),
        set(track, device, ParamId::EqHighCutHz, 16_000.0),
    ]
}

/// 短いチェーン: 音源 → 歪み → クラッシャー → フィルター → 音量 → EQ → サチュレーター。
/// EQ は、ベル 2 つを動かしただけ (カットは切)。
fn chain_short() -> Vec<Command> {
    vec![
        insert(1, 6, DeviceKind::Eq),
        set(1, 6, ParamId::EqBell1Db, 6.0),
        set(1, 6, ParamId::EqBell2Db, -4.0),
        insert(1, 7, DeviceKind::Saturator),
        set(1, 7, ParamId::SatShape, SatShape::Diode),
        set(1, 7, ParamId::SatDriveDb, 24.0),
        set(1, 7, ParamId::SatOutputDb, 6.0),
        set(1, 7, ParamId::SatMix, 0.75),
    ]
}

/// `track` の `first` から `last` 番めを、`chains` 本のチェーンのあるラックにする。デバイスは、はじめのチェーンに 1 つずつ (余りは最後の
/// チェーンに) 入り、足りないチェーンは空のまま。どのチェーンも、ミュートしない。
fn racked(
    track: Host<TrackRef>,
    rack: usize,
    (first, last): (usize, usize),
    chains: usize,
) -> Vec<Command> {
    let rack = RackRef::from(rack);
    let mut commands = vec![Command::RackGroup {
        track,
        first: first.into(),
        last: last.into(),
    }];
    for chain in 2..=chains {
        commands.push(Command::RackChainAdd {
            track,
            rack,
            name: None,
        });
        commands.push(Command::RackChainSetMute {
            track,
            rack,
            chain: chain.into(),
            muted: false,
        });
    }
    // うしろのデバイスから、場所はそのままで移す。
    commands.extend((first + 1..=last).rev().map(|position| {
        let chain = (position - first + 1).min(chains).into();
        Command::DeviceMove {
            track,
            device: position.into(),
            position,
            chain: Some(ChainPlace::Within { rack, chain }),
        }
    }));
    commands
}

fn rack_chain(
    track: Host<TrackRef>,
    chain: usize,
    name: &str,
    gain_db: f32,
    muted: bool,
) -> [Command; 3] {
    let (rack, chain) = (RackRef::from(1), RackChainRef::from(chain));
    let name = name.to_owned();
    [
        Command::RackChainRename {
            track,
            rack,
            chain,
            name,
        },
        Command::RackChainSetGain {
            track,
            rack,
            chain,
            gain_db,
        },
        Command::RackChainSetMute {
            track,
            rack,
            chain,
            muted,
        },
    ]
}

/// ラックが 2 つ: 開いているチェーン、ミュート中、長い名前、空 (音がそのまま出る) の 4 本のものと、1 本だけのもの。
fn chain_racks() -> Vec<Command> {
    let track = Host::Track(1.into());
    let mut commands = vec![
        insert(1, 2, DeviceKind::Eq),
        insert(1, 7, DeviceKind::Saturator),
        set(1, 3, ParamId::DriveDb, 12.0),
    ];
    commands.extend(racked(track, 1, (3, 5), 4));
    commands.extend(rack_chain(track, 1, "Clean", 0.0, false));
    commands.extend(rack_chain(track, 2, "Dirt", -12.5, true));
    commands.extend(rack_chain(
        track,
        3,
        "Dark filter for the second half of the drop",
        -6.0,
        false,
    ));
    commands.extend(racked(track, 2, (6, 7), 1));
    commands.push(Command::RackSetBypass {
        track,
        rack: 2.into(),
        bypassed: true,
    });
    commands
}

/// [`chain_racks`] のうしろに、ほかのトラックを鍵にしたコンプレッサー (ラックに入れられない)。
fn chain_racks_refusing() -> Vec<Command> {
    let mut commands = chain_racks();
    commands.push(insert(1, 8, DeviceKind::Compressor));
    commands.push(Command::DeviceSetKey {
        track: Host::Track(1.into()),
        device: 8.into(),
        source: Some(2.into()),
    });
    commands
}

/// `track` の `rack` 番めのラックに、名前 `name` で、先 `targets` (デバイスの番号、パラメータ、範囲) を回すマクロ `number` を足し、`at` まで回す。
fn macro_of(
    track: Host<TrackRef>,
    rack: usize,
    (number, name, at): (usize, &str, f32),
    targets: &[(usize, ParamId, f32, f32)],
) -> Vec<Command> {
    let own = MacroRef::Within {
        rack: rack.into(),
        r#macro: number.into(),
    };
    let mut commands = vec![Command::MacroAdd {
        track,
        rack: rack.into(),
        name: (!name.is_empty()).then(|| name.to_owned()),
    }];
    commands.extend(
        targets
            .iter()
            .map(|(device, param, from, to)| Command::MacroMap {
                track,
                r#macro: own,
                device: (*device).into(),
                param: *param,
                from: Some(*from),
                to: Some(*to),
            }),
    );
    commands.push(Command::MacroSet {
        track,
        r#macro: own,
        value: at,
    });
    commands
}

/// [`chain_racks`] のはじめのラックに、マクロが 3 つ: 先が 3 つのもの (1 つは、ずれている)、長い名前のもの、名前も先もないもの。
fn chain_rack_macros() -> Vec<Command> {
    let track = Host::Track(1.into());
    let mut commands = chain_racks();
    commands.extend(macro_of(
        track,
        1,
        (1, "Push", 0.44),
        &[
            (3, ParamId::DriveDb, 0.0, 24.0),
            (5, ParamId::CutoffHz, 8_000.0, 200.0),
            (5, ParamId::Resonance, 0.0, 0.6),
        ],
    ));
    commands.extend(macro_of(track, 1, (2, "Darker and darker", 1.0), &[]));
    commands.extend(macro_of(track, 1, (3, "", 0.0), &[]));
    // 先の 1 つを、手で直に回したところ: マクロの位置から、ずれている。
    commands.push(Command::DeviceSetParam {
        track,
        device: 3.into(),
        param: ParamId::DriveDb,
        value: 20.0.into(),
    });
    commands
}

/// [`chain_rack_macros`] の、先のあるデバイスを 1 つ消したところ。
fn chain_rack_macros_dropped() -> Vec<Command> {
    let mut commands = chain_rack_macros();
    commands.push(Command::DeviceRemove {
        track: Host::Track(1.into()),
        device: 5.into(),
    });
    commands
}

/// マクロと線と LFO の動かすチェーンを、複製したところ。線と LFO は、もとのチェーンに残る。
fn chain_rack_copied() -> Vec<Command> {
    let (track, own) = (Host::Track(1.into()), 1.into());
    let mut commands = vec![set(1, 2, ParamId::DriveDb, 12.0)];
    commands.extend(racked(track, 1, (2, 3), 1));
    commands.extend(rack_chain(track, 1, "Dirt", -6.0, false));
    commands.extend(macro_of(
        track,
        1,
        (1, "Push", 0.5),
        &[(2, ParamId::DriveDb, 0.0, 24.0)],
    ));
    let drive = || "device_param/2/drive_db".parse().expect("a target");
    let points = ["0:6", "2:18"].map(|own| own.parse().expect("a point"));
    commands.extend([
        Command::EnvelopeSet {
            track,
            scene: 1.into(),
            target: drive(),
            points: points.to_vec(),
        },
        Command::LfoAdd {
            track: own,
            shape: LfoShape::Sine,
            rate: LfoRate::Hz(2.0),
        },
        Command::LfoSetDepth {
            track: own,
            lfo: 1.into(),
            target: drive().straight().expect("not a macro"),
            depth: 0.25,
        },
        Command::RackChainDuplicate {
            track,
            rack: 1.into(),
            chain: 1.into(),
        },
    ]);
    commands
}

/// 上限の数 (8 つ) のマクロ。
fn chain_rack_macros_full() -> Vec<Command> {
    let mut commands = chain_racks();
    for number in 1..=MAX_MACROS_PER_RACK {
        let at = (number - 1) as f32 / (MAX_MACROS_PER_RACK - 1) as f32;
        commands.extend(macro_of(Host::Track(1.into()), 1, (number, "", at), &[]));
    }
    commands
}

/// 上限の数 (4 つ) のラックに、上限の数 (4 本) のチェーン。
fn chain_racks_full() -> Vec<Command> {
    let track = Host::Track(1.into());
    let mut commands = chain_full();
    for (rack, ends) in [(1, (2, 5)), (2, (6, 9)), (3, (10, 13)), (4, (14, 16))] {
        commands.extend(racked(track, rack, ends, 4));
    }
    commands
}

/// マスターの、並列のコンプレッサーのラックと、うしろのリミッター。
fn chain_racks_master() -> Vec<Command> {
    let track = Host::Master;
    let insert = |position, kind| Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    };
    let mut commands = vec![
        insert(1, DeviceKind::Eq),
        insert(2, DeviceKind::Compressor),
        insert(3, DeviceKind::Limiter),
        Command::DeviceSetParam {
            track,
            device: 2.into(),
            param: ParamId::CompThresholdDb,
            value: (-40.0).into(),
        },
    ];
    commands.extend(racked(track, 1, (1, 2), 2));
    commands.extend(rack_chain(track, 1, "Dry", 0.0, false));
    commands.extend(rack_chain(track, 2, "Crushed", -9.0, false));
    commands.extend(macro_of(
        track,
        1,
        (1, "Crush", 0.5),
        &[(2, ParamId::CompThresholdDb, -10.0, -40.0)],
    ));
    commands
}

/// 上限 (16 個) までデバイスを挿したチェーン。
fn chain_full() -> Vec<Command> {
    let kinds = [
        DeviceKind::Eq,
        DeviceKind::Saturator,
        DeviceKind::Filter,
        DeviceKind::Gain,
    ];
    (6..=MAX_DEVICES_PER_TRACK)
        .zip(kinds.into_iter().cycle())
        .map(|(position, kind)| insert(1, position, kind))
        .collect()
}

/// 6 つのバンドを使った EQ。
fn chain_eq() -> Vec<Command> {
    let mut commands = vec![insert(1, 2, DeviceKind::Eq)];
    commands.extend(shaped_eq(1, 2));
    commands
}

/// 先頭が、拍に合わせて左右を行き来するディレイ。
fn chain_delay() -> Vec<Command> {
    vec![
        insert(1, 2, DeviceKind::Delay),
        set(1, 2, ParamId::DelaySync, DelaySync::EighthDotted),
        set(1, 2, ParamId::DelayMode, DelayMode::PingPong),
        set(1, 2, ParamId::DelayOffsetMs, -7.5),
        set(1, 2, ParamId::DelayFeedback, 0.65),
    ]
}

/// 先頭がリバーブ。
fn chain_reverb() -> Vec<Command> {
    vec![
        insert(1, 2, DeviceKind::Reverb),
        set(1, 2, ParamId::ReverbSize, 0.8),
        set(1, 2, ParamId::ReverbDecayS, 6.5),
        set(1, 2, ParamId::ReverbPreDelayMs, 30.0),
    ]
}

/// Bass の音源をアナログにしたもの。
fn chain_analog() -> Vec<Command> {
    vec![
        Command::tune(2, ParamId::Instrument, Instrument::Analog),
        Command::tune(2, ParamId::AnWave2, aoto_core::AnalogWave::Pulse),
        Command::tune(2, ParamId::AnFilter, aoto_core::AnalogFilter::Ladder),
        set(2, 1, ParamId::AnSemi2, -12.0),
        set(2, 1, ParamId::AnWidth, 0.3),
        set(2, 1, ParamId::AnSub, 0.4),
        set(2, 1, ParamId::AnCutoffHz, 420.0),
        set(2, 1, ParamId::AnResonance, 0.7),
        set(2, 1, ParamId::AnDriveDb, 18.0),
        set(2, 1, ParamId::AnAmount, 36.0),
    ]
}

/// Bass の音源をウェーブテーブルにしたもの。位置は、鳴り始めに動く。
fn chain_wavetable() -> Vec<Command> {
    vec![
        Command::tune(2, ParamId::Instrument, Instrument::Wavetable),
        Command::tune(2, ParamId::WtTable, aoto_core::WaveTable::Sync),
        set(2, 1, ParamId::WtPosition, 0.35),
        set(2, 1, ParamId::WtWarp, 0.3),
        set(2, 1, ParamId::WtAmount, 0.6),
        set(2, 1, ParamId::WtDecayMs, 700.0),
        set(2, 1, ParamId::SmpReleaseMs, 60.0),
    ]
}

/// 先頭が、4 声に増やしたコーラス。
fn chain_chorus() -> Vec<Command> {
    vec![
        insert(1, 2, DeviceKind::Chorus),
        set(1, 2, ParamId::ChorusRateHz, 0.35),
        set(1, 2, ParamId::ChorusDepthMs, 3.5),
        set(1, 2, ParamId::ChorusVoices, 4.0),
    ]
}

/// Bass の音源を FM にしたもの。深さは、鳴り始めだけ深い。
fn chain_fm() -> Vec<Command> {
    vec![
        Command::tune(2, ParamId::Instrument, Instrument::Fm),
        set(2, 1, ParamId::FmRatio, 2.0),
        set(2, 1, ParamId::FmIndex, 18.0),
        set(2, 1, ParamId::FmDecayMs, 450.0),
        set(2, 1, ParamId::FmSustain, 0.2),
        set(2, 1, ParamId::SmpReleaseMs, 60.0),
    ]
}

/// Kick で下がる Bass。Kick は Bass に送り返せない (鍵の輪) ので、選べない鍵と理由も見える。Kick にはリミッター。
fn chain_compressor() -> Vec<Command> {
    let key = |track: usize, source: usize| Command::DeviceSetKey {
        track: track.into(),
        device: 2.into(),
        source: Some(source.into()),
    };
    vec![
        insert(2, 2, DeviceKind::Compressor),
        insert(1, 2, DeviceKind::Limiter),
        insert(1, 2, DeviceKind::Compressor),
        set(1, 3, ParamId::LimInputDb, 21.0),
        set(1, 2, ParamId::CompThresholdDb, -30.0),
        key(1, 2),
        Command::SceneLaunch { scene: 3.into() },
    ]
}

/// 音源の前に、スケール・コード・アルペジエーター。
fn chain_notes() -> Vec<Command> {
    vec![
        insert(2, 1, DeviceKind::Scale),
        set(2, 1, ParamId::ScaleRoot, ScaleRoot::FSharp),
        set(2, 1, ParamId::ScaleType, ScaleType::Minor),
        insert(2, 2, DeviceKind::Chord),
        set(2, 2, ParamId::Chord1, 3.0),
        set(2, 2, ParamId::Chord2, 7.0),
        set(2, 2, ParamId::Chord2Vel, 0.6),
        set(2, 2, ParamId::Chord3, 10.0),
        insert(2, 3, DeviceKind::Arpeggiator),
        set(2, 3, ParamId::ArpStyle, ArpStyle::Random),
        set(2, 3, ParamId::ArpHold, BandSwitch::Enabled),
    ]
}

/// マスターに、Kick で下がるコンプレッサーと、天井を守るリミッター。
fn chain_master() -> Vec<Command> {
    let track = Host::Master;
    let insert = |position, kind| Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    };
    let set = |device: usize, param, value: f32| Command::DeviceSetParam {
        track,
        device: device.into(),
        param,
        value: value.into(),
    };
    vec![
        insert(1, DeviceKind::Compressor),
        insert(2, DeviceKind::Limiter),
        Command::DeviceSetKey {
            track,
            device: 1.into(),
            source: Some(1.into()),
        },
        set(1, ParamId::CompThresholdDb, -30.0),
        set(2, ParamId::LimInputDb, 21.0),
        set(2, ParamId::LimCeilingDb, -1.0),
        Command::SceneLaunch { scene: 3.into() },
    ]
}

/// 同じ EQ を、バイパスしたもの。
fn chain_bypassed() -> Vec<Command> {
    let mut commands = chain_eq();
    commands.push(Command::DeviceSetBypass {
        track: 1.into(),
        device: 2.into(),
        bypassed: true,
    });
    commands
}

fn return_add(name: &str) -> Command {
    Command::ReturnAdd {
        name: name.to_owned(),
    }
}

fn group_add(name: &str) -> Command {
    Command::GroupAdd {
        name: name.to_owned(),
    }
}

/// `track` 番めを、`group` 番めのグループに入れる。
fn into_group(track: usize, group: usize) -> Command {
    Command::TrackSetOutput {
        track: track.into(),
        group: Some(group.into()),
    }
}

/// `track` 番めから、`to` 番めのリターンへ送る。
fn send(track: usize, to: usize, level_db: f32) -> Command {
    Command::SendSet {
        track: track.into(),
        to: to.into(),
        level_db,
    }
}

/// デモを、グループ 2 つ (Drums は Mix の中) と、リターン 2 つにつなぐ。
fn routing() -> Vec<Command> {
    let mut commands = vec![
        return_add("Room"),
        return_add("Long Delay"),
        group_add("Drums"),
        group_add("Mix"),
        into_group(9, 10),
        into_group(1, 9),
        into_group(2, 10),
        send(1, 7, -12.0),
        send(1, 8, -6.5),
        send(3, 8, 0.0),
        send(7, 8, -20.0),
    ];
    commands.push(Command::SendSetPre {
        track: 1.into(),
        to: 8.into(),
        pre: true,
    });
    commands
}

/// 上限いっぱい: デモに足して 64 本にする。グループは 8 段に入れ子で、どのストリップも、送れるリターンのすべてへ送る。
fn routing_full() -> Vec<Command> {
    let voices = MAX_TRACKS - MAX_GROUP_DEPTH - MAX_RETURNS;
    let first_return = voices + MAX_GROUP_DEPTH + 1;
    let mut commands: Vec<Command> = (7..=voices)
        .map(|n| track_add(&format!("Track {n}")))
        .collect();
    commands.extend((1..=MAX_GROUP_DEPTH).map(|n| group_add(&format!("Group Bus {n}"))));
    commands.extend((1..=MAX_RETURNS).map(|n| return_add(&format!("Return {n}"))));
    // グループは、内側から順に次のグループへ。トラックは、いろいろな深さへ (9 本に 1 本は、直にマスターへ)。
    commands.extend((1..MAX_GROUP_DEPTH).map(|n| into_group(voices + n, voices + n + 1)));
    commands.extend(
        (1..=voices)
            .filter(|n| n % (MAX_GROUP_DEPTH + 1) != 0)
            .map(|n| into_group(n, voices + n % (MAX_GROUP_DEPTH + 1))),
    );
    commands.extend((1..MAX_TRACKS).flat_map(|from| {
        (first_return.max(from + 1)..=MAX_TRACKS).map(move |to| send(from, to, -12.5))
    }));
    commands
}

/// 機能地図用の、行き先のあるプロジェクト。
fn map_routing() -> Vec<Command> {
    vec![
        track_add("<track>"),
        return_add("<return>"),
        return_add("<return>"),
        group_add("<group>"),
        into_group(1, 4),
        send(1, 2, -6.0),
    ]
}

/// `track` 番めのトラックの `scene` 番めのクリップが、`count` 拍ごとに、7 割は次へ移り、3 割は `other` へ移る。
fn follow(track: usize, scene: usize, count: u16, other: usize) -> Command {
    Command::ClipSetFollow {
        track: track.into(),
        scene: scene.into(),
        count,
        unit: FollowUnit::Beats,
        a: FollowDeed::Next,
        chance_a: 70,
        b: FollowDeed::Clip { clip: other.into() },
        chance_b: 30,
    }
}

/// 行のフォローアクション: `count` ごとに、7 割は次の行へ、3 割は `other` の行へ。
fn scene_follow(scene: usize, count: u16, unit: SceneFollowUnit, other: usize) -> Command {
    Command::SceneSetFollow {
        scene: scene.into(),
        count,
        unit,
        a: SceneDeed::Next,
        chance_a: 70,
        b: SceneDeed::Scene {
            scene: other.into(),
        },
        chance_b: 30,
    }
}

/// 機能地図 (docs/feature-map.md) 用。名前がそのまま表の「何の名前が入るか」になる。
fn map_names() -> Vec<Command> {
    vec![
        track_add("<track>"),
        scene_add("<scene>"),
        scene_add("<scene>"),
        clip_set(1, 1, "<clip>"),
        note_add(1, 1, 48, 1.0, 1.0),
        // すべて選ぶと 2 つになる。表示範囲の外なので、部品としては並ばない。
        note_add(1, 1, 96, 2.0, 1.0),
        Command::tune(1, ParamId::Filter, Filter::Lowpass),
        Command::tune(1, ParamId::Distortion, Distortion::Fold),
        // どの種類のデバイスの部品も、地図に出す。
        insert(1, 6, DeviceKind::Eq),
        insert(1, 7, DeviceKind::Saturator),
        insert(1, 8, DeviceKind::Delay),
        insert(1, 9, DeviceKind::Reverb),
        insert(1, 10, DeviceKind::Compressor),
        insert(1, 11, DeviceKind::Limiter),
        insert(1, 12, DeviceKind::Chorus),
        insert(1, 1, DeviceKind::Scale),
        insert(1, 2, DeviceKind::Chord),
        insert(1, 3, DeviceKind::Arpeggiator),
        follow(1, 1, 16, 1),
        map(
            MapControl::Cc(10),
            MapTarget::TrackMix {
                track: 1.into(),
                param: MixParam::Pan,
            },
        ),
    ]
}

/// 入力 `keys` のチャンネル 1 の `control` を、`target` に割り当てる。
fn map(control: MapControl, target: MapTargetRef) -> Command {
    let source = MapSource {
        input: Some("keys".to_owned()),
        channel: 1,
        control,
    };
    Command::MappingAdd { source, target }
}

/// つまみとパッドの割り当て。CC 74 は、回した量で送るつまみで、2 つを動かす。パンは逆向き。
fn mapped() -> Vec<Command> {
    let (track, scene) = (2.into(), 3.into());
    vec![
        map(
            MapControl::CcTwos(74),
            MapTarget::DeviceParam {
                track: Host::Track(track),
                device: 4.into(),
                param: ParamId::CutoffHz,
            },
        ),
        map(
            MapControl::CcTwos(74),
            MapTarget::DeviceParam {
                track: Host::Track(track),
                device: 2.into(),
                param: ParamId::DriveDb,
            },
        ),
        map(
            MapControl::Cc(10),
            MapTarget::TrackMix {
                track,
                param: MixParam::Pan,
            },
        ),
        Command::MappingSetRange {
            mapping: 3.into(),
            from: 0.5,
            to: -0.5,
        },
        map(MapControl::Note(36), MapTarget::ClipLaunch { track, scene }),
        map(MapControl::Note(37), MapTarget::SceneLaunch { scene }),
        map(MapControl::Note(38), MapTarget::PlayStop),
    ]
}

/// クリップ (`track` 番めのトラックの、`scene` 番めのシーン) に、`target` の線を `points` で描く。書き方は CLI と同じ。
fn envelope(track: usize, scene: usize, target: &str, points: &str) -> Command {
    Command::EnvelopeSet {
        track: track.into(),
        scene: scene.into(),
        target: target.parse().expect("a target"),
        points: points
            .split_whitespace()
            .map(|point| point.parse().expect("a point"))
            .collect(),
    }
}

/// Bass の 2 つめのクリップ (4 拍) の Cutoff に線と段と曲がった線、パンに揺れ。Cutoff の 2 点は、クリップの終わりより後ろ。
fn enveloped() -> Vec<Command> {
    let cutoff = "0:180 1:2400 1.5:600:hold 2:5200:hold 2.5:900:-0.6 3.5:7800 5:300 6:300";
    vec![
        envelope(2, 2, "device_param/4/cutoff_hz", cutoff),
        envelope(2, 2, "track_mix/pan", "0:-0.4 2:0.4 4:-0.4"),
    ]
}

/// `track` 番めのトラック (かマスター) に LFO を足し (その `lfo` 番めになる)、`targets` を動かす。書き方は CLI と同じ。
fn lfo(
    track: impl Into<HostRef>,
    lfo: usize,
    shape: LfoShape,
    rate: &str,
    targets: &[(&str, f32)],
) -> Vec<Command> {
    let track = track.into();
    let add = Command::LfoAdd {
        track,
        shape,
        rate: rate.parse().expect("a rate"),
    };
    let pull = |(target, depth): &(&str, f32)| Command::LfoSetDepth {
        track,
        lfo: lfo.into(),
        target: target.parse().expect("a target"),
        depth: *depth,
    };
    std::iter::once(add)
        .chain(targets.iter().map(pull))
        .collect()
}

/// マスターに挿したフィルターとリミッター。音量とカットオフを、1 つの LFO で揺らす。
fn swinging_master() -> Vec<Command> {
    let insert = |position, kind| Command::DeviceInsert {
        track: Host::Master,
        position,
        kind,
        chain: None,
    };
    let targets = [
        ("track_mix/volume_db", 0.05),
        ("device_param/1/cutoff_hz", -0.2),
    ];
    [
        insert(1, DeviceKind::Filter),
        insert(2, DeviceKind::Limiter),
        Command::DeviceSetParam {
            track: Host::Master,
            device: 1.into(),
            param: ParamId::Filter,
            value: Filter::Lowpass.into(),
        },
    ]
    .into_iter()
    .chain(lfo(HostRef::Master, 1, LfoShape::Triangle, "4", &targets))
    .collect()
}

/// Bass のつまみを、2 つの LFO で揺らす。Cutoff は両方が動かす。1 つの先は、バイパス中のデバイス。
fn swinging() -> Vec<Command> {
    let one = [
        ("device_param/2/drive_db", 0.2),
        ("device_param/4/cutoff_hz", 0.25),
        ("device_param/4/resonance", -0.15),
    ];
    let two = [("device_param/4/cutoff_hz", 0.1), ("track_mix/pan", 0.3)];
    let mut commands = lfo(2, 1, LfoShape::Sine, "4", &one);
    commands.extend(lfo(2, 2, LfoShape::SampleHold, "0.5", &two));
    commands.push(Command::DeviceSetBypass {
        track: Host::Track(2.into()),
        device: 2.into(),
        bypassed: true,
    });
    commands
}

/// 上限いっぱい: 8 つの LFO。1 つめは、先も 8 つ。名前のない長さ、三連、付点、Hz も混ぜる。
fn swinging_full() -> Vec<Command> {
    let eight = [
        ("device_param/2/drive_db", 0.1),
        ("device_param/4/cutoff_hz", -0.2),
        ("device_param/4/resonance", 0.3),
        ("device_param/5/gain_db", -1.0),
        ("track_mix/volume_db", 0.05),
        ("track_mix/pan", 1.0),
        ("send_level/7", 0.125),
        ("send_level/8", -0.5),
    ];
    let mut commands = vec![return_add("Room"), return_add("Long Delay")];
    commands.extend([send(2, 7, -12.0), send(2, 8, -6.5)]);
    commands.extend(lfo(2, 1, LfoShape::Triangle, "5.3", &eight));
    let rates = [
        "0.3333333333333333",
        "0.375",
        "0.5hz",
        "8",
        "16",
        "32",
        "0.25",
    ];
    for (number, rate) in (2..).zip(rates) {
        commands.extend(lfo(2, number, LfoShape::SawUp, rate, &[]));
    }
    commands
}

/// 台本の一覧。画面の状態を足すときは、ここに足して `scripts/update-visual.sh` を実行する。
#[expect(clippy::too_many_lines, reason = "台本を並べた、データの表")]
fn scripts() -> Vec<Script> {
    vec![
        script("demo", Session::demo()),
        script("demo_clip_launch", Session::demo())
            .steps(vec![click_clip(2, 2)])
            .heard(TAKEN),
        script("mixer", Session::demo())
            .setup(mixer())
            .steps(vec![click_scene(3), toggle_solo(3)])
            .heard(TAKEN)
            .loud(),
        script("demo_tempo_up", Session::demo()).steps(vec![tempo_up()]),
        script("tempo_limit", Session::demo())
            .setup(vec![Command::TempoSet { bpm: 999.0 }])
            .steps(vec![tempo_up()]),
        script("many_tracks", Session::demo()).setup(many_tracks()),
        script("long_names", Session::default())
            .setup(long_names())
            .steps(vec![click_clip(1, 1)])
            .heard(TAKEN),
        script("mappings_lost", Session::default()).setup(mappings_lost()),
        script("grid_32x32", Session::default())
            .setup(grid_32x32())
            .heard(TAKEN),
        script("empty", Session::default()),
        script("song", Session::demo()).setup(song()).heard(12_000),
        script("song_lines", Session::demo())
            .setup(song_lines())
            .heard(12_000),
        script("song_lines_master", Session::demo())
            .setup(song_lines_master())
            .heard(12_000),
        script("song_long", Session::demo()).setup(song_long()),
        script("mapped", Session::demo()).setup(mapped()),
        script("transport", Session::demo())
            .setup(transport_setup())
            .steps(vec![toggle_loop(), toggle_click(), press_play()]),
        // 音量は、画面に出るいちばん長い値 (小数 1 桁) から始める。
        script("click_settings", Session::demo())
            .setup(vec![Command::MetronomeSetLevel { db: -21.5 }])
            .steps(vec![count_in_up(), click_level_up()]),
        script("envelope", Session::demo())
            .setup(enveloped())
            .steps(vec![click_clip(2, 2)])
            .heard(TAKEN),
        // 鳴らしながら、エンベロープの動かしている音量とパンのうち、音量を、手で動かした。
        script("envelope_by_hand", Session::demo())
            .setup(
                std::iter::once(envelope(2, 2, "track_mix/volume_db", "0:0 3:-12 4:0"))
                    .chain(enveloped())
                    .collect(),
            )
            .steps(vec![
                click_clip(2, 2),
                Box::new(|project| {
                    let track = &project.tracks[1];
                    Command::TrackSetMix {
                        track: track.id.into(),
                        param: MixParam::VolumeDb,
                        value: track.strip.volume_db - 1.0,
                    }
                }),
            ])
            .heard(TAKEN),
        // そのあと、つまみの動きを書くことにした。
        script("envelope_writing", Session::demo())
            .setup(
                std::iter::once(envelope(2, 2, "track_mix/volume_db", "0:0 3:-12 4:0"))
                    .chain(enveloped())
                    .collect(),
            )
            .steps(vec![
                click_clip(2, 2),
                Box::new(|project| {
                    let track = &project.tracks[1];
                    Command::TrackSetMix {
                        track: track.id.into(),
                        param: MixParam::VolumeDb,
                        value: track.strip.volume_db - 1.0,
                    }
                }),
                Box::new(|_| Command::EnvelopeArm { armed: true }),
            ])
            .heard(TAKEN),
        // 起動したクリップから、1 拍で次のクリップへ移ったところ。
        script("follow", Session::demo())
            .setup(vec![follow(2, 2, 1, 3), follow(2, 3, 16, 2)])
            .steps(vec![click_clip(2, 2)])
            .heard(30_000),
        // 起動した行から、1 拍で次の行へ移り、その次に頼んだ行が、小節の頭を待っているところ。
        script("scene_follow", Session::demo())
            .setup(vec![
                scene_follow(2, 1, SceneFollowUnit::Beats, 4),
                scene_follow(3, 8, SceneFollowUnit::Bars, 1),
            ])
            .steps(vec![click_scene(2), click_scene(4)])
            .heard(30_000),
        // シーン 3 を鳴らしながら、Lead を止め、Bass の別のクリップを待たせ、Kick を起動し直す (どれも、次の小節を待つ)。
        script("launching", Session::demo())
            .setup(vec![
                Command::ClipSetLaunchQuantize {
                    track: 1.into(),
                    scene: 3.into(),
                    quantize: Some(LaunchQuantize::FourBars),
                },
                Command::SceneLaunch { scene: 3.into() },
            ])
            .steps(vec![click_empty(3), click_clip(2, 4), click_clip(1, 3)])
            .heard(11_000),
        // 起動した Bass のクリップの途中。LFO が揺らしているつまみに、帯と印が出る。
        script("lfo", Session::demo())
            .setup(swinging())
            .steps(vec![click_clip(2, 2)])
            .heard(TAKEN),
        // エンベロープの線の上で揺れる。
        script("lfo_envelope", Session::demo())
            .setup(swinging().into_iter().chain(enveloped()).collect())
            .steps(vec![click_clip(2, 2)])
            .heard(TAKEN),
        script("lfo_full", Session::demo()).setup(swinging_full()),
        // 秒の速さで、音声の流れがまだ鳴らしていない: どこまで回ったか分からないので、帯だけ。
        script("lfo_return", Session::demo()).setup(
            [return_add("Room"), insert(7, 1, DeviceKind::Reverb)]
                .into_iter()
                .chain(lfo(
                    7,
                    1,
                    LfoShape::Sine,
                    "0.3hz",
                    &[("device_param/1/reverb_mix", 0.2)],
                ))
                .collect(),
        ),
        // マスターの音量とフィルターを、1 つの LFO が揺らしている。
        script("lfo_master", Session::demo())
            .setup(swinging_master())
            .steps(vec![click_scene(3)])
            .heard(TAKEN),
        script("map_lfo", Session::default()).setup({
            let mut commands = map_names();
            // 先は、ノートごとにも揺らせる値: 揺れ方も選べる。
            commands.push(set(1, 4, ParamId::Instrument, Instrument::Fm));
            commands.extend(lfo(
                1,
                1,
                LfoShape::SampleHold,
                "4",
                &[("device_param/4/fm_index", 0.2)],
            ));
            commands
        }),
        script("chain_short", Session::demo())
            .setup(chain_short())
            // 鳴らす: トラックの出力が 0 dB を超えたサンプルの数が出る。
            .steps(vec![click_scene(3)]),
        script("chain_full", Session::demo()).setup(chain_full()),
        script("chain_racks", Session::demo()).setup(chain_racks()),
        script("chain_racks_refusing", Session::demo()).setup(chain_racks_refusing()),
        script("chain_racks_full", Session::demo()).setup(chain_racks_full()),
        script("chain_rack_macros", Session::demo()).setup(chain_rack_macros()),
        script("chain_rack_macros_full", Session::demo()).setup(chain_rack_macros_full()),
        script("chain_rack_macros_dropped", Session::demo()).setup(chain_rack_macros_dropped()),
        script("chain_rack_copied", Session::demo()).setup(chain_rack_copied()),
        script("chain_racks_master", Session::demo()).setup(chain_racks_master()),
        script("chain_eq", Session::demo()).setup(chain_eq()),
        script("chain_delay", Session::demo()).setup(chain_delay()),
        script("chain_reverb", Session::demo()).setup(chain_reverb()),
        script("chain_chorus", Session::demo()).setup(chain_chorus()),
        // 深さを、ノートごとに揺らす: どの音のものでもない、1 つの「いまの値」はないので、帯だけ。
        script("chain_fm", Session::demo()).setup({
            let mut commands = chain_fm();
            commands.extend(lfo(
                2,
                1,
                LfoShape::Sine,
                "0.5",
                &[("device_param/1/fm_index", 0.1)],
            ));
            commands.push(Command::LfoSetStart {
                track: 2.into(),
                lfo: 1.into(),
                start: LfoStart::Note,
            });
            commands
        }),
        script("chain_wavetable", Session::demo()).setup(chain_wavetable()),
        script("chain_analog", Session::demo()).setup(chain_analog()),
        script("chain_compressor", Session::demo()).setup(chain_compressor()),
        script("chain_notes", Session::demo()).setup(chain_notes()),
        script("chain_master", Session::demo()).setup(chain_master()),
        script("chain_bypassed", Session::demo()).setup(chain_bypassed()),
        script("routing", Session::demo())
            .setup(routing())
            .steps(vec![click_scene(3)])
            .heard(TAKEN),
        script("routing_full", Session::demo()).setup(routing_full()),
        script("map_routing", Session::default()).setup(map_routing()),
        script("map_stopped", Session::default()).setup(map_names()),
        // ラックのチェーンの行。
        script("map_fm", Session::default()).setup({
            let mut commands = map_names();
            // 音源の前に、ノートのデバイスが 3 つ。
            commands.push(set(1, 4, ParamId::Instrument, Instrument::Fm));
            commands
        }),
        script("map_wavetable", Session::default()).setup({
            let mut commands = map_names();
            // 音源の前に、ノートのデバイスが 3 つ。
            commands.push(set(1, 4, ParamId::Instrument, Instrument::Wavetable));
            commands
        }),
        script("map_analog", Session::default()).setup({
            let mut commands = map_names();
            commands.push(set(1, 4, ParamId::Instrument, Instrument::Analog));
            commands
        }),
        script("map_racks", Session::default()).setup({
            let mut commands = map_names();
            // ノートのデバイスと音源のうしろ。
            commands.extend(racked(Host::Track(1.into()), 1, (5, 5), 1));
            commands.extend(rack_chain(Host::Track(1.into()), 1, "<chain>", 0.0, false));
            // 名前のないマクロ。
            commands.extend(macro_of(Host::Track(1.into()), 1, (1, "", 0.0), &[]));
            // チェーンを消せるのは、ほかにデバイスのあるチェーンがあるとき。
            commands.extend(racked(Host::Track(1.into()), 2, (6, 7), 2));
            // まだ選べる先のあるマクロ。
            commands.extend(macro_of(
                Host::Track(1.into()),
                2,
                (1, "<macro>", 0.5),
                &[(7, ParamId::CutoffHz, 8_000.0, 200.0)],
            ));
            commands
        }),
        // エンベロープの欄の部品: 線の引ける値と、選ぶ値。
        script("map_envelope", Session::default()).setup({
            let mut commands = map_names();
            commands.push(envelope(1, 1, "track_mix/pan", "0:0 1:0.5 3:-0.5"));
            commands.push(envelope(1, 1, "device_param/7/filter", "0:lowpass:hold"));
            commands
        }),
        // 曲の時間の線の欄の部品。
        script("map_song_line", Session::default()).setup({
            let mut commands = map_names();
            commands.extend([
                arrange(1, 1, 0.0, 16.0),
                song_line(1, "track_mix/pan", "0:0 8:0.5 24:-0.5"),
            ]);
            commands
        }),
        // 手で上書きした値を、エンベロープに戻すボタン。
        script("map_by_hand", Session::default())
            .setup({
                let mut commands = map_names();
                commands.extend([
                    envelope(1, 1, "track_mix/pan", "0:0 1:0.5 3:-0.5"),
                    Command::ClipLaunch {
                        track: 1.into(),
                        scene: 1.into(),
                    },
                    Command::TrackSetMix {
                        track: 1.into(),
                        param: MixParam::Pan,
                        value: 0.5,
                    },
                ]);
                commands
            })
            .heard(TAKEN),
        script("map_playing", Session::default())
            .setup({
                let mut commands = map_names();
                commands.push(Command::ClipLaunch {
                    track: 1.into(),
                    scene: 1.into(),
                });
                commands
            })
            .heard(480)
            .loud(),
        // 止まるのを待っているトラック (音声スレッドが起動を受け取ったあと): 空のスロットは「いますぐ止める」になる。
        script("map_stopping", Session::default())
            .setup({
                let mut commands = map_names();
                commands.push(Command::ClipLaunch {
                    track: 1.into(),
                    scene: 1.into(),
                });
                commands.push(Command::TrackStop { track: 1.into() });
                commands
            })
            .heard(480),
    ]
}

const GENERATED: &str = "// This file was generated by crates/aoto-harness/tests/gui_scripts.rs (scripts/update-visual.sh). Do not edit this file manually.";

/// つなげない行き先と、足せない役割と、その理由と、編集があとに残したこと (`aoto_ipc::View` と同じく、なければ項目ごと書かない)。
fn told_in(session: &Session) -> impl Iterator<Item = (&'static str, Value)> {
    let (routes, adds) = (
        session.project().refused_routes(),
        session.project().refused_adds(),
    );
    let keys = session.project().refused_keys();
    let keys = (!keys.is_empty()).then(|| ("refused_keys", json!(keys)));
    let routes = (!routes.is_empty()).then(|| ("refused_routes", json!(routes)));
    let adds = (!adds.is_empty()).then(|| ("refused_adds", json!(adds)));
    let after = session.aftermath();
    let after = (*after != Aftermath::default()).then(|| ("aftermath", json!(after)));
    let told = routes.into_iter().chain(adds).chain(keys);
    told.chain(after)
}

/// 線がいま動かしている先と、その値 (`MovingChange` の中身)。音声の流れのないアプリか、線がなければ、項目ごと無い。
fn moving_in(project: &Project, now: &Playhead) -> Option<Value> {
    let value = now.moving(project)?;
    let driven = driven_values(
        project,
        now.sounding(project),
        |track| now.is_on_the_song(track),
        &now.overrides,
    );
    let (targets, values): (Vec<Value>, Vec<_>) = driven
        .iter()
        .map(|own| {
            let target = json!({ "track": own.track, "target": own.target });
            (target, value(own.track, own.target))
        })
        .unzip();
    (!targets.is_empty()).then(|| json!({ "targets": targets, "values": values }))
}

/// 台本を TypeScript のファイルにする (型は生成された `Project` / `Command` と突き合わされる)。
/// 差分が読めるよう 1 手を 1 行にする (プロジェクトは 1 行に詰める)。
fn to_text(script: &Script) -> String {
    let mut session = script.start.clone();
    // 再生位置は、音声の流れのないアプリが答えるもの (命じた位置) か、エンジンに `heard` フレーム鳴らさせたもの。
    // どちらも時刻なし: 画面は、時間で進めない (撮る画像が、時刻によって変わらない)。
    let mut engine = Engine::playing(48_000, Play::Song);
    let mut playhead = |session: &mut Session| {
        let (project, runtime) = (session.project(), session.runtime());
        let heard = script.heard.map(|frames| {
            let plan = RenderPlan::new(Generation::FIRST, project, runtime, 48_000);
            engine.render(&plan, &mut vec![0.0; frames * 2]);
            Heard {
                position: engine.beat_position().expect("a position").beats(),
                rolling: engine.is_rolling(),
                count_in_left: None,
                played_seconds: Some(engine.played_seconds()),
                at_ms: 0,
                unix_ms: 0,
                grain_ms: 0,
                pending: false,
                launches: engine.launches().report(),
            }
        });
        let launches = heard.as_ref().map(|heard| heard.launches.clone());
        let now = Playhead::of(project, runtime, heard);
        let moving = moving_in(project, &now);
        let shown = json!(Playhead {
            at_ms: None,
            writing: runtime.is_writing().then(|| {
                Box::new(Writing {
                    armed: true,
                    ..Writing::default()
                })
            }),
            ..now
        });
        // アプリと同じく、次の手は、エンジンがどこまで当てたかを知っている (手が触った値を、エンベロープが動かしていたか)。
        if let Some(launches) = launches {
            session.settle_launches(&launches, false);
        }
        (shown, moving)
    };
    // 準備も、1 つずつエンジンに聞かせる (起動と、それを止める依頼が、同じブロックに届かないように)。
    let mut at_start = playhead(&mut session);
    for command in &script.setup {
        session
            .dispatch(command)
            .unwrap_or_else(|e| panic!("{} の準備 {command:?}: {e}", script.name));
        at_start = playhead(&mut session);
    }
    let start = json!(session.project());
    let revision = session.revision();
    let runtime = json!(session.runtime());
    let (at_start, moving) = at_start;
    let moving = moving.map(|own| ("moving", own));
    let told: Vec<String> = told_in(&session)
        .chain(moving)
        .map(|(name, value)| format!("  {name}: {value},\n"))
        .collect();
    let steps: Vec<String> = script
        .steps
        .iter()
        .map(|step| {
            let command = &step(session.project());
            let step: Value = match session.dispatch(command) {
                Ok(()) => {
                    let (now, moving) = playhead(&mut session);
                    let mut done = json!({
                    "command": command,
                    "project": session.project(),
                    "revision": session.revision(),
                    "runtime": session.runtime(),
                    "playhead": now,
                    });
                    let moving = moving.map(|own| ("moving", own));
                    for (name, value) in told_in(&session).chain(moving) {
                        done[name] = value;
                    }
                    done
                }
                Err(error) => {
                    json!({ "command": command, "error": error.to_string(), "why": error })
                }
            };
            format!("    {step},\n")
        })
        .collect();
    format!(
        "{GENERATED}\nimport type {{ Script }} from \"../stage\";\n\n\
         export const script: Script = {{\n  project: {start},\n  revision: {},\n  runtime: {runtime},\n{}  playhead: {at_start},\n  meters: {},\n  steps: [\n{}  ],\n}};\n",
        json!(revision),
        told.concat(),
        meters(&session, script.loud),
        steps.concat()
    )
}

/// 割り当ての先の種類のすべてと、つまみ・パッドが送るコマンド (`Mapping::press` / `Mapping::set`)。画面の部品が送るものと、
/// `src/test/mappedCommands.test.tsx` が、同じプロジェクトで突き合わせる。
fn mapped_commands() -> String {
    let (track, muted, scene) = (1.into(), 2.into(), 3.into());
    let mut session = Session::demo();
    let bus = session.project().tracks.len() + 1;
    for command in [
        return_add("Space"),
        send(1, bus, -9.0),
        Command::TrackSetMute {
            track: muted,
            muted: true,
        },
        Command::RackGroup {
            track: Host::Track(track),
            first: 2.into(),
            last: 4.into(),
        },
        Command::MacroAdd {
            track: Host::Track(track),
            rack: 1.into(),
            name: None,
        },
    ] {
        session.dispatch(&command).expect("command");
    }
    let mut targets = vec![
        MapTarget::DeviceParam {
            track: Host::Track(track),
            device: 1.into(),
            param: ParamId::Instrument,
        },
        MapTarget::TrackMix {
            track,
            param: MixParam::Pan,
        },
        MapTarget::SendLevel {
            track,
            to: bus.into(),
        },
        MapTarget::MasterVolume,
        MapTarget::Macro {
            track: Host::Track(track),
            r#macro: MacroRef::Within {
                rack: 1.into(),
                r#macro: 1.into(),
            },
        },
        MapTarget::SceneLaunch { scene },
        MapTarget::TrackStop { track },
        MapTarget::PlayStop,
        MapTarget::TransportStart,
        MapTarget::TransportStop,
        MapTarget::TrackArm { track },
        MapTarget::TrackMute { track },
        MapTarget::TrackMute { track: muted },
        MapTarget::TrackSolo { track },
        MapTarget::TrackOff { track },
    ];
    // 埋まったスロットと、空のスロット。
    let clips = &session.project().tracks[0].clips;
    for full in [true, false] {
        let index = clips.iter().position(|clip| clip.is_some() == full);
        let scene = (index.expect("a slot") + 1).into();
        targets.push(MapTarget::ClipLaunch { track, scene });
    }
    let project = json!(session.project());
    let sounding = clips.iter().flatten().next().expect("a clip").id;
    let playing = json!({ "track": session.project().tracks[0].id, "clip": sounding });
    let rows: Vec<String> = targets
        .into_iter()
        .map(|target| {
            let target = session.project().map_target(target).expect("target");
            let control = match target.full_range() {
                Some(_) => MapControl::Cc(1),
                None => MapControl::Note(1),
            };
            let mut mapped = session.clone();
            mapped
                .dispatch(&map(control, target.by_id()))
                .expect("a mapping");
            let mapping = mapped.project().mappings.last().expect("a mapping");
            let command = mapping
                .value_at(100)
                .and_then(|value| mapping.set(value))
                .or_else(|| mapping.press(mapped.project()));
            let row = json!({
                "name": target.by_id().to_string(),
                "target": target,
                "command": command.expect("a command"),
            });
            format!("  {row},\n")
        })
        .collect();
    format!(
        "{GENERATED}\nimport type {{ Command, Mapping, WholeProject }} from \"../../src/types\";\n\n\
         export const MAPPED_PROJECT: WholeProject = {project};\n\n\
         /** 鳴っているクリップ (何か鳴っているトラックでは、空のスロットを押すと止まる)。 */\n\
         export const MAPPED_PLAYING = {playing};\n\n\
         export const MAPPED_COMMANDS: readonly {{ name: string; target: Mapping[\"target\"]; command: Command }}[] = [\n{}];\n",
        rows.concat()
    )
}

/// 足すと `turning` 番めになるトラックの、マクロの線。先の 1 つは自分の線のほうが勝ち、もう 1 つの自分の線は、クリップの終わりに隠れていて、何も
/// 動かさない。
fn turned_by_lines(turning: usize) -> Vec<Command> {
    let mut setup = vec![Command::TrackAdd {
        name: "Macro".into(),
    }];
    setup.extend([2, 3].map(|position| insert(turning, position, DeviceKind::Saturator)));
    setup.extend(racked(Host::Track(turning.into()), 1, (2, 3), 1));
    let (drive, mix) = (ParamId::SatDriveDb, ParamId::SatMix);
    setup.extend(macro_of(
        Host::Track(turning.into()),
        1,
        (1, "Push", 0.5),
        &[
            (2, drive, 0.0, 12.0),
            (2, mix, 1.0, 0.0),
            (3, drive, 0.0, 6.0),
        ],
    ));
    setup.push(clip_set(turning, 1, "Turning"));
    setup.extend([
        envelope(turning, 1, "macro/1.1", "0:0.5"),
        envelope(turning, 1, "device_param/2/sat_drive_db", "1:3"),
        envelope(turning, 1, "device_param/2/sat_mix", "4:0.5"),
        arrange(turning, 1, 4.0, 4.0),
    ]);
    for (target, points) in [("macro/1.1", "0:0"), ("device_param/3/sat_drive_db", "0:1")] {
        setup.push(Command::EnvelopeSet {
            track: turning.into(),
            scene: LineHome::Song,
            target: target.parse().expect("target"),
            points: vec![points.parse().expect("a point")],
        });
    }
    setup
}

/// 足すと `beaten` 番めになるトラックの、位置だけを動かすマクロの線: 先のどれもが、曲に自分の線を持つ。
fn beaten_by_lines(beaten: usize) -> Vec<Command> {
    let host = Host::Track(beaten.into());
    let mut setup = vec![
        Command::TrackAdd {
            name: "Beaten".into(),
        },
        insert(beaten, 2, DeviceKind::Saturator),
    ];
    setup.extend(racked(host, 1, (2, 2), 1));
    let targets = [
        (2, ParamId::SatDriveDb, 0.0, 12.0),
        (2, ParamId::SatMix, 1.0, 0.0),
    ];
    setup.extend(macro_of(host, 1, (1, "Push", 0.5), &targets));
    for (target, points) in [
        ("macro/1.1", "0:0"),
        ("device_param/2/sat_drive_db", "0:1"),
        ("device_param/2/sat_mix", "0:0.5"),
    ] {
        setup.push(Command::EnvelopeSet {
            track: beaten.into(),
            scene: LineHome::Song,
            target: target.parse().expect("target"),
            points: vec![points.parse().expect("a point")],
        });
    }
    setup
}

/// 曲の線と配置。リターンを、`last` 番めに足す。
fn along_the_song(last: usize) -> Vec<Command> {
    // 曲の時間の線: クリップと同じ先、クリップに無い先、クリップの鳴らないトラック、リターン。
    let mut setup = vec![Command::ReturnAdd {
        name: "Delay".into(),
    }];
    for (track, target) in [
        (2, "track_mix/volume_db"),
        (2, "device_param/3/crush_bits"),
        (3, "track_mix/pan"),
        (4, "track_mix/pan"),
        (last, "track_mix/volume_db"),
    ] {
        setup.push(Command::EnvelopeSet {
            track: track.into(),
            scene: LineHome::Song,
            target: target.parse().expect("target"),
            points: vec!["2000:0:hold".parse().expect("a point")],
        });
    }
    // 曲の配置: 線のある 2 つがすき間なく並び、もう 1 つは、鳴る範囲に点のない線だけを持つ。
    setup.push(envelope(2, 3, "track_mix/volume_db", "4:-6"));
    setup.extend([
        arrange(2, 2, 4.0, 4.0),
        arrange(2, 3, 8.0, 4.0),
        arrange(3, 3, 6.0, 4.0),
    ]);
    setup
}

/// 再生の状態ごとに、エンベロープがいま動かしている先 (`driven_values`)。画面の計算と、`src/logic/driven.test.ts` が突き合わせる。
fn driven_cases() -> String {
    let mut session = Session::demo();
    let mut setup = enveloped();
    // 終わりちょうどの点だけの線は、何も動かさない。
    setup.push(envelope(2, 2, "track_mix/volume_db", "4:-6"));
    setup.push(envelope(3, 3, "track_mix/pan", "3.9:1"));
    // 時刻の細かさ (tick) より終わりに近い点は、終わりちょうどと同じ。1 tick でも手前なら、動かす。
    setup.push(envelope(3, 3, "track_mix/volume_db", "3.99999999:-6"));
    setup.push(envelope(
        2,
        2,
        "device_param/3/crush_bits",
        "3.99999994:8:hold",
    ));
    let last = session.project().tracks.len() + 1;
    setup.extend(along_the_song(last));
    let turning = last + 1;
    setup.extend(turned_by_lines(turning));
    setup.extend(beaten_by_lines(turning + 1));
    for command in &setup {
        session.dispatch(command).expect("command");
    }
    let project = session.project();
    let slot = |track: usize, scene: usize, phase| {
        let track = &project.tracks[track - 1];
        let clip = track.clips[scene - 1].as_ref().expect("a clip").id;
        SlotState {
            track: track.id,
            clip,
            phase,
            origin: Some(0.0),
            target: None,
            position: Some(0.0),
        }
    };
    // 手で上書きした値は、動かしている値に入らない。
    let by_hand = Override {
        track: Host::Track(project.tracks[1].id),
        target: project
            .envelope_target(2.into(), "track_mix/pan".parse().expect("target"))
            .expect("target"),
        launch: 1,
    };
    // マクロの先の 1 つだけを手が持っても、マクロの線は、まだその位置を動かしている。
    let beaten = Host::Track(project.tracks[turning].id);
    let drive = "device_param/2/sat_drive_db".parse().expect("target");
    let on_a_target = Override {
        track: beaten,
        target: project
            .envelope_target((turning + 1).into(), drive)
            .expect("target"),
        launch: 1,
    };
    let source = |track: usize, source| TrackSource {
        track: project.tracks[track - 1].id,
        source,
        next: Some(SourceKind::Session),
        target: None,
    };
    let phases = [SlotPhase::Playing, SlotPhase::Queued, SlotPhase::Stopping];
    let still = Playhead::of(project, session.runtime(), None);
    let launched = [true, false]
        .into_iter()
        .flat_map(|rolling| phases.map(|phase| (rolling, phase, Vec::new(), Vec::new())))
        .chain([
            (
                true,
                SlotPhase::Playing,
                vec![by_hand, on_a_target],
                Vec::new(),
            ),
            // 曲から離れたトラックの、曲の線は、何も動かさない。離れるのを待っているあいだは、まだ動かす。
            (
                true,
                SlotPhase::Playing,
                Vec::new(),
                vec![
                    source(2, SourceKind::Session),
                    source(3, SourceKind::Stopped),
                    source(4, SourceKind::Song),
                ],
            ),
            (
                false,
                SlotPhase::Playing,
                vec![by_hand],
                vec![source(4, SourceKind::Stopped)],
            ),
        ])
        .map(|(rolling, phase, overrides, sources)| Playhead {
            rolling,
            slots: vec![
                slot(2, 2, phase),
                slot(3, 3, SlotPhase::Playing),
                slot(turning, 1, phase),
            ],
            overrides,
            sources,
            ..still.clone()
        });
    // 曲の配置だけが鳴っているところ: 始まり・境・すき間、曲から離れたとき、止まっているとき。
    let along = |beats, rolling, sources| Playhead {
        beats,
        rolling,
        sources,
        ..still.clone()
    };
    let in_the_song = [3.75, 4.0, 7.5, 8.0, 10.0, 12.0]
        .map(|beats| along(beats, true, Vec::new()))
        .into_iter()
        .chain([
            along(6.0, true, vec![source(2, SourceKind::Stopped)]),
            along(6.0, false, Vec::new()),
        ]);
    let rows: Vec<String> = launched
        .chain(in_the_song)
        .map(|playhead| {
            let driven: Vec<Value> = driven_values(
                project,
                playhead.sounding(project),
                |track| playhead.is_on_the_song(track),
                &playhead.overrides,
            )
            .iter()
            .map(|own| json!({ "track": own.track, "target": own.target }))
            .collect();
            format!("  {},\n", json!({ "playhead": playhead, "driven": driven }))
        })
        .collect();
    format!(
        "{GENERATED}\nimport type {{ Envelope, Playhead, Project, TrackId, WholeProject }} from \"../../src/types\";\n\n\
         export const DRIVEN_PROJECT: WholeProject = {};\n\n\
         /** 同じものを、アプリが画面に渡す形にしたもの (どのクリップも開いていない)。 */\n\
         export const DRIVEN_SUMMARY: Project = {};\n\n\
         export const DRIVEN_CASES: readonly {{\n  playhead: Playhead;\n  driven: readonly {{ track: TrackId; target: Envelope[\"target\"] }}[];\n}}[] = [\n{}];\n",
        json!(project),
        json!(ProjectSummary::of(
            project,
            None,
            &Changes::since(Revision::default())
        )),
        rows.concat()
    )
}

/// ラックのあるチェーンごとに、デバイス (1 番めから) を動かせる位置。行き先のチェーンを書かないもの (`accepted`) と、いまいるのとは
/// 違うチェーン (か、ラックの外) を名指しするもの (`across`)。ラックをまるごと動かせる位置 (`moves`) も。画面のドラッグとキーが送ってよいものと、
/// `src/logic/rackPlaces.test.ts` が突き合わせる。
fn rack_places() -> String {
    let track = Host::Track(1.into());
    // ノートのデバイス 2 つ、音源、エフェクト 7 つ。
    let mut plain = vec![
        Command::TrackAdd {
            name: "A".to_owned(),
        },
        insert(1, 1, DeviceKind::Chord),
        insert(1, 1, DeviceKind::Scale),
    ];
    plain.extend([8, 9, 10].map(|position| insert(1, position, DeviceKind::Gain)));
    // (はじめ, 終わり, チェーンの数)。前から順に。
    let shapes: [&[(usize, usize, usize)]; 9] = [
        &[],
        &[(4, 6, 2)],
        &[(4, 4, 1), (5, 7, 3)],
        &[(6, 8, 4)],
        &[(5, 6, 4), (8, 10, 2)],
        &[(9, 10, 1)],
        &[(4, 10, 3)],
        // 1 つだけの中身が、ほかのチェーンへ移ると、ラックは一度、空になる。
        &[(6, 6, 3)],
        // 最後のものだけは、いちばんうしろに、ほかのトラックを鍵にしたコンプレッサーを足す。
        &[(4, 6, 2), (7, 7, 1)],
    ];
    let rows: Vec<String> = shapes
        .iter()
        .enumerate()
        .map(|(row, racks)| {
            let mut session = Session::default();
            let grouped = (1..).zip(*racks);
            let grouped = grouped.flat_map(|(rack, (first, last, chains))| {
                racked(track, rack, (*first, *last), *chains)
            });
            for command in plain.iter().cloned().chain(grouped) {
                session.dispatch(&command).expect("command");
            }
            if row + 1 == shapes.len() {
                let device = 11;
                for command in [
                    Command::TrackAdd {
                        name: "B".to_owned(),
                    },
                    insert(1, device, DeviceKind::Compressor),
                    Command::DeviceSetKey {
                        track,
                        device: device.into(),
                        source: Some(2.into()),
                    },
                ] {
                    session.dispatch(&command).expect("command");
                }
            }
            let own = &session.project().tracks[0];
            let count = own.devices.len();
            let across = places_across(&session, own);
            let accepted: Vec<Vec<usize>> = (1..=count)
                .map(|device| {
                    let takes = |position: &usize| {
                        let command = Command::DeviceMove {
                            track,
                            device: device.into(),
                            position: *position,
                            chain: None,
                        };
                        *position != device && session.clone().dispatch(&command).is_ok()
                    };
                    (0..=count + 1).filter(takes).collect()
                })
                .collect();
            let moves: Vec<Vec<usize>> = (1..=own.racks.len())
                .map(|rack| {
                    let to = |position: &usize| {
                        let mut moved = session.clone();
                        let command = Command::RackMove {
                            track,
                            rack: rack.into(),
                            position: *position,
                        };
                        moved.dispatch(&command).is_ok()
                            && moved.project().tracks[0].devices != own.devices
                    };
                    (0..=count + 1).filter(to).collect()
                })
                .collect();
            let copies: Vec<Vec<bool>> = (1..=own.racks.len())
                .map(|rack| {
                    let copied = |chain: usize| {
                        let command = Command::RackChainDuplicate {
                            track,
                            rack: rack.into(),
                            chain: chain.into(),
                        };
                        session.clone().dispatch(&command).is_ok()
                    };
                    let count = own.racks[rack - 1].chains.len();
                    (1..=count).map(copied).collect()
                })
                .collect();
            format!(
                "  {},\n",
                json!({ "devices": own.devices, "racks": own.racks, "accepted": accepted, "across": across, "moves": moves, "copies": copies })
            )
        })
        .collect();
    format!(
        "{GENERATED}\nimport type {{ Device, Rack, RackChainId }} from \"../../src/types\";\n\n\
         export const RACK_PLACES: readonly {{\n  devices: Device[];\n  racks: Rack[];\n  \
         /** デバイスごとの、動かせる位置 (1 始まり。いまの位置は除く)。 */\n  accepted: readonly (readonly number[])[];\n  \
         /** デバイスごとの、いまとは違う行き先 (ラックの外なら null) と、そこで動かせる位置。1 つもない行き先は、載せない。 */\n  \
         across: readonly (readonly {{ chain: RackChainId | null; places: readonly number[] }}[])[];\n  \
         /** ラックごとの、まるごと動かせる位置 (いちばん前のデバイスの番号。いまの位置は除く)。 */\n  moves: readonly (readonly number[])[];\n  \
         /** ラックごとの、チェーンを複製できるか。 */\n  copies: readonly (readonly boolean[])[];\n}}[] = [\n{}];\n",
        rows.concat()
    )
}

/// 1 つめのトラック `own` のデバイスごとに、いまとは違う行き先と、そこで受け付ける位置。
fn places_across(session: &Session, own: &Track) -> Vec<Vec<Value>> {
    let count = own.devices.len();
    let chains = own
        .racks
        .iter()
        .flat_map(|rack| rack.chains.iter().map(move |chain| (rack.id, chain)));
    let lanes: Vec<_> = chains
        .map(|(rack, chain)| {
            let into = ChainPlace::Within {
                rack: rack.into(),
                chain: chain.id.into(),
            };
            (Some(chain.id), chain.devices.clone(), into)
        })
        .collect();
    let racked: Vec<DeviceId> = lanes.iter().flat_map(|(_, own, _)| own.clone()).collect();
    let free = own.devices.iter().map(|device| device.id);
    let free: Vec<DeviceId> = free.filter(|id| !racked.contains(id)).collect();
    let outside = ChainPlace::OUTSIDE;
    let lanes: Vec<_> = lanes.into_iter().chain([(None, free, outside)]).collect();
    own.devices
        .iter()
        .map(|device| {
            let others = lanes.iter().filter(|(_, own, _)| !own.contains(&device.id));
            let places = others.map(|(chain, _, into)| {
                let takes = |position: &usize| {
                    let command = Command::DeviceMove {
                        track: Host::Track(1.into()),
                        device: device.id.into(),
                        position: *position,
                        chain: Some(*into),
                    };
                    session.clone().dispatch(&command).is_ok()
                };
                (chain, (0..=count + 1).filter(takes).collect::<Vec<usize>>())
            });
            places
                .filter(|(_, places)| !places.is_empty())
                .map(|(chain, places)| json!({ "chain": chain, "places": places }))
                .collect()
        })
        .collect()
}

/// すべての台本を名前で引けるようにする `index.ts`。
fn index_text(scripts: &[Script]) -> String {
    let imports: Vec<String> = scripts
        .iter()
        .map(|script| format!("import {{ script as {0} }} from \"./{0}\";\n", script.name))
        .collect();
    let names: Vec<&str> = scripts.iter().map(|script| script.name).collect();
    format!(
        "{GENERATED}\n{}\nexport const SCRIPTS = {{ {} }};\n",
        imports.concat(),
        names.join(", ")
    )
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/visual/scripts")
}

/// 台本のファイル (名前, 中身)。
fn files() -> Vec<(String, String)> {
    let scripts = scripts();
    let mut files: Vec<(String, String)> = scripts
        .iter()
        .map(|script| (format!("{}.ts", script.name), to_text(script)))
        .collect();
    files.push(("index.ts".to_owned(), index_text(&scripts)));
    files.push(("mapped_commands.ts".to_owned(), mapped_commands()));
    files.push(("driven.ts".to_owned(), driven_cases()));
    files.push(("rack_places.ts".to_owned(), rack_places()));
    files
}

#[test]
fn gui_scripts_match_the_model() {
    let update = std::env::var_os(UPDATE_ENV).is_some();
    let mut stale = Vec::new();
    for (name, actual) in files() {
        let path = dir().join(&name);
        if update {
            std::fs::write(&path, actual).expect("write script");
        } else if std::fs::read_to_string(&path).unwrap_or_default() != actual {
            stale.push(name);
        }
    }
    assert!(
        stale.is_empty(),
        "\n画面のスクリーンショット用の台本 (apps/desktop/visual/scripts/) が、いまのモデルの結果と違います: {}\n\n\
         モデル (Project / Command) か台本の一覧 (crates/aoto-harness/tests/gui_scripts.rs) を変えたなら、\n\
         scripts/update-visual.sh を実行し、台本と画像の差分をコミットしてください。\n",
        stale.join(", ")
    );
}

#[test]
fn there_is_no_gui_script_without_a_case() {
    let mut found: Vec<String> = std::fs::read_dir(dir())
        .expect("apps/desktop/visual/scripts")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        // 音声の台本は、アプリ本体の音声の持ち主が作る (ここからは、アプリ本体に依存できない)。
        // ファイルを扱うダイアログの台本は、gui_dialogs.rs が作る。
        .filter(|name| name != AUDIO_SCRIPT && name != DIALOG_SCRIPT)
        .collect();
    found.sort();
    let mut expected: Vec<String> = files().into_iter().map(|(name, _)| name).collect();
    expected.sort();
    assert_eq!(
        found, expected,
        "apps/desktop/visual/scripts/ のファイルと scripts() が合いません。scripts/update-visual.sh を実行し、\
         使われなくなった台本は消してください"
    );
}
