//! MIDI ファイルのトラックを空のスロットに置くダイアログと、書き出した結果の台本。読むのも書くのも本物の `App` で、
//! ファイルは一時フォルダに置く。

use aoto_core::{ClipRef, Ref};
use aoto_ipc::{MidiExportOrder, MidiOrder, MidiWhat};

use super::{expecting, json, step, whole, Place, Request, Value, NOW};

/// 4 分音符の刻み。
const DIVISION: u8 = 96;

/// トラック 1 つ: 名前と、出来事 (前からの刻みと、そのバイト列)。
fn track(name: &str, events: &[(u16, &[u8])]) -> Vec<u8> {
    let mut body = vec![
        0,
        0xff,
        0x03,
        u8::try_from(name.len()).expect("a short name"),
    ];
    body.extend(name.as_bytes());
    for (delta, event) in events {
        // 14 ビットまでの可変長の数。
        if *delta > 127 {
            body.push(u8::try_from(delta >> 7).expect("a short wait") | 0x80);
        }
        body.push(u8::try_from(delta & 0x7f).expect("seven bits"));
        body.extend(*event);
    }
    body.extend([0, 0xff, 0x2f, 0]);
    let mut chunk = b"MTrk".to_vec();
    chunk.extend(u32::try_from(body.len()).expect("short").to_be_bytes());
    chunk.extend(body);
    chunk
}

/// テンポ (途中で 2 度変わる) と拍子のトラック、チャンネル 2 つのドラム、ピッチベンドのあるベース。
fn file() -> Vec<u8> {
    let mut bytes = b"MThd\0\0\0\x06\0\x01\0\x03\0".to_vec();
    bytes.push(DIVISION);
    // 170 BPM (352941 µs)、4/4。
    bytes.extend(track(
        "",
        &[
            (0, &[0xff, 0x51, 3, 0x05, 0x62, 0xad]),
            (0, &[0xff, 0x58, 4, 4, 2, 24, 8]),
            // 2 拍めから 150 BPM (400000 µs)、3 拍めから 170 BPM。
            (192, &[0xff, 0x51, 3, 0x06, 0x1a, 0x80]),
            (96, &[0xff, 0x51, 3, 0x05, 0x62, 0xad]),
        ],
    ));
    bytes.extend(track(
        "Break",
        &[
            (0, &[0x99, 36, 110]),
            (48, &[0x89, 36, 0]),
            (48, &[0x99, 38, 120]),
            (48, &[0x89, 38, 0]),
            (48, &[0x90, 42, 80]),
            (24, &[0x80, 42, 0]),
            (72, &[0x99, 38, 118]),
            (96, &[0x89, 38, 0]),
        ],
    ));
    bytes.extend(track(
        "Reese",
        &[
            (0, &[0xe0, 0, 72]),
            (0, &[0x90, 33, 100]),
            (288, &[0x80, 33, 0]),
            (0, &[0x90, 36, 100]),
            (96, &[0x80, 36, 0]),
        ],
    ));
    bytes
}

/// Lead の空のスロットに、`break.mid` の 2 番めのトラックを置く。
fn placed() -> Value {
    let mut place = Place::new("midi");
    let mut app = place.start(NOW);
    let path = place.song().with_file_name("break.mid");
    std::fs::write(&path, file()).expect("the MIDI file");
    let start = app.view();
    let lead = start.project.tracks.get(2).expect("the lead").id;
    let scene = start.project.scenes.first().expect("a scene").id;
    let read = Request::MidiRead { path: path.clone() };
    let import = Request::MidiImport {
        order: MidiOrder {
            path,
            from: 2,
            channel: None,
            tempos_at: None,
            track: Ref::Id { id: lead },
            scene: Ref::Id { id: scene },
        },
        expected: expecting(&start),
    };
    let steps = [read, import].map(|request| step(&mut place, &mut app, &request));
    json!({ "start": place.settle(&whole(&start)), "steps": steps })
}

/// 開いている Bass のクリップを、`Reese A.mid` に書く。
fn written() -> Value {
    let mut place = Place::new("midi-out");
    let mut app = place.start(NOW);
    let start = app.view();
    let bass = start.project.tracks.get(1).expect("the bass");
    let clip = bass.clips.get(1).and_then(Option::as_ref).expect("a clip");
    let order = MidiExportOrder {
        out: place.song().with_file_name(format!("{}.mid", clip.name)),
        what: MidiWhat::Clip {
            track: Ref::Id { id: bass.id },
            scene: ClipRef::Clip { clip: clip.id },
        },
    };
    let done = step(&mut place, &mut app, &Request::MidiExport { order });
    json!({ "start": place.settle(&whole(&start)), "steps": [done] })
}

pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    vec![("midi_placed", placed()), ("midi_written", written())]
}
