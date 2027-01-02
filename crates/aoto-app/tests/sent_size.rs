//! 画面に送る表示の大きさ。表示は、依頼のたびに書いて読む: つまみを回しているあいだは、1 段ごと。上限に近い曲でも、大きくなりすぎては
//! いけない。

#![cfg(test)]

use std::cmp::Reverse;
use std::collections::BTreeMap;

use aoto_app::App;
use aoto_core::{
    Command, DeviceId, Lfo, Macro, ParamId, ParamValue, Rack, RackChain, Revision, Session,
    MAX_ASSETS, MAX_CHAINS_PER_RACK, MAX_ENVELOPES_PER_CLIP, MAX_LFOS_PER_TRACK, MAX_LFO_TARGETS,
    MAX_MACROS_PER_RACK, MAX_MACRO_TARGETS, MAX_MAPPINGS, MAX_PADS_PER_TRACK, MAX_PLACEMENTS,
    MAX_RACKS_PER_HOST, MAX_RETURNS, MAX_SIGNATURE_CHANGES, MAX_TEMPO_CHANGES, MAX_TRACKS,
};
use aoto_ipc::{
    Changes, ClipSummary, Expected, Looked, MasterSummary, Numbers, Opened, PlacedClipSummary,
    PlacementSummary, ProjectSummary, Request, TrackList, TrackSummary, Windowed,
};
use serde_json::{json, Value};

/// 画面がいまの状態を読む答え (`show`) の、大きさの上限 (バイト)。決めたときの大きさに 1 割を足したもの。小さくしたら、上限も下げる。
/// 上げることはない。
const FIRST_VIEW: usize = 21_800_000;
/// 小さい編集 1 つの答えの、大きさの上限。
const ONE_EDIT: usize = 1_830_000;

const SCENES: usize = 64;
const GROUPS: usize = 8;
/// トラックに挿すもの。EQ を 1 つおきに: 線とマクロの先が、いちばん多い。鳴りの残るものと、鍵のあるものの数には、文書の全体の上限がある。
const EFFECTS: [&str; 11] = [
    "eq",
    "compressor",
    "reverb",
    "eq",
    "delay",
    "filter",
    "eq",
    "compressor",
    "saturator",
    "eq",
    "limiter",
];

struct Stage(Session);

impl Stage {
    fn tries(&mut self, command: Value) -> bool {
        self.0.dispatch(&read(command)).is_ok()
    }

    fn run(&mut self, command: Value) {
        let text = command.to_string();
        let done = self.0.dispatch(&read(command));
        done.unwrap_or_else(|error| panic!("{text}: {error}"));
    }

    fn all(&mut self, commands: impl IntoIterator<Item = Value>) {
        let all: Vec<Command> = commands.into_iter().map(read).collect();
        self.0.transact(&all, None, None).expect("a batch");
    }

    /// `host` (トラック 1 か `master`) のデバイスの値を順に試して、`each` の作る依頼を `most` 個まで通す。通った数。
    fn fill(&mut self, host: &Value, most: usize, each: impl Fn(Spot) -> Value) -> usize {
        let project = self.0.project();
        let devices = match host {
            Value::String(_) => project.master.devices.clone(),
            _ => project.tracks[0].devices.clone(),
        };
        let values = devices.iter().flat_map(|own| {
            let params = own.kind().params().iter();
            params.filter_map(|param| Some((own.id, *param, own.settings.get(*param)?)))
        });
        let mut done = 0;
        for (device, param, value) in values {
            if done == most {
                break;
            }
            let first = done == 0;
            let spot = Spot {
                device,
                param,
                value,
                first,
            };
            done += usize::from(self.tries(each(spot)));
        }
        done
    }

