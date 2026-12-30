//! プリセットの欄とライブラリのフォルダの台本: 本物の `App` に、一時フォルダの中のライブラリを渡して、画面が送る依頼に答えさせる。

use aoto_app::LibraryHome;
use aoto_core::{ChainPlace, DeviceKind, HostRef, Monitor};
use aoto_ipc::{PresetDone, PresetState};

use super::{expecting, json, run, step, whole, App, Command, Place, Request, Value, NOW};

/// 欄を開くトラックの番号 (デモの Bass)。
const TRACK: usize = 2;
/// 1 行に収まらない名前。
const LONG: &str =
    "Reese for the second drop with a very long name that does not fit in one row (v12, darker)";

struct Shelf {
    place: Place,
    app: App,
    /// `TRACK` の、最後に足したコンプレッサーの番号。
    compressor: usize,
}

impl Shelf {
    /// デモの Bass を `track` という名前にし、そのチェーンを、`names` の名前で保存したライブラリ。
    fn new(name: &str, track: &str, names: &[&str]) -> Self {
        let mut place = Place::new(name);
        let music = place.root.join("music");
        let home = LibraryHome::chosen_in(&place.root.join("library.json"), music.join("aoto"));
        let app = place.start(NOW).with_library(Ok(home));
        let compressor = app.view().project.tracks[TRACK - 1].devices.len() + 1;
        let mut shelf = Self {
            place,
            app,
            compressor,
        };
        shelf.edit(Command::TrackRename {
            track: TRACK.into(),
            name: track.to_owned(),
        });
        for name in names {
            shelf.save(name, None);
        }
        shelf
    }

    fn edit(&mut self, command: Command) {
        let expected = expecting(&self.app.view());
        let gesture = None;
        run(
            &mut self.app,
            &Request::Dispatch {
                command,
                expected,
                gesture,
            },
        );
    }

    fn save(&mut self, name: &str, device: Option<usize>) {
        self.save_part(name, device, None);
    }

    fn save_part(&mut self, name: &str, device: Option<usize>, rack: Option<usize>) {
        let request = Request::PresetSave {
            name: name.to_owned(),
            track: TRACK.into(),
            device: device.map(Into::into),
            rack: rack.map(Into::into),
            overwrite: None,
            expected: expecting(&self.app.view()),
        };
        run(&mut self.app, &request);
    }

    /// キックを鍵にしたコンプレッサーを足して、それだけを保存する。鍵は、プリセットに入らない。
    fn ducking(mut self, name: &str) -> Self {
        let (track, position) = (HostRef::from(TRACK), self.compressor);
        self.edit(Command::DeviceInsert {
            track,
            position,
            kind: DeviceKind::Compressor,
            chain: None,
        });
        self.edit(Command::DeviceSetKey {
            track,
            device: position.into(),
            source: Some(1.into()),
        });
        self.save(name, Some(position));
        self
    }

    /// 2 番めと 3 番めのデバイスをラックにする: 1 本めに 2 つともあり、2 本めは空。
    fn racked(mut self) -> Self {
        let (track, rack) = (HostRef::from(TRACK), 1.into());
        self.edit(Command::RackGroup {
            track,
            first: 2.into(),
            last: 3.into(),
        });
        self.edit(Command::RackChainAdd {
            track,
            rack,
            name: Some("Dirt".to_owned()),
        });
        self
    }

    /// 入力の音を聞くことにしたオーディオトラックを足す: 画面の下に、モニターの帯が出る。
    fn monitored(mut self) -> Self {
        let track = self.app.view().project.tracks.len() + 1;
        self.edit(Command::AudioTrackAdd {
            name: "Voice".to_owned(),
        });
        self.edit(Command::TrackSetMonitor {
            track: track.into(),
            monitor: Monitor::In,
        });
        self
    }

    /// 読めないものと、新しい aoto のものを、ライブラリに置く。
    fn strangers(self) -> Self {
        let folder = self.place.root.join("music").join("aoto").join("presets");
        for (name, text) in [
            ("Broken", "this is not a preset"),
            (
                "From the future",
                r#"{"format":"aoto-preset","version":9999}"#,
            ),
        ] {
            std::fs::write(folder.join(format!("{name}.aotopreset")), text).expect("write");
        }
        self
    }

