//! 短いループの写し ([`crate::voices`] の `ring`) を使う読み方と、使わない読み方を、エンジンごと比べる。
//!
//! 片方の作り手は、写しを 1 つも貸さない ([`Lender::without_rings`])。同じ編集を続けながら同じ音になるなら、写しは、どのループ・どの向き・どの速さ・
//! どの周でも、並べ直した値と同じ。ループを動かしたあとも鳴っている発音は、前の写しを読み続ける。

use aoto_core::{
    AssetSource, BandSwitch, ClipParam, Command, Generation, Identity, LaunchQuantize, ParamId,
    SampleMode, SampleRate, Session,
};
use aoto_pcm::{Loader, Samples, Shelf, SoundKey};
use proptest::prelude::*;

use super::{Planner, RenderPlan};
use crate::voices::Lender;
use crate::Engine;

const FRAMES: usize = 6_000;

/// ステレオとモノラルの、フレームごとに違う音を 1 つずつ持つプロジェクト: サンプラーのトラックと、オーディオのトラック。
fn studio() -> (Session, Samples) {
    let mut shelf = Shelf::new(1 << 24);
    let mut session = Session::default();
    let mut run = |command: Command| session.dispatch(&command).expect("command");
    run(Command::SceneAdd { name: "A".into() });
    run(Command::TrackAdd { name: "S".into() });
    run(Command::AudioTrackAdd { name: "L".into() });
    run(Command::ClipSet {
        track: 1.into(),
        scene: 1.into(),
        name: "C".into(),
    });
    let mut keys = Vec::new();
    for channels in [2_u16, 1] {
        let rate = SampleRate::new(48_000).expect("rate");
        let mut loader = Loader::new(FRAMES as u64, channels, rate).expect("memory");
        let count = FRAMES * usize::from(channels);
        let wave: Vec<f64> = (0..count)
            .map(|n| (n as f64 * n as f64 * 0.37).sin())
            .collect();
        loader.push(&wave);
        let pcm = loader.finish().expect("sound");
        let source = AssetSource {
            name: format!("{channels}.wav"),
            content: Identity::from_digest(1 << 20, [u8::try_from(channels).expect("few"); 32]),
            channels,
            sample_rate: 48_000,
            frames: FRAMES as u64,
        };
        let room = shelf.reserve(pcm.bytes()).expect("room");
        shelf.insert(room, source.content, pcm).expect("its room");
        keys.push(SoundKey::from(&source));
        run(Command::AssetAdd {
            source: Box::new(source),
        });
    }
    run(Command::LaunchSetQuantize {
        quantize: LaunchQuantize::None,
    });
    run(Command::TrackSetSample {
        track: 1.into(),
        asset: 1.into(),
    });
    run(Command::ClipSetAudio {
        track: 2.into(),
        scene: 1.into(),
        asset: 1.into(),
        name: None,
    });
    run(Command::tune(1, ParamId::SmpLoop, BandSwitch::Enabled));
    run(Command::SceneLaunch { scene: 1.into() });
    (session, shelf.lend(keys))
}

/// 短いループになりやすい場所: 始まりと、長さ (フレーム)。
fn short() -> impl Strategy<Value = (usize, usize)> {
    let around = prop_oneof![3 => 1usize..200, 2 => 200usize..2_300, 1 => 3_900usize..4_300];
    (0..FRAMES - 100, around)
}

