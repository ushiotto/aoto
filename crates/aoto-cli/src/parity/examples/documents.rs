//! 前提と、まとまり。

use super::*;

pub(crate) fn premises() -> Vec<(Request, bool)> {
    let here = Expected {
        document: Some(CURRENT_DOCUMENT),
        revision: None,
    };
    let elsewhere = Expected {
        document: Some(ANOTHER_DOCUMENT),
        revision: None,
    };
    let track: TrackRef = 1.into();
    let scene = 1.into();
    let clip: ClipRef = 1.into();
    vec![
        // いまの文書を前提にした編集は通り、別の文書を前提にしたものは通らない。
        (
            expecting(dispatch(Command::TempoSet { bpm: 139.0 }), here),
            true,
        ),
        (
            expecting(dispatch(Command::TempoSet { bpm: 138.0 }), elsewhere),
            false,
        ),
        (
            expecting(batch(vec![Command::TempoSet { bpm: 137.0 }]), here),
            true,
        ),
        (
            expecting(batch(vec![Command::TempoSet { bpm: 136.0 }]), elsewhere),
            false,
        ),
        (
            expecting(dispatch(Command::SceneLaunch { scene }), here),
            true,
        ),
        (
            expecting(dispatch(Command::SceneLaunch { scene }), elsewhere),
            false,
        ),
        ok(Command::TempoSet { bpm: 140.0 }),
        ok(Command::Undo),
        ok(Command::Redo),
        // 同じ合言葉で続けた書き換えは 1 段にまとまり、Undo 1 回で両方戻る。
        (gesture(Command::TempoSet { bpm: 141.0 }, "tempo"), true),
        (gesture(Command::TempoSet { bpm: 142.0 }, "tempo"), true),
        ok(Command::Undo),
        (gesture(Command::Undo, "tempo"), false),
        (gesture(Command::TempoSet { bpm: 143.0 }, ""), false),
        // まとめて実行する。途中で通らないコマンドがあれば、何も変わらない。
        (
            batch(vec![
                Command::TempoSet { bpm: 144.0 },
                note_add(),
                Command::tune(track, ParamId::GainDb, -9.5),
            ]),
            true,
        ),
        (
            batch(vec![
                Command::TempoSet { bpm: 145.0 },
                Command::TrackRemove { track: 99.into() },
            ]),
            false,
        ),
        (batch(vec![Command::Undo]), false),
        // 手で動かせるのは、つまみだけ。同じつまみは 1 度だけ。
        (
            touch(HandGrip::Held, vec![Command::TempoSet { bpm: 135.0 }], 0),
            false,
        ),
        (touch(HandGrip::Held, vec![pan(0.5), pan(-0.5)], 0), false),
        (touch(HandGrip::Held, vec![pan(-0.25)], 0), true),
        (
            touch(HandGrip::Released { at: 5 }, vec![pan(0.25)], 1),
            true,
        ),
        (touch(HandGrip::Loose, vec![pan(0.0)], 2), false),
        (touch(HandGrip::Released { at: 5 }, Vec::new(), 0), true),
        (batch(Vec::new()), false),
        ok(Command::Undo),
        ok(Command::ClipClear { track, scene: clip }),
        ok(bass()),
        ok(Command::TrackRemove { track: 2.into() }),
        no(Command::TrackRemove { track: 99.into() }),
        (expecting(save(Some("a.aoto")), elsewhere), false),
        (save(Some("a.aoto")), true),
        ok(Command::TempoSet { bpm: 150.0 }),
        (expecting(save(None), elsewhere), false),
        (expecting(save(None), here), true),
        (save(None), true),
        (save(Some("no-such-folder/c.aoto")), false),
        (open("missing.aoto"), false),
        (open("garbage.aoto"), false),
        // 見ていない文書は、捨てない。
        (expecting(open("a.aoto"), elsewhere), false),
        (expecting(new(), elsewhere), false),
        (expecting(new(), Expected::revision(0.into())), false),
        (expecting(open("a.aoto"), here), true),
        (open("a.aoto"), true),
        // 開き直しても、履歴は続いている。
        ok(Command::Undo),
    ]
}

pub(crate) fn endings() -> Vec<(Request, bool)> {
    let here = Expected {
        document: Some(CURRENT_DOCUMENT),
        revision: None,
    };
    let elsewhere = Expected {
        document: Some(ANOTHER_DOCUMENT),
        revision: None,
    };
    let [untitled, spare, missing] = JOURNALS;
    vec![
        // 終える: 保存していない変更があれば、捨てると書いたときだけ。見ていない文書の変更は、書いてあっても捨てない。
        (quit(false), false),
        // 録音とテイク。このアプリに入力はないので、録音は断られ、テイクもない (通る録音は、デスクトップのテスト)。
        (record_start(1, 1), false),
        // 音を鳴らしていないこのアプリでは、演奏も録れない (通るのは、デスクトップのテスト)。
        (
            Request::SongRecordStart {
                expected: Expected::NOTHING,
            },
            false,
        ),
        (
            Request::SongRecordStop {
                turn: None,
                expected: Expected::NOTHING,
            },
            false,
        ),
        (
            Request::SongRecordCancel {
                turn: None,
                expected: Expected::NOTHING,
            },
            false,
        ),
        (record_stop(None), false),
        (record_stop(Some("0123456789abcdef.1")), false),
        (Request::TakeList, true),
        (take_status("0123456789abcdef.1"), false),
        (take_recover("0123456789abcdef.1", 1, 1), false),
        (take_discard("0123456789abcdef.1"), false),
        (take_discard("../elsewhere"), false),
        (expecting(quit(true), elsewhere), false),
        (expecting(quit(true), here), true),
        (expecting(new(), here), true),
        (new(), true),
        (quit(false), true),
        // 別の文書のファイルへの保存は、黙っては上書きしない。置き換えるのは、確かめた版の指紋を添えたときだけ
        // (別の版の指紋では、通らない)。
        ok(Command::TempoSet { bpm: 151.0 }),
        (save(Some("a.aoto")), false),
        (save_with(Some("a.aoto"), Some(another_version())), false),
        (save_with(Some("a.aoto"), Some(what_is_in("a.aoto"))), true),
        (save_with(None, Some(what_is_in("a.aoto"))), true),
        // 前の起動が残した、保存していない作業。ない名前は断る。捨てたものは、もうない。
        (recover(missing, true), false),
        (discard(missing), false),
        (expecting(recover(untitled, false), elsewhere), false),
        (recover(untitled, false), true),
        (recover(untitled, false), false),
        ok(Command::Undo),
        (expecting(discard(spare), elsewhere), false),
        (discard(spare), true),
        (discard(spare), false),
    ]
}
