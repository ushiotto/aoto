//! ラックのあるプロジェクトファイルの形 (#40)。

#![cfg(test)]

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use aoto_core::strategies::{rack_turn, RackSeed};
use aoto_core::{
    check_racks, Command, DeviceKind, Host, HostRef, Project, Session, MAX_CHAIN_NAME_BYTES,
    MAX_EFFECTS_PER_TRACK, MAX_TRACKS,
};
use aoto_file::format::{decode, encode, CURRENT_VERSION};
use aoto_file::validation::validate;
use proptest::prelude::*;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

fn sample() -> Session {
    let session = decode(&fixture("v28-racks.aoto")).expect("open");
    validate(&session).expect("valid");
    session
}

fn json_of(session: &Session) -> Value {
    serde_json::from_str(&encode(session).expect("encode")).expect("json")
}

/// 開くときの検査をすべて通るか。だめなら、その文。
fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

fn count(project: &Project) -> usize {
    project.racks().map(|(_, racks)| racks.len()).sum()
}

/// 履歴のない、`file` の写し。
fn without_history(file: &Value) -> Value {
    let mut bare = file.clone();
    for side in ["undo", "redo"] {
        bare["payload"]["history"][side] = json!([]);
    }
    bare
}

/// 履歴で通るすべての状態の、すべての表を見る。
fn assert_every_state_fits(mut session: Session) {
    let fits = |session: &Session| {
        let project = session.project();
        for ((_, devices), (host, racks)) in project.chains().zip(project.racks()) {
            assert_eq!(check_racks(devices, racks), Ok(()), "{host:?}");
        }
    };
    fits(&session);
    for command in [Command::Undo, Command::Redo] {
        while session.dispatch(&command).is_ok() {
            fits(&session);
        }
    }
}

/// 前の版のファイルは、番号のほかは変わらず、ラックなしで開く。
#[test]
fn a_version_27_file_only_changes_its_number_and_has_no_rack() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        let Some(rest) = name.strip_prefix("v27-") else {
            continue;
        };
        let old = fixture(&name);
        let session = decode(&old).expect("27");
        assert_eq!(count(session.project()), 0);
        let numbered = |version: u64| {
            let to = format!("\"version\":{version}");
            old.trim_end().replacen("\"version\":27", &to, 1)
        };
        let saved = common::without_fm(&encode(&session).expect("save"));
        assert_eq!(saved.trim_end(), numbered(CURRENT_VERSION), "{name}");
        let new = fixture(&format!("v28-{rest}"));
        assert_eq!(numbered(28), new.trim_end(), "{name}");
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}

#[test]
fn the_sample_holds_racks_in_the_project_and_on_both_sides_of_the_history() {
    let session = sample();
    let project = session.project();
    assert_eq!(project.tracks[0].racks.len(), 1);
    assert_eq!(project.master.racks.len(), 1);
    let file = json_of(&session);
    for side in ["undo", "redo"] {
        let side = file["payload"]["history"][side].to_string();
        assert!(side.contains("\"type\":\"racks\""), "{side}");
    }
    assert_every_state_fits(session);
}

