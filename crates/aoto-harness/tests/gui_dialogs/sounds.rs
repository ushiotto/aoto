//! 音を探す欄の台本: 本物の `App` に、一時フォルダの中の音のフォルダを渡して、画面が送る依頼に答えさせる。

use std::path::{Path, PathBuf};

use aoto_app::{Scan, Scanner, SoundHome};
use aoto_audiofile::{Format, WavWriter};
use aoto_core::{Instrument, ParamId, Ref};
use aoto_file::Identify as _;
use aoto_ipc::{Expected, ImportTarget, SliceBy, SoundQuery};

use super::{
    expecting, json, pads, run, step, whole, App, Command, Holding, Identity, Place, Request,
    Value, JOBS, NOW,
};

/// 画面が 1 度に読む音の数 (src/logic/sounds.ts の `PAGE`)。
const PAGE: u32 = 500;
/// 1 行に収まらない名前。終わりの番号だけが違う。
const LONG: [&str; 2] = [
    "Reese for the second drop with a very long name that does not fit in one row (take 01).wav",
    "Reese for the second drop with a very long name that does not fit in one row (take 02).wav",
];
const SCAN: Request = Request::SoundScan {
    expected: Expected::NOTHING,
};

/// 渡された、フォルダを見る仕事を、進めずに持っておく。
struct Still(Vec<Scan>);

impl Scanner for Still {
    fn start(&mut self, scan: Scan) -> Result<(), String> {
        self.0.push(scan);
        Ok(())
    }
}

fn search(words: &str) -> Request {
    Request::SoundSearch {
        query: SoundQuery {
            words: words.to_owned(),
            ..SoundQuery::default()
        },
        limit: Some(PAGE),
        after: None,
    }
}

/// 0.5 秒ごとの、だんだん小さくなる低い音を `count` 回。指紋が台本に出るので、どの計算機でも同じ値になる四則だけで作る。
fn beats(path: &Path, count: usize) {
    const BEAT: usize = 24_000;
    const PERIOD: usize = 800;
    let sound: Vec<f32> = (0..count * BEAT)
        .map(|at| {
            let left = (BEAT - at % BEAT) as f32 / BEAT as f32;
            let turn = (at % PERIOD) as f32 / PERIOD as f32;
            let wave = (1.0 - (4.0 * turn - 2.0).abs()) * 0.9;
            wave * left * left * left
        })
        .collect();
    write(path, &sound);
}

/// `frames` フレームの、鳴らない音。
fn silence(path: &Path, frames: usize) {
    write(path, &vec![0.0; frames]);
}

fn write(path: &Path, sound: &[f32]) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("dir");
    let file = std::fs::File::create(path).expect("a file");
    let mut writer = WavWriter::new(file, 1, 48_000, Format::I16).expect("a header");
    writer.write(sound).expect("samples");
    writer.finish().expect("a file");
}

struct Shelf {
    place: Place,
    app: App,
}

impl Shelf {
    /// 音のフォルダを 1 つも見ていないアプリ。ディスクには、音の入ったフォルダが 2 つと、空のフォルダが 1 つある。
    fn new(name: &str) -> Self {
        let mut place = Place::new(name);
        // アプリは、フォルダの本当の場所を答える。台本に出す場所に置き換えられるよう、はじめから本当の場所で作る。
        place.root = place.root.real();
        let music = place.root.join("music");
        for (path, frames) in [
            ("shared/808/Kick.wav", 24_000),
            ("shared/909/Kick.wav", 9_600),
            ("shared/909/Snare.wav", 14_400),
            ("Loops/ガラスの割れる音.wav", 72_000),
        ] {
            silence(&music.join(path), frames);
        }
        beats(&music.join("shared/Breaks/174 bpm/Amen.wav"), 22);
        for take in LONG {
            silence(&music.join("Loops/Bass resampled").join(take), 96_000);
        }
        std::fs::write(music.join("shared/909/Broken.wav"), "this is not a sound").expect("write");
        std::fs::create_dir_all(music.join("Empty")).expect("dir");
        let home = SoundHome::at(&place.settings());
        let app = place.start(NOW).with_sounds(Ok(home));
        Self { place, app }
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.place.root.join("music").join(name)
    }

    fn add(&self, name: &str) -> Request {
        Request::SoundFolderAdd {
            path: self.folder(name),
            expected: Expected::NOTHING,
        }
    }

    /// `names` のフォルダを足した。まだ調べていない。
    fn added(mut self, names: &[&str]) -> Self {
        for name in names {
            let add = self.add(name);
            run(&mut self.app, &add);
        }
        self
    }

    /// `names` のフォルダを足して、調べ終わった。
    fn scanned(mut self, names: &[&str]) -> Self {
        self = self.added(names);
        run(&mut self.app, &SCAN);
        self
    }

