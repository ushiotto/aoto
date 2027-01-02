//! エンジンの中を見るテスト: 近道 (休む、まとめて受け取る) をしても、音が 1 ビットも変わらないこと。

use aoto_core::{
    Beats, Bpm, ClipOrigin, Command, DeviceKind, Filter, FrameRange, Instrument, MixParam, ParamId,
    SampleFrame, SampleRate, Session, Tempo, TempoChange, TempoMap,
};
use proptest::prelude::*;

use crate::plan::ClipPlan;
use crate::scheduler::{Offs, Sink};
use crate::timeline::Timeline;

use super::{Board, Engine, Generation, RenderPlan};

const SR: u32 = 48_000;

/// 出力の値の端。正規化数は、いちばん小さいものもそのまま。非正規化数は、どちらの符号でも +0.0。-0.0 と NaN は、そのまま。
#[test]
fn only_subnormals_and_values_above_the_limit_change_on_the_way_out() {
    let out = |x: f32| super::to_sample(f64::from(x)).to_bits();
    let least = f32::MIN_POSITIVE;
    for x in [0.0, -0.0, least, -least, 1.0, -3.5, 1e35, f32::NAN] {
        assert_eq!(out(x), x.to_bits(), "{x:e}");
    }
    for x in [f32::from_bits(1), least.next_down(), -least.next_down()] {
        assert_eq!(out(x), 0, "{x:e}");
    }
    for x in [1.1e36, f32::MAX, f32::INFINITY] {
        assert_eq!((out(x), out(-x)), (1e36f32.to_bits(), (-1e36f32).to_bits()));
    }
}

/// 1 トラックに 1 クリップを置いて鳴らす。`notes` は (位置, 長さ)。
fn session(instrument: Instrument, length: f64, notes: &[(f64, f64)]) -> Session {
    let mut commands = vec![
        Command::TrackAdd {
            name: "Voice".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Clip".to_owned(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: length,
        },
        Command::tune(1, ParamId::Instrument, instrument),
    ];
    for (index, (start, length)) in notes.iter().enumerate() {
        commands.push(Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 30 + u8::try_from(index % 60).expect("pitch"),
            start: *start,
            length: *length,
            velocity: 100,
        });
    }
    commands.push(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    let mut session = Session::default();
    for command in &commands {
        session.dispatch(command).expect("setup");
    }
    session
}

/// 途切れ途切れに鳴るトラック 2 を足し、それを鍵にするコンプレッサーと、リミッターを、トラック 1 のうしろに挿す。
fn ducked(session: &mut Session) {
    let insert = |position, kind| Command::DeviceInsert {
        track: 1.into(),
        position,
        kind,
        chain: None,
    };
    let track = 2.into();
    let commands = [
        Command::TrackAdd {
            name: "Key".to_owned(),
        },
        Command::ClipSet {
            track,
            scene: 1.into(),
            name: "Key".to_owned(),
        },
        Command::NoteAdd {
            track,
            scene: 1.into(),
            pitch: 40,
            start: 0.3,
            length: 0.05,
            velocity: 100,
        },
        insert(6, DeviceKind::Compressor),
        insert(7, DeviceKind::Limiter),
        Command::DeviceSetKey {
            track: 1.into(),
            device: 6.into(),
            source: Some(track),
        },
        set(6, ParamId::CompReleaseMs, 5.0),
        set(7, ParamId::LimReleaseMs, 5.0),
        Command::ClipLaunch {
            track,
            scene: 1.into(),
        },
    ];
    for command in &commands {
        session.dispatch(command).expect("setup");
    }
}

fn set(device: usize, param: ParamId, value: f32) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: device.into(),
        param,
        value: value.into(),
    }
}