/// 版 27 と名乗るファイルにラックがあれば断る: いまの状態だけ、Undo だけ、Redo だけのどれでも、トラックでもマスターでも。
#[test]
fn a_version_27_file_with_a_rack_is_refused_wherever_the_rack_is() {
    let refused = |mut file: Value| {
        assert!(file.to_string().contains("\"racks\""));
        file["version"] = json!(27);
        let error = opens(&file).expect_err("版 27 にはない形");
        assert!(error.contains("has a rack"), "{error}");
    };
    let bare = without_history(&json_of(&sample()));
    let drop_racks = |host: &mut Value| {
        host.as_object_mut().expect("object").remove("racks");
    };
    let mut on_the_master = bare.clone();
    drop_racks(&mut on_the_master["payload"]["project"]["tracks"][0]);
    refused(on_the_master);
    let mut on_a_track = bare;
    drop_racks(&mut on_a_track["payload"]["project"]["master"]);
    refused(on_a_track);

    // Redo だけ。
    let mut session = sample();
    while session.dispatch(&Command::Undo).is_ok() {}
    assert_eq!(count(session.project()), 0);
    refused(json_of(&session));
    // Undo だけ: どのラックも、最後のデバイスと一緒に消えたあと。
    let mut session = sample();
    for host in [HostRef::from(1), Host::Master] {
        let effects = |session: &Session| match host {
            Host::Master => session.project().master.racks.len(),
            Host::Track(_) => session.project().tracks[0].racks.len(),
        };
        while effects(&session) > 0 {
            let device = if host == Host::Master { 1 } else { 3 };
            let command = Command::DeviceRemove {
                track: host,
                device: device.into(),
            };
            session.dispatch(&command).expect("remove");
        }
    }
    let file = json_of(&session);
    assert_eq!(file["payload"]["history"]["redo"], json!([]));
    assert!(!file["payload"]["project"].to_string().contains("\"racks\""));
    refused(file);
    // 消えたトラックの中だけ。
    let mut session = opens(&without_history(&json_of(&sample()))).expect("open");
    let command = Command::TrackRemove { track: 1.into() };
    session.dispatch(&command).expect("remove");
    let mut file = json_of(&session);
    drop_racks(&mut file["payload"]["project"]["master"]);
    refused(file);
}

type Damage = fn(&mut Value);

/// 表 1 つの壊し方。元は、トラックのラック 1 つで、はじめのチェーンにデバイスが 2 つ。
const DAMAGES: [(&str, Damage); 16] = [
    ("twice", |racks| {
        let first = racks[0]["chains"][0]["devices"][0].clone();
        racks[0]["chains"][2]["devices"] = json!([first]);
    }),
    ("order", |racks| {
        let own = racks[0]["chains"][0]["devices"].as_array_mut();
        own.expect("devices").reverse();
    }),
    ("nobody", |racks| {
        racks[0]["chains"][0]["devices"][0] = json!(9_999);
    }),
    ("the instrument", |racks| {
        racks[0]["chains"][0]["devices"] = json!([2]);
    }),
    ("empty", |racks| {
        racks[0]["chains"][0]["devices"] = json!([]);
    }),
    ("no chain", |racks| racks[0]["chains"] = json!([])),
    ("too loud", |racks| {
        racks[0]["chains"][1]["gain_db"] = json!(6.1);
    }),
    ("too quiet", |racks| {
        racks[0]["chains"][1]["gain_db"] = json!(-70.1);
    }),
    ("infinite", |racks| {
        racks[0]["chains"][1]["gain_db"] = json!(1e300);
    }),
    ("a long name", |racks| {
        racks[0]["chains"][1]["name"] = json!("x".repeat(MAX_CHAIN_NAME_BYTES + 1));
    }),
    ("five chains", |racks| {
        let chains = racks[0]["chains"].as_array_mut().expect("chains");
        for id in [900, 901] {
            let mut more = chains[2].clone();
            more["id"] = json!(id);
            chains.push(more);
        }
    }),
    ("five racks", |racks| {
        let own = racks[0].clone();
        *racks = json!([own, own, own, own, own]);
    }),
    ("the id of a device", |racks| racks[0]["id"] = json!(3)),
    ("the same id", |racks| {
        racks[0]["chains"][1]["id"] = racks[0]["id"].clone();
    }),
    ("not given out yet", |racks| {
        racks[0]["chains"][1]["id"] = json!(99_999);
    }),
    ("an unknown field", |racks| {
        racks[0]["bypassed"] = json!(false);
    }),
];

/// `next_id` を、壊した表の ID がすべて配り済みになるところまで進めたもの。
fn roomy(mut file: Value) -> Value {
    file["payload"]["next_id"] = json!(10_000);
    file
}

#[test]
fn a_damaged_table_is_refused_in_the_project() {
    let file = roomy(without_history(&json_of(&sample())));
    opens(&file).expect("the sample itself");
    for (name, damage) in DAMAGES {
        let mut broken = file.clone();
        damage(&mut broken["payload"]["project"]["tracks"][0]["racks"]);
        assert!(opens(&broken).is_err(), "{name}");
    }
    let mut empty = file;
    empty["payload"]["project"]["master"]["racks"] = json!([]);
    let error = opens(&empty).expect_err("空の表は、書かない");
    assert!(error.contains("/project/master/racks"), "{error}");
}