    /// オーディオトラックが 1 本ある曲。
    fn with_audio(mut self) -> Self {
        let add = Request::Dispatch {
            command: Command::AudioTrackAdd {
                name: "<audio>".to_owned(),
            },
            expected: expecting(&self.app.view()),
            gesture: None,
        };
        run(&mut self.app, &add);
        self
    }

    /// 1 番めのトラックが、音をまだ選んでいないサンプラーの曲。
    fn with_sampler(self, name: &str) -> Self {
        let rename = Command::TrackRename {
            track: 1.into(),
            name: name.to_owned(),
        };
        let sampler = Command::tune(1, ParamId::Instrument, Instrument::Sampler);
        self.with_first(name, [rename, sampler])
    }

    /// 1 番めのトラックが、パッドを 1 枚持つドラムの曲。
    fn with_drums(self, name: &str, pad: &str) -> Self {
        let kick = Command::PadAdd {
            track: 1.into(),
            note: 36,
            asset: None,
            low: None,
            high: None,
            name: Some(pad.to_owned()),
        };
        self.with_first(name, pads::drums(name).into_iter().chain([kick]))
    }

    /// 1 番めのトラック (無ければ、足す) に、`commands` を当てた曲。
    fn with_first(mut self, name: &str, commands: impl IntoIterator<Item = Command>) -> Self {
        let add = Command::TrackAdd {
            name: name.to_owned(),
        };
        let none = self.app.view().project.tracks.is_empty();
        let first = none.then_some(add);
        for command in first.into_iter().chain(commands) {
            let request = Request::Dispatch {
                command,
                expected: expecting(&self.app.view()),
                gesture: None,
            };
            run(&mut self.app, &request);
        }
        self
    }

    /// フォルダを調べている途中。
    fn scanning(mut self) -> Self {
        self.app = self.app.with_scanner(Still(Vec::new()));
        let view = run(&mut self.app, &SCAN);
        let id = view.scan.expect("a running scan").id;
        self.place.name_run(&id.to_string(), JOBS);
        self
    }

    /// 音声ファイルを取り込んでいる途中。
    fn importing(mut self) -> Self {
        self.app = self.app.with_worker(Holding(Vec::new()));
        let import = Request::AssetImport {
            path: self.folder("shared/909/Snare.wav"),
            into: None,
            seen: None,
            expected: expecting(&self.app.view()),
        };
        let view = run(&mut self.app, &import);
        let id = view.job.expect("a running job").id;
        self.place.name_run(&id.to_string(), JOBS);
        self
    }

    /// いまの画面から始まる台本。画面は、欄が開いたら探し、`requests` を順に送る。
    fn script(mut self, requests: &[Request]) -> Value {
        let start = self.app.view();
        let steps: Vec<Value> = std::iter::once(&search(""))
            .chain(requests)
            .map(|request| step(&mut self.place, &mut self.app, request))
            .collect();
        json!({ "start": self.place.settle(&whole(&start)), "steps": steps })
    }
}

/// 一覧のはじめの音を選んで、波形とテンポを読み、`into` へ取り込む (無ければ、読むところまで)。`gone` なら、選ぶ前にファイルがなくなっている。
fn chosen(name: &str, gone: bool, into: Option<ImportTarget>) -> Value {
    chosen_in(Shelf::new(name).scanned(&["shared"]), gone, into)
}

/// 音を選び、1 番めのトラックのサンプラーに入れる。画面は、トラックを ID で指す。
fn into_sampler(shelf: Shelf) -> Value {
    let id = shelf.app.view().project.tracks[0].id;
    let track = Ref::Id { id };
    chosen_in(shelf, false, Some(ImportTarget::Sampler { track }))
}

/// `shelf` で、[`chosen`] と同じことをする。
fn chosen_in(mut shelf: Shelf, gone: bool, into: Option<ImportTarget>) -> Value {
    let listed = run(&mut shelf.app, &search("")).sounds.expect("sounds");
    let sound = listed.page.expect("a page").sounds[0].clone();
    let path = PathBuf::from(&sound.path);
    if gone {
        std::fs::remove_file(&path).expect("remove");
    }
    let outline = Request::SoundOutline {
        path: path.clone(),
        seen: sound.seen.clone(),
    };
    // 画面は、波形を読めたら、続けてテンポを尋ねる。
    let tempo = (!gone).then(|| Request::SoundTempo {
        path: path.clone(),
        seen: sound.seen.clone(),
    });
    let import = into.map(|into| Request::AssetImport {
        path: path.clone(),
        into: Some(into),
        seen: Some(sound.seen.clone()),
        expected: expecting(&shelf.app.view()),
    });
    if import.is_some() {
        // 取り込んだ曲には、音の指紋が出る。
        let bytes = std::fs::read(&path).expect("the sound");
        shelf.place.sounds.push(Identity::of(&bytes));
    }
    let requests: Vec<_> = std::iter::once(outline)
        .chain(tempo)
        .chain(import)
        .collect();
    let mut script = shelf.script(&requests);
    // 一覧のはじめの音のしるしは、`settle_seen` が 0 にしている。
    for step in script["steps"].as_array_mut().into_iter().flatten().skip(1) {
        for at in [
            "/request/seen",
            "/view/sounds/outline/seen",
            "/view/sounds/tempo/seen",
        ] {
            if let Some(seen) = step.pointer_mut(at) {
                *seen = json!(format!("{:032x}", 0));
            }
        }
    }
    script
}

