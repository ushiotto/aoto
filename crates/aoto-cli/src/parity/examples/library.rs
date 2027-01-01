//! プリセットと、音のフォルダ。

use super::*;

pub(crate) fn library() -> Vec<(Request, bool)> {
    let here = Expected {
        document: Some(CURRENT_DOCUMENT),
        revision: None,
    };
    let elsewhere = Expected {
        document: Some(ANOTHER_DOCUMENT),
        revision: None,
    };
    vec![
        // プリセット。ライブラリはどの側にもあり、はじめは空。
        (Request::PresetList, true),
        ok(Command::DeviceInsert {
            track: 2.into(),
            position: 1,
            kind: DeviceKind::Gain,
            chain: None,
        }),
        (preset_save("Bass", 2.into(), None, false), true),
        (preset_save("Bass", 1.into(), None, false), false),
        (preset_save("bass", 1.into(), None, true), false),
        (preset_save("Bass", 2.into(), Some(1), true), true),
        (preset_save("../out", 2.into(), None, false), false),
        (preset_save("-dash", HostRef::Master, None, false), true),
        (preset_load("Bass", 1.into(), None), true),
        (
            preset_load("factory:Deep Kick", HostRef::Master, None),
            false,
        ),
        (
            preset_load("factory:Wide Room", HostRef::Master, Some(1)),
            true,
        ),
        (preset_load("factory:Wide Room", 1.into(), Some(1)), false),
        (preset_load("nothing", 1.into(), None), false),
        ok(Command::Undo),
        ok(Command::Undo),
        // ラック 1 つ。保存し、足し、足したものと入れ替える。
        ok(Command::RackGroup {
            track: 2.into(),
            first: 1.into(),
            last: 1.into(),
        }),
        (rack_save("Rack", 1), true),
        (rack_save("Rack 2", 2), false),
        (rack_load(None, None), true),
        (rack_load(Some(2), None), true),
        (rack_load(None, Some(2)), true),
        (rack_load(None, Some(4)), false),
        ok(Command::Undo),
        ok(Command::Undo),
        ok(Command::Undo),
        ok(Command::Undo),
        (preset_delete("Rack"), true),
        (
            Request::PresetRename {
                from: "Bass".to_owned(),
                seen: listed_now(),
                to: "Low".to_owned(),
                expected: here,
            },
            true,
        ),
        (preset_delete("low"), false),
        (preset_delete("Low"), true),
        (preset_delete("factory:Wide Room"), false),
        (Request::PresetList, true),
        (library_set(Some("a")), true),
        (library_set(Some("no/where")), false),
        (library_set(None), true),
        // キーの割り当て。
        (Request::Keys, true),
        (
            keys_set("save", &["cmd+b", "f5"], false, Expected::NOTHING),
            true,
        ),
        (
            keys_set("open", &["cmd+b"], false, Expected::NOTHING),
            false,
        ),
        (keys_set("open", &["cmd+b"], true, here), true),
        (keys_set("open", &["cmd+j"], false, elsewhere), false),
        (
            keys_set("open", &["ctrl+j"], false, Expected::NOTHING),
            false,
        ),
        (keys_set("undo", &[], false, Expected::NOTHING), true),
        (
            keys_set("no_such", &["cmd+j"], false, Expected::NOTHING),
            false,
        ),
        (Request::Keys, true),
        (keys_reset(Some("save"), false), true),
        (keys_reset(Some("open"), true), true),
        (keys_reset(None, false), true),
        // 音のフォルダ。はじめは何もなく、足しただけでは調べない。
        (Request::SoundFolders, true),
        (sound_search("", None), true),
        (sound_folder(true, SOUNDS), true),
        (sound_folder(true, SOUNDS), false),
        (sound_folder(true, "no-such-folder"), false),
        (sound_folder(true, KICK), false),
        (sound_search("", None), true),
        (sound_scan(), true),
        (expecting(sound_scan(), elsewhere), false),
        (Request::SoundFolders, true),
        (sound_search("", None), true),
        (sound_search("DEEP hat", None), true),
        (sound_search("", Some("listed-now")), true),
        (sound_search("hat", Some("listed-now")), false),
        (sound_search("", Some("0")), false),
        (sound_outline("0"), false),
        (export(ExportWhat::SONG), false),
        (export(launched(9)), false),
        (export(launched(1)), true),
        (sound_outline("listed-now"), true),
        // 2 度めは、控えてあるもの。
        (sound_outline("listed-now"), true),
        (sound_tempo("0"), false),
        (sound_tempo("listed-now"), true),
        (sound_tempo("listed-now"), true),
        (sound_import("listed-now"), true),
        (sound_import("0"), false),
        ok(Command::Undo),
        (sound_folder(false, KICK), false),
        (sound_folder(false, SOUNDS), true),
        (sound_folder(false, SOUNDS), false),
        (sound_search("", Some("listed-now")), false),
    ]
}
