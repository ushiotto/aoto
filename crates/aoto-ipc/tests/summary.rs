//! 画面に渡すプロジェクト ([`aoto_ipc::ProjectSummary`]): クリップの中身は、開いている 1 つだけに付く。

#![cfg(test)]

use aoto_core::{ClipId, Command, Project, Revision, Session};
use aoto_ipc::{Changes, ProjectSummary};
use serde_json::{json, Value};

fn run(session: &mut Session, command: Value) {
    let command: Command = serde_json::from_value(command).expect("command");
    session.dispatch(&command).expect("run");
}

/// 見本: ノートのクリップ 2 つ (片方に、鳴る線と、クリップの終わりより後ろにしか点のない線) と、空のスロット。
fn sample() -> Session {
    let mut session = Session::demo();
    let line = |target: &str, beat: f64| json!({ "type": "envelope_set", "track": 1, "scene": 1, "target": { "type": "track_mix", "param": target }, "points": [{ "beat": beat, "value": 0.0, "shape": "linear" }] });
    run(&mut session, line("volume_db", 0.0));
    run(&mut session, line("pan", 3.0));
    run(
        &mut session,
        json!({ "type": "clip_set_length", "track": 1, "scene": 1, "beats": 2.0 }),
    );
    session
}

fn whole(project: &Project) -> Value {
    serde_json::to_value(project).expect("json")
}

fn shown(project: &Project, open: Option<ClipId>) -> Value {
    let changes = Changes::since(Revision::default());
    serde_json::to_value(ProjectSummary::of(project, open, &changes)).expect("json")
}

/// クリップのほかは、プロジェクトの JSON と 1 つも違わない。
#[test]
fn everything_but_the_clips_is_the_project_itself() {
    let mut session = sample();
    let rack = aoto_core::strategies::RackSeed::of(0, 0, &[1, 1]).turned(&[2]);
    rack.place(&mut session).expect("a rack");
    // 途中の拍子とテンポの変化は、無ければ項目ごと届かない。
    assert_eq!(shown(session.project(), None).get("signatures"), None);
    assert_eq!(shown(session.project(), None).get("tempos"), None);
    let change = Command::TempoChangeSet {
        at: 9.5.into(),
        bpm: 61.5,
    };
    session.dispatch(&change).expect("a change");
    let change = Command::SignatureChangeSet {
        at: 8.5.into(),
        numerator: 7,
        denominator: 8,
    };
    session.dispatch(&change).expect("a change");
    let project = session.project();
    let strip = |mut json: Value| {
        for track in json["tracks"].as_array_mut().expect("tracks") {
            if let Some(list) = track["clips"].get("list").cloned() {
                track["clips"] = list;
            }
            let clips = track["clips"].as_array_mut().expect("clips");
            for clip in clips.iter_mut() {
                *clip = json!(clip.is_null());
            }
        }
        json
    };
    let shown = strip(shown(project, None));
    assert_eq!(shown, strip(whole(project)));
    let rack = &shown["tracks"][0]["racks"][0];
    assert_eq!(rack["chains"][1]["gain_db"], 0.0);
    assert_eq!(rack["macros"][0]["targets"][1]["from"], 48_000.0);
    assert_eq!(shown["tracks"][1].get("racks"), None);
}

#[test]
fn a_clip_is_counted_and_only_the_open_one_is_handed_over() {
    let session = sample();
    let project = session.project();
    let clip = project.tracks[0].clips[0].as_ref().expect("a clip");
    let full = whole(project)["tracks"][0]["clips"][0].clone();
    let closed = shown(project, None);
    assert_eq!(
        closed["tracks"][0]["clips"]["list"][0],
        json!({
            "id": full["id"],
            "changed_at": 0,
            "name": full["name"],
            "length_beats": 2.0,
            "launch": full["launch"],
            "notes": full["notes"].as_array().expect("notes").len(),
            "envelopes": [
                { "target": { "type": "track_mix", "param": "pan" }, "sounds": false },
                { "target": { "type": "track_mix", "param": "volume_db" }, "sounds": true },
            ],
        })
    );
    assert!(closed.get("open").is_none());
    let open = shown(project, Some(clip.id));
    assert_eq!(open["open"], full);
    assert_eq!(
        open["tracks"], closed["tracks"],
        "開いても、並びは要約のまま"
    );
}

