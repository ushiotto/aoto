//! 「音声スレッドで確保も解放もしない」を検査する仕掛けそのものの検査 (ロードマップ R09 / #24)。
//!
//! `aoto-engine/tests/realtime.rs` などは、`assert_no_alloc` の中で確保か解放が起きるとプロセスが止まることに頼っている。
//! ここでは、わざと違反する子プロセスを起こして、本当に止まることを確かめる:
//! 計画 (`RenderPlan`) を音声スレッドの役の中で解放すると止まり、確保しても止まり、借りて鳴らすだけなら止まらない。
//!
//! 子プロセスを起こすので、ここ (`aoto-harness`) に置く (`aoto-engine` は外のプロセスを起こせない)。

#![cfg(test)]

use std::process::Command;

use aoto_core::{Generation, Session};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// 子プロセスに、何をさせるかを伝える環境変数。
const ROLE: &str = "AOTO_REALTIME_GUARD_ROLE";

fn plan() -> RenderPlan {
    let mut session = Session::demo();
    session
        .dispatch(&aoto_core::Command::SceneLaunch { scene: 3.into() })
        .expect("launch");
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        48_000,
    )
}

/// 子プロセスの役。`role` のとおりに、音声スレッドの役 (`assert_no_alloc` の中) で振る舞う。
fn play(role: &str) {
    let plan = plan();
    let mut engine = Engine::new(48_000);
    let mut out = vec![0.0f32; 512];
    match role {
        "borrow" => assert_no_alloc(|| engine.render(&plan, &mut out)),
        "free" => assert_no_alloc(|| {
            engine.render(&plan, &mut out);
            drop(plan);
        }),
        "allocate" => {
            // 確保したものは外へ持ち出して、外で解放する (確保だけで止まることを見る)。
            let again = assert_no_alloc(|| plan.clone());
            engine.render(&again, &mut out);
        }
        other => panic!("知らない役です: {other}"),
    }
}

/// このテスト自身を、役つきでもう 1 度起こす。返すのは、正常に終わったか。
fn child_succeeds(role: &str) -> bool {
    let output = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "--exact",
            "a_free_or_an_allocation_inside_the_guard_stops_the_process",
        ])
        .env(ROLE, role)
        .output()
        .expect("run the test binary again");
    output.status.success()
}

#[test]
fn a_free_or_an_allocation_inside_the_guard_stops_the_process() {
    if let Ok(role) = std::env::var(ROLE) {
        play(&role);
        return;
    }
    assert!(
        child_succeeds("borrow"),
        "計画を借りて鳴らすだけなら、止まらないはず"
    );
    assert!(
        !child_succeeds("free"),
        "計画を assert_no_alloc の中で解放しても、止まりませんでした。解放を数えない設定になっています \
         (assert_no_alloc の disable_release / warn_debug を確かめてください)"
    );
    assert!(
        !child_succeeds("allocate"),
        "assert_no_alloc の中で確保しても、止まりませんでした"
    );
}
