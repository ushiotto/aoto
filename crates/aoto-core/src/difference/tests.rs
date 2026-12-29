//! 前と後の違いにした段が、1 つずつ実行したのと同じ状態を通ること、中身より大きくならないこと、どの腕も本当に通ること。

use proptest::prelude::*;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use serde_json::{from_value, json, Value};

use super::*;
use crate::command::Route;
use crate::ids::IdAllocator;
use crate::{strategies, Command, Session};

fn command(value: Value) -> Command {
    let text = value.to_string();
    from_value(value).unwrap_or_else(|error| panic!("{text}: {error}"))
}

fn source(name: &str, content: u8) -> Value {
    json!({
        "name": name, "channels": 1, "sample_rate": 48_000, "frames": 96_000,
        "content": {"bytes": 192_044, "sha256": format!("{content:02x}").repeat(32)},
    })
}

fn param(track: usize, device: usize, param: &str) -> Value {
    json!({"type": "device_param", "track": track, "device": device, "param": param})
}

fn line(track: usize, scene: usize, target: &Value) -> Value {
    let mut target = target.clone();
    if let Some(own) = target.as_object_mut() {
        own.remove("track");
    }
    json!({"type": "envelope_set", "track": track, "scene": scene, "target": target,
        "points": [{"beat": 0.0, "value": -3.0, "shape": "linear"}]})
}

/// `line` を、マスターの曲の時間の線にしたもの。
fn on_master(mut line: Value) -> Value {
    line["track"] = json!("master");
    line["scene"] = json!("song");
    line
}

fn cc(number: u8) -> Value {
    json!({"input": null, "channel": 1, "control": {"cc": number}})
}