/// 音と、トラックのチェーン・ストリップ・マスターを動かすもの。
fn edit() -> impl Strategy<Value = Command> {
    prop_oneof![
        2 => prop::sample::select(&[0.0f32, 300.0, 7_001.0, 44_100.0][..])
            .prop_map(|hz| Command::tune(1, ParamId::CrushRateHz, hz)),
        2 => (200.0f32..9_000.0).prop_map(|hz| Command::tune(1, ParamId::CutoffHz, hz)),
        1 => (0.0f32..1.0).prop_map(|q| Command::tune(1, ParamId::Resonance, q)),
        1 => prop::sample::select(&[Filter::Off, Filter::Lowpass, Filter::Highpass][..])
            .prop_map(|filter| Command::tune(1, ParamId::Filter, filter)),
        1 => (0.0f32..24.0).prop_map(|db| Command::tune(1, ParamId::DriveDb, db)),
        1 => prop::sample::select(&[0u8, 4, 12][..])
            .prop_map(|bits| Command::tune(1, ParamId::CrushBits, bits)),
        2 => (-1.0f32..1.0).prop_map(|value| Command::TrackSetMix {
            track: 1.into(),
            param: MixParam::Pan,
            value,
        }),
        1 => any::<bool>().prop_map(|muted| Command::TrackSetMute { track: 1.into(), muted }),
        1 => (-20.0f32..6.0).prop_map(|volume_db| Command::MasterSetVolume { volume_db }),
        1 => Just(Command::TrackStop { track: 1.into() }),
        2 => Just(Command::ClipLaunch { track: 1.into(), scene: 1.into() }),
        1 => (-60.0f32..0.0).prop_map(|db| set(6, ParamId::CompThresholdDb, db)),
        1 => (0.0f32..30.0).prop_map(|db| set(7, ParamId::LimInputDb, db)),
        1 => Just(Command::TrackStopNow { track: 2.into() }),
        // 音のないあいだも、エンベロープは値を動かし続ける。
        2 => prop::sample::select(&[
            ("device_param/4/cutoff_hz", "0:200 1:9000"),
            ("track_mix/pan", "0:-1 1:1 1.2:-1:hold"),
        ][..])
        .prop_map(|(target, points)| Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target: target.parse().expect("target"),
            points: points
                .split(' ')
                .map(|own| own.parse().expect("point"))
                .collect(),
        }),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// 無音の区間を省いても、省かなかったときと、音もメーターも 1 ビットも変わらない。
    /// クラッシャーの位相、フィルターの余韻、値の動かしかけ、途中で鳴り始めるノートを通る。
    #[test]
    fn resting_through_silence_changes_neither_the_sound_nor_the_meters(
        steps in prop::collection::vec((edit(), 1usize..9_000), 1..16),
        instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat, Instrument::Fm, Instrument::Wavetable, Instrument::Analog][..]),
        keyed in any::<bool>(),
    ) {
        let mut session = session(instrument, 2.0, &[(0.05, 0.02), (0.9, 0.1), (0.903, 0.1)]);
        if keyed {
            ducked(&mut session);
        }
        let mut resting = Engine::new(SR);
        let mut full = Engine::new(SR);
        full.rests = false;
        for (command, frames) in steps {
            let _ = session.dispatch(&command);
            let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
            let mut heard = [vec![0.0f32; frames * 2], vec![0.0f32; frames * 2]];
            let mut read = Vec::new();
            let plans = [plan.clone(), plan];
            let engines = [&mut resting, &mut full].into_iter().zip(&plans);
            for ((engine, plan), out) in engines.zip(&mut heard) {
                // 省く区間は、ブロックで決まる: 細かく切って、鳴る区間のすぐ隣まで省かせる。
                for block in out.chunks_mut(200) {
                    engine.render(plan, block);
                }
                let board = Board::default();
                engine.publish_meters(&board);
                read.push(board.read().expect("a reading"));
            }
            prop_assert!(resting.work().mixed_frames <= full.work().mixed_frames);
            let bits = |out: &[f32]| out.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
            prop_assert!(bits(&heard[0]) == bits(&heard[1]), "{:?} のあと", command);
            prop_assert_eq!(&read[0], &read[1]);
        }
    }
}

