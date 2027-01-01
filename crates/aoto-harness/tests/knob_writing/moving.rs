//! 線が動かしている値の知らせ (`moving`、#590): 本物のエンジンが鳴らす位置で、画面が持つ値は、いつも、CLI の言う値 (`driven` の `heard`)
//! と同じ。並びは、替わったときにだけ届く。

use aoto_app::MovingFeed;
use aoto_core::{Host, LineTarget, MAX_ENVELOPE_POINTS};
use aoto_ipc::{DocumentId, MovingChange, MovingTarget, Playhead};
use serde_json::json;

use super::rig::*;

const PAN_LINE: &str = "track_mix/pan";
const DRIVE: &str = "device_param/2/drive_db";
const MACRO: &str = "macro/1.1";

/// 依頼を、JSON の書き方で。
fn told(json: serde_json::Value) -> Command {
    serde_json::from_value(json).expect("a command")
}

fn draw(home: &str, target: &str, points: &str) -> Command {
    Command::EnvelopeSet {
        track: 1.into(),
        scene: home.parse().expect("a home"),
        target: target.parse().expect("a target"),
        points: points
            .split(' ')
            .map(|own| own.parse().expect("a point"))
            .collect(),
    }
}

/// トラック 1 の Drive を、マクロ 1 が 0 から 40 まで回す。
fn racked() -> Rig {
    let mut rig = Rig::new(4.0);
    for command in [
        json!({ "type": "rack_group", "track": 1, "first": 2, "last": 3 }),
        json!({ "type": "macro_add", "track": 1, "rack": 1, "name": null }),
        json!({ "type": "macro_map", "track": 1, "macro": { "rack": 1, "macro": 1 }, "device": 2, "param": "drive_db", "from": 0.0, "to": 40.0 }),
    ] {
        rig.run(told(command));
    }
    rig
}

/// 画面の側: 届いたものから、いまの値を持つ。
#[derive(Default)]
struct Window {
    list: Option<(DocumentId, u32, Vec<MovingTarget>)>,
    values: Vec<Option<ParamValue>>,
}

impl Window {
    fn hear(&mut self, change: MovingChange) {
        if let Some(targets) = change.targets {
            self.list = Some((change.document, change.list, targets));
        }
        let own = self.list.as_ref().expect("a list first");
        assert_eq!((own.0, own.1), (change.document, change.list));
        assert_eq!(own.2.len(), change.values.len());
        self.values = change.values;
    }

    fn shown(&self) -> Vec<(Host<TrackId>, LineTarget, ParamValue)> {
        let targets = self.list.iter().flat_map(|own| &own.2);
        let all = targets.zip(&self.values);
        all.filter_map(|(own, value)| Some((own.track, own.target, (*value)?)))
            .collect()
    }
}

/// CLI の `show` が言うもの: 応答の JSON を読み直した再生位置から。
fn said(view: &View) -> Vec<(Host<TrackId>, LineTarget, ParamValue)> {
    let sent = serde_json::to_string(&view.playhead).expect("json");
    let playhead: Playhead = serde_json::from_str(&sent).expect("a playhead");
    let project = &view.project;
    let Some(moving) = playhead.moving(project) else {
        return Vec::new();
    };
    let driven = aoto_core::driven_values(
        project,
        playhead.sounding(project),
        |track| playhead.is_on_the_song(track),
        &playhead.overrides,
    );
    let values = driven.iter().map(|own| {
        let value = moving(own.track, own.target).expect("a driven value is heard");
        (own.track, own.target, value)
    });
    values.collect()
}

fn same(rig: &Rig, window: &Window) {
    let order = |own: &(Host<TrackId>, LineTarget, ParamValue)| format!("{own:?}");
    let (mut shown, mut heard) = (window.shown(), said(&rig.app.view()));
    shown.sort_by_key(order);
    heard.sort_by_key(order);
    assert_eq!(shown, heard);
}

fn number(value: Option<ParamValue>) -> f32 {
    value.expect("moved").number().expect("a number")
}