/// すべてが揃った曲。1・2 は楽器、3 はオーディオ、4・5 はリターン、6・7 はグループ (7 は 6 の中)。
///
/// 1 のチェーンは、音源・歪み・ビット・フィルター・ゲイン・EQ・コンプレッサー (2 が鍵) で、EQ はラックの中。マスターにも、ラックと鍵がある。
pub(crate) fn stage() -> Session {
    let cutoff = param(1, 4, "cutoff_hz");
    let band = param(1, 6, "eq_low_shelf_db");
    let send = json!({"type": "send_level", "track": 1, "to": 4});
    let mut commands = vec![
        json!({"type": "track_add", "name": "A"}),
        json!({"type": "track_add", "name": "B"}),
        json!({"type": "audio_track_add", "name": "C"}),
        json!({"type": "return_add", "name": "D"}),
        json!({"type": "return_add", "name": "E"}),
        json!({"type": "group_add", "name": "F"}),
        json!({"type": "group_add", "name": "G"}),
        json!({"type": "track_set_output", "track": 7, "group": 6}),
        json!({"type": "track_set_output", "track": 1, "group": 7}),
        json!({"type": "send_set", "track": 1, "to": 4, "level_db": -6.0}),
        json!({"type": "send_set", "track": 2, "to": 5, "level_db": -6.0}),
        json!({"type": "send_set", "track": 4, "to": 5, "level_db": -9.0}),
        json!({"type": "asset_add", "source": source("one", 1)}),
        json!({"type": "asset_add", "source": source("two", 2)}),
        json!({"type": "asset_add", "source": source("nobody plays this", 3)}),
        json!({"type": "track_set_sample", "track": 1, "asset": 1}),
        json!({"type": "device_insert", "track": 1, "position": 6, "kind": "eq"}),
        json!({"type": "device_insert", "track": 1, "position": 7, "kind": "compressor"}),
        json!({"type": "device_set_key", "track": 1, "device": 7, "source": 2}),
        json!({"type": "rack_group", "track": 1, "first": 6, "last": 6}),
        json!({"type": "device_insert", "track": "master", "position": 1, "kind": "gain"}),
        json!({"type": "device_insert", "track": "master", "position": 2, "kind": "compressor"}),
        json!({"type": "device_set_key", "track": "master", "device": 2, "source": 1}),
        json!({"type": "rack_group", "track": "master", "first": 1, "last": 1}),
        json!({"type": "macro_add", "track": 1, "rack": 1, "name": "A"}),
        json!({"type": "macro_add", "track": "master", "rack": 1, "name": null}),
        json!({"type": "lfo_add", "track": 1, "shape": "sine", "rate": {"hz": 1.0}}),
        json!({"type": "lfo_add", "track": 1, "shape": "sine", "rate": {"beats": 1.0}}),
    ];
    let bare = |target: &Value| {
        let mut target = target.clone();
        target.as_object_mut().expect("a target").remove("track");
        target
    };
    for target in [&cutoff, &band, &send] {
        commands.push(json!({"type": "lfo_set_depth", "track": 1, "lfo": 1, "target": bare(target), "depth": 0.5}));
    }
    commands.extend((1..=4).map(|row| json!({"type": "scene_add", "name": format!("s{row}")})));
    for (track, scene) in [(1, 1), (1, 2), (2, 1), (2, 3)] {
        commands.push(json!({"type": "clip_set", "track": track, "scene": scene, "name": "c"}));
        let notes: Vec<Value> = (0..3)
            .map(|at| json!({"pitch": 60 + at, "start": f64::from(at), "length": 0.5, "velocity": 100}))
            .collect();
        commands.push(json!({"type": "notes_add", "track": track, "scene": scene, "notes": notes}));
    }
    commands.push(json!({"type": "clip_set_audio", "track": 3, "scene": 1, "asset": 2}));
    commands.push(json!({"type": "clip_set_warp_tempo", "track": 3, "scene": 1, "bpm": 120.0}));
    commands.push(line(1, 1, &band));
    commands.push(line(1, 1, &send));
    let mut pan = line(1, 2, &json!({"type": "track_mix", "param": "pan"}));
    pan["points"][0]["value"] = json!(0.25);
    commands.push(pan);
    // 曲の時間の線: マスターの音量と、そのデバイス 1 つめ。
    let gain = param(1, 1, "gain_db");
    for target in [&json!({"type": "track_mix", "param": "volume_db"}), &gain] {
        commands.push(on_master(line(1, 1, target)));
    }
    for (scene, other) in [(1, 2), (2, 1)] {
        commands.push(json!({"type": "clip_set_follow", "track": 1, "scene": scene, "count": 1, "unit": "loops",
            "a": {"type": "clip", "clip": other}, "chance_a": 100, "b": {"type": "nothing"}, "chance_b": 0}));
    }
    for (track, start) in [(1, 0.0), (1, 4.0), (2, 0.0), (3, 0.0)] {
        commands.push(json!({"type": "arrange_add", "track": track, "scene": 1, "start": start, "length": 4.0}));
    }
    let targets = [
        band,
        param(1, 7, "comp_threshold_db"),
        send,
        json!({"type": "clip_launch", "track": 1, "scene": 2}),
        json!({"type": "scene_launch", "scene": 3}),
        json!({"type": "track_mute", "track": 2}),
        json!({"type": "device_param", "track": "master", "device": 1, "param": "gain_db"}),
        json!({"type": "macro", "track": 1, "macro": {"rack": 1, "macro": 1}}),
        json!({"type": "macro", "track": "master", "macro": {"rack": 1, "macro": 1}}),
    ];
    commands.extend((1..).zip(targets).map(
        |(number, target)| json!({"type": "mapping_add", "source": cc(number), "target": target}),
    ));
    let commands: Vec<Command> = commands.into_iter().map(command).collect();
    let mut session = Session::default();
    for command in &commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

/// [`stage`] にあるものに当たりやすい編集。
fn nearby() -> impl Strategy<Value = Command> {
    let nothing = || json!({"type": "nothing"});
    let numbers = (1u8..11, 1u8..11, 1u8..6, 1u8..6, -12i8..7);
    (0usize..51, numbers).prop_map(move |(which, (track, other, scene, row, value))| {
        let own = track.min(3);
        let host = if track > 7 { json!("master") } else { json!(1 + track % 2) };
        let kinds = ["gain", "eq", "compressor", "delay", "scale"];
        command(match which {
            0 | 1 => json!({"type": "track_remove", "track": track}),
            2 => json!({"type": "track_add", "name": "new"}),
            3 => json!({"type": "return_add", "name": "new"}),
            4 => json!({"type": "group_add", "name": "new"}),
            5 | 6 => json!({"type": "send_set", "track": own, "to": other, "level_db": value.min(6)}),
            7 => json!({"type": "track_set_output", "track": own, "group": (value > -6).then_some(6 + other % 4)}),
            8 | 9 => {
                // コンプレッサーのいるところ: 1 の 7 番めと、マスターの 2 番め。
                let (host, device) = if value > 0 { (json!("master"), 2) } else { (json!(1), 7) };
                let source = (row > 1).then_some(2 + other % 3);
                json!({"type": "device_set_key", "track": host, "device": device, "source": source})
            }
            10 => json!({"type": "device_remove", "track": host, "device": other}),
            11 => json!({"type": "device_insert", "track": host, "position": scene + 1, "kind": kinds[usize::from(row) - 1]}),
            12 => json!({"type": "device_move", "track": host, "device": other, "position": scene + 1}),
            13 => json!({"type": "asset_add", "source": source("new", other)}),
            14 => json!({"type": "asset_remove", "asset": 3 + other % 2}),
            15 => json!({"type": "asset_replace", "asset": scene, "source": source("again", other)}),
            16 => json!({"type": "track_set_sample", "track": own, "asset": scene}),
            17 => json!({"type": "clip_set_audio", "track": 3, "scene": scene, "asset": row}),
            18 | 19 => json!({"type": "clip_move", "track": own, "scene": scene, "to_track": 1 + other % 3, "to_scene": row}),
            20 => json!({"type": "clip_clear", "track": own, "scene": scene}),
            21 => json!({"type": "clip_set_follow", "track": own, "scene": scene, "count": 1, "unit": "loops",
                "a": {"type": "clip", "clip": row}, "chance_a": 100, "b": nothing(), "chance_b": 0}),
            22 => json!({"type": "lfo_set_depth", "track": own, "lfo": 1 + row % 2, "depth": 0.25,
                "target": {"type": "device_param", "device": 6, "param": "eq_low_shelf_db"}}),
            23 => json!({"type": "lfo_remove", "track": 1, "lfo": 1 + row % 2}),
            24 => json!({"type": "lfo_add", "track": own, "shape": "sine", "rate": {"hz": 2.0}}),
            25 => json!({"type": "mapping_set_source", "mapping": scene, "source": cc(other)}),
            26 => json!({"type": "mapping_remove", "mapping": scene}),
            27 => {
                let mut band = line(1, 1 + usize::from(row % 2), &param(1, 6, "eq_low_shelf_db"));
                band["points"][0]["value"] = json!(value.min(6));
                band
            },
            28 => json!({"type": "envelope_clear", "track": own, "scene": scene,
                "target": {"type": "send_level", "to": 4}}),
            29 => json!({"type": "clip_set_sound", "track": 3, "scene": 1, "param": "gain_db", "value": value.min(6)}),
            30 => json!({"type": "clip_set_length", "track": own, "scene": scene, "beats": row}),
            31 => json!({"type": "track_set_monitor", "track": 3, "monitor": if value > 0 { "auto" } else { "off" }}),
            32 => json!({"type": "launch_set_empty_slots", "empty_slots": if value > 0 { "stop" } else { "leave" }}),
            33 => json!({"type": "device_set_bypass", "track": host, "device": 1 + other % 7, "bypassed": value > 0}),
            34 => json!({"type": "device_set_param", "track": 1, "device": 5, "param": "gain_db", "value": value.min(6)}),
            35 => json!({"type": "device_set_param", "track": "master", "device": 1, "param": "gain_db", "value": value.min(6)}),
            36 => json!({"type": "note_add", "track": own.min(2), "scene": scene, "pitch": 60 + other, "start": 0.5,
                "length": 0.25, "velocity": 90}),
            37 => json!({"type": "note_remove", "track": own.min(2), "scene": scene, "note": row}),
            38 => json!({"type": "notes_move", "track": own.min(2), "scene": scene, "notes": "all", "beats": 0.0, "pitch": value}),
            39 => json!({"type": "track_set_mix", "track": own, "param": "volume_db", "value": value.min(6)}),
            40 => json!({"type": "master_set_volume", "volume_db": value.min(6)}),
            41 => json!({"type": "track_rename", "track": own, "name": format!("n{other}")}),
            42 => {
                let mut pan = line(usize::from(own), usize::from(scene), &json!({"type": "track_mix", "param": "pan"}));
                pan["points"][0]["value"] = json!(f64::from(value) / 16.0);
                pan
            }
            // 1 つしかないもの (サンプルと、リターンからのセンド)。
            43 => json!({"type": "track_clear_sample", "track": 1}),
            44 => json!({"type": "send_set", "track": 4, "to": 5, "level_db": value.min(6)}),
            45 => json!({"type": "track_set_mute", "track": own, "muted": value > 0}),
            47 | 48 => {
                let target = if row > 3 { json!({"type": "track_mix", "param": "volume_db"}) } else { param(1, scene.into(), "gain_db") };
                let mut line = on_master(line(1, 1, &target));
                line["points"][0]["value"] = json!(value.min(6));
                line
            }
            49 => json!({"type": "envelope_clear", "track": "master", "scene": "song",
                "target": {"type": "track_mix", "param": "volume_db"}}),
            _ => json!({"type": "scene_add", "name": "new"}),
        })
    })
}

pub(crate) fn commands() -> impl Strategy<Value = Vec<Command>> {
    let one = prop_oneof![
        8 => nearby().boxed(),
        3 => strategies::edit().boxed(),
        1 => strategies::relocation().boxed(),
        1 => strategies::scenery().boxed(),
        1 => strategies::track_places().boxed(),
        1 => strategies::arrangement().boxed(),
        1 => strategies::routing().boxed(),
        1 => strategies::chain_edit().boxed(),
        1 => strategies::racking().boxed(),
        1 => strategies::several_notes().boxed(),
    ];
    prop::collection::vec(one, 2..40)
}

/// [`stage`] に、ノートも線の点も多いクリップを足したもの (2 の 2 行め)。
fn large_stage() -> Session {
    let mut session = stage();
    let notes: Vec<Value> = (0..600)
        .map(|at| json!({"pitch": 60, "start": f64::from(at) / 200.0, "length": 0.1, "velocity": 100}))
        .collect();
    let points: Vec<Value> = (0..600)
        .map(|at| json!({"beat": f64::from(at) / 200.0, "value": 0.5, "shape": "linear"}))
        .collect();
    for own in [
        json!({"type": "clip_set", "track": 2, "scene": 2, "name": "large"}),
        json!({"type": "notes_add", "track": 2, "scene": 2, "notes": notes}),
        json!({"type": "envelope_set", "track": 2, "scene": 2, "target": {"type": "track_mix", "param": "pan"},
            "points": points}),
    ] {
        session.dispatch(&command(own)).expect("a large clip");
    }
    session
}

/// 大きなクリップを別々のところへ写し、それぞれの中を 1 度だけ減らす・書き換える (`notes_clear` は、クリップの入れ替え 1 つなので、
/// もとから 2 度めに数えられ、ほかの穴を隠す)。ときどき、ほかの編集も。
fn cutting() -> impl Strategy<Value = Vec<Command>> {
    let places = [(1, 1), (1, 2), (1, 3), (1, 4), (2, 1), (2, 3), (2, 4)];
    let places = prop::sample::subsequence(places.to_vec(), 1..=7);
    let cuts = prop::collection::vec((0u8..5, 0u8..8), 7);
    let others = prop::collection::vec(nearby(), 0..3);
    (places, cuts, prop_oneof![3 => Just(Vec::new()).boxed(), 1 => others.boxed()]).prop_map(|(places, cuts, others)| {
        let pan = json!({"type": "track_mix", "param": "pan"});
        let pairs = places.into_iter().zip(cuts).flat_map(|((track, scene), (which, value))| {
            let copy = json!({"type": "clip_copy", "track": 2, "scene": 2, "to_track": track, "to_scene": scene});
            let cut = match which {
                0..=2 => json!({"type": "clip_set_length", "track": track, "scene": scene, "beats": 0.125 * f64::from(value + 1)}),
                3 => json!({"type": "envelope_clear", "track": track, "scene": scene, "target": pan}),
                _ => {
                    let mut line = line(track, scene, &pan);
                    line["points"][0]["value"] = json!(f64::from(value) / 16.0);
                    line
                }
            };
            [command(copy), command(cut)]
        });
        pairs.chain(others).collect()
    })
}

fn json_of(session: &Session) -> Value {
    serde_json::to_value(session).expect("json")
}

/// `project` にある中身の大きさと、変わりうるものの数。`same` のクリップの中身は数えない。
fn extent(project: &Project, same: &BTreeSet<ClipId>) -> (usize, usize) {
    let mut project = project.clone();
    for track in &mut project.tracks {
        let slots = track.clips.iter_mut().flatten();
        let song = track.song.iter_mut().map(|own| &mut own.clip);
        for clip in slots.chain(song).filter(|own| same.contains(&own.id)) {
            clip.envelopes.clear();
            clip.content = ClipContent::Notes(Vec::new().into());
        }
    }
    let rig = |devices: &[Device]| {
        let params = devices.iter().map(|own| own.kind().params().len());
        // デバイス 1 つにつき: 足すか消す、動かす、バイパス、サンプルと鍵を外す・付ける。
        1 + params.sum::<usize>() + 7 * devices.len()
    };
    let clip = |own: &Clip| 6 + own.notes().len() + own.envelopes.len();
    let track = |own: &Track| {
        let clips = own.every_clip().map(clip).sum::<usize>();
        // 名前、音量とパン、切り替え 3 つ、モニター、出力を外す・付ける、曲。
        11 + own.sends.len() + 2 * own.lfos.len() + clips + rig(&own.devices)
    };
    let tracks = project.tracks.iter();
    // シーン 1 つにつき: 足すか消すか動かす、名前。
    let things = 4
        + 2 * project.scenes.len()
        + project.assets.len()
        + project.mappings.len()
        + rig(&project.master.devices)
        + tracks.map(track).sum::<usize>();
    let tracks = project.tracks.iter().map(|own| Change::TrackAdded {
        track: 1,
        value: Box::new(own.clone()),
    });
    let assets = project.assets.iter().map(|own| Change::AssetAdded {
        asset: 1,
        value: Box::new(own.clone()),
    });
    let mappings = project.mappings.iter().map(|own| Change::MappingAdded {
        mapping: 1,
        value: Box::new(own.clone()),
    });
    let scenes = project.scenes.iter().map(|own| Change::SceneAdded {
        scene: 1,
        value: own.clone(),
    });
    let racks = Change::Racks {
        track_id: Host::Master,
        before: Vec::new(),
        after: project.master.racks.clone(),
    };
    let all = tracks.chain(assets).chain(mappings).chain(scenes);
    let contents = all.chain([racks]).map(|own| own.bytes()).sum();
    (things, contents)
}

/// 1 段の大きさの上限。前と後のものだけで決まる: 途中に何があったかも、コマンドの数も、入らない。前も後も同じクリップの中身は、値の変わらない
/// 書き換え 1 回ずつのぶんだけ。曲の上で、同じトラックの中を動いただけのクリップも同じ。
fn bound(before: &Project, after: &Project) -> usize {
    let old: BTreeMap<ClipId, _> = places(before)
        .map(|(own, at)| (own.id, (own, at)))
        .collect();
    let stays = |was: Spot, at: Spot| match (was, at) {
        (Spot::Song(from, .., stem), Spot::Song(to, .., other)) => (from, stem) == (to, other),
        _ => was == at,
    };
    let same = places(after).filter(|(own, at)| {
        let old = old.get(&own.id);
        old.is_some_and(|(was, from)| was == own && stays(*from, *at))
    });
    let same: BTreeMap<ClipId, &Clip> = same.map(|(own, _)| (own.id, own)).collect();
    let idle = same
        .values()
        .map(|own| own.notes().len() + own.envelopes.len());
    let idle: usize = idle.sum();
    let same: BTreeSet<ClipId> = same.into_keys().collect();
    let ((things, contents), (later_things, later)) = (extent(before, &same), extent(after, &same));
    (things + later_things + idle) * size_of::<Change>() + contents + later
}

/// 直前の段の変更。
fn last_step(session: &Session) -> Vec<Value> {
    let json = json_of(session);
    let steps = json["history"]["undo"].as_array().expect("steps");
    let step = steps.last().expect("a step");
    step["changes"].as_array().expect("changes").clone()
}

/// `commands` のうち通るものを、1 つずつと、まとめてとで実行し、比べる。作り直した段なら、その変更を返す (並べたままの段なら、空)。
fn compare(start: &Session, commands: Vec<Command>) -> Result<Vec<Value>, TestCaseError> {
    let mut one_by_one = start.clone();
    let mut raw: Vec<Change> = Vec::new();
    let mut passed = Vec::new();
    for command in commands {
        let depth = one_by_one.undo_depth();
        if one_by_one.dispatch(&command).is_ok() {
            if one_by_one.undo_depth() > depth {
                let changes = last_step(&one_by_one).into_iter();
                raw.extend(changes.map(|own| from_value(own).expect("a change")));
            }
            passed.push(command);
        }
    }
    let commands = passed;
    if commands.is_empty() {
        return Ok(Vec::new());
    }
    let mut session = start.clone();
    session
        .transact(&commands, None, None)
        .expect("each one passed");
    prop_assert_eq!(session.unjoined_steps(), 0, "{:?}", commands);
    prop_assert_eq!(session.project(), one_by_one.project());
    prop_assert_eq!(
        &json_of(&session)["next_id"],
        &json_of(&one_by_one)["next_id"]
    );
    if session.project() == start.project() {
        prop_assert_eq!(session.position(), start.position());
        prop_assert_eq!(session.history_bytes(), start.history_bytes());
        return Ok(Vec::new());
    }
    prop_assert_eq!(session.undo_depth(), start.undo_depth() + 1);
    let step = session.history_bytes() - start.history_bytes();
    let most = bound(start.project(), session.project());
    prop_assert!(
        step <= most,
        "{} bytes, at most {}: {:?}",
        step,
        most,
        commands
    );
    // 開いたものも、開いたままのものも、同じ状態を端から端まで通る。途中の段は、1 つずつのものと同じ。
    let text = serde_json::to_string(&session).expect("json");
    let read: Session = serde_json::from_str(&text).expect("read");
    prop_assert!(
        read.validate_history().is_ok(),
        "{:?}: {:?}",
        commands,
        read.validate_history()
    );
    for mut session in [session.clone(), read] {
        let end = serde_json::to_string(session.project()).expect("json");
        for _ in 0..2 {
            session.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(session.project(), start.project());
            session.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(
                serde_json::to_string(session.project()).expect("json"),
                end.as_str()
            );
        }
        while session.dispatch(&Command::Undo).is_ok() {}
        while session.dispatch(&Command::Redo).is_ok() {}
        prop_assert_eq!(serde_json::to_string(session.project()).expect("json"), end);
    }
    if !tangled(&raw) {
        return Ok(Vec::new());
    }
    Ok(last_step(&session))
}

/// 変更の種類と向き: `+` は現れる、`-` は消える、`=` は変わる。マスターのものは別に数える。
fn arm(change: &Value) -> String {
    let own = |key: &str| change.get(key).is_some_and(|own| !own.is_null());
    let name = change["type"].as_str().expect("a type");
    let way = match (name, own("before"), own("after")) {
        ("song", ..) => {
            let empty = |key: &str| change[key].as_array().is_none_or(Vec::is_empty);
            if empty("removed") {
                "+"
            } else {
                "-"
            }
        }
        (_, true, false) => "-",
        (_, false, true) => "+",
        (_, true, true) => "=",
        (_, false, false) => "",
    };
    let named = |side: &str| change[side].to_string().contains("\"clip\"");
    let way = match name {
        "clip_launch" if named("before") && !named("after") => " forgets a clip",
        "clip_launch" if named("after") => " names a clip",
        _ => way,
    };
    let host = change.get("track_id").or(change.get("track"));
    let master = if host == Some(&json!("master")) {
        " on the master"
    } else {
        ""
    };
    format!("{name}{way}{master}")
}

/// 順番を間違えると通らない組み合わせが、1 つの段の中で起きたか。
fn together(step: &[Value]) -> [(&'static str, bool); 10] {
    let arms: BTreeSet<String> = step.iter().map(arm).collect();
    let has = |name: &str| arms.iter().any(|own| own.starts_with(name));
    let of = |name: &'static str| step.iter().filter(move |own| own["type"] == name);
    let clips = |side: &str| -> BTreeSet<u64> {
        let slots = of("slot").filter_map(|own| {
            own[side]["clip"]["id"]
                .as_u64()
                .or(own[side]["id"].as_u64())
        });
        slots.collect()
    };
    let (gone, new) = (clips("before"), clips("after"));
    [
        (
            "tracks go and come",
            has("track_added") && has("track_removed"),
        ),
        (
            "a key goes with its track",
            has("key-") && has("track_removed"),
        ),
        (
            "a send goes with its return",
            has("send-") && has("track_removed"),
        ),
        (
            "a device goes, and its rack changes",
            has("device_removed") && has("racks="),
        ),
        (
            "a device goes, and an LFO lets go",
            has("device_removed") && has("lfo="),
        ),
        (
            "a device goes, and a line with it",
            has("device_removed") && has("envelope-"),
        ),
        (
            "a mapping goes with a device or a track",
            has("mapping_removed") && (has("device_removed") || has("track_removed")),
        ),
        (
            "a mapping goes with its macro",
            of("mapping_removed").any(|own| own["value"]["target"]["type"] == "macro")
                && has("racks="),
        ),
        (
            "a clip is put somewhere else",
            gone.intersection(&new).next().is_some(),
        ),
        ("slots and the song change", has("slot") && has("song")),
    ]
}

/// [`Walk`] のどの腕も、すべてが揃った曲への、いつも同じ乱数の段の中で通る。1 度も通らない腕は、試していないのと同じ。
#[test]
fn every_arm_of_the_walk_is_taken_and_leads_to_the_same_states() {
    let arms = [
        "tempo=",
        "transport=",
        "launch=",
        "master_volume=",
        "track_added",
        "track_removed",
        "track_name=",
        "device_added",
        "device_added on the master",
        "device_removed",
        "device_removed on the master",
        "device_moved",
        "device_bypass=",
        "param=",
        "param= on the master",
        "sample-",
        "sample+",
        "key-",
        "key+",
        "key- on the master",
        "key+ on the master",
        "racks=",
        "racks= on the master",
        "output-",
        "output+",
        "send-",
        "send+",
        "send=",
        "strip_value=",
        "strip_switch=",
        "strip_monitor=",
        "scene_added",
        "scene_removed",
        "track_moved",
        "scene_moved",
        "scene_name=",
        "slot-",
        "slot+",
        "song-",
        "song+",
        "song_moved",
        "clip_length=",
        "clip_audio=",
        "clip_launch forgets",
        "clip_launch names",
        "envelope-",
        "envelope+",
        "envelope=",
        "song_line on the master",
        "note_added",
        "note_removed",
        "note=",
        "asset_added",
        "asset_removed",
        "asset_replaced=",
        "mapping_added",
        "mapping_removed",
        "lfo-",
        "lfo+",
        "lfo=",
    ];
    let start = stage();
    let mut runner = TestRunner::new_with_rng(
        Config {
            failure_persistence: None,
            ..Config::with_cases(2000)
        },
        TestRng::deterministic_rng(RngAlgorithm::ChaCha),
    );
    let taken = std::cell::RefCell::new(BTreeMap::<String, usize>::new());
    let met = std::cell::RefCell::new(BTreeMap::<&str, usize>::new());
    let done = runner.run(&commands(), |commands| {
        let step = compare(&start, commands)?;
        for (own, here) in together(&step) {
            *met.borrow_mut().entry(own).or_insert(0) += usize::from(here);
        }
        let mut taken = taken.borrow_mut();
        for own in step.iter().map(arm).collect::<BTreeSet<_>>() {
            *taken.entry(own).or_default() += 1;
        }
        Ok(())
    });
    done.unwrap_or_else(|error| panic!("{error}"));
    let taken = taken.into_inner();
    println!("{taken:#?}\n{:#?}", met.borrow());
    for (own, count) in met.into_inner() {
        assert!(count >= 5, "{own}: {count}");
    }
    for own in arms {
        let count: usize = taken
            .iter()
            .filter(|(name, _)| name.starts_with(own))
            .map(|(_, count)| count)
            .sum();
        assert!(count >= 5, "{own}: {count}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// いつも同じ乱数のもの (上) のほかに、毎回違うものも。
    #[test]
    fn a_step_is_the_difference_and_leads_to_the_same_states(commands in commands()) {
        compare(&stage(), commands)?;
    }

    /// 大きなクリップのある曲でも: 写したものの中を減らしたり書き換えたりしても、写したときの中身は残らない。
    #[test]
    fn what_came_whole_and_was_cut_down_is_not_kept(commands in cutting()) {
        compare(&large_stage(), commands)?;
    }

    /// 段の途中で違いにしても、途中で失敗しても、同じところに着き、同じところへ戻る。溜める大きさは、残りの 2 倍か境まで
    /// (最後のコマンドのぶんは、当ててから数える)。
    #[test]
    fn a_long_batch_is_joined_on_the_way(commands in commands(), limit in 0usize..20_000) {
        let start = stage();
        let mut project = start.project().clone();
        let mut ids = IdAllocator::after(Some(100_000));
        let mut pending = Pending::new(limit);
        for command in &commands {
            let Route::Edit(edit) = command.route() else { continue };
            let Ok(planned) = project.plan(edit, &mut ids) else { continue };
            if apply_all(&planned, &mut project, Direction::Forward).is_err() {
                continue;
            }
            pending.add(planned, &project);
            let held: usize = pending.changes().iter().map(Change::bytes).sum();
            prop_assert_eq!(pending.bytes, held);
            prop_assert!(held <= limit.max(2 * bound(start.project(), &project)), "{} bytes", held);
            // ここで失敗したら。
            let mut back = project.clone();
            apply_all(pending.changes(), &mut back, Direction::Back).expect("back");
            prop_assert_eq!(&back, start.project());
        }
        let (changes, unjoined) = pending.close(&project, true);
        prop_assert_eq!(unjoined, 0);
        let mut again = start.project().clone();
        apply_all(&changes, &mut again, Direction::Forward).expect("forward");
        prop_assert_eq!(&again, &project);
    }
}

/// 違いを作れなければ、もとの並びを残して、数える。ここでは、当てていない変更を渡して起こす。
#[test]
fn a_step_that_cannot_be_joined_is_kept_and_counted() {
    let session = stage();
    let tempo = |before: f64, after: f64| Change::Tempo { before, after };
    let wrong = vec![tempo(1.0, 2.0), tempo(2.0, 3.0)];
    let mut pending = Pending::new(usize::MAX);
    pending.add(wrong.clone(), session.project());
    assert_eq!(pending.close(session.project(), true), (wrong, 1));
}

/// 段に残るのは、何かを変える変更だけ。1 つも残らなければ、段にならない。
#[test]
fn a_step_keeps_only_what_changes_something() {
    let mut session = stage();
    let rename = |track: usize| Command::TrackRename {
        track: track.into(),
        name: "same".to_owned(),
    };
    session.dispatch(&rename(1)).expect("rename");
    session
        .transact(&[rename(1), rename(2)], None, None)
        .expect("batch");
    let step = last_step(&session);
    assert_eq!(step.len(), 1);
    assert_eq!(step[0]["track"], 2);
    let depth = session.undo_depth();
    session
        .transact(&[rename(1), rename(1)], None, None)
        .expect("batch");
    assert_eq!(session.undo_depth(), depth);
}

/// 乱数がめったに作らない順番。どれも、逆の順に当てると、途中の状態が断られる。
#[test]
fn the_orders_that_random_batches_seldom_need_are_right_too() {
    let moved = |note: usize, start: f64| json!({"type": "note_move", "track": 2, "scene": 1, "note": note, "pitch": 70, "start": start});
    let length =
        |beats: f64| json!({"type": "clip_set_length", "track": 2, "scene": 1, "beats": beats});
    let batches = [
        // 前にいる新しいトラックが、後ろの新しいグループとリターンを指す。
        vec![
            json!({"type": "track_add", "name": "new"}),
            json!({"type": "group_add", "name": "new"}),
            json!({"type": "return_add", "name": "new"}),
            json!({"type": "track_set_output", "track": 8, "group": 9}),
            json!({"type": "send_set", "track": 8, "to": 10, "level_db": -3.0}),
            json!({"type": "track_rename", "track": 8, "name": "once"}),
            json!({"type": "track_rename", "track": 8, "name": "twice"}),
        ],
        // 縮めるのは、はみ出すノートが戻ってから。延ばすのは、はみ出すノートが動く前。
        vec![moved(3, 1.5), moved(3, 0.5), length(2.0)],
        vec![length(16.0), moved(3, 9.0), moved(3, 12.0)],
    ];
    for batch in batches {
        let count = batch.len();
        let commands: Vec<Command> = batch.into_iter().map(command).collect();
        let mut each = stage();
        assert_eq!(
            commands
                .iter()
                .filter(|own| each.dispatch(own).is_ok())
                .count(),
            count
        );
        let step = compare(&stage(), commands).expect("the same states");
        assert_ne!(step, Vec::<Value>::new());
    }
}

/// この段で来たクリップやシーンは、途中で行がずれても、直し終えた姿だけを持つ。番号は、そのたびに別の行を指す。
#[test]
fn what_came_and_was_cut_is_kept_as_it_ends_wherever_its_row_went() {
    let copy = json!({"type": "clip_copy", "track": 2, "scene": 2, "to_track": 1, "to_scene": 3});
    let cut =
        |scene: usize| json!({"type": "clip_set_length", "track": 1, "scene": scene, "beats": 0.5});
    let up = json!({"type": "scene_move", "scene": 3, "position": 1});
    let between = json!({"type": "scene_insert", "position": 2, "name": "new"});
    let named = json!({"type": "scene_rename", "scene": 2, "name": "bridge"});
    for (batch, kinds) in [
        (vec![copy.clone(), up, cut(1)], vec!["scene_moved", "slot"]),
        (
            vec![copy, between.clone(), cut(4)],
            vec!["scene_added", "slot"],
        ),
        (vec![between, named], vec!["scene_added"]),
    ] {
        let mut session = large_stage();
        let commands: Vec<Command> = batch.into_iter().map(command).collect();
        session.transact(&commands, None, None).expect("batch");
        let step = last_step(&session);
        let own: Vec<&str> = step.iter().filter_map(|own| own["type"].as_str()).collect();
        assert_eq!(own, kinds);
        compare(&large_stage(), commands).expect("the same states");
    }
}

/// 新しいトラックの中を直した段が持つのは、直し終えたトラック 1 つ。
#[test]
fn a_new_track_is_kept_as_it_ends() {
    let batch = [
        json!({"type": "track_add", "name": "new"}),
        json!({"type": "device_remove", "track": 8, "device": 2}),
        json!({"type": "track_set_mix", "track": 8, "param": "pan", "value": 0.5}),
    ];
    let step = compare(&stage(), batch.map(command).to_vec()).expect("the same states");
    let kinds: Vec<&Value> = step.iter().map(|own| &own["type"]).collect();
    assert_eq!(kinds, ["track_added"]);
}

/// ほとんどのノートが変わったクリップは、1 つずつ書くより小さいので、丸ごと置き直す。1 つだけなら、その 1 つ。
#[test]
fn a_clip_is_edited_or_replaced_whichever_is_smaller() {
    let mut start = stage();
    let notes: Vec<Value> = (0..500)
        .map(|at| json!({"pitch": 60, "start": f64::from(at % 16) / 8.0, "length": 0.1, "velocity": 100}))
        .collect();
    let add = json!({"type": "notes_add", "track": 2, "scene": 1, "notes": notes});
    start.dispatch(&command(add)).expect("notes");
    let kinds = |notes: Value| -> BTreeSet<String> {
        let shift = json!({"type": "notes_move", "track": 2, "scene": 1, "notes": notes, "beats": 0.0, "pitch": 1});
        let step = compare(&start, vec![command(shift); 2]).expect("the same states");
        step.iter()
            .map(|own| own["type"].as_str().expect("a type").to_owned())
            .collect()
    };
    assert_eq!(kinds(json!("all")), BTreeSet::from(["slot".to_owned()]));
    let one = start.project().tracks[1].clips[0]
        .as_ref()
        .expect("a clip")
        .notes()[0]
        .id;
    assert_eq!(
        kinds(json!([{"id": one}])),
        BTreeSet::from(["note".to_owned()])
    );
}

/// 実行の途中に溜めるのも、境か、残りの 2 倍まで: コマンドの数では増えない。
#[test]
fn a_long_batch_never_holds_what_has_already_gone() {
    let mut project = stage().project().clone();
    let mut ids = IdAllocator::after(Some(100_000));
    let limit = 10_000;
    let mut pending = Pending::new(limit);
    let copy = json!({"type": "clip_copy", "track": 1, "scene": 1, "to_track": 2, "to_scene": 4});
    let clear = json!({"type": "clip_clear", "track": 2, "scene": 4});
    let pair = [copy, clear].map(command);
    let mut passed = 0;
    for command in pair.iter().cycle().take(400) {
        let Route::Edit(edit) = command.route() else {
            panic!("an edit")
        };
        let planned = project.plan(edit, &mut ids).expect("plan");
        passed += planned.iter().map(Change::bytes).sum::<usize>();
        apply_all(&planned, &mut project, Direction::Forward).expect("apply");
        pending.add(planned, &project);
        assert!(pending.bytes <= limit, "{} bytes", pending.bytes);
    }
    assert!(passed > 10 * limit, "{passed} bytes went by");
    assert_eq!(pending.close(&project, true), (Vec::new(), 0));
}