/// 途中で変わるテンポ (拍, BPM)。空なら、変わらない曲。短いノートが、遅いところでは、いくつものフレームをまたぐ。
const SONGS: &[&[(f64, f64)]] = &[
    &[],
    &[(0.0, 120.0), (40.0, 999.0)],
    &[(0.0, 20.0), (0.011, 400.0), (0.03, 60.0)],
];

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 同じフレームに来たイベントをまとめて受け取っても (消音は押さえている発音のぶんだけ、発音は置き場を 1 周する
    /// ぶんを飛ばす)、1 つずつ受け取ったときと、音は 1 ビットも変わらず、数えたものも、押さえている発音も同じ。
    /// 同じ拍に何十・何百と重なるノート、短いループ (折り返しで、消音と発音が同じフレームに来る)、
    /// 余韻や消えていく発音が残っているところへの発音、断られる発音を含む。
    #[test]
    fn taking_same_frame_events_in_bulk_changes_nothing(
        groups in prop::collection::vec(
            (
                // 位置 (ループの中の割合)、長さ (拍)、重ねる数。
                prop::sample::select(&[0.0, 0.0, 0.25, 0.251, 0.252, 0.5, 0.9][..]),
                // 1 フレーム (0.000_04 拍) より短いものも、同じくらい。
                prop::sample::select(&[0.000_02, 0.000_03, 0.000_035, 0.000_5, 0.002, 0.01, 0.05, 8.0][..]),
                prop::sample::select(&[1usize, 3, 31, 32, 33, 63, 64, 65, 97, 200, 500][..]),
                // 1 つごとのずれ (拍)。短いノートが、木のいくつもの節に分かれる。
                prop::sample::select(&[0.0, 0.000_000_1, 0.000_001][..]),
            ),
            1..6,
        ),
        length in prop::sample::select(&[0.002, 0.01, 0.04, 0.25][..]),
        instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat, Instrument::Fm, Instrument::Wavetable, Instrument::Analog][..]),
        device in prop::sample::select(&[None, None, Some(DeviceKind::Chord), Some(DeviceKind::Arpeggiator)][..]),
        tempos in prop::sample::select(SONGS),
        blocks in prop::collection::vec(1usize..700, 1..8),
    ) {
        let notes: Vec<(f64, f64)> = groups
            .iter()
            .flat_map(|(at, long, count, apart)| {
                (0..*count).map(move |own| (at * length + own as f64 * apart, *long))
            })
            .filter(|(at, _)| *at < length)
            .take(aoto_core::MAX_NOTES_PER_CLIP)
            .collect();
        let mut session = session(instrument, length, &notes);
        if let Some(kind) = device {
            let insert = Command::DeviceInsert { track: 1.into(), position: 1, kind, chain: None };
            session.dispatch(&insert).expect("a note device");
        }
        let plan = match tempos {
            [] => RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR),
            [first, rest @ ..] => {
                let bpm = |own: f64| Bpm::new(own).expect("a tempo");
                let changes = rest.iter().map(|(at, own)| TempoChange {
                    at: Beats::from_f64(*at).expect("a beat"),
                    bpm: bpm(*own),
                });
                let map = TempoMap::new(bpm(first.1), changes.collect()).expect("in order");
                let heard = (session.runtime(), &aoto_pcm::Samples::NONE);
                RenderPlan::with_tempo(Tempo::changing(map), Generation::FIRST, session.project(), heard, SR)
            }
        };
        let same = plan.clone();
        let mut bulk = Engine::new(SR);
        let mut single = Engine::new(SR);
        single.burst = usize::MAX;
        let mut most = 0;
        for frames in blocks {
            let mut heard = [vec![0.0f32; frames * 2], vec![0.0f32; frames * 2]];
            bulk.render(&plan, &mut heard[0]);
            single.render(&same, &mut heard[1]);
            let bits = |out: &[f32]| out.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
            prop_assert_eq!(bits(&heard[0]), bits(&heard[1]));
            prop_assert_eq!(bulk.census(), single.census());
            prop_assert_eq!(bulk.held().collect::<Vec<_>>(), single.held().collect::<Vec<_>>());
            prop_assert!(bulk.work().events <= single.work().events);
            most = most.max(single.work().events);
        }
        // まとめる数に届く例を、実際に通っている (届かない例も混ざる)。
        prop_assume!(most > 0);
    }
}