fn edit() -> impl Strategy<Value = Vec<Command>> {
    let part = |frames: usize| frames.min(FRAMES) as f32 / FRAMES as f32;
    let tune = |id, value: f32| vec![Command::tune(1, id, value)];
    let on = |on| [BandSwitch::Disabled, BandSwitch::Enabled][usize::from(on)];
    prop_oneof![
        6 => (short(), prop::sample::select(&[0.0f32, 0.0, 0.0, 0.05, 3.0][..])).prop_map(move |((from, around), fade)| vec![
            Command::tune(1, ParamId::SmpLoopStart, part(from)),
            Command::tune(1, ParamId::SmpLoopEnd, part(from + around)),
            Command::tune(1, ParamId::SmpLoopFadeMs, fade),
        ]),
        6 => (0u8..=127, 0.0..3.9f64, 0.05..3.0f64).prop_map(|(pitch, start, length)| vec![Command::NoteAdd {
            track: 1.into(), scene: 1.into(), pitch, start, length, velocity: 100,
        }]),
        1 => any::<bool>().prop_map(move |own| vec![Command::tune(1, ParamId::SmpReverse, on(own))]),
        1 => (0..FRAMES / 2).prop_map(move |own| tune(ParamId::SmpStart, part(own))),
        1 => (FRAMES / 2..=FRAMES).prop_map(move |own| tune(ParamId::SmpEnd, part(own))),
        1 => (-100.0..100.0f32).prop_map(move |own| tune(ParamId::SmpFine, own)),
        1 => (1usize..=2).prop_map(|asset| vec![Command::TrackSetSample { track: 1.into(), asset: asset.into() }]),
        1 => prop::sample::select(&SampleMode::ALL[..]).prop_map(|own| vec![Command::tune(1, ParamId::SmpMode, own)]),
        3 => short().prop_map(|(from, around)| vec![Command::ClipSetLoop {
            track: 2.into(), scene: 1.into(), start: from as u64, end: (from + around).min(FRAMES) as u64,
        }]),
        1 => (-48.0..48.0f32).prop_map(|value| vec![Command::ClipSetSound {
            track: 2.into(), scene: 1.into(), param: ClipParam::Transpose, value: value.round(),
        }]),
        1 => any::<bool>().prop_map(|enabled| vec![Command::ClipSetLoopEnabled {
            track: 2.into(), scene: 1.into(), enabled,
        }]),
    ]
}

/// 作り手とエンジンの組。
struct Player(Planner, Engine);

impl Player {
    fn new(rate: u32, lender: Lender) -> Self {
        let planner = Planner {
            lender,
            ..Planner::new(rate)
        };
        Self(planner, Engine::new(rate))
    }

    fn plan(&mut self, (session, samples): (&Session, &Samples)) -> RenderPlan {
        let (project, runtime) = (session.project(), session.runtime());
        let plan = (self.0).plan_with(Generation::FIRST, project, runtime, samples);
        plan.expect("room")
    }

    fn hear(&mut self, plan: &RenderPlan, frames: usize) -> Vec<u32> {
        let mut out = vec![0.0f32; frames * 2];
        self.1.render(plan, &mut out);
        out.iter().map(|sample| sample.to_bits()).collect()
    }
}

type Step = (Vec<Command>, usize);

/// 写しのあるほうとないほうを、並べて鳴らす。返すのは、写しを貸していた計画の数と、音の出た区切りの数。
fn compare(steps: &[Step], rate: u32) -> Result<(usize, usize), TestCaseError> {
    let (mut session, samples) = studio();
    let mut own = Player::new(rate, Lender::default());
    let mut old = Player::new(rate, Lender::without_rings());
    let (mut lent, mut loud) = (0, 0);
    for (commands, frames) in steps {
        for command in commands {
            // 範囲の外になる編集は断られる: 何も変わらない。
            let _ = session.dispatch(command);
        }
        let plan = own.plan((&session, &samples));
        let other = old.plan((&session, &samples));
        prop_assert_eq!(old.0.lender.rings_held(), 0);
        lent += usize::from(own.0.lender.rings_held() > 0);
        prop_assert!(plan == other, "写しは、計画の違いではない");
        let heard = own.hear(&plan, *frames);
        loud += usize::from(heard.iter().any(|bits| f32::from_bits(*bits) != 0.0));
        prop_assert_eq!(heard, old.hear(&other, *frames), "{:?} のあと", commands);
    }
    Ok((lent, loud))
}

