//! スライスのつなぎ目 (#47): 同じ音を切れ目で分けたパッドを、順に、切れ目のフレームちょうどで鳴らすと、分けていない音になる。
//!
//! 正解は、同じ音のオーディオクリップ (`tests/audio_clips.rs` が、定義と突き合わせている)。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう道具で、ここでは使わないものがある"
)]
mod sampler_support;

use aoto_core::{
    Command, MidiMessage, ParamHome, ParamId, ParamValue, SampleFrame, SampleMode, TICKS_PER_BEAT,
};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use aoto_pcm::Pcm;
use proptest::prelude::*;
use sampler_support::*;

/// 音の長さ (フレーム)。クリップは 4 拍 (48 kHz で 96,000 フレーム) なので、2 回めの前に鳴り終わる。
const FRAMES: usize = 50_000;
/// 1 ms (48 kHz)。
const EDGE: usize = 48;
const FIRST: u8 = 36;

/// くり返しのない、左右で違う音。隣のフレームとも、切れ目の前後とも違うので、1 フレームずれても、少し欠けても、値に出る。
fn drone(rate: u32) -> Pcm {
    let wave = |a: f64, b: f64| {
        let wave = |n: usize| {
            let n = n as f64;
            0.3 * (n * a).cos() + 0.2 * (n * b + n * n * 1e-7).sin()
        };
        (0..FRAMES).map(wave).collect::<Vec<f64>>()
    };
    sound(rate, &[wave(0.031, 0.17), wave(0.023, 0.29)])
}

fn turn(pad: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: ParamHome::Pad { pad: pad.into() },
        param,
        value: value.into(),
    }
}

/// ファイルのフレーム `frame` が鳴る拍 (120 BPM)。そのフレームより後にならない、いちばん近い tick。
fn beat(frame: usize, rate: u32) -> f64 {
    let ticks = frame as u64 * 2 * TICKS_PER_BEAT / u64::from(rate);
    ticks as f64 / TICKS_PER_BEAT as f64
}

/// `index` 番 (0 から) の切れのノート。
fn note_of(index: usize) -> u8 {
    FIRST + u8::try_from(index).expect("few slices")
}

/// `drone` を `cuts` (はじめは、鳴らす区間の頭) で分けたパッドを並べたもの。クリップには、`played` 番 (0 から) の切れのノートだけがある。
fn sliced(rate: u32, cuts: &[usize], played: &[usize]) -> Studio {
    let ends = cuts.iter().skip(1).copied().chain([FRAMES]);
    let spans: Vec<(usize, usize)> = cuts.iter().copied().zip(ends).collect();
    let notes: Vec<NoteSpec> = played
        .iter()
        .map(|&index| {
            let (start, end) = spans[index];
            let [start, end] = [start, end].map(|frame| beat(frame - cuts[0], rate));
            (note_of(index), start, end - start, 127)
        })
        .collect();
    let mut studio = Studio::new(4.0, &notes);
    let asset = studio.add(drone(rate));
    for (index, (start, end)) in spans.into_iter().enumerate() {
        let place = |frame: usize| frame as f32 / FRAMES as f32;
        studio.run(&[
            Command::PadAdd {
                track: 1.into(),
                note: note_of(index),
                asset: Some(asset.into()),
                low: None,
                high: None,
                name: None,
            },
            turn(index + 1, ParamId::PadChoke, 1.0),
        ]);
        // 終わりを先に: 始まりは、終わりを越えられない。
        studio.run(&[turn(index + 1, ParamId::SmpEnd, place(end))]);
        studio.run(&[turn(index + 1, ParamId::SmpStart, place(start))]);
    }
    studio.run(&[LAUNCH]);
    studio
}

fn all(cuts: &[usize]) -> Vec<usize> {
    (0..cuts.len()).collect()
}