/// 流れの状態のすべて: アルペジエーターが持つ音、鳴らしている音、時計、残りの枠。「持っているかもしれない」印 (`marks`) だけは除く:
/// まとめて消音すると余分に残るが、次の消音が 1 度余分に見るだけで、何も変えない。
fn held_in_flows(engine: &mut Engine, plan: &RenderPlan) -> String {
    // 来た音を、押さえている音に加えるのは、次に何かが起きるとき: まとめて消音すると、それが早い。
    // 何にも当てはまらない消音で、どちらも済ませる。
    for (flow, track) in engine.flows.iter_mut().zip(plan.tracks()) {
        flow.notes_off(&track.notes, engine.frame, |_, _| false);
    }
    let all = format!("{:?}", engine.flows);
    let parts = all.split("marks: Marks([").enumerate();
    let parts = parts.map(|(at, part)| match part.split_once("])") {
        Some((_, rest)) if at > 0 => rest,
        _ => part,
    });
    parts.collect()
}

/// ノートのデバイスの並び。
const NOTE_DEVICES: &[&[DeviceKind]] = &[
    &[DeviceKind::Chord],
    &[DeviceKind::Arpeggiator],
    &[DeviceKind::Scale, DeviceKind::Arpeggiator],
    &[DeviceKind::Chord, DeviceKind::Arpeggiator],
    &[DeviceKind::Arpeggiator, DeviceKind::Chord],
];

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// ノートのデバイスのあるトラックで、集まった短いノートの残りを数だけで断っても (#459)、アルペジエーターが持つ音も、コードが鳴らす音も、
    /// 断った数も、1 つずつ受け取ったときと同じ。短いノートは次のフレームで終わるので、断ったノートの消音も、必ずブロックの中に来る。
    #[test]
    fn refusing_a_crowd_by_count_leaves_the_same_notes_held(
        crowds in prop::collection::vec((0usize..40, 70usize..400, 0.0f64..0.2), 1..4),
        // 集まりと同じフレームの、長いノート。
        long in prop::collection::vec((0usize..40, 0.000_2f64..0.02), 0..40),
        kinds in prop::sample::select(NOTE_DEVICES),
        hold in any::<bool>(),
        blocks in prop::collection::vec(1usize..90, 4..12),
    ) {
        // 120 BPM・48 kHz の 1 フレーム。短いノートは、どれも次の境をまたぐ。
        let frame = 1.0 / 24_000.0;
        let short = crowds.iter().flat_map(|(at, count, apart)| {
            (0..*count).map(move |own| {
                let late = own as f64 / *count as f64 * apart;
                ((*at as f64 + 0.3 + late) * frame, 0.8 * frame)
            })
        });
        let long = long.iter().map(|(at, long)| ((*at as f64 + 0.35) * frame, *long));
        let notes: Vec<(f64, f64)> = short.chain(long).collect();
        let mut session = session(Instrument::Saw, 0.01, &notes);
        for (kind, position) in kinds.iter().zip(1..) {
            let insert = Command::DeviceInsert { track: 1.into(), position, kind: *kind, chain: None };
            session.dispatch(&insert).expect("a note device");
            match kind {
                DeviceKind::Chord => {
                    session.dispatch(&set(position, ParamId::Chord1, 7.0)).expect("a tone");
                }
                DeviceKind::Arpeggiator if hold => {
                    let hold = Command::DeviceSetParam {
                        track: 1.into(),
                        device: position.into(),
                        param: ParamId::ArpHold,
                        value: aoto_core::BandSwitch::Enabled.into(),
                    };
                    session.dispatch(&hold).expect("hold");
                }
                _ => {}
            }
        }
        let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
        let same = plan.clone();
        let (mut bulk, mut single) = (Engine::new(SR), Engine::new(SR));
        single.burst = usize::MAX;
        let mut given = [0, 0];
        for frames in blocks.into_iter().chain([240]) {
            let mut heard = [vec![0.0f32; frames * 2], vec![0.0f32; frames * 2]];
            bulk.render(&plan, &mut heard[0]);
            single.render(&same, &mut heard[1]);
            let bits = |out: &[f32]| out.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
            prop_assert_eq!(bits(&heard[0]), bits(&heard[1]));
            prop_assert_eq!(bulk.census(), single.census());
            prop_assert_eq!(held_in_flows(&mut bulk, &plan), held_in_flows(&mut single, &same));
            given = [given[0] + bulk.work().events, given[1] + single.work().events];
        }
        prop_assert!(given[0] < given[1], "どの例でも、数だけで断ったものがある: {:?}", given);
        prop_assert!(bulk.census().rejected > 0);
    }
}