proptest! {
    #![proptest_config(aoto_cases::usual(192))]

    #[test]
    fn a_prepared_loop_sounds_bit_for_bit_like_one_laid_out_at_every_frame(
        steps in prop::collection::vec((prop::collection::vec(edit(), 1..4).prop_map(|own| own.concat()), 1usize..900), 1..24),
        rate in prop::sample::select(&[22_050, 48_000, 96_000][..]),
    ) {
        compare(&steps, rate)?;
    }
}

/// サンプラーのループを、`from` から `to` のフレームまでに。
fn looped(from: usize, to: usize) -> Vec<Command> {
    let part = |frame: usize| frame as f32 / FRAMES as f32;
    [
        (ParamId::SmpLoopStart, part(from)),
        (ParamId::SmpLoopEnd, part(to)),
        (ParamId::SmpLoopFadeMs, 0.0),
    ]
    .map(|(id, value)| Command::tune(1, id, value))
    .to_vec()
}

fn note(pitch: u8, start: f64) -> Command {
    Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch,
        start,
        length: 3.0,
        velocity: 100,
    }
}

/// 同じフレームから、順と逆に回る 2 つのループが、同時に鳴る: 写しは別。
#[test]
fn a_loop_and_its_mirror_from_the_same_frame_have_copies_of_their_own() {
    let reverse = Command::tune(1, ParamId::SmpReverse, BandSwitch::Enabled);
    let steps: Vec<Step> = vec![
        ([looped(100, 148), vec![note(60, 0.0)]].concat(), 2_000),
        // 逆に回るループの頭は、終わりの手前のフレーム (100)。
        (
            [looped(53, 101), vec![reverse, note(60, 0.2)]].concat(),
            12_000,
        ),
    ];
    let reached = compare(&steps, 48_000).expect("the same sound");
    assert_eq!(reached, (2, 2));
}

/// 上の試しは、写しを読んでいる音を、本当に比べている。
#[test]
fn the_comparison_reaches_prepared_loops_that_sound() {
    let steps: Vec<Step> = vec![
        (
            [looped(600, 648), vec![note(60, 0.0), note(108, 0.01)]].concat(),
            4_000,
        ),
        // 鳴っているあいだに、ループが動く: 前の音は、前の写しのまま。
        (looped(3_000, 3_006), 500),
        (vec![note(20, 0.25)], 9_000),
        (
            vec![
                Command::tune(1, ParamId::SmpReverse, BandSwitch::Enabled),
                note(72, 0.7),
            ],
            9_000,
        ),
    ];
    let reached = compare(&steps, 48_000).expect("the same sound");
    assert_eq!(reached, (4, 4));
}

/// ループを動かすと、前の写しは、読んでいる発音が消えるまで残り、消えたあとの計画で手放される。同じループの計画は、同じ写しを使い回す。
#[test]
fn a_copy_stays_as_long_as_a_voice_reads_it() {
    let (mut session, samples) = studio();
    let mut run = |command: Command| session.dispatch(&command).expect("command");
    run(Command::ClipClear {
        track: 2.into(),
        scene: 1.into(),
    });
    run(Command::tune(1, ParamId::SmpLoopFadeMs, 0.0));
    run(Command::tune(1, ParamId::SmpLoopEnd, 0.01));
    run(Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 60,
        start: 0.0,
        length: 0.5,
        velocity: 100,
    });
    let mut player = Player::new(48_000, Lender::default());
    let plan = player.plan((&session, &samples));
    player.hear(&plan, 500);
    drop(plan);
    let again = player.plan((&session, &samples));
    assert_eq!(player.0.lender.rings_held(), 1, "同じループ");
    player.hear(&again, 500);
    session
        .dispatch(&Command::tune(1, ParamId::SmpLoopEnd, 0.02))
        .expect("command");
    let moved = player.plan((&session, &samples));
    player.hear(&moved, 500);
    drop(again);
    let later = player.plan((&session, &samples));
    assert_eq!(player.0.lender.rings_held(), 2, "鳴っている音の写しも");
    player.hear(&later, 40_000);
    drop(moved);
    let _last = player.plan((&session, &samples));
    assert_eq!(player.0.lender.rings_held(), 1, "鳴り終わった");
}