/// フォルダの 1 つが、最後に調べたとき、つながっていなかった。
fn unplugged() -> Value {
    let mut shelf = Shelf::new("sounds-missing").scanned(&["shared", "Loops"]);
    std::fs::remove_dir_all(shelf.folder("Loops")).expect("unplug");
    run(&mut shelf.app, &SCAN);
    let script = shelf.script(&[]);
    let sounds = &script["steps"][0]["view"]["sounds"];
    assert_eq!(sounds["folders"][1]["state"], "missing", "{script}");
    script
}

/// 見るフォルダの一覧を読めない。
fn unread() -> Value {
    let shelf = Shelf::new("sounds-unread").scanned(&["shared"]);
    let setting = shelf.place.settings().join("sounds.json");
    std::fs::write(setting, "this is not a setting").expect("write");
    let script = shelf.script(&[]);
    assert!(script["steps"][0].get("refusal").is_some(), "{script}");
    script
}

/// 見つけた音のしるしを、毎回同じもの (並びの番号) にする: 本物は、ファイルの実体から決まる。
pub(super) fn settle_seen(report: &mut Value) {
    let list = report
        .pointer_mut("/page/sounds")
        .and_then(Value::as_array_mut);
    for (index, entry) in list.into_iter().flatten().enumerate() {
        entry["seen"] = json!(format!("{index:032x}"));
    }
}

/// 名前が `map_` で始まるものは、機能地図用。
pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    let both = |name| Shelf::new(name).scanned(&["shared", "Loops"]);
    let fresh = Shelf::new("sounds-first");
    let first = fresh.add("shared");
    let scene = fresh.app.view().project.scenes[0].id;
    vec![
        ("sounds_first", fresh.script(&[first, search("")])),
        (
            "sounds",
            both("sounds").script(&[search("kick"), search("zzz")]),
        ),
        (
            "sounds_nothing",
            both("sounds-nothing").script(&[search("zzz")]),
        ),
        (
            "sounds_narrowed",
            both("sounds-narrowed").script(&[Request::SoundSearch {
                query: SoundQuery {
                    max_seconds: Some(1.0),
                    ..SoundQuery::default()
                },
                limit: Some(PAGE),
                after: None,
            }]),
        ),
        (
            "sounds_empty",
            Shelf::new("sounds-empty").scanned(&["Empty"]).script(&[]),
        ),
        ("sounds_missing", unplugged()),
        (
            "sounds_scanning",
            both("sounds-scanning").scanning().script(&[]),
        ),
        (
            "sounds_two_jobs",
            both("sounds-two-jobs").scanning().importing().script(&[]),
        ),
        ("sounds_unread", unread()),
        (
            "sounds_imported",
            chosen(
                "sounds-imported",
                false,
                Some(ImportTarget::NewAudioTrack {
                    scene: scene.into(),
                }),
            ),
        ),
        (
            "sounds_sliced",
            chosen(
                "sounds-sliced",
                false,
                Some(ImportTarget::Sliced {
                    scene: scene.into(),
                    by: SliceBy::Hits,
                }),
            ),
        ),
        ("sounds_no_wave", chosen("sounds-no-wave", true, None)),
        (
            "map_sounds",
            Shelf::new("sounds-map").scanned(&["shared"]).script(&[]),
        ),
        (
            "map_sounds_audio",
            Shelf::new("sounds-map-audio")
                .scanned(&["shared"])
                .with_audio()
                .script(&[]),
        ),
        (
            "sounds_pads",
            chosen_in(
                Shelf::new("sounds-pads")
                    .scanned(&["shared"])
                    .with_drums("Kit", "Kick"),
                false,
                None,
            ),
        ),
        (
            "map_sounds_pads",
            Shelf::new("sounds-map-pads")
                .scanned(&["shared"])
                .with_drums("<track>", "<pad>")
                .script(&[]),
        ),
        (
            "sounds_sampler",
            into_sampler(
                Shelf::new("sounds-sampler")
                    .scanned(&["shared"])
                    .with_sampler("Break"),
            ),
        ),
        (
            "map_sounds_sampler",
            Shelf::new("sounds-map-sampler")
                .scanned(&["shared"])
                .with_sampler("<track>")
                .script(&[]),
        ),
        (
            "map_sounds_added",
            Shelf::new("sounds-map-added")
                .added(&["shared"])
                .script(&[]),
        ),
    ]
}