    /// `host` のデバイスを、ラックとマクロと LFO と曲の線で埋める。
    fn furnish(&mut self, host: &Value, first: usize) {
        for rack in 1..=MAX_RACKS_PER_HOST {
            let from = first + (rack - 1) * 3;
            self.run(
                json!({ "type": "rack_group", "track": host, "first": from, "last": from + 2 }),
            );
            for _ in 1..MAX_CHAINS_PER_RACK {
                self.run(
                    json!({ "type": "rack_chain_add", "track": host, "rack": rack, "name": "Dry" }),
                );
            }
            for own in 1..=MAX_MACROS_PER_RACK {
                self.run(
                    json!({ "type": "macro_add", "track": host, "rack": rack, "name": "Push" }),
                );
                // 先は、中のデバイスの値の数までしかないので、うしろのマクロには残らない。
                self.fill(host, MAX_MACRO_TARGETS, |spot| json!({ "type": "macro_map", "track": host, "macro": { "rack": rack, "macro": own }, "device": { "id": spot.device }, "param": spot.param, "from": null, "to": null }));
            }
        }
        for own in 1..=MAX_LFOS_PER_TRACK {
            self.run(json!({ "type": "lfo_add", "track": host, "shape": "sine", "rate": { "beats": 4.0 } }));
            self.fill(host, MAX_LFO_TARGETS, |spot| json!({ "type": "lfo_set_depth", "track": host, "lfo": own, "target": spot.target(), "depth": 0.125 }));
        }
        let lines = self.fill(host, MAX_ENVELOPES_PER_CLIP, |spot| {
            spot.line(host, &json!("song"))
        });
        assert_eq!(lines, MAX_ENVELOPES_PER_CLIP);
    }
}

/// 線で動かせるかもしれない値 1 つ。
struct Spot {
    device: DeviceId,
    param: ParamId,
    value: ParamValue,
    /// 並びの頭か。
    first: bool,
}

impl Spot {
    fn target(&self) -> Value {
        json!({ "type": "device_param", "device": { "id": self.device }, "param": self.param })
    }

    /// 点が 1 つの線。頭のものの点は、クリップ (4 拍) の終わりより後ろで、鳴らない。
    fn line(&self, host: &Value, scene: &Value) -> Value {
        let beat = if self.first { 5.0 } else { 0.0 };
        json!({ "type": "envelope_set", "track": host, "scene": scene, "target": self.target(), "points": [{ "beat": beat, "value": self.value, "shape": "hold" }] })
    }
}

fn read(command: Value) -> Command {
    serde_json::from_value(command).expect("a command")
}

fn asset(at: usize) -> Value {
    json!({ "type": "asset_add", "source": {
        "name": format!("kick-long-{at:04}.wav"),
        "content": { "bytes": 1_048_576 + at, "sha256": format!("{at:064x}") },
        "channels": 2, "sample_rate": 48_000, "frames": 96_000,
    } })
}

/// 文書にある並びのどれもが、上限かその近くまである曲。クリップも配置も、線を上限まで持つ。
fn full() -> Session {
    let mut stage = Stage(Session::default());
    stage.all((0..MAX_ASSETS).map(asset));
    stage.all((1..=MAX_TEMPO_CHANGES).map(|at| json!({ "type": "tempo_change_set", "at": at * 4, "bpm": 120.5 + if at % 2 == 0 { 1.0 } else { 0.0 } })));
    stage.all((1..=MAX_SIGNATURE_CHANGES).map(|at| json!({ "type": "signature_change_set", "at": at * 16, "numerator": 3 + at % 2, "denominator": 4 })));
    stage.all((1..=SCENES).map(|at| json!({ "type": "scene_add", "name": format!("Scene {at}") })));
    stage.all((1..=SCENES).map(|at| json!({ "type": "scene_set_follow", "scene": at, "count": 2, "unit": "bars", "a": { "type": "next" }, "chance_a": 1, "b": { "type": "first" }, "chance_b": 1 })));
    let (lead, master) = (json!(1), json!("master"));
    stage.run(json!({ "type": "track_add", "name": "Lead synth" }));
    stage.all(
        (1..=MAX_RETURNS).map(|at| json!({ "type": "return_add", "name": format!("Return {at}") })),
    );
    stage.all((1..=GROUPS).map(|at| json!({ "type": "group_add", "name": format!("Group {at}") })));
    let returns: Vec<_> = stage.0.project().tracks[1..=MAX_RETURNS]
        .iter()
        .map(|own| own.id)
        .collect();
    stage.all(returns.iter().map(
        |to| json!({ "type": "send_set", "track": lead, "to": { "id": to }, "level_db": -6.5 }),
    ));
    for (at, kind) in EFFECTS.iter().enumerate() {
        stage.run(
            json!({ "type": "device_insert", "track": lead, "position": at + 2, "kind": kind }),
        );
    }
    for at in 1..=12 {
        stage
            .run(json!({ "type": "device_insert", "track": master, "position": at, "kind": "eq" }));
    }
    stage.furnish(&lead, 2);
    stage.furnish(&master, 1);
    stage.all((1..=MAX_PADS_PER_TRACK).map(|at| json!({ "type": "pad_add", "track": lead, "note": 35 + at, "asset": at, "name": "Kick long" })));
    stage.run(json!({ "type": "clip_set", "track": lead, "scene": 1, "name": "Verse A" }));
    let lines = stage.fill(&lead, MAX_ENVELOPES_PER_CLIP, |spot| {
        spot.line(&lead, &json!(1))
    });
    assert_eq!(lines, MAX_ENVELOPES_PER_CLIP);
    stage.all((2..=SCENES).map(|to| json!({ "type": "clip_copy", "track": lead, "scene": 1, "to_track": lead, "to_scene": to })));
    let left = MAX_TRACKS - stage.0.project().tracks.len();
    let placed = MAX_PLACEMENTS / (left + 1);
    stage.all((0..placed).map(|at| json!({ "type": "arrange_add", "track": lead, "scene": 1, "start": at * 4, "length": 4.0 })));
    stage.all((0..left).map(|_| json!({ "type": "track_duplicate", "track": lead })));
    stage.all((0..MAX_MAPPINGS).map(|at| json!({ "type": "mapping_add", "source": { "input": "Controller", "channel": 1 + at / 100, "control": { "cc": at % 100 } }, "target": { "type": "track_mix", "track": lead, "param": "volume_db" } })));
    stage.0
}

