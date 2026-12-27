//! 音を探す欄の台本: 本物の `App` に、一時フォルダの中の音のフォルダを渡して、画面が送る依頼に答えさせる。

use std::path::{Path, PathBuf};

use aoto_app::{Scan, Scanner, SoundHome};
use aoto_audiofile::{Format, WavWriter};
use aoto_ipc::{Expected, SoundQuery};

use super::{expecting, json, run, step, App, Holding, Place, Request, Value, JOBS, NOW};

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

/// `frames` フレームの、鳴らない音。
fn silence(path: &Path, frames: usize) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("dir");
    let file = std::fs::File::create(path).expect("a file");
    let mut writer = WavWriter::new(file, 1, 48_000, Format::I16).expect("a header");
    writer.write(&vec![0.0; frames]).expect("samples");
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
        place.root = std::fs::canonicalize(&place.root).expect("a real folder");
        let music = place.root.join("music");
        for (path, frames) in [
            ("shared/808/Kick.wav", 24_000),
            ("shared/909/Kick.wav", 9_600),
            ("shared/909/Snare.wav", 14_400),
            ("shared/Breaks/174 bpm/Amen.wav", 528_000),
            ("Loops/ガラスの割れる音.wav", 72_000),
        ] {
            silence(&music.join(path), frames);
        }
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
        json!({ "start": self.place.settle(&start), "steps": steps })
    }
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
        (
            "sounds_waiting",
            both("sounds-waiting").importing().script(&[]),
        ),
        ("sounds_unread", unread()),
        (
            "map_sounds",
            Shelf::new("sounds-map").scanned(&["shared"]).script(&[]),
        ),
        (
            "map_sounds_added",
            Shelf::new("sounds-map-added")
                .added(&["shared"])
                .script(&[]),
        ),
    ]
}
