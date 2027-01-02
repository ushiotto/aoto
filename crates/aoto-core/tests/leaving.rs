//! いま片付けている音を、指しはじめる編集だけを断る ([`Session::bar`])。

use std::collections::BTreeSet;

use aoto_core::{AssetSource, Command, CommandError, Identity, Session};

fn source(seed: u8) -> AssetSource {
    AssetSource {
        name: format!("{seed}.wav"),
        content: Identity::from_digest(1_000, [seed; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: 100,
    }
}

fn add(seed: u8) -> Command {
    Command::AssetAdd {
        source: Box::new(source(seed)),
    }
}

fn replace(asset: usize, seed: u8) -> Command {
    Command::AssetReplace {
        asset: asset.into(),
        source: Box::new(source(seed)),
    }
}

/// 足すのも、替えるのも、まとめた中でも断り、何も変えない。ほかの音と、ほかの編集と、抜くのと、Undo / Redo は通る。
#[test]
fn only_an_edit_that_starts_to_name_what_is_leaving_is_refused() {
    let mut session = Session::default();
    for seed in [1, 2, 9] {
        session.dispatch(&add(seed)).expect("added");
    }
    // 9 を指すものが、履歴にもいまの姿にもあるうちに、片付けはじめたことにする (実際には、指していないものだけを片付ける)。
    session.bar(BTreeSet::from([source(9).content]));
    let before = session.clone();
    let why = CommandError::SoundLeaving {
        name: "9.wav".to_owned(),
    };
    for command in [add(9), replace(1, 9)] {
        assert_eq!(session.dispatch(&command), Err(why.clone()));
        let batch = [Command::TempoSet { bpm: 90.0 }, command];
        let refused = session.transact(&batch, None, None);
        let inner = why.clone();
        assert_eq!(
            refused,
            Err(CommandError::InBatch {
                position: 2,
                source: Box::new(inner)
            })
        );
        assert_eq!(session, before);
    }
    session.dispatch(&add(3)).expect("another sound");
    session.dispatch(&replace(3, 4)).expect("away from it");
    session.dispatch(&Command::Undo).expect("back to it");
    session
        .dispatch(&Command::AssetRemove { asset: 3.into() })
        .expect("removed");
    session.dispatch(&Command::Undo).expect("undone");
    session.dispatch(&Command::Redo).expect("redone");
    assert_eq!(session.dispatch(&add(9)), Err(why));
    session.bar(BTreeSet::new());
    session.dispatch(&add(9)).expect("it is gone");
}