/// 並びは 1 度だけで、あとは値だけ。止まれば、何も届かない。手が取れば、並びはそのままで、その値だけがなくなる。
#[test]
fn the_list_comes_once_and_then_only_values_while_the_song_moves() {
    let (mut rig, mut feed) = (racked(), MovingFeed::default());
    rig.run(draw("song", PAN_LINE, "0:0 8:0.8"));
    rig.run(draw("song", MACRO, "0:0 8:1"));
    rig.play(10);
    let first = feed.next(&rig.app).expect("the whole");
    assert_eq!(first.targets.as_ref().map(Vec::len), Some(3));
    assert!(first.values.iter().all(|own| number(*own) == 0.0));
    assert_eq!(feed.next(&rig.app), None, "止まっている");

    rig.run(told(json!({ "type": "transport_start" })));
    rig.play(500);
    let moved = feed.next(&rig.app).expect("moved");
    assert_eq!((moved.targets.clone(), moved.list), (None, first.list));
    let [drive, pan, turned] = moved.values[..] else {
        panic!("{moved:?}")
    };
    assert!(number(pan) > 0.05);
    assert!((number(drive) - number(turned) * 40.0).abs() < 1e-4);

    rig.run(turn(MixParam::Pan, -0.5));
    rig.play(10);
    let held = feed.next(&rig.app).expect("taken");
    assert_eq!((held.targets.clone(), held.list), (None, first.list));
    assert_eq!(held.values[1], None);

    rig.run(told(json!({ "type": "transport_stop" })));
    rig.play(10);
    feed.next(&rig.app);
    rig.play(200);
    assert_eq!(feed.next(&rig.app), None, "止まっている");

    // 忘れれば (窓が隠れていた、開き直した)、変わっていなくても、並びごと。番号は、同じ。
    feed.forget();
    let again = feed.next(&rig.app).expect("the whole");
    assert_eq!((again.targets, again.list), (first.targets, first.list));
}

/// 並びは、文書が変わらなくても、鳴るものが替われば作り直す: 替わるのは、どれも、並びを決めるものの 1 つだけ。
#[test]
fn the_list_follows_what_sounds_without_an_edit() {
    let launch = |scene: u8| json!({ "type": "clip_launch", "track": 1, "scene": scene });
    let start = || json!({ "type": "transport_start" });
    let stop = || json!({ "type": "transport_stop" });
    let place = json!({ "type": "arrange_add", "track": 1, "scene": 1, "start": 2, "length": 4.0 });
    // 用意、並びを 1 度読むまでにすること、そのあとにすること。どれも、あとで 1 つ以上の値が加わる。
    let scenes = [
        ("配置の下に来た", vec![place], vec![start()], vec![]),
        ("別のクリップ", vec![], vec![launch(1)], vec![launch(2)]),
        (
            "曲に戻した",
            vec![],
            vec![json!({ "type": "track_stop", "track": 1 })],
            vec![json!({ "type": "arrange_return", "track": 1, "now": false })],
        ),
        ("また動いた", vec![], vec![launch(1), stop()], vec![start()]),
    ];
    for (name, ready, before, after) in scenes {
        let (mut rig, mut feed, mut window) = (racked(), MovingFeed::default(), Window::default());
        rig.run(told(
            json!({ "type": "launch_set_quantize", "quantize": "none" }),
        ));
        rig.run(draw("1", PAN_LINE, "0:0 3:1"));
        rig.run(draw("2", DRIVE, "0:0 3:20"));
        rig.run(draw("song", "track_mix/volume_db", "0:-6"));
        ready
            .into_iter()
            .chain(before)
            .for_each(|own| drop(rig.run(told(own))));
        rig.play(50);
        window.hear(feed.next(&rig.app).expect("the whole"));
        same(&rig, &window);
        let old: Vec<LineTarget> = window.shown().iter().map(|own| own.1).collect();
        let made = rig.app.document().session().revision();
        after.into_iter().for_each(|own| drop(rig.run(told(own))));
        rig.play(1_500);
        window.hear(feed.next(&rig.app).expect("a new list"));
        same(&rig, &window);
        assert!(
            window.shown().iter().any(|own| !old.contains(&own.1)),
            "{name}"
        );
        assert_eq!(rig.app.document().session().revision(), made, "{name}");
    }
}