/// 曲の上のクリップも、要約になる: 位置と、クリップの要約だけ (株は渡さない)。開いていれば、中身が付く。
#[test]
fn a_clip_in_the_song_is_summed_up_like_one_in_a_slot() {
    let mut session = sample();
    assert!(shown(session.project(), None)["tracks"][0]
        .get("song")
        .is_none());
    run(
        &mut session,
        json!({ "type": "arrange_add", "track": 1, "scene": 1, "start": 4.0, "length": 9.0 }),
    );
    run(
        &mut session,
        json!({ "type": "arrange_split", "track": 1, "placement": 1, "at": 7.0 }),
    );
    let project = session.project();
    let closed = shown(project, None);
    assert_eq!(closed["tracks"][0]["song"]["at"], 0);
    let song = &closed["tracks"][0]["song"]["list"];
    assert_eq!(song.as_array().expect("song").len(), 2);
    let mut expected = closed["tracks"][0]["clips"]["list"][0].clone();
    let own = &project.tracks[0].song[1].clip;
    expected["id"] = json!(own.id);
    // 起動の設定は要らず、線は、先だけ (別のトラックへ移すと、消えるものを言う)。
    let fields = expected.as_object_mut().expect("a clip");
    assert!(fields.remove("launch").is_some() && fields.remove("envelopes").is_some());
    let mix = |param: &str| json!({ "type": "track_mix", "param": param });
    fields.insert("lines".to_owned(), json!([mix("pan"), mix("volume_db")]));
    // パンの点は、鳴る範囲の外にしかない: 何も動かさない。
    fields.insert("silent".to_owned(), json!([mix("pan")]));
    assert_eq!(
        song[1],
        json!({
            "start": 7.0, "end": 13.0, "offset": 3.0, "fade_in": 0.0, "fade_out": 0.0, "clip": expected,
        })
    );
    let open = shown(project, Some(own.id));
    assert_eq!(open["open"], serde_json::to_value(own).expect("json"));
    assert_eq!(open["tracks"], closed["tracks"]);
}

/// 配置を 2,000 個並べても、画面に渡す要約は 1 MiB より小さい。
#[test]
fn the_summary_of_a_long_song_stays_small() {
    let mut session = Session::demo();
    let adds: Vec<Command> = (0..2_000)
        .map(|index| {
            serde_json::from_value(json!({
                "type": "arrange_add", "track": 1, "scene": 1, "start": index * 4, "length": 4.0,
            }))
            .expect("command")
        })
        .collect();
    session.transact(&adds, None, None).expect("a long song");
    assert_eq!(session.project().placements(), 2_000);
    let small = shown(session.project(), None).to_string().len();
    assert!(small < 1024 * 1024, "{small}");
    // 線があって、その値を LFO が振っていても、スロットにも配置にも点を付けない。
    let points: Vec<Value> = (0..150)
        .map(|index| json!({ "beat": f64::from(index) / 64.0, "value": 0.0, "shape": "linear" }))
        .collect();
    let pan = json!({ "type": "track_mix", "param": "pan" });
    for command in [
        json!({ "type": "undo" }),
        json!({ "type": "envelope_set", "track": 1, "scene": 1, "target": pan, "points": points }),
        json!({ "type": "lfo_add", "track": 1, "shape": "sine", "rate": { "beats": 4.0 } }),
        json!({ "type": "lfo_set_depth", "track": 1, "lfo": 1, "target": pan, "depth": 0.2 }),
    ] {
        run(&mut session, command);
    }
    session.transact(&adds, None, None).expect("a long song");
    let summary = shown(session.project(), None);
    let track = &summary["tracks"][0];
    assert!(track["clips"]["list"][0]["envelopes"][0]
        .get("points")
        .is_none());
    assert!(track["song"]["list"][0]["clip"].get("envelopes").is_none());
    let swung = summary.to_string().len();
    assert!(swung < 1024 * 1024, "{swung}");
}

