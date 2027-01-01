//! ラックをまるごとバイパスした音: ラックのない音を、ラックの遅れのぶん遅らせたもの。中に何があっても、何を触っても変わらない。

use aoto_core::{Command, DeviceKind, Host, ParamId, Session};

use super::{
    apart, bits, insert, number, plan, position, run, set, sound, stage, twin, whole, A, B, FRAMES,
    HOSTS, LIMITER, SATURATOR, SR,
};
use crate::Engine;

fn bypass(host: Host<usize>, bypassed: bool) -> Command {
    Command::RackSetBypass {
        track: number(host),
        rack: 1.into(),
        bypassed,
    }
}

/// `host` のゲインのうしろに、[サチュレーター・リバーブ・リミッター] のラック。-4 dB で、写しも鳴っている。
fn loud(host: Host<usize>) -> Vec<Command> {
    vec![
        insert(host, 1, DeviceKind::Saturator),
        set(host, 1, ParamId::SatDriveDb, 9.0),
        insert(host, 2, DeviceKind::Reverb),
        set(host, 2, ParamId::ReverbMix, 0.5),
        insert(host, 3, DeviceKind::Limiter),
        set(host, 3, ParamId::LimCeilingDb, -9.0),
        whole(host, 1, 3),
        twin(host),
        mute(host, 2, false),
        gain(host, 1, -4.0),
    ]
}

fn gain(host: Host<usize>, chain: usize, gain_db: f32) -> Command {
    Command::RackChainSetGain {
        track: number(host),
        rack: 1.into(),
        chain: chain.into(),
        gain_db,
    }
}

fn mute(host: Host<usize>, chain: usize, muted: bool) -> Command {
    Command::RackChainSetMute {
        track: number(host),
        rack: 1.into(),
        chain: chain.into(),
        muted,
    }
}

/// ラックの遅れ。
const LATE: usize = SATURATOR + LIMITER;

fn heard(session: &Session) -> Vec<f32> {
    sound(&plan(session, &[]), FRAMES + LATE)
}

#[test]
fn a_bypassed_rack_is_the_sound_without_it_late_by_its_delay() {
    let flat = stage();
    let wanted = sound(&plan(&flat, &[]), FRAMES);
    for host in HOSTS {
        let on = run(&flat, &loud(host));
        let off = run(&on, &[bypass(host, true)]);
        for own in [&on, &off] {
            assert_eq!(plan(own, &[]).latency_frames() as usize, LATE, "{host:?}");
        }
        assert!(apart(&heard(&on)[2 * LATE..], &wanted) > 0.01, "{host:?}");
        let late = heard(&off);
        let most = apart(&late[2 * LATE..], &wanted);
        assert!(most < 1e-6, "{host:?}: {most}");

        // 切ってあるあいだに何を触っても、1 ビットも動かない。
        let touched = run(
            &off,
            &[
                mute(host, 1, true),
                gain(host, 1, 3.0),
                gain(host, 2, 6.0),
                Command::DeviceSetBypass {
                    track: number(host),
                    device: position(host, 2).into(),
                    bypassed: true,
                },
                set(host, 1, ParamId::SatDriveDb, 30.0),
            ],
        );
        assert!(bits(&heard(&touched)) == bits(&late), "{host:?}");
    }
}

/// 手でミュートしたチェーンも、切ったデバイスも、切って戻せば前のまま: 計画が、切らなかったのと同じ。
#[test]
fn a_rack_that_is_turned_on_again_is_the_rack_it_was() {
    for host in HOSTS {
        let by_hand = [
            mute(host, 1, true),
            Command::DeviceSetBypass {
                track: number(host),
                device: position(host, 5).into(),
                bypassed: true,
            },
        ];
        let before = run(&run(&stage(), &loud(host)), &by_hand);
        let off = run(&before, &[bypass(host, true)]);
        assert_ne!(plan(&off, &[]), plan(&before, &[]), "{host:?}");
        let again = run(&off, &[bypass(host, false)]);
        assert_eq!(plan(&again, &[]), plan(&before, &[]), "{host:?}");
    }
}

/// ソロは、前のまま効く: ソロのトラックのラックも、ソロのために黙っているトラックのラックも。
#[test]
fn a_solo_hears_the_same_tracks_through_a_bypassed_rack() {
    for soloed in [A, B] {
        let solo = Command::TrackSetSolo {
            track: (soloed.track().expect("a track") + 1).into(),
            soloed: true,
        };
        let flat = run(&stage(), &[solo]);
        let wanted = sound(&plan(&flat, &[]), FRAMES);
        let off = run(&run(&flat, &loud(A)), &[bypass(A, true)]);
        let most = apart(&heard(&off)[2 * LATE..], &wanted);
        assert!(most < 1e-6, "{soloed:?}: {most}");
    }
}

/// 止めたあとの余韻の途中で切ると、つなぎ終わったところで余韻はなくなり、戻しても鳴らない。切るところも、戻すところも、飛ばない。
#[test]
fn a_bypass_in_the_tail_ends_it_without_a_click() {
    const BLOCK: usize = 160;
    const FADE: usize = SR as usize / 200;
    for host in HOSTS {
        let wet = set(host, 2, ParamId::ReverbMix, 1.0);
        let playing = run(&run(&stage(), &loud(host)), &[wet]);
        let stopped = run(&playing, &[Command::TransportStop]);
        let off = run(&stopped, &[bypass(host, true)]);
        // 鳴らす、止める、切る、戻す。
        let turns = [(&playing, 40), (&stopped, 20), (&off, 20), (&stopped, 20)];
        let plans = turns.map(|(own, blocks)| (plan(own, &[]), blocks));
        let mut engine = Engine::new(SR);
        let parts = plans.each_ref().map(|(plan, blocks)| {
            let mut out = vec![0.0_f32; 2 * BLOCK * blocks];
            for block in out.chunks_mut(2 * BLOCK) {
                engine.render(plan, block);
            }
            out
        });
        let [_, tail, closing, back] = &parts;
        let most = |own: &[f32]| own.iter().fold(0.0_f32, |most, x| most.max(x.abs()));
        let steps = |own: &[f32]| {
            let pairs = own.iter().zip(own.iter().skip(2));
            pairs.fold(0.0_f32, |most, (a, b)| most.max((a - b).abs()))
        };
        let ringing = &tail[2 * BLOCK * 10..];
        assert!(most(ringing) > 1e-3, "{host:?}: 余韻がない");
        let across = [ringing, closing].concat();
        // 5 ms でつなぐので、1 フレームに、音量の 1/240 だけ余分に動ける。デバイスは 3 つ続き、道も動く。
        let extra = 4.0 * most(ringing) / FADE as f32;
        assert!(
            steps(&across) <= steps(ringing) + extra,
            "{host:?}: {} against {} and {extra}",
            steps(&across),
            steps(ringing)
        );
        let after = &closing[2 * (FADE + LATE + BLOCK)..];
        assert!(most(after) == 0.0, "{host:?}: {}", most(after));
        assert!(most(back) == 0.0, "{host:?}: {}", most(back));
    }
}