/// ラックを置く段 1 つだけの履歴。`undone` なら、取り消してある。
fn one_step(undone: bool) -> Value {
    let mut session = opens(&without_history(&json_of(&sample()))).expect("open");
    let command = Command::TrackAdd {
        name: "B".to_owned(),
    };
    session.dispatch(&command).expect("track");
    session = opens(&without_history(&json_of(&session))).expect("open");
    let seed = RackSeed::of(1, 0, &[2, 0, 0]);
    seed.place(&mut session).expect("rack");
    if undone {
        session.dispatch(&Command::Undo).expect("undo");
    }
    roomy(json_of(&session))
}

/// 履歴の中の表も、同じ検査を通る: Undo の側では、いまの状態も同じに壊してある (だから、段の後の姿だけは合っている)。
#[test]
fn a_damaged_table_is_refused_on_both_sides_of_the_history() {
    for (name, damage) in DAMAGES {
        let mut redo = one_step(true);
        opens(&redo).expect("a whole step");
        damage(&mut redo["payload"]["history"]["redo"][0]["changes"][0]["after"]);
        assert!(opens(&redo).is_err(), "redo: {name}");

        let mut undo = one_step(false);
        opens(&undo).expect("a whole step");
        damage(&mut undo["payload"]["history"]["undo"][0]["changes"][0]["after"]);
        damage(&mut undo["payload"]["project"]["tracks"][1]["racks"]);
        assert!(opens(&undo).is_err(), "undo: {name}");
    }
}

/// 変更が覚えている前の表は、その時点の表とビットまで同じでなければならない。
#[test]
fn a_step_that_remembers_other_racks_is_refused() {
    let mut file = one_step(true);
    let after = file["payload"]["history"]["redo"][0]["changes"][0]["after"].clone();
    file["payload"]["history"]["redo"][0]["changes"][0]["before"] = after;
    let error = opens(&file).expect_err("no rack was there");
    assert!(error.contains("not the ones that were recorded"), "{error}");
}

/// 並びだけ・表だけが変わる段は、段の終わりで食い違う。途中が食い違うだけの段 (デバイスを抜く) は、開ける。
#[test]
fn a_step_that_leaves_the_table_behind_is_refused() {
    let base = || opens(&without_history(&json_of(&sample()))).expect("open");
    // 抜く段から、抜く変更だけを除いたものは、開ける: 表から出たデバイスが、ラックの外に残るだけ。
    let edits: [(&str, Command, &[usize]); 2] = [
        (
            "removed",
            Command::DeviceRemove {
                track: 1.into(),
                device: 3.into(),
            },
            &[1],
        ),
        (
            "moved",
            Command::DeviceMove {
                track: 1.into(),
                device: 3.into(),
                position: 4,
                chain: None,
            },
            &[0, 1],
        ),
    ];
    for (name, command, needed) in edits {
        let mut session = base();
        session.dispatch(&command).expect("edit");
        session.dispatch(&Command::Undo).expect("undo");
        let file = json_of(&session);
        opens(&file).expect(name);
        let step = &file["payload"]["history"]["redo"][0]["changes"];
        assert_eq!(step.as_array().expect("changes").len(), 2, "{name}");
        for at in needed {
            let mut broken = file.clone();
            let step = &mut broken["payload"]["history"]["redo"][0]["changes"];
            step.as_array_mut().expect("changes").remove(*at);
            let error = opens(&broken).map(drop).expect_err(name);
            assert!(error.contains("rack"), "{name} {at}: {error}");
        }
    }
}