    /// 画面が送るのと同じ、当てる依頼 (ID で指す)。
    fn load(&self, name: &str, device: Option<usize>) -> Request {
        let view = self.app.view();
        let track = &view.project.tracks[TRACK - 1];
        Request::PresetLoad {
            name: name.to_owned(),
            track: track.id.into(),
            position: None,
            replaces: device.map(|at| track.devices[at - 1].id.into()),
            expected: expecting(&view),
            chain: None,
            replaces_rack: None,
        }
    }

    /// 2 本めのチェーンに足す依頼。
    fn load_into(&self, name: &str) -> Request {
        let mut request = self.load(name, None);
        let rack = &self.app.view().project.tracks[TRACK - 1].racks[0];
        if let Request::PresetLoad { chain, .. } = &mut request {
            *chain = Some(ChainPlace::Within {
                rack: rack.id.into(),
                chain: rack.chains[1].id.into(),
            });
        }
        request
    }

    /// いまの画面から始まる台本。画面は、一覧を読んでから、`requests` を順に送る。
    fn script(mut self, requests: &[Request]) -> Value {
        let start = self.app.view();
        let steps: Vec<Value> = std::iter::once(&Request::PresetList)
            .chain(requests)
            .map(|request| step(&mut self.place, &mut self.app, request))
            .collect();
        json!({ "start": self.place.settle(&whole(&start)), "steps": steps })
    }
}

/// チェーンに 1 つ当てるもの。使えないものも 2 つ並ぶ。
fn chain() -> Value {
    let mut shelf = Shelf::new("presets", "Bass", &["Reese", LONG])
        .ducking("Duck")
        .strangers();
    let listed = run(&mut shelf.app, &Request::PresetList).presets;
    let presets = listed.and_then(|it| it.presets).expect("a list");
    for state in [PresetState::Unreadable, PresetState::Newer] {
        assert!(presets.iter().any(|it| it.state == state), "{state:?}");
    }
    let load = shelf.load("factory:Acid Saw", None);
    shelf.script(&[load])
}

/// デバイス 1 つを入れ替えるもの。鍵が入っていないと言う。
fn device() -> Value {
    let mut shelf = Shelf::new("presets-device", "Bass", &["Reese"]).ducking("Duck");
    let load = shelf.load("Duck", Some(shelf.compressor));
    let loaded = run(&mut shelf.app, &load).presets.and_then(|it| it.done);
    assert!(matches!(
        loaded,
        Some(PresetDone::Loaded {
            key_left_out: true,
            ..
        })
    ));
    shelf.edit(Command::Undo);
    let load = shelf.load("Duck", Some(shelf.compressor));
    shelf.script(&[load])
}

/// ドラムのキットごと保存するもの。もう 1 つのキットが、パッドの数と一緒に並ぶ。
fn kit() -> Value {
    let mut shelf = Shelf::new("presets-kit", "Kit", &["Reese"]);
    for (note, name) in [
        (36, "Kick 808.wav"),
        (38, "Snare.wav"),
        (42, "Hat closed.wav"),
    ] {
        shelf.edit(Command::PadAdd {
            track: TRACK.into(),
            note,
            asset: None,
            low: None,
            high: None,
            name: Some(name.to_owned()),
        });
    }
    shelf.save("Kit one", None);
    shelf.script(&[])
}

/// ラックの、空のチェーンに 1 つ足すもの。チェーンのプリセットは、足せないわけと一緒に並ぶ。
fn into_rack() -> Value {
    let shelf = Shelf::new("presets-into", "Bass", &["Reese"]).racked();
    let load = shelf.load_into("factory:Wide Room");
    shelf.script(&[load])
}