/// 渡された発音と、飛ばした数を覚える。
struct Counted {
    burst: usize,
    ons: Vec<usize>,
    skipped: usize,
}

impl Sink for Counted {
    fn burst(&self) -> usize {
        self.burst
    }
    fn skips_short(&self) -> bool {
        true
    }
    fn note_offs(&mut self, _: SampleFrame, _: u64, _: Offs) {}
    fn note_ons_skipped(&mut self, _: SampleFrame, count: usize) {
        assert!(self.ons.len() >= self.burst && count.is_multiple_of(self.burst));
        self.skipped += count;
    }
    fn note_off(&mut self, _: SampleFrame, _: usize, _: u64) {}
    fn note_on(&mut self, _: SampleFrame, note: usize, _: u64) {
        self.ons.push(note);
    }
}

/// 集まった短いノートの途中から始めても (曲の区画の頭など)、それより前に始まったノートは、数にも、飛ばした数にも入らない。
#[test]
fn a_start_in_the_middle_of_a_crowd_counts_only_what_begins_after_it() {
    // 120 BPM・48 kHz の 1 フレーム。その中に、少しずつずれた 200 個。
    let frame = 1.0 / 24_000.0;
    let notes: Vec<_> = (0..200u32)
        .map(|own| (f64::from(own) * frame * 0.004, 0.99 * frame))
        .collect();
    let session = session(Instrument::Saw, 1.0, &notes);
    let clip = session.project().tracks[0].clips[0].as_ref();
    let clock = Timeline::new(SampleRate::clamped(SR), Bpm::clamped(120.0));
    let clip = clip.expect("a clip");
    let range = FrameRange::new(SampleFrame::ZERO, SampleFrame::new(1)).expect("a frame");
    // この時計の索引と、もっと速いところのある曲の索引。
    let indexes = [1, 8].map(|times| ClipPlan::new(clip, clock.whole_ticks_per_frame() * times));
    for (plan, floor) in indexes
        .iter()
        .flat_map(|plan| (0..330).map(move |floor| (plan, floor)))
    {
        let [single, bulk] = [usize::MAX, 8].map(|burst| {
            let mut sink = Counted {
                burst,
                ons: Vec::new(),
                skipped: 0,
            };
            let start = (Beats::ZERO, floor);
            assert!(plan.schedule_from(
                &clock,
                ClipOrigin::SONG_START,
                start,
                range,
                &mut 0,
                &mut sink
            ));
            sink
        });
        assert_eq!(single.skipped, 0);
        assert_eq!(bulk.ons.len() + bulk.skipped, single.ons.len(), "{floor}");
        let last = |own: &Counted| own.ons.iter().rev().take(8).copied().collect::<Vec<_>>();
        assert_eq!(last(&bulk), last(&single), "{floor}");
    }
}
