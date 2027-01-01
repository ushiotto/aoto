//! MIDI ファイルのテンポの変化を曲に置くと、曲にある変化がどうなるか。答えは、本物の取り込み。

use aoto_app::App;
use aoto_core::{Command, Session};
use aoto_ipc::{Expected, MidiOrder, Request};
use serde_json::{json, Value};

use super::{lines, Row};

/// 4 分音符の刻み。ファイルは、どれもこの 8 倍の長さ。
const DIVISION: u8 = 64;
/// 置くところ (拍)。
const PLACES: &[f64] = &[0.0, 0.03125, 4.0, 8.0];
/// ファイルの変化: 頭からの刻みと、四分音符のマイクロ秒。頭に書いてあるもの、ないもの、詰まっていて、終わりの間際でも変わるもの。
const FILES: &[&[(u16, u32)]] = &[
    &[(0, 600_000), (128, 400_000)],
    &[(128, 400_000), (256, 500_000)],
    &[(0, 600_000), (128, 400_000), (129, 410_000), (510, 300_000)],
];
/// 曲にある変化 (拍)。置くところと、ファイルの終わりの、ちょうどと、すぐ前と、すぐあと。
const SONGS: &[&[f64]] = &[
    &[],
    &[3.96875, 6.0],
    &[4.0, 8.0, 12.0],
    &[7.9375, 8.03125, 12.03125, 16.0625],
    &[1.0, 11.96875, 15.96875, 30.0],
];
/// 曲のずっとうしろ (100 拍から 1 拍ごと) に足す変化の数。上限の前後。
const MANY: &[u16] = &[0, 997, 998];

pub fn table() -> (&'static str, String, Vec<Row>) {
    let folder = aoto_cases::Folder::new("file-tempos");
    let path = folder.join("a.mid");
    let mut rows = Vec::new();
    for changes in FILES {
        std::fs::write(&path, file(changes)).expect("the MIDI file");
        for (song, many) in songs() {
            for at in PLACES {
                let order = MidiOrder {
                    path: path.clone(),
                    from: 2,
                    channel: None,
                    track: 1.into(),
                    scene: 1.into(),
                    tempos_at: Some((*at).into()),
                };
                rows.push(row(order, song, many));
            }
        }
    }
    let text = format!(
        "import type {{ MidiTempos, MidiTemposPlaced }} from \"../../types\";\n\n\
         /** `song` (拍) と、100 拍から 1 拍ごとの `many` 個に変化のある曲に、`file` を `at` から置くと。`refused` は、断られたわけ。 */\n\
         export const FILE_TEMPOS: readonly {{\n  file: MidiTempos;\n  song: readonly number[];\n  many: number;\n  at: number;\n  \
         placed: MidiTemposPlaced | null;\n  refused: \"near\" | \"many\" | null;\n}}[] = [\n{}];\n",
        lines(&rows),
    );
    ("fileTempos.ts", text, rows)
}

/// 上限の前後は、変化のない曲と、終わりに変化の残る曲だけで確かめる。
fn songs() -> impl Iterator<Item = (&'static [f64], u16)> {
    let few = SONGS.iter().map(|song| (*song, 0));
    let many = MANY.iter().skip(1).map(|many| (SONGS[0], *many));
    few.chain(many)
}

fn row(order: MidiOrder, song: &[f64], many: u16) -> Row {
    let mut app = App::new(Session::default(), |_| {});
    let name = || "A".to_owned();
    let far = (0..many).map(|own| 100.0 + f64::from(own));
    let changes = song.iter().copied().chain(far);
    let changes = changes.map(|at| Command::TempoChangeSet {
        at: at.into(),
        bpm: 90.0,
    });
    let commands = [
        Command::SceneAdd { name: name() },
        Command::TrackAdd { name: name() },
    ];
    for command in commands.into_iter().chain(changes) {
        app.execute(&Request::dispatch(command)).expect("an edit");
    }
    let path = order.path.clone();
    let read = app.execute(&Request::MidiRead { path }).expect("read");
    let listing = read.midi_listing.expect("a listing").changes;
    let at = order.tempos_at;
    let asked = app.execute(&Request::MidiImport {
        order,
        expected: Expected::NOTHING,
    });
    let (placed, refused) = match asked {
        Ok(view) => (json!(view.midi_placed.expect("placed").tempos), None),
        Err(error) => (Value::Null, Some(why(&error.to_string()))),
    };
    Row {
        rule: "tempos",
        told: json!({
            "file": listing.expect("changes"), "song": song, "many": many, "at": at, "placed": placed, "refused": refused,
        }),
        refused: refused.map(str::to_owned),
    }
}

fn why(error: &str) -> &'static str {
    if error.contains("less than 0.0625 beats") {
        "near"
    } else if error.contains("tempo changes") {
        "many"
    } else {
        panic!("another reason: {error}")
    }
}

/// テンポのトラックと、ノート 1 つのトラック。
fn file(changes: &[(u16, u32)]) -> Vec<u8> {
    let length = u16::from(DIVISION) * 8;
    let mut tempos = Vec::new();
    let mut from = 0;
    for (at, micros) in changes {
        wait(&mut tempos, at - from);
        tempos.extend([0xff, 0x51, 3]);
        tempos.extend(&micros.to_be_bytes()[1..]);
        from = *at;
    }
    wait(&mut tempos, length - from);
    let mut notes = vec![0, 0x90, 60, 100];
    wait(&mut notes, length);
    notes.extend([0x80, 60, 0, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\x01\0\x02\0".to_vec();
    bytes.push(DIVISION);
    for mut body in [tempos, notes] {
        body.extend([0xff, 0x2f, 0]);
        bytes.extend(b"MTrk");
        bytes.extend(u32::try_from(body.len()).expect("short").to_be_bytes());
        bytes.extend(body);
    }
    bytes
}

/// 前の出来事からの刻み (14 ビットまで)。
fn wait(body: &mut Vec<u8>, ticks: u16) {
    if ticks > 127 {
        body.push(u8::try_from(ticks >> 7).expect("a short wait") | 0x80);
    }
    body.push(u8::try_from(ticks & 0x7f).expect("seven bits"));
}