/// ラックのあるチェーンごと保存して、混ぜ方を変えたあとで当てるもの: ラックも、保存したときのものに戻る。
fn racks() -> Value {
    let mut shelf = Shelf::new("presets-racks", "Bass", &["Reese"]).racked();
    let racks = |shelf: &Shelf| shelf.app.view().project.tracks[TRACK - 1].racks.clone();
    let mix = |shelf: &Shelf| -> Vec<f32> {
        let racks = racks(shelf);
        let chains = racks.iter().flat_map(|rack| &rack.chains);
        chains.map(|chain| chain.gain_db).collect()
    };
    shelf.save("Parallel Dirt", None);
    let saved = mix(&shelf);
    shelf.edit(Command::RackChainSetGain {
        track: TRACK.into(),
        rack: 1.into(),
        chain: 2.into(),
        gain_db: -9.0,
    });
    assert_ne!(mix(&shelf), saved);
    let load = shelf.load("Parallel Dirt", None);
    run(&mut shelf.app, &load);
    assert_eq!(mix(&shelf), saved);
    shelf.edit(Command::Undo);
    let load = shelf.load("Parallel Dirt", None);
    shelf.script(&[load])
}

/// ラック 1 つを保存して、混ぜ方を変えたあとで、そのラックと入れ替えるもの。
fn one_rack() -> Value {
    let mut shelf = Shelf::new("presets-one-rack", "Bass", &["Reese"]).racked();
    shelf.save_part("Dirt Rack", None, Some(1));
    shelf.edit(Command::RackChainSetGain {
        track: TRACK.into(),
        rack: 1.into(),
        chain: 2.into(),
        gain_db: -9.0,
    });
    let mut load = shelf.load("Dirt Rack", None);
    let own = shelf.app.view().project.tracks[TRACK - 1].racks[0].id;
    if let Request::PresetLoad { replaces_rack, .. } = &mut load {
        *replaces_rack = Some(own.into());
    }
    shelf.script(&[load])
}

/// チェーンの末尾に、ラックのプリセットを 1 つ足すもの。
fn at_end() -> Value {
    let mut shelf = Shelf::new("presets-end", "Bass", &["Reese"]).racked();
    shelf.save_part("Dirt Rack", None, Some(1));
    let mut load = shelf.load("Dirt Rack", None);
    if let Request::PresetLoad { chain, .. } = &mut load {
        *chain = Some(ChainPlace::OUTSIDE);
    }
    shelf.script(&[load])
}

/// ライブラリのフォルダがあるはずのところに、フォルダでないものがある。
fn unread() -> Value {
    // はじめからこの名前なので、1 度替えてから戻す (何も変えない編集では、「未保存」にならない)。
    let mut shelf = Shelf::new("presets-unread", "Sub", &[]);
    shelf.edit(Command::TrackRename {
        track: TRACK.into(),
        name: "Bass".to_owned(),
    });
    let folder = shelf.place.root.join("music").join("aoto");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::write(folder, "not a folder").expect("write");
    let script = shelf.script(&[]);
    assert!(script["steps"][0].get("refusal").is_some(), "{script}");
    script
}

/// 自分のプリセットのしるしを、毎回同じもの (並びの番号) にする: 本物は、ファイルの実体から決まる。
pub(super) fn settle_seen(report: &mut Value) {
    let list = report.get_mut("presets").and_then(Value::as_array_mut);
    for (index, entry) in list.into_iter().flatten().enumerate() {
        if let Some(seen) = entry.get_mut("seen") {
            *seen = json!(format!("{index:032x}"));
        }
    }
}

/// 名前が `map_` で始まるものは、機能地図用。
pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    vec![
        ("presets", chain()),
        ("presets_device", device()),
        ("presets_kit", kit()),
        ("presets_into", into_rack()),
        ("presets_racks", racks()),
        ("presets_one_rack", one_rack()),
        ("presets_end", at_end()),
        ("presets_unread", unread()),
        (
            "presets_monitored",
            Shelf::new("presets-monitored", "Bass", &["Reese", LONG])
                .strangers()
                .monitored()
                .script(&[]),
        ),
        (
            "map_presets",
            Shelf::new("presets-map", "<track>", &["Mine"])
                .strangers()
                .script(&[]),
        ),
    ]
}
