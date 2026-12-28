//! ラックの形を変えながら鳴らし続けても、音声スレッドの経路が、確保も解放もしないか。

use aoto_core::{Command, DeviceKind, Generation, Host};
use aoto_pcm::Samples;
use assert_no_alloc::assert_no_alloc;

use super::{bits, insert, key, layouts, number, position, run, stage, LaneShape, B, HOSTS, SR};
use crate::exchange::{exchange, Capacity};
use crate::plan::{Planner, RenderPlan};
use crate::Engine;

/// 鳴らしながら、トラック・グループ・リターン・マスターの形を、つなぎ終える前にも変え続ける。計画は受け渡しの口を通り、届かずに
/// 捨てられるものもある。音声スレッドは確保も解放もせず、音は、届いた計画だけを初めから作って渡したのと同じ。
#[test]
fn a_storm_of_shapes_costs_no_allocation_and_only_the_plans_that_arrive_are_heard() {
    let mut steps = Vec::new();
    for host in HOSTS {
        steps.extend([
            insert(host, 1, DeviceKind::Saturator),
            insert(host, 2, DeviceKind::Reverb),
            insert(host, 3, DeviceKind::Limiter),
            insert(host, 4, DeviceKind::Compressor),
        ]);
        if host != B {
            steps.push(key(host, 4, B));
        }
    }
    let session = run(&stage(), &steps);
    let removed = Command::DeviceRemove {
        track: number(Host::Master),
        device: position(Host::Master, 1).into(),
    };
    let sessions = [session.clone(), run(&session, &[removed])];
    let shapes: [&[LaneShape]; 4] = [
        &[(1, 0.0, false), (2, -3.0, false)],
        &[(1, 0.0, false), (2, -9.0, true)],
        &[(0, 0.0, false), (3, -3.0, false)],
        &[(2, 0.0, false), (0, 0.0, true), (1, 3.0, false)],
    ];
    let mut planner = Planner::new(SR);
    let (mut sender, mut receiver) = exchange::<RenderPlan>(Capacity::MIN);
    let (mut engine, mut twin) = (Engine::new(SR), Engine::new(SR));
    // 送った計画を、同じ中身で作り直すためのもの。
    let mut sent = Vec::new();
    let (mut heard, mut dropped) = (0, 0);
    for block in 0..240usize {
        // 1 ブロックに 0 から 3 回。
        for nth in 0..(block / 7) % 4 {
            let turn = block + nth;
            let racks: Vec<_> = HOSTS
                .iter()
                .enumerate()
                .filter(|(at, _)| (turn + at) % 5 != 0)
                .map(|(at, host)| (*host, 0, shapes[(turn + at) % shapes.len()]))
                .collect();
            let session = &sessions[turn / 11 % 2];
            let layouts = layouts(session, &racks);
            let (project, runtime) = (session.project(), session.runtime());
            let samples = (runtime, &Samples::NONE);
            let made = planner.plan_laid_out(Generation::FIRST, project, samples, &layouts);
            let Ok(made) = made else {
                sender.reclaim();
                continue;
            };
            sent.push((turn, layouts));
            sender.send(made);
        }
        let mut out = [0.0f32; 2 * 128];
        let played = assert_no_alloc(|| {
            let latest = receiver.latest();
            latest.map(|plan| engine.render(plan, &mut out)).is_some()
        });
        if !played {
            continue;
        }
        let last = usize::try_from(sender.acknowledged().expect("a plan")).expect("few");
        let (turn, layouts) = &sent[last - 1];
        let session = &sessions[turn / 11 % 2];
        let (project, runtime) = (session.project(), session.runtime());
        let same = RenderPlan::laid_out(project, runtime, layouts, SR);
        let mut wanted = [0.0f32; 2 * 128];
        twin.render(&same, &mut wanted);
        assert!(bits(&out) == bits(&wanted), "block {block}");
        heard += usize::from(out.iter().any(|x| *x != 0.0));
        dropped += usize::from(sender.is_waiting());
    }
    assert!(heard > 150, "{heard}");
    assert!(dropped > 0, "どの計画も届きました");
}
