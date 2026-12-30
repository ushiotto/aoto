//! エンジンの中で、有限でない値 (NaN と無限大) が出来ないこと。出来たら、止めて数えること (`src/broken.rs`)。
//!
//! 出口は、出来た値を 0 にしてから出す。だから、出た音ではなく [`Engine::broken`] の数を見る。

#![cfg(test)]

mod sampler_support;

use aoto_core::{
    ChainPart, Command, DeviceKind, Generation, ParamId, ParamValue, Range, LEGACY_CHAIN,
};
use aoto_core::{HostRef, MixParam, Monitor, Session};
use aoto_engine::plan::Planner;
use aoto_engine::Engine;
use aoto_pcm::SoundKey;
use proptest::prelude::*;
use sampler_support::{sound, NoteSpec, Studio, SR};

/// 範囲の両端を、よく選ぶ。
fn extreme(param: ParamId) -> BoxedStrategy<ParamValue> {
    match param.descriptor().range {
        Range::Number { min, max, .. } => prop_oneof![
            3 => Just(ParamValue::Number(min)),
            3 => Just(ParamValue::Number(max)),
            1 => (min..=max).prop_map(ParamValue::Number),
        ]
        .boxed(),
        Range::Choice { choices } => prop::sample::select(choices).boxed(),
    }
}

/// トラック 1 かマスターの、`device` 番め (1 始まり、端を超えたら回る) のデバイスの、値 1 つ。
#[derive(Debug, Clone)]
struct Turn {
    master: bool,
    device: usize,
    param: ParamId,
    value: ParamValue,
}

fn turn() -> impl Strategy<Value = Turn> {
    let param = prop::sample::select(ParamId::all().collect::<Vec<_>>());
    param.prop_flat_map(|param| {
        (any::<bool>(), 0usize..16, extreme(param)).prop_map(move |(master, device, value)| Turn {
            master,
            device,
            param,
            value,
        })
    })
}

impl Turn {
    /// `param` を持つデバイスのうちの 1 つを動かす。なければ、何もしない。
    fn apply(&self, session: &mut Session) {
        let host: HostRef = if self.master {
            HostRef::Master
        } else {
            1.into()
        };
        let project = session.project();
        let chain = if self.master {
            &project.master.devices
        } else {
            &project.tracks[0].devices
        };
        let own = chain.iter().zip(1usize..);
        let own = own.filter(|(device, _)| device.kind() == self.param.device());
        let own: Vec<usize> = own.map(|(_, position)| position).collect();
        let Some(device) = own.get(self.device % own.len().max(1)) else {
            return;
        };
        set(session, &host, *device, &[(self.param, self.value.clone())]);
    }
}

/// エフェクトと、そのすべての値。
type Effect = (DeviceKind, Vec<(ParamId, ParamValue)>);

/// `kind` の値の、すべて。
fn settings(kind: DeviceKind) -> impl Strategy<Value = Vec<(ParamId, ParamValue)>> {
    let each = kind.params().iter();
    each.map(|param| extreme(*param).prop_map(move |value| (*param, value)))
        .collect::<Vec<_>>()
}

fn effects() -> impl Strategy<Value = Vec<Effect>> {
    let all = DeviceKind::ALL.into_iter();
    let all: Vec<_> = all.filter(|kind| kind.part() == ChainPart::Audio).collect();
    let one = prop::sample::select(all).prop_flat_map(|kind| (Just(kind), settings(kind)));
    prop::collection::vec(one, 0..7)
}

fn add(session: &mut Session, track: &HostRef, effects: &[Effect], after: usize) {
    for ((kind, values), position) in effects.iter().zip(after + 1..) {
        let insert = Command::DeviceInsert {
            track: track.clone(),
            position,
            kind: *kind,
            chain: None,
        };
        session.dispatch(&insert).expect("an effect");
        set(session, track, position, values);
    }
}