/// 要約にある並びの、それぞれの長さの合計。項目を並べて分ける: 並びを足すと、ここで数えるまでコンパイルできず、数えると、
/// [`full`] が埋めるまで落ちる。
#[derive(Default)]
struct Lists(BTreeMap<&'static str, usize>);

impl Lists {
    fn count<T>(&mut self, name: &'static str, list: &[T]) {
        *self.0.entry(name).or_default() += list.len();
    }

    fn of(summary: &ProjectSummary) -> Self {
        let mut all = Self::default();
        let ProjectSummary {
            tempo: _,
            tempos,
            signatures,
            transport: _,
            launch: _,
            master,
            tracks,
            scenes,
            assets,
            mappings,
            open: _,
            open_line: _,
        } = summary;
        all.count("tempos", tempos);
        all.count("signatures", signatures);
        all.count("tracks", tracks);
        all.count("scenes", scenes);
        all.count("assets", assets);
        all.count("mappings", mappings);
        let MasterSummary {
            volume_db: _,
            devices,
            racks,
            lines,
            lfos,
        } = master;
        all.count("master.devices", devices);
        all.count("master.lines", lines);
        all.racks(racks);
        all.lfos(lfos);
        for track in tracks {
            all.track(track);
        }
        all
    }

    fn track(&mut self, track: &TrackSummary) {
        let TrackSummary {
            id: _,
            name: _,
            role: _,
            output: _,
            sends,
            devices,
            racks,
            pads,
            strip: _,
            clips,
            lfos,
            song,
            lines,
        } = track;
        self.count("tracks.sends", sends);
        self.count("tracks.devices", devices);
        let pads = pads.as_ref().and_then(|own| own.list.as_deref());
        self.count("tracks.pads", pads.unwrap_or_default());
        self.count("tracks.lines", lines);
        self.racks(racks);
        self.lfos(lfos);
        let TrackList { at: _, list: clips } = clips;
        let clips = clips.as_deref().unwrap_or_default();
        self.count("tracks.clips", clips);
        for clip in clips.iter().flatten() {
            let ClipSummary {
                id: _,
                changed_at: _,
                name: _,
                length_beats: _,
                launch: _,
                content: _,
                envelopes,
            } = clip;
            self.count("clips.envelopes", envelopes);
        }
        let Some(TrackList {
            at: _,
            list: placements,
        }) = song
        else {
            return;
        };
        let placements = placements.as_deref().unwrap_or_default();
        self.count("song.placements", placements);
        for PlacementSummary {
            start: _,
            end: _,
            offset: _,
            fade_in: _,
            fade_out: _,
            clip,
        } in placements
        {
            let PlacedClipSummary {
                id: _,
                changed_at: _,
                name: _,
                length_beats: _,
                content: _,
                lines,
                silent,
            } = clip;
            self.count("placements.lines", lines);
            self.count("placements.silent", silent);
        }
    }

    fn racks(&mut self, racks: &[Rack]) {
        self.count("racks", racks);
        for Rack {
            id: _,
            chains,
            bypassed: _,
            macros,
        } in racks
        {
            self.count("racks.chains", chains);
            self.count("racks.macros", macros);
            for RackChain {
                id: _,
                name: _,
                gain_db: _,
                muted: _,
                devices,
            } in chains
            {
                self.count("chains.devices", devices);
            }
            for Macro {
                id: _,
                name: _,
                value: _,
                targets,
            } in macros
            {
                self.count("macros.targets", targets);
            }
        }
    }

    fn lfos(&mut self, lfos: &[Lfo]) {
        self.count("lfos", lfos);
        for Lfo {
            id: _,
            shape: _,
            rate: _,
            start: _,
            phase: _,
            seed: _,
            targets,
        } in lfos
        {
            self.count("lfos.targets", targets);
        }
    }
}

/// `value` の中の、場所ごとの大きさ (バイト)。並びの中の同じ場所は、合わせて数える。
fn parts(value: &Value, path: &str, deep: usize, into: &mut BTreeMap<String, usize>) {
    match value {
        Value::Object(own) if deep > 0 => {
            for (key, inner) in own {
                parts(inner, &format!("{path}.{key}"), deep - 1, into);
            }
        }
        Value::Array(own) if own.iter().any(Value::is_object) && deep > 0 => {
            for inner in own {
                parts(inner, path, deep, into);
            }
        }
        _ => *into.entry(path.to_owned()).or_default() += value.to_string().len(),
    }
}

/// `limit` を超えていれば、大きいほうから 5 つの場所を言って落ちる。
fn check(what: &str, shown: &Windowed, limit: usize) {
    let size = serde_json::to_string(shown).expect("json").len();
    if size <= limit {
        return;
    }
    let mut all = BTreeMap::new();
    parts(&serde_json::to_value(shown).expect("json"), "", 4, &mut all);
    let mut all: Vec<(String, usize)> = all.into_iter().collect();
    all.sort_by_key(|(_, size)| Reverse(*size));
    all.truncate(5);
    panic!(
        "{what} sends {size} bytes to the window, over the limit of {limit}. The biggest parts: {all:#?}\n\
         Send less: the limit only ever goes down."
    );
}

#[test]
fn the_full_song_fills_every_list_that_the_window_is_sent() {
    let session = full();
    let changes = Changes::since(Revision::default());
    let lists = Lists::of(&ProjectSummary::of(session.project(), None, &changes));
    let empty: Vec<&str> = lists
        .0
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(name, _)| *name)
        .collect();
    assert!(empty.is_empty(), "fill them in `full`: {empty:?}");
}

#[test]
fn a_full_song_is_not_sent_in_too_many_bytes() {
    let mut app = App::new(full(), |_| {});
    let (mut numbers, mut opened) = (Numbers::default(), Opened::default());
    let mut first = app.execute(&Request::Show).expect("show");
    // ファイルの状態も、どの答えにも付く。
    let looked = |view: &mut aoto_ipc::View| Looked {
        look: Some(1),
        assets: std::mem::take(&mut view.assets),
        asset_folder: view.asset_folder.take(),
        asset_help: view.asset_help.take(),
        ..Looked::default()
    };
    let files = looked(&mut first);
    let mut first = numbers.number(first);
    first.fill(files);
    check("the first view", &opened.read_all(first), FIRST_VIEW);
    let mut after = app
        .execute(&Request::Dispatch {
            command: read(
                json!({ "type": "track_set_mix", "track": 1, "param": "volume_db", "value": -3.0 }),
            ),
            expected: Expected::NOTHING,
            gesture: None,
        })
        .expect("an edit");
    let files = looked(&mut after);
    let mut after = numbers.number(after);
    after.fill(files);
    check("one small edit", &opened.show(after), ONE_EDIT);
}