/// 音声の流れがなくなれば、並びは空になる: つまみは、しまってある値を見せる。
#[test]
fn nothing_moves_without_a_stream() {
    let (mut rig, mut feed) = (racked(), MovingFeed::default());
    rig.run(draw("song", PAN_LINE, "0:0.5"));
    rig.play(10);
    let first = feed.next(&rig.app).expect("the whole");
    assert_eq!(first.values.len(), 1);
    rig.deck.0.lock().expect("stage").open = false;
    let closed = feed.next(&rig.app).expect("gone");
    assert_eq!((closed.targets, closed.values), (Some(vec![]), vec![]));
    assert_ne!(closed.list, first.list);
    assert_eq!(said(&rig.app.view()), []);
    rig.deck.0.lock().expect("stage").open = true;
    let open = feed.next(&rig.app).expect("back");
    assert_eq!(open.targets, first.targets);
}

/// 別の文書は、別の並び: 先の並びが同じでも、並びごと届く。
#[test]
fn another_document_is_another_list() {
    let (mut rig, mut feed) = (racked(), MovingFeed::default());
    rig.play(10);
    let first = feed.next(&rig.app).expect("the whole");
    let expected = Expected::NOTHING;
    rig.app.execute(&Request::New { expected }).expect("new");
    rig.play(10);
    let second = feed.next(&rig.app).expect("the whole");
    assert_ne!(first.document, second.document);
    assert_eq!(second.targets, Some(vec![]));
}

/// 1 つのこと。
#[derive(Debug, Clone)]
enum Deed {
    Do(serde_json::Value),
    Draw(&'static str, &'static str, f32, f64),
    Play(u64),
    Undo,
    Forget,
}