/// 分けていない、同じ音の `from` フレームから先のオーディオクリップ。
fn whole(rate: u32, from: usize) -> Studio {
    let mut studio = Studio::new(4.0, &[]);
    let asset = studio.add(drone(rate));
    let (track, scene) = (2.into(), 1.into());
    studio.run(&[
        Command::AudioTrackAdd {
            name: "Loop".to_owned(),
        },
        Command::ClipSetAudio {
            track,
            scene,
            asset: asset.into(),
            name: None,
        },
        Command::ClipSetRegion {
            track: 2.into(),
            scene: 1.into(),
            start: from as u64,
            end: FRAMES as u64,
        },
        Command::ClipSetStart {
            track: 2.into(),
            scene: 1.into(),
            frame: from as u64,
        },
        Command::ClipSetLength {
            track: 2.into(),
            scene: 1.into(),
            beats: 4.0,
        },
        Command::ClipLaunch {
            track: 2.into(),
            scene: 1.into(),
        },
    ]);
    studio
}

type Sound = Vec<[u32; 2]>;

/// `sizes` フレームずつ (くり返す)、`frames` フレーム。`plans` は、鳴らし始めるフレームと計画。
fn heard(
    plans: &[(usize, RenderPlan)],
    events: &[LiveEvent],
    frames: usize,
    sizes: &[usize],
) -> (Sound, Engine) {
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0_f32; frames * 2];
    let (mut done, mut sizes) = (0, sizes.iter().cycle());
    while done < frames {
        let next = plans.iter().map(|(at, _)| *at).find(|at| *at > done);
        let size = *sizes.next().expect("a size");
        let end = (done + size).min(frames).min(next.unwrap_or(frames));
        let (_, plan) = plans.iter().rfind(|(at, _)| *at <= done).expect("a plan");
        let inside = events.iter().filter(|it| (done..end).contains(&it.offset));
        let inside: Vec<LiveEvent> = inside
            .map(|it| LiveEvent {
                offset: it.offset - done,
                ..*it
            })
            .collect();
        engine.render_live(plan, &inside, &mut out[done * 2..end * 2]);
        done = end;
    }
    let sound = out.as_chunks::<2>().0.iter();
    (sound.map(|own| own.map(f32::to_bits)).collect(), engine)
}

fn play(studio: &Studio, frames: usize) -> Sound {
    heard(&[(0, studio.plan())], &[], frames, &[512]).0
}

/// はじめて違うフレーム。
fn first_apart(one: &Sound, other: &Sound) -> Option<usize> {
    one.iter().zip(other).position(|(one, other)| one != other)
}

fn value(sound: &Sound, frame: usize) -> f32 {
    f32::from_bits(sound[frame][0])
}