/// 鍵は、ラックの中のコンプレッサーに、履歴を通っても付かない。
#[test]
fn a_step_that_gives_a_key_to_a_device_in_a_rack_is_refused() {
    let mut session = Session::default();
    for name in ["A", "B"] {
        let name = name.to_owned();
        session
            .dispatch(&Command::TrackAdd { name })
            .expect("track");
    }
    let insert = Command::DeviceInsert {
        track: 1.into(),
        position: 6,
        kind: DeviceKind::Compressor,
        chain: None,
    };
    session.dispatch(&insert).expect("insert");
    let seed = RackSeed::of(0, 4, &[1]);
    seed.place(&mut session).expect("rack");
    session.dispatch(&Command::Undo).expect("undo");
    let mut file = json_of(&session);
    let place = file["payload"]["history"]["redo"][0].clone();
    let project = &file["payload"]["project"]["tracks"];
    let key = json!({ "type": "key", "track_id": project[0]["id"],
        "device_id": project[0]["devices"][5]["id"], "before": null, "after": project[1]["id"] });
    let next = file["payload"]["history"]["next_position"].clone();
    // Redo は、最後のものが先。ラックを置いたあとで、鍵を付ける。
    let later = json!({ "position": next, "changes": [key] });
    file["payload"]["history"]["next_position"] = json!(next.as_u64().expect("a number") + 1);
    file["payload"]["history"]["redo"] = json!([later, place]);
    let error = opens(&file).expect_err("a key in a rack");
    assert!(error.contains("cannot have a key"), "{error}");
    // 段の順だけの違い: ラックがなければ、同じ鍵を付けられる。
    file["payload"]["history"]["redo"] = json!([later]);
    opens(&file).expect("a key outside a rack");
}

