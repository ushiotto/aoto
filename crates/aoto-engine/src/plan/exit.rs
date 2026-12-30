//! マスターの出口: 有限でない値は、どこで出来ても、ここで止まる ([`crate::broken`])。

use aoto_core::{Command, Session};

use super::{Generation, RenderPlan};
use crate::Engine;

#[test]
fn a_broken_master_is_silent_counted_and_sounds_again() {
    let mut session = Session::demo();
    let launch = Command::SceneLaunch { scene: 1.into() };
    session.dispatch(&launch).expect("a scene");
    let plan = || {
        let (project, runtime) = (session.project(), session.runtime());
        RenderPlan::new(Generation::FIRST, project, runtime, 48_000)
    };
    let mut engine = Engine::new(48_000);
    let mut render = |plan: &RenderPlan, frames: usize| {
        let mut out = vec![0.0_f32; frames * 2];
        engine.render(plan, &mut out);
        (out, engine.broken())
    };
    let (sound, none) = render(&plan(), 1_000);
    assert!(sound.iter().any(|x| *x != 0.0) && none == 0);

    let mut bad = plan();
    bad.master_db = f32::NAN;
    let (sound, some) = render(&bad, 1_000);
    assert!(sound.iter().all(|x| x.is_finite()) && some > 0);

    // 値がなだらかに戻るあいだは、まだ数える。
    let (_, some) = render(&plan(), 1_000);
    let (sound, still) = render(&plan(), 1_000);
    assert!(sound.iter().any(|x| *x != 0.0) && still == some);
}
