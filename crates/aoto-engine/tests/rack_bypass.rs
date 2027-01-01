//! 鳴らしながらラックをまるごとバイパスする・戻す ([`Command::RackSetBypass`])。ゆっくりした正弦波は、飛びを隠さない。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう道具で、ここでは使わないものがある"
)]
mod sampler_support;

use aoto_core::{ChainPlace, Command, DeviceKind, Host, HostRef, ParamId};
use aoto_engine::Engine;
use proptest::prelude::*;
use sampler_support::*;

const TRACK: HostRef = Host::Track(aoto_core::Ref::Position(1));
const FRAMES: usize = 24_000;
/// つなぐ長さ。
const FADE: f32 = 240.0;

/// 道ごとの、デバイスと値。
type Lanes = &'static [&'static [(DeviceKind, &'static [(ParamId, f32)])]];

/// 歪み・遅れ・余韻・天井のある、いろいろなラック。
const RACKS: [Lanes; 5] = [
    &[
        &[
            (DeviceKind::Saturator, &[(ParamId::SatDriveDb, 18.0)]),
            (DeviceKind::Delay, &[]),
        ],
        &[(DeviceKind::Reverb, &[(ParamId::ReverbMix, 0.6)])],
        &[],
    ],
    &[
        &[(DeviceKind::Drive, &[(ParamId::DriveDb, 24.0)])],
        &[(DeviceKind::Gain, &[(ParamId::GainDb, 6.0)])],
    ],
    &[&[
        (DeviceKind::Gain, &[(ParamId::GainDb, 12.0)]),
        (DeviceKind::Limiter, &[(ParamId::LimCeilingDb, -12.0)]),
    ]],
    &[
        &[],
        &[(DeviceKind::Chorus, &[])],
        &[(DeviceKind::Filter, &[])],
    ],
    &[
        &[(DeviceKind::Compressor, &[(ParamId::CompThresholdDb, -40.0)])],
        &[(DeviceKind::Limiter, &[]), (DeviceKind::Limiter, &[])],
    ],
];

fn bypass(bypassed: bool) -> Command {
    Command::RackSetBypass {
        track: TRACK,
        rack: 1.into(),
        bypassed,
    }
}

/// 鳴りっぱなしの 50 Hz の正弦波と、`lanes` のラックだけのトラック。
fn studio(lanes: Lanes) -> Studio {
    let wave = |n: usize| 0.25 * (std::f64::consts::TAU * 50.0 * n as f64 / f64::from(SR)).sin();
    let pcm = sound(SR, &[(0..FRAMES * 2).map(wave).collect()]);
    let mut studio = Studio::playing(pcm, 8.0, &[(60, 0.0, 8.0, 127)]);
    let count = studio.session.project().tracks[0].devices.len();
    for _ in 1..count {
        studio.run(&[Command::DeviceRemove {
            track: TRACK,
            device: 2.into(),
        }]);
    }
    // はじめの 1 つで、ラックを作る。1 本めが空なら、あとで次の道へ移す。
    let mut position = 2;
    let insert = |position, kind, chain| Command::DeviceInsert {
        track: TRACK,
        position,
        kind,
        chain,
    };
    studio.run(&[
        insert(2, DeviceKind::Gain, None),
        Command::RackGroup {
            track: TRACK,
            first: 2.into(),
            last: 2.into(),
        },
    ]);
    for (at, lane) in lanes.iter().enumerate() {
        if at > 0 {
            studio.run(&[
                Command::RackChainAdd {
                    track: TRACK,
                    rack: 1.into(),
                    name: None,
                },
                Command::RackChainSetMute {
                    track: TRACK,
                    rack: 1.into(),
                    chain: (at + 1).into(),
                    muted: false,
                },
            ]);
        } else {
            // 作るときの Gain (0 dB)。
            position += 1;
        }
        for (kind, values) in *lane {
            let place = ChainPlace::Within {
                rack: 1.into(),
                chain: (at + 1).into(),
            };
            studio.run(&[insert(position, *kind, Some(place))]);
            for (param, value) in *values {
                studio.run(&[Command::DeviceSetParam {
                    track: TRACK,
                    device: position.into(),
                    param: *param,
                    value: (*value).into(),
                }]);
            }
            position += 1;
        }
    }
    studio.run(&[LAUNCH]);
    studio
}

/// `turns` のフレームごとに切り替えながら鳴らす。はじめは切っていない。
fn toggled(lanes: Lanes, turns: &[usize], cut: usize) -> Vec<f32> {
    let mut studio = studio(lanes);
    let mut engine = Engine::new(SR);
    let (mut heard, mut at, mut off) = (Vec::new(), 0, false);
    for end in turns.iter().copied().chain([FRAMES]) {
        let plan = studio.plan();
        while at < end {
            let mut out = vec![0.0_f32; cut.min(end - at) * 2];
            engine.render(&plan, &mut out);
            at += out.len() / 2;
            heard.extend(out);
        }
        off = !off;
        studio.run(&[bypass(off)]);
    }
    heard
}

fn peak(own: &[f32]) -> f32 {
    own.iter().fold(0.0, |most, x| most.max(x.abs()))
}

/// 左の、いちばん大きな、隣のフレームとの差。
fn steepest(own: &[f32]) -> f32 {
    let left = own.iter().step_by(2);
    let pairs = left.clone().zip(left.skip(1));
    pairs.fold(0.0, |most, (a, b)| most.max((a - b).abs()))
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// いつ、どれだけ続けて切り替えても、プチッと言わず、ブロックの切り方で音は変わらない。
    #[test]
    fn toggling_a_rack_is_smooth_in_any_blocks(
        rack in 0..RACKS.len(),
        turns in prop::collection::vec(
            prop_oneof![2 => 2_000..FRAMES, 1 => 6_000usize..6_600],
            1..7,
        ),
        cut in prop::sample::select(vec![64usize, 173, 480, 1_024]),
    ) {
        let mut turns = turns;
        turns.sort_unstable();
        let own = RACKS[rack];
        let heard = toggled(own, &turns, 512);
        let bits = |own: &[f32]| own.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        prop_assert!(bits(&toggled(own, &turns, cut)) == bits(&heard), "blocks of {cut}");

        let (on, off) = (toggled(own, &[], 512), toggled(own, &[0], 512));
        let still = steepest(&on).max(steepest(&off));
        // 5 ms でつなぐので、1 フレームに、音量の 1/240 だけ余分に動ける。続けて並ぶデバイスと、道の音量のぶん。
        let stages = own.iter().map(|lane| lane.len() + 1).sum::<usize>();
        let loud = peak(&on).max(peak(&off));
        let most = still + loud * stages as f32 / FADE;
        let step = steepest(&heard);
        prop_assert!(step <= most, "{step} over {most} ({still} while nothing changes)");
    }
}