fn deed() -> impl Strategy<Value = Deed> {
    let home = prop::sample::select(vec!["song", "1", "2"]);
    let to = prop::sample::select(vec![PAN_LINE, DRIVE, MACRO]);
    let plain = prop::sample::select(vec![
        json!({ "type": "clip_launch", "track": 1, "scene": 1 }),
        json!({ "type": "clip_launch", "track": 1, "scene": 2 }),
        json!({ "type": "track_stop", "track": 1 }),
        json!({ "type": "arrange_return", "track": null, "now": true }),
        json!({ "type": "transport_start" }),
        json!({ "type": "transport_stop" }),
        json!({ "type": "envelope_resume", "scope": { "type": "all" } }),
        json!({ "type": "envelope_clear", "track": 1, "scene": "song", "target": { "type": "track_mix", "param": "pan" } }),
        json!({ "type": "macro_unmap", "track": 1, "macro": { "rack": 1, "macro": 1 }, "device": 2, "param": "drive_db" }),
        json!({ "type": "loop_set", "start": 0.0, "end": 1.0 }),
        json!({ "type": "loop_set_enabled", "enabled": true }),
        json!({ "type": "device_remove", "track": 1, "device": 2 }),
        json!({ "type": "redo" }),
    ]);
    let seek = (0u8..24).prop_map(|beat| json!({ "type": "transport_seek", "position": beat }));
    let place = (0u8..12, 1u8..3).prop_map(|(start, scene)| {
        json!({ "type": "arrange_add", "track": 1, "scene": scene, "start": start, "length": 3.0 })
    });
    let hand = (-1.0f32..1.0).prop_map(
        |value| json!({ "type": "track_set_mix", "track": 1, "param": "pan", "value": value }),
    );
    let whirl = (0.0f32..1.0).prop_map(
        |value| json!({ "type": "macro_set", "track": 1, "macro": { "rack": 1, "macro": 1 }, "value": value }),
    );
    prop_oneof![
        5 => (home, to, 0.0f32..1.0, 0.0..3.0f64).prop_map(|(h, t, v, b)| Deed::Draw(h, t, v, b)),
        6 => plain.prop_map(Deed::Do),
        2 => seek.prop_map(Deed::Do),
        2 => place.prop_map(Deed::Do),
        1 => hand.prop_map(Deed::Do),
        1 => whirl.prop_map(Deed::Do),
        6 => (1u64..40).prop_map(|blocks| Deed::Play(blocks * BLOCK_MS)),
        2 => Just(Deed::Undo),
        1 => Just(Deed::Forget),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// 何をどの順にしても、画面が持つ値は、CLI の言う値と同じ: 並びを作り直さなかったところでも。
    #[test]
    fn the_window_holds_what_the_command_line_says(deeds in prop::collection::vec(deed(), 1..24)) {
        let (mut rig, mut feed, mut window) = (racked(), MovingFeed::default(), Window::default());
        let ready = rig.app.document().session().revision();
        let mut undone = 0;
        for deed in deeds {
            match deed {
                // 断られるものは、何も変えない (もうないものを消す、など)。
                Deed::Do(json) => drop(rig.attempt(told(json))),
                Deed::Draw(home, to, value, beat) => {
                    drop(rig.attempt(draw(home, to, &format!("{beat}:{value} 3.5:1"))));
                }
                Deed::Play(ms) => drop(rig.play(ms)),
                // 用意したところより前までは、戻さない。
                Deed::Undo => {
                    let made = rig.app.document().session().revision().get() - ready.get();
                    if made > 2 * undone {
                        undone += 1;
                        drop(rig.attempt(told(json!({ "type": "undo" }))));
                    }
                }
                Deed::Forget => {
                    feed.forget();
                    window = Window::default();
                }
            }
            if let Some(change) = feed.next(&rig.app) {
                window.hear(change);
            }
            same(&rig, &window);
        }
    }
}

/// いちばん重いところの時間。数えるのは、錠を持ったまま: 結果は、手で読む (`--ignored --nocapture`)。
#[test]
#[ignore = "計測"]
fn how_long_the_lock_is_held() {
    for (tracks, lines) in [(1usize, 8usize), (8, 24), (24, 24), (64, 32)] {
        let mut rig = crowded(tracks, lines);
        rig.run(told(json!({ "type": "transport_start" })));
        rig.play(50);
        let mut feed = MovingFeed::default();
        let count = feed.next(&rig.app).expect("the whole").values.len();
        let mut still = Vec::new();
        let mut edited = Vec::new();
        for turn in 0..40u8 {
            rig.play(50);
            let began = std::time::Instant::now();
            let change = feed.next(&rig.app).expect("moved");
            still.push(began.elapsed());
            assert_eq!(change.targets, None);
            let value = f32::from(turn) / 100.0;
            rig.run(Command::MasterSetVolume { volume_db: -value });
            rig.play(50);
            let began = std::time::Instant::now();
            feed.next(&rig.app).expect("moved");
            edited.push(began.elapsed());
        }
        still.sort();
        edited.sort();
        println!(
            "{count} 個: 値だけ {:?} (最大 {:?})、並びの作り直し {:?} (最大 {:?})",
            still[20], still[39], edited[20], edited[39]
        );
    }
}

/// トラックごとに、`lines` 本の曲の線 (どれも、点は 64)。
fn crowded(tracks: usize, lines: usize) -> Rig {
    let mut session = Session::default();
    let points: Vec<String> = (0..64.min(MAX_ENVELOPE_POINTS))
        .map(|at| format!("{at}:{}", f64::from(u8::try_from(at % 2).expect("small"))))
        .collect();
    let points = points.join(" ");
    for track in 1..=tracks {
        let mut add = |command: Command| session.dispatch(&command).expect("setup");
        add(Command::TrackAdd {
            name: format!("T{track}"),
        });
        for at in 0..lines {
            if at % 4 == 0 {
                add(told(
                    json!({ "type": "device_insert", "track": track, "position": 2, "kind": "eq" }),
                ));
            }
        }
        for at in 0..lines {
            let param = [
                "eq_low_shelf_db",
                "eq_bell1_db",
                "eq_bell2_db",
                "eq_high_shelf_db",
            ][at % 4];
            let device = 2 + at / 4;
            add(Command::EnvelopeSet {
                track: track.into(),
                scene: "song".parse().expect("song"),
                target: format!("device_param/{device}/{param}")
                    .parse()
                    .expect("a target"),
                points: points
                    .split(' ')
                    .map(|own| own.parse().expect("a point"))
                    .collect(),
            });
        }
    }
    Rig::of(session)
}