/// トラックが上限まで、どのスロットにも線があり、その値を LFO も揺らしている曲でも、要約は小さい: つまみを 1 段回すごとに書く。
#[test]
fn the_summary_of_a_full_stage_does_not_grow_with_its_lines() {
    let mut session = Session::demo();
    let pan = json!({ "type": "track_mix", "param": "pan" });
    let points: Vec<Value> = (0..120)
        .map(|index| json!({ "beat": f64::from(index) / 64.0, "value": 0.0, "shape": "linear" }))
        .collect();
    let of = |command: Value| serde_json::from_value::<Command>(command).expect("command");
    let mut build = vec![
        of(
            json!({ "type": "envelope_set", "track": 1, "scene": 1, "target": pan, "points": points }),
        ),
        of(json!({ "type": "lfo_add", "track": 1, "shape": "sine", "rate": { "beats": 4.0 } })),
        of(json!({ "type": "lfo_set_depth", "track": 1, "lfo": 1, "target": pan, "depth": 0.2 })),
    ];
    let scenes = session.project().scenes.len();
    build.extend((0..31).map(|_| of(json!({ "type": "scene_add", "name": "S" }))));
    build.extend((1..=31).map(|added| {
        of(json!({ "type": "clip_copy", "track": 1, "scene": 1, "to_track": 1, "to_scene": scenes + added }))
    }));
    let tracks = session.project().tracks.len();
    build.extend((tracks..64).map(|_| of(json!({ "type": "track_duplicate", "track": 1 }))));
    session.transact(&build, None, None).expect("a full stage");
    let project = session.project();
    let slots = project.tracks.iter().flat_map(|track| &track.clips);
    let lines: usize = slots.flatten().map(|clip| clip.envelopes.len()).sum();
    let sent = shown(project, None).to_string().len();
    assert!(lines > 1_800);
    assert!(sent < 1024 * 1024, "{sent}");
}

/// もう無いクリップを開いていれば、中身は付かない (画面が、消えたクリップを描き続けない)。
#[test]
fn a_clip_that_is_gone_has_no_content() {
    let mut session = sample();
    let clip = session.project().tracks[0].clips[0]
        .as_ref()
        .expect("a clip")
        .id;
    run(
        &mut session,
        json!({ "type": "clip_clear", "track": 1, "scene": 1 }),
    );
    assert!(ProjectSummary::of(
        session.project(),
        Some(clip),
        &Changes::since(Revision::default())
    )
    .open
    .is_none());
}

/// 要約の大きさは、ノートの数によらない。
#[test]
fn the_summary_does_not_grow_with_the_notes() {
    let mut session = Session::demo();
    run(
        &mut session,
        json!({ "type": "clip_set_length", "track": 1, "scene": 1, "beats": 64.0 }),
    );
    let size = |session: &Session| shown(session.project(), None).to_string().len();
    let before = size(&session);
    for note in 0..500 {
        let start = f64::from(note) * 0.125;
        run(
            &mut session,
            json!({ "type": "note_add", "track": 1, "scene": 1, "pitch": 40, "start": start, "length": 0.1, "velocity": 100 }),
        );
    }
    assert!(whole(session.project()).to_string().len() > before * 2);
    // 数の桁だけ。
    assert!(size(&session) <= before + 3);
}

/// 線の点は、要約には入らない: 揺れの帯のまん中は、いま鳴っている値の知らせ (`moving`) から。
#[test]
fn the_points_of_a_line_stay_out_of_the_summary_even_under_an_lfo() {
    let mut session = sample();
    run(
        &mut session,
        json!({ "type": "lfo_add", "track": 1, "shape": "sine", "rate": { "beats": 4.0 } }),
    );
    run(
        &mut session,
        json!({ "type": "lfo_set_depth", "track": 1, "lfo": 1, "target": { "type": "track_mix", "param": "volume_db" }, "depth": -0.2 }),
    );
    let told = shown(session.project(), None)["tracks"][0]["clips"]["list"][0]["envelopes"].clone();
    let lines = told.as_array().expect("lines");
    assert_eq!(lines.len(), 2);
    for line in lines {
        let keys: Vec<&String> = line.as_object().expect("a line").keys().collect();
        assert_eq!(keys, ["sounds", "target"]);
    }
}