/// 切れ目。はじめと終わりの切れだけは、1 ms (96 kHz で 96 フレーム) より長い。あとは、4 フレームしか離れていないこともある。
fn cuts() -> impl Strategy<Value = Vec<usize>> {
    let from = prop::sample::select(vec![0usize, 1, 12_345]);
    let near = prop::collection::btree_set(0usize..400, 0..4);
    let far = prop::collection::btree_set(400usize..3_700, 0..12);
    let last = prop::option::of(100usize..500);
    (from, near, far, last).prop_map(|(from, near, far, last)| {
        let cuts = near.into_iter().chain(far);
        let cuts = cuts.map(|cut| from + 100 + cut * 10 + cut % 7);
        let last = last.map(|left| FRAMES - left);
        [from].into_iter().chain(cuts).chain(last).collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// 切れ目がどこでも、ブロックをどう切っても、同じ中身の計画に取り替えても、ファイルのレートが出力と違っても、
    /// クリップと 1 ビットも違わない。2 回めの周も。
    #[test]
    fn the_slices_of_a_sound_are_the_sound_bit_for_bit(
        cuts in cuts(),
        rate in prop::sample::select(vec![48_000u32, 44_100, 96_000, 32_000]),
        sizes in prop::collection::vec(1usize..3_000, 1..5),
        swap in 1usize..FRAMES,
    ) {
        let studio = sliced(rate, &cuts, &all(&cuts));
        let plans = [(0, studio.plan()), (swap, studio.plan())];
        let frames = 96_000 + FRAMES;
        let (sound, engine) = heard(&plans, &[], frames, &sizes);
        prop_assert_eq!(first_apart(&sound, &play(&whole(rate, cuts[0]), frames)), None);
        prop_assert!(engine.census().sounding <= 1);
    }
}

/// 切れ目 1 つ (10,000 フレーム) の両側。
const CUT: usize = 10_000;
const PAIR: [usize; 3] = [0, CUT, 2 * CUT];

/// 1 枚めだけを鳴らすと、終わりのフレームまでは分けていない音のままで、そのあとの 1 ms で消える。
#[test]
fn a_slice_alone_fades_after_its_end() {
    let sound = play(&sliced(SR, &PAIR, &[0]), 40_000);
    let clip = play(&whole(SR, 0), 40_000);
    assert_eq!(sound[..=CUT], clip[..=CUT]);
    for far in 1..EDGE {
        let left = 1.0 - far as f32 / EDGE as f32;
        let expected = value(&clip, CUT + far) * left;
        assert!((value(&sound, CUT + far) - expected).abs() < 1e-6, "{far}");
    }
    assert!(sound[CUT + EDGE..].iter().all(|own| *own == [0; 2]));
}

/// 隣と 1 つでも設定が違えば、続きではない: その切れ目には、区間の中のフェードが戻る。戻せば、また続く。
#[test]
fn a_slice_with_a_setting_of_its_own_gets_its_fades_back() {
    let clip = play(&whole(SR, 0), 40_000);
    let one = |param: ParamId, value: ParamValue| turn(2, param, value);
    for change in [
        one(ParamId::SmpGainDb, (-0.1).into()),
        one(ParamId::PadPan, 0.1.into()),
        one(ParamId::SmpFine, 1.0.into()),
        one(ParamId::SmpAttackMs, 1.0.into()),
        one(ParamId::SmpReleaseMs, 20.0.into()),
        one(ParamId::SmpMode, SampleMode::Gated.into()),
        one(ParamId::PadChoke, 2.0.into()),
        one(ParamId::PadMute, aoto_core::BandSwitch::Enabled.into()),
        one(ParamId::SmpStart, 0.2001.into()),
    ] {
        let mut studio = sliced(SR, &PAIR, &[0, 1, 2]);
        studio.run(std::slice::from_ref(&change));
        let sound = play(&studio, 40_000);
        assert_eq!(
            first_apart(&sound, &clip),
            Some(CUT - EDGE + 1),
            "{change:?}"
        );
        // 2 枚めの頭も、0 から立ち上がる (前の音は、もう消えている)。
        assert!(value(&sound, CUT).abs() < 1e-6, "{change:?}");
        studio.run(&[Command::Undo]);
        assert_eq!(first_apart(&play(&studio, 40_000), &clip), None);
    }
}

/// 打つ強さが違えば、引き継がない。前の音が消えるあいだに、次の音が立ち上がる: 音は途切れない。
#[test]
fn a_softer_slice_is_not_handed_over() {
    let mut studio = sliced(SR, &PAIR, &[0]);
    let start = beat(CUT, SR);
    studio.run(&[Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: FIRST + 1,
        start,
        length: 0.25,
        velocity: 64,
    }]);
    let sound = play(&studio, 40_000);
    let clip = play(&whole(SR, 0), 40_000);
    assert_eq!(first_apart(&sound, &clip), Some(CUT + 1));
    let jump = |sound: &Sound, at: usize| (value(sound, at + 1) - value(sound, at)).abs();
    let around = CUT - EDGE..CUT + 6 * EDGE;
    let widest = |sound: &Sound| {
        let jumps = around.clone().map(|at| jump(sound, at));
        jumps.fold(0.0, f32::max)
    };
    assert!(widest(&sound) < widest(&clip) * 1.2);
}

const KEYS: LiveSource = LiveSource(1);

fn key(offset: usize, pitch: u8, down: bool) -> LiveEvent {
    let message = if down {
        MidiMessage::NoteOn {
            channel: 0,
            key: pitch,
            velocity: 127,
        }
    } else {
        MidiMessage::NoteOff {
            channel: 0,
            key: pitch,
        }
    };
    let deed = LiveDeed::Message {
        source: KEYS,
        message,
    };
    LiveEvent { offset, deed }
}

/// クリップの切れのちょうど次を、手で弾いても続く (逆も)。鍵を離すのを忘れても、鍵のほうを先に離しても、鳴りっぱなしにならない。
#[test]
fn a_key_and_the_clip_hand_over_to_each_other() {
    let clip = play(&whole(SR, 0), 60_000);
    let (first, second) = (FIRST, FIRST + 1);
    // 1 枚めは、手で弾くと、クリップの起動と同じフレームから。
    let by_hand = [
        (vec![0, 2], vec![key(CUT, second, true)]),
        (
            vec![0, 2],
            vec![key(CUT, second, true), key(CUT + 5, second, false)],
        ),
        (
            vec![1, 2],
            vec![key(0, first, true), key(CUT, first, false)],
        ),
        (vec![1, 2], vec![key(0, first, true)]),
    ];
    for (played, events) in by_hand {
        let studio = armed(&played);
        for sizes in [&[512][..], &[1, 77, 3_000]] {
            let (sound, engine) = heard(&[(0, studio.plan())], &events, 60_000, sizes);
            assert_eq!(first_apart(&sound, &clip), None, "{played:?} {events:?}");
            assert_eq!(engine.census().sounding, 0, "{played:?} {events:?}");
        }
    }
}

fn armed(played: &[usize]) -> Studio {
    let mut studio = sliced(SR, &PAIR, played);
    let (track, armed) = (1.into(), true);
    studio.run(&[Command::TrackSetArm { track, armed }]);
    studio
}

/// 続きでないところで弾いた音は、自分の頭から立ち上がる: 前の音の途中でも、前の音がもう離れているときも。
#[test]
fn a_key_that_is_no_continuation_starts_from_its_own_head() {
    let alone = |at: usize| {
        let events = [key(at, FIRST + 1, true)];
        heard(&[(0, armed(&[]).plan())], &events, 40_000, &[512]).0
    };
    // 1 枚めの途中。1 枚めは 5 ms で消える。
    for at in [CUT / 2, CUT - 1, CUT + 1] {
        let events = [key(at, FIRST + 1, true)];
        let (sound, _) = heard(&[(0, armed(&[0]).plan())], &events, 40_000, &[512]);
        let gone = at + 6 * EDGE;
        assert_eq!(sound[gone..], alone(at)[gone..], "{at}");
        assert_ne!(sound[at + 1], play(&whole(SR, 0), at + 2)[at + 1], "{at}");
    }
    // 1 枚めが離れて消えていく途中 (曲を止めた)。鳴り始めのフレームに足されるのは、0 から立ち上がる音だけ。
    let sound = |events: &[LiveEvent]| {
        let mut again = armed(&[0]);
        let playing = again.plan();
        again.run(&[Command::TransportStop]);
        let plans = [(0, playing), (CUT - 100, again.plan())];
        heard(&plans, events, 40_000, &[512]).0
    };
    let (with, without) = (sound(&[key(CUT, FIRST + 1, true)]), sound(&[]));
    assert_eq!(with[..=CUT], without[..=CUT]);
}

/// 鳴る前に止められる音は、前の音を引き継がない: 初めから打たれなかったのと同じ。
#[test]
fn a_slice_cut_before_it_sounds_takes_nothing_over() {
    let events = [key(CUT, FIRST + 2, true)];
    let sound = |played: &[usize]| heard(&[(0, armed(played).plan())], &events, 60_000, &[512]).0;
    assert_eq!(first_apart(&sound(&[0, 1]), &sound(&[0])), None);
}

/// 途中から鳴らしても、立ち上がったあとは、クリップと同じ。
#[test]
fn from_the_middle_the_slices_go_on_joining() {
    let clip = play(&whole(SR, 0), 60_000);
    let studio = sliced(SR, &PAIR, &[0, 1, 2]);
    for from in [1, 4_321, CUT - 500, CUT - 10, CUT, CUT + 10, 2 * CUT - 1] {
        let mut engine = Engine::new(SR);
        engine.locate(SampleFrame::new(from as u64));
        let mut out = vec![0.0_f32; (60_000 - from) * 2];
        engine.render(&studio.plan(), &mut out);
        let sound: Sound = out
            .as_chunks::<2>()
            .0
            .iter()
            .map(|own| own.map(f32::to_bits))
            .collect();
        // 途中から入ったところは、クリップとは立ち上がり方が違う。
        let settled = 6 * EDGE;
        assert_eq!(sound[settled..], clip[from + settled..], "{from}");
        assert_eq!(engine.census().sounding, 0);
    }
}

#[derive(Debug, Clone)]
enum Deed {
    Set(usize, ParamId, f32),
    Stop,
    Launch,
    Key(u8, bool),
    /// クリップが置いたノートを、すべて弾く (横取りが起きるまで)。
    Crowd,
}

fn deeds() -> impl Strategy<Value = Vec<(usize, Deed)>> {
    // 切れ目のちょうどそのフレームと、その前後に集める。
    let at = (
        0usize..5,
        prop::sample::select(vec![0usize, 1, 47, 48, 49, 300, 9_000]),
    )
        .prop_map(|(cut, far)| cut * CUT + far);
    let deed = prop_oneof![
        3 => (1usize..=5, prop::sample::select(vec![
            (ParamId::SmpGainDb, -3.0f32), (ParamId::SmpGainDb, 0.0),
            (ParamId::PadPan, 0.5), (ParamId::PadPan, 0.0),
            (ParamId::PadChoke, 0.0), (ParamId::PadChoke, 1.0),
        ])).prop_map(|(pad, (param, value))| Deed::Set(pad, param, value)),
        1 => Just(Deed::Stop),
        1 => Just(Deed::Launch),
        3 => (0u8..5, any::<bool>()).prop_map(|(pad, down)| Deed::Key(FIRST + pad, down)),
        1 => Just(Deed::Crowd),
    ];
    prop::collection::vec((at, deed), 0..10).prop_map(|mut all| {
        all.sort_by_key(|(at, _)| *at);
        all
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// 計画の取り替え・停止・起動・弾いた鍵・横取りが、切れ目にどう重なっても、ブロックの切り方で音は変わらず、
    /// 鳴りっぱなしの発音は残らない。出入りの数も合う。
    #[test]
    fn whatever_meets_a_join_no_voice_is_left_hanging(
        deeds in deeds(),
        sizes in prop::collection::vec(1usize..5_000, 1..5),
    ) {
        let cuts: Vec<usize> = (0..5).map(|cut| cut * CUT).collect();
        let sound = |sizes: &[usize]| {
            let mut studio = sliced(SR, &cuts, &all(&cuts));
            studio.run(&[Command::TrackSetArm { track: 1.into(), armed: true }]);
            let (mut plans, mut events) = (vec![(0, studio.plan())], Vec::new());
            for (at, deed) in &deeds {
                match deed {
                    Deed::Set(pad, param, value) => studio.run(&[turn(*pad, *param, *value)]),
                    Deed::Stop => studio.run(&[Command::TrackStop { track: 1.into() }]),
                    Deed::Launch => studio.run(&[LAUNCH]),
                    Deed::Key(pitch, down) => events.push(key(*at, *pitch, *down)),
                    Deed::Crowd => for _ in 0..8 {
                        events.extend((0..5).map(|pad| key(*at, FIRST + pad, true)));
                    },
                }
                plans.push((*at, studio.plan()));
            }
            // 最後に止める: 4 拍めの頭より前から、あとは余韻だけ。
            studio.run(&[Command::TransportStop]);
            plans.push((90_000, studio.plan()));
            heard(&plans, &events, 90_000 + FRAMES + 2_000, sizes)
        };
        let (one, engine) = sound(&sizes);
        let census = engine.census();
        prop_assert_eq!(census.sounding, 0);
        prop_assert_eq!(census.fading, 0);
        prop_assert_eq!(census.started, census.finished + census.stolen + census.cut);
        prop_assert_eq!(first_apart(&one, &sound(&[512]).0), None);
    }
}