/// `device` 番めのデバイスの値を書く。組み合わせで断られる値もある。
fn set(session: &mut Session, track: &HostRef, device: usize, values: &[(ParamId, ParamValue)]) {
    for (param, value) in values {
        let _ = session.dispatch(&Command::DeviceSetParam {
            track: track.clone(),
            device: device.into(),
            param: *param,
            value: value.clone(),
        });
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(192))]

    /// どのデバイスの、どの値の端どうしの組み合わせでも、0 dBFS をどれだけ超えた音でも、有限でない値は出来ない。ファイルの音は、
    /// エンジンが出す大きさの上限 (1e36、720 dBFS) まで。32-bit float の上限のすぐ下では、補間の足し算があふれる。
    #[test]
    fn no_extreme_setting_and_no_loudness_makes_a_number_that_is_not_finite(
        (track, master) in (effects(), effects()),
        own in LEGACY_CHAIN.map(settings),
        after in prop::collection::vec((turn(), 1usize..400), 1..24),
        loudness in prop::sample::select(&[1e-30_f64, 1.0, 1e6, 1e30, 1e36][..]),
        sampled in any::<bool>(),
        (rate, volume) in (prop::sample::select(&[8_000_u32, 48_000, 192_000][..]), prop::sample::select(&[-6.0_f32, 6.0][..])),
        pitches in prop::collection::vec(0_u8..=127, 1..5),
    ) {
        let notes: Vec<NoteSpec> = pitches.iter().map(|pitch| (*pitch, 0.0, 0.05, 127)).collect();
        let wave = |step: usize| (0..600).map(|n| if n / step % 2 == 0 { loudness } else { -loudness }).collect();
        let mut studio = Studio::playing(sound(SR, &[wave(1), wave(37)]), 0.1, &notes);
        if !sampled {
            studio.set(ParamId::Instrument, aoto_core::Instrument::Saw);
        }
        // 新しいトラックに、はじめからあるデバイス。鳴らす音源は、上で決めた。
        for (values, position) in own.iter().zip(1usize..) {
            let values: Vec<_> = values.iter().filter(|(param, _)| *param != ParamId::Instrument).cloned().collect();
            set(&mut studio.session, &1.into(), position, &values);
        }
        let last = own.len();
        add(&mut studio.session, &1.into(), &track, last);
        add(&mut studio.session, &HostRef::Master, &master, 0);
        let louder = Command::TrackSetMix { track: 1.into(), param: MixParam::VolumeDb, value: volume };
        studio.run(&[louder]);

        let mut planner = Planner::new(rate);
        let mut engine = Engine::new(rate);
        for (turn, frames) in after {
            turn.apply(&mut studio.session);
            let project = studio.session.project();
            let sounds = project.assets.iter().map(|asset| SoundKey::from(&asset.source));
            let samples = studio.shelf.lend(sounds);
            let runtime = studio.session.runtime();
            let plan = planner.plan_with(Generation::FIRST, project, runtime, &samples);
            let mut out = vec![0.0_f32; frames * 2];
            engine.render(&plan.expect("room"), &mut out);
            prop_assert!(out.iter().all(|x| x.is_finite()));
            prop_assert_eq!(engine.broken(), 0, "{:?} のあと", turn);
        }
    }
}

/// 1 本のトラックに有限でない音が入っても、ほかのトラックの音は 1 ビットも変わらず、数に出る。止んだあとは、元どおり。
#[test]
fn a_broken_sound_is_counted_and_never_reaches_another_track() {
    let studio = |monitor: Monitor| {
        let file = (0..48_000).map(|n| f64::from(n % 97) / 200.0).collect();
        let mut studio = Studio::playing(sound(SR, &[file]), 8.0, &[(60, 0.0, 8.0, 100)]);
        let name = "Mic".to_owned();
        let track = 2.into();
        studio.run(&[
            Command::AudioTrackAdd { name },
            Command::TrackSetMonitor { track, monitor },
        ]);
        studio
    };
    let play = |monitor: Monitor, heard: &[[f64; 2]]| {
        let mut engine = Engine::new(SR);
        let mut out = vec![0.0; heard.len() * 2];
        engine.render_heard(&studio(monitor).plan(), &[], heard, &mut out);
        (out, engine.broken())
    };
    let mut heard = vec![[0.0; 2]; 4_000];
    heard[1_000..1_100].fill([f64::NAN, f64::INFINITY]);
    let (alone, none) = play(Monitor::Off, &heard);
    let (beside, some) = play(Monitor::In, &heard);
    assert_eq!((none, some), (0, 100));
    assert!(alone[2_000..2_200].iter().any(|x| *x != 0.0));
    assert_eq!(alone, beside);
}

/// 1 つの制御側の計画は、はじめに鳴らしたエンジンだけのもの: 長い履歴を分け合うので、別のエンジンでは無音になり、
/// はじめのエンジンの音は変わらない。計画の写しなら、別のエンジンでも同じ音で鳴る。
#[test]
fn the_plans_of_one_planner_sound_in_one_engine_only() {
    let file = (0..48_000).map(|n| f64::from(n % 97) / 200.0).collect();
    let mut studio = Studio::playing(sound(SR, &[file]), 8.0, &[(60, 0.0, 0.1, 100)]);
    let last = studio.session.project().tracks[0].devices.len();
    let kinds = [DeviceKind::Delay, DeviceKind::Reverb];
    let effects = kinds.map(|kind| (kind, Vec::new()));
    add(&mut studio.session, &1.into(), &effects, last);
    let assets = &studio.session.project().assets;
    let sounds = assets.iter().map(|asset| SoundKey::from(&asset.source));
    let samples = studio.shelf.lend(sounds);
    let (project, runtime) = (studio.session.project(), studio.session.runtime());
    let made = |planner: &mut Planner| {
        let plan = planner.plan_with(Generation::FIRST, project, runtime, &samples);
        plan.expect("room")
    };
    let render = |engine: &mut Engine, plan: &_| {
        let mut out = vec![0.0_f32; 9_600];
        engine.render(plan, &mut out);
        out
    };

    let mut planner = Planner::new(SR);
    let (mut home, mut other, mut copy) = (Engine::new(SR), Engine::new(SR), Engine::new(SR));
    let mut lone = (Planner::new(SR), Engine::new(SR));
    for round in 0..3 {
        let plan = made(&mut planner);
        let expected = render(&mut lone.1, &made(&mut lone.0));
        assert!(expected.iter().any(|x| *x != 0.0));
        let same = plan.clone();
        if round > 0 {
            // 別のエンジンが先に試しても、置き場は残っている。
            assert!(render(&mut other, &plan).iter().all(|x| *x == 0.0));
        }
        assert_eq!(render(&mut home, &plan), expected, "round {round}");
        assert_eq!(render(&mut copy, &same), expected, "round {round}");
    }
}