/// チェーンは、履歴を通って別のラックのものにならず、消えたラックの ID は、あとの段で戻らない。
#[test]
fn the_ids_of_racks_and_chains_name_one_thing_through_the_history() {
    let file = one_step(true);
    let step = |after: Value, before: &Value, position: u64| {
        let change = &file["payload"]["history"]["redo"][0]["changes"][0];
        json!({ "position": position, "changes": [{ "type": "racks",
            "track_id": change["track_id"], "before": before, "after": after }] })
    };
    let first = file["payload"]["history"]["redo"][0].clone();
    let table = first["changes"][0]["after"].clone();
    let next = file["payload"]["history"]["next_position"].as_u64();
    let next = next.expect("a number");
    let with = |later: Vec<Value>| {
        let mut own = file.clone();
        let mut redo = later;
        redo.push(first.clone());
        own["payload"]["history"]["next_position"] = json!(next + 9);
        own["payload"]["history"]["redo"] = json!(redo);
        opens(&own)
    };
    let mut louder = table.clone();
    louder[0]["chains"][0]["gain_db"] = json!(1.0);
    with(vec![step(louder, &table, next)]).expect("only a gain");

    let mut other = table.clone();
    other[0]["id"] = json!(9_000);
    let error = with(vec![step(other, &table, next)]).expect_err("another rack");
    assert!(error.contains("belonged to"), "{error}");

    let gone = step(json!([]), &table, next);
    let back = step(table.clone(), &json!([]), next + 1);
    with(vec![gone.clone()]).expect("a rack goes");
    let error = with(vec![back, gone]).expect_err("the same rack again");
    assert!(error.contains("never used again"), "{error}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 何をしたあとで保存しても、同じものとして開き、履歴のどの状態の表も、並びに合っている。
    #[test]
    fn a_saved_project_with_racks_opens_as_it_was(turns in prop::collection::vec(rack_turn(), 1..40)) {
        let mut session = Session::demo();
        let seed = RackSeed::of(0, 0, &[1, 2]).turned(&[3, 2, 0]);
        seed.place(&mut session).expect("a rack");
        for turn in &turns {
            let _ = turn.take(&mut session);
        }
        let opened = opens(&json_of(&session)).expect("open");
        prop_assert_eq!(opened.project(), session.project());
        assert_every_state_fits(opened);
    }
}

/// どの持ち主も、上限までのデバイスを持ち、はじめの `racked` 個の持ち主は、それを上限までのラックとチェーンに、いちばん長い名前で入れたもの。
/// ラックごとに、`macros` の数だけの先を持つマクロも付ける。
fn fullest(racked: usize, macros: &[usize]) -> Session {
    let mut session = Session::default();
    let hosts = (1..=MAX_TRACKS).map(HostRef::from).chain([Host::Master]);
    let mut edits = Vec::new();
    for host in hosts {
        let has = usize::from(host != Host::Master) * 4;
        if host != Host::Master {
            edits.push(Command::TrackAdd {
                name: "T".to_owned(),
            });
        }
        for own in has..MAX_EFFECTS_PER_TRACK {
            edits.push(Command::DeviceInsert {
                track: host,
                position: own + 1 + usize::from(host != Host::Master),
                kind: DeviceKind::Eq,
                chain: None,
            });
        }
    }
    session.transact(&edits, None, None).expect("devices");
    let name = "\u{1}".repeat(MAX_CHAIN_NAME_BYTES);
    for host in 0..racked {
        for (first, devices) in [(0, 4), (4, 4), (8, 4), (12, 3)] {
            let each: Vec<usize> = (0..4).map(|own| usize::from(own < devices)).collect();
            let seed = RackSeed::of(host, first, &each);
            let seed = seed.turned(macros).named(&name);
            seed.place(&mut session).expect("rack");
        }
    }
    session
}

/// `session` を保存して開くのにかかる時間。
fn time_to_open(session: &Session) -> Duration {
    let text = encode(session).expect("save");
    let start = Instant::now();
    let opened = decode(&text).expect("open");
    let read = start.elapsed();
    validate(&opened).expect("valid");
    let all = start.elapsed();
    println!(
        "{} bytes: read {read:?}, with the checks {all:?}",
        text.len()
    );
    assert_eq!(opened, *session);
    all
}

/// ラックのいちばん多いファイルを開くのに、長くはかからない。
#[test]
fn the_most_racks_open_quickly() {
    let session = fullest(MAX_TRACKS + 1, &[]);
    assert_eq!(count(session.project()), (MAX_TRACKS + 1) * 4);
    let all = time_to_open(&session);
    assert!(all < Duration::from_secs(1), "{all:?}");
}

/// マクロも、その先も、いちばん多いファイル (約 29 MB)。最適化なしで約 1.3 秒、最適化つきで約 0.15 秒。ほとんどは、JSON を読む時間。
#[test]
fn the_most_macros_open_quickly() {
    let session = fullest(MAX_TRACKS + 1, &[8; 8]);
    let racks = session.project().racks().flat_map(|(_, racks)| racks);
    let macros = racks.flat_map(|rack| &rack.macros);
    let targets: usize = macros.map(|own| own.targets.len()).sum();
    // マスターは EQ が 15 個。トラックの 1 つめのラックは、はじめからある 4 つのデバイスで、線の引ける値は 5 つ。
    assert_eq!(targets, 15 * 16 + MAX_TRACKS * (5 + 11 * 16));
    let all = time_to_open(&session);
    assert!(all < Duration::from_secs(5), "{all:?}");
}

/// 履歴の検査は、段が触った持ち主だけを見る: 10 万段を見る時間は、ほかの持ち主にいくつラックがあっても変わらない。
/// 同じ並びのプロジェクトどうしを比べるので、マシンの速さにも、最適化にもよらない。
#[test]
fn a_long_history_of_a_racked_track_is_checked_quickly() {
    let measure = |racked: usize| {
        let mut file = without_history(&json_of(&fullest(racked, &[])));
        // 同じ場所へ動かす段。並びは変わらないが、段ごとに、その持ち主の表を見る。
        let step = json!([{ "type": "device_moved", "track": 1, "from": 2, "to": 2 }]);
        let entries: Vec<Value> = (1..=100_000)
            .map(|position| json!({ "position": position, "changes": step }))
            .collect();
        file["payload"]["history"] =
            json!({ "base": 0, "undo": entries, "redo": [], "next_position": 100_001 });
        let session = decode(&file.to_string()).expect("open");
        let start = Instant::now();
        validate(&session).expect("valid");
        start.elapsed()
    };
    let (one, all) = (measure(1), measure(MAX_TRACKS + 1));
    println!("100,000 steps: {one:?} with one racked host, {all:?} with every host racked");
    assert!(all < one * 3, "{one:?} {all:?}");
}
