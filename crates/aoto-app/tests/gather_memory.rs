//! 書き出しのために読んだ音 ([`aoto_app::gather`]) は、使い終われば、そのたびに返る (同じプロセスで何度書き出しても、溜まらない)。
//!
//! 確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルのテストは 1 つだけ。

#![cfg(test)]

use std::alloc::System;

use aoto_app::{gather, SAMPLE_BUDGET_BYTES};
use aoto_core::{asset_file_name, AssetSource, Command, Identity, Session};
use aoto_file::Identify;
use aoto_ipc::SampleStatus;
use cap::Cap;

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

const FRAMES: u32 = 500_000;

/// 16 bit・モノラル・48 kHz の、値が一定の WAV。
fn wav() -> Vec<u8> {
    aoto_cases::wav(aoto_cases::Shape::MONO, &vec![1; FRAMES as usize * 2])
}

#[test]
fn gathering_again_and_again_gives_the_memory_back() {
    let folder = aoto_cases::Folder::new("gather");
    let bytes = wav();
    let source = AssetSource {
        name: "a.wav".to_owned(),
        content: Identity::of(&bytes),
        channels: 1,
        sample_rate: 48_000,
        frames: u64::from(FRAMES),
    };
    std::fs::write(folder.join(asset_file_name(&source.content)), &bytes).expect("write");
    drop(bytes);
    let mut session = Session::default();
    for command in [
        Command::TrackAdd {
            name: "T".to_owned(),
        },
        Command::AssetAdd {
            source: Box::new(source.clone()),
        },
        Command::TrackSetSample {
            track: 1.into(),
            asset: 1.into(),
        },
    ] {
        session.dispatch(&command).expect("command");
    }
    let sound = usize::try_from(aoto_pcm::resident_bytes(source.frames, 1)).expect("small");
    let mut before = None;
    for _ in 0..8 {
        let gathered = gather(session.project(), Some(&folder), SAMPLE_BUDGET_BYTES);
        assert_eq!(gathered.states()[0].state, SampleStatus::Ready);
        // 計画と発音のように写しを持って、先に手放す。
        let borrowed = gathered.samples().clone();
        let held = HEAP.allocated();
        assert!(borrowed.get(&source).is_some());
        drop(borrowed);
        drop(gathered);
        let after = HEAP.allocated();
        assert!(
            after + sound <= held,
            "音 1 つぶんが返る: {held} -> {after}"
        );
        assert!(after < before.unwrap_or(after) + sound / 100 + 1);
        before = before.or(Some(after));
    }
}
