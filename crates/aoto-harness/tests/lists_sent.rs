//! トラックの並び (`aoto_ipc::TrackList`: スロット、曲の配置、ドラムのパッド) は、変わったときにだけ画面へ渡る (`aoto_ipc::Opened`)。画面役は、届いた並びを
//! 番号と一緒に持つだけのもの (アプリ本体の画面の `logic/heldLists.ts` と同じ決まり)。並びの名前は書かない: 足した並びも、確かめられる。

#![cfg(test)]

use std::collections::HashMap;

use aoto_app::App;
use aoto_core::{
    Command, EnvelopePoint, EnvelopeTarget, MixParam, PointShape, Session, SongPosition,
    MAX_PADS_PER_TRACK,
};
use aoto_ipc::{Expected, Numbers, Opened, Request};
use proptest::prelude::*;
use serde_json::{json, Value};

/// トラックの数だけ、ノートのクリップが 1 つずつある文書。
fn session(tracks: usize) -> Session {
    let mut session = Session::default();
    let mut run = |command: Command| session.dispatch(&command).expect("setup");
    run(Command::SceneAdd { name: "A".into() });
    for track in 1..=tracks {
        run(Command::TrackAdd {
            name: format!("T{track}"),
        });
        run(Command::ClipSet {
            track: track.into(),
            scene: 1.into(),
            name: "Verse lead".into(),
        });
    }
    session
}

fn add(track: usize, start: f64) -> Command {
    Command::ArrangeAdd {
        track: track.into(),
        scene: 1.into(),
        start: SongPosition::Beats(start),
        length: Some(4.0),
    }
}

/// ノート `note` を鳴らすパッドを足す。
fn add_pad(track: usize, note: u32) -> Command {
    let all = json!({ "type": "pad_add", "track": track, "note": note, "name": "Kick" });
    serde_json::from_value(all).expect("a command")
}

/// トラックの、番号 `pad` のパッドの音の位置を決める。
fn pan_pad(track: usize, pad: usize, value: f32) -> Command {
    let all = json!({ "type": "device_set_param", "track": track, "device": { "pad": pad }, "param": "pad_pan", "value": value });
    serde_json::from_value(all).expect("a command")
}

/// どのトラックにも `each` 個ずつ、配置と、パッド (上限まで) を並べる。`lines` なら、どの配置にもエンベロープが 2 本ある。
fn long_song(tracks: usize, each: u32, lines: bool) -> Session {
    let mut session = session(tracks);
    for track in 1..=tracks {
        for param in [MixParam::Pan, MixParam::VolumeDb] {
            let set = Command::EnvelopeSet {
                track: track.into(),
                scene: 1.into(),
                target: EnvelopeTarget::TrackMix { param },
                points: vec![EnvelopePoint {
                    beat: 0.0,
                    value: 0.0.into(),
                    shape: PointShape::LINEAR,
                }],
            };
            if lines {
                session.dispatch(&set).expect("a line");
            }
        }
        let adds: Vec<Command> = (0..each)
            .map(|nth| add(track, f64::from(nth) * 4.0))
            .collect();
        let pads = (0..each)
            .take(MAX_PADS_PER_TRACK)
            .map(|note| add_pad(track, note));
        let all: Vec<Command> = adds.into_iter().chain(pads).collect();
        if !all.is_empty() {
            session.transact(&all, None, None).expect("a song");
        }
    }
    session
}

/// アプリと、画面へ送る口。
struct Sender {
    app: App,
    numbers: Numbers,
    opened: Opened,
}

impl Sender {
    fn new(session: Session) -> Self {
        Self {
            app: App::new(session, |_| {}),
            numbers: Numbers::default(),
            opened: Opened::default(),
        }
    }

    /// 依頼を実行して、画面に渡す JSON を返す。通らなければ `None`。
    fn send(&mut self, request: &Request) -> Option<Value> {
        self.send_beside(request).map(|(sent, _)| sent)
    }

    /// [`Sender::send`] と、同じ状態の、すべての並びの付いた表示。
    fn send_beside(&mut self, request: &Request) -> Option<(Value, Value)> {
        let view = self.app.execute(request).ok()?;
        let view = self.numbers.number(view);
        let whole = Opened::default().read_all(view.clone());
        let shown = match request {
            Request::Show => self.opened.read_all(view),
            _ => self.opened.show(view),
        };
        let json = |own| serde_json::to_value(own).expect("json");
        Some((json(shown), json(whole)))
    }
}

fn pan(track: usize, value: f32) -> Request {
    Request::dispatch(Command::TrackSetMix {
        track: track.into(),
        param: MixParam::Pan,
        value,
    })
}

/// `json` に、並び `name` の付いているトラックの番号 (0 始まり)。
fn sent_in(json: &Value, name: &str) -> Vec<usize> {
    let tracks = json["project"]["tracks"].as_array().expect("tracks");
    let sent = |track: &Value| track[name].get("list").is_some();
    (0..tracks.len()).filter(|at| sent(&tracks[*at])).collect()
}

/// つまみを 1 段回した答えの大きさは、配置の数にもクリップの数にもパッドの数にもよらない: 配置が上限の 4,096 個でも、回したトラック 1 本に
/// 線つきの 512 個があっても。
#[test]
fn turning_a_knob_never_sends_a_list() {
    for (tracks, each, lines) in [(64, 64, false), (1, 512, true)] {
        let size = |each: u32| {
            let mut sender = Sender::new(long_song(tracks, each, lines));
            let whole = sender.send(&Request::Show).expect("show");
            let songs = if each == 0 { 0 } else { tracks };
            assert_eq!(sent_in(&whole, "song").len(), songs);
            assert_eq!(sent_in(&whole, "pads").len(), songs);
            assert_eq!(sent_in(&whole, "clips").len(), tracks);
            let turned = sender.send(&pan(1, 0.5)).expect("a turn");
            assert!(!turned.to_string().contains("\"list\""));
            turned.to_string().len()
        };
        let (none, long) = (size(0), size(each));
        // 残るのは、トラックごとの番号と、revision の桁。
        assert!(long < none + tracks * 64, "{long} bytes, {none} without");
    }
}

/// 送るのは、変わったトラックの、変わった並びだけ。クリップの中身・取り消し・やり直しも、番号を進める。
#[test]
fn only_the_list_that_changed_is_sent_and_a_restored_one_is_new() {
    let none = [0_usize; 0];
    let mut sender = Sender::new(long_song(3, 2, false));
    let run = |command: Command| Request::dispatch(command);
    let mut sent = |request: Request| {
        let answer = sender.send(&request).expect("ran");
        ["clips", "song", "pads"].map(|name| sent_in(&answer, name))
    };
    let every = |tracks: &[usize]| [(); 3].map(|()| tracks.to_vec());
    let only = |clips: &[usize], song: &[usize]| [clips.to_vec(), song.to_vec(), vec![]];
    let pads = |pads: &[usize]| [vec![], vec![], pads.to_vec()];
    assert_eq!(sent(Request::Show), every(&[0, 1, 2]));
    assert_eq!(sent(run(add(2, 40.0))), only(&none, &[1]));
    assert_eq!(sent(run(Command::Undo)), only(&none, &[1]));
    assert_eq!(sent(run(Command::Redo)), only(&none, &[1]));
    let clip = Command::ClipSetLength {
        track: 3.into(),
        scene: 1.into(),
        beats: 2.0,
    };
    assert_eq!(sent(run(clip)), only(&[2], &none));
    assert_eq!(sent(run(Command::Undo)), only(&[2], &none));
    assert_eq!(sent(run(pan_pad(1, 2, 0.5))), pads(&[0]));
    assert_eq!(sent(run(Command::Undo)), pads(&[0]));
    assert_eq!(sent(run(add_pad(3, 60))), pads(&[2]));
    assert_eq!(sent(pan(2, 0.25)), every(&none));
    let remove = Command::TrackRemove { track: 2.into() };
    assert_eq!(sent(run(remove)), every(&none));
    assert_eq!(
        sent(run(Command::Undo)),
        every(&[1]),
        "戻ったトラックは、もう 1 度"
    );
    assert_eq!(sent(Request::Show), every(&[0, 1, 2]), "読み直せば、すべて");
    let new = Request::New {
        expected: Expected::NOTHING,
    };
    assert_eq!(sent(new), every(&none));
}

/// 開いた文書の曲は、どれも同じ番号から始まる。同じ番号でも、別の文書の曲は、渡したことにならない。
#[test]
fn the_same_number_in_another_document_is_sent() {
    let mut sender = Sender::new(long_song(1, 2, false));
    let first = sender.send(&pan(1, 0.5)).expect("the first");
    sender.app = App::new(long_song(1, 2, false), |_| {});
    let other = sender.send(&pan(1, 0.5)).expect("the other");
    let track = |view: &Value| {
        let own = &view["project"]["tracks"][0];
        let at = |name: &str| own[name]["at"].clone();
        (own["id"].clone(), at("clips"), at("song"), at("pads"))
    };
    assert_ne!(first["document"], other["document"]);
    assert_eq!(
        track(&first),
        track(&other),
        "番号が重ならないと、試したことにならない"
    );
    for name in ["clips", "song", "pads"] {
        assert_eq!(
            (sent_in(&first, name), sent_in(&other, name)),
            (vec![0], vec![0])
        );
    }
}

/// 並びの場所: トラックと、項目の名前。
type Place = (u64, String);

/// `view` のトラックの、番号のある並びのすべて。
fn lists_in(view: &mut Value) -> Vec<(Place, &mut Value)> {
    let tracks = view["project"]["tracks"].as_array_mut().expect("tracks");
    let lists = tracks.iter_mut().flat_map(|track| {
        let id = track["id"].as_u64().expect("an id");
        let fields = track.as_object_mut().expect("a track").iter_mut();
        fields.filter_map(move |(name, own)| {
            own.get("at")?;
            Some(((id, name.clone()), own))
        })
    });
    lists.collect()
}

/// 画面役: 届いた並びを、番号と一緒に持つ。
#[derive(Default)]
struct Window {
    /// 出している表示の通し番号。
    sequence: Option<u64>,
    document: Option<String>,
    held: HashMap<Place, (u64, Value)>,
    /// 出しているトラック。持っている並びは、入れてある。
    tracks: Value,
    missing: usize,
}

impl Window {
    fn hear(&mut self, view: &Value) {
        let text = view["sequence"].as_str().expect("sequence");
        let sequence: u64 = text.parse().expect("a number");
        let document = view["document"].as_str().expect("document").to_owned();
        let newer = self.sequence.is_none_or(|own| sequence >= own);
        if self.document.as_ref() != Some(&document) {
            if !newer {
                return;
            }
            self.held.clear();
            self.document = Some(document);
        }
        let (mut view, mut missing) = (view.clone(), 0);
        for (place, own) in lists_in(&mut view) {
            let at = own["at"].as_u64().expect("a number");
            if let Some(list) = own.get("list") {
                if self.held.get(&place).is_none_or(|(held, _)| *held < at) {
                    self.held.insert(place, (at, list.clone()));
                }
            } else if let Some((_, list)) = self.held.get(&place).filter(|(held, _)| *held == at) {
                own["list"] = list.clone();
            } else {
                missing += 1;
            }
        }
        if newer {
            self.sequence = Some(sequence);
            self.tracks = view["project"]["tracks"].take();
            self.missing = missing;
        }
    }
}

/// スロットからスロットへの操作 `kind`。
fn slot(kind: &str, track: usize, scene: usize, to_track: usize, to_scene: usize) -> Command {
    let all = json!({ "type": kind, "track": track, "scene": scene, "to_track": to_track, "to_scene": to_scene });
    serde_json::from_value(all).expect("a command")
}

fn requests() -> impl Strategy<Value = Request> {
    let track = 1..=3_usize;
    let edit = prop_oneof![
        4 => (track.clone(), 0..12_u8).prop_map(|(own, at)| add(own, f64::from(at) * 2.0)),
        2 => (track.clone(), 1..4_usize).prop_map(|(own, at)| Command::ArrangeRemove {
            track: own.into(),
            placement: at.into(),
        }),
        2 => (track.clone(), 0..8_u8).prop_map(|(own, at)| Command::ArrangeOffset {
            track: own.into(),
            placement: 1.into(),
            beats: f64::from(at) * 0.5,
        }),
        3 => (track.clone(), 0..32_u64, 1..6_u8).prop_map(|(own, clip, beats)| Command::ClipSetLength {
            track: own.into(),
            scene: serde_json::from_value(json!({ "clip": clip })).expect("a clip"),
            beats: f64::from(beats),
        }),
        3 => Just(Command::Undo),
        3 => Just(Command::Redo),
        1 => track.clone().prop_map(|own| Command::TrackRemove { track: own.into() }),
        1 => track.clone().prop_map(|own| Command::TrackDuplicate { track: own.into() }),
        3 => (track.clone(), 1..4_usize, track.clone(), 1..4_usize).prop_map(|(own, scene, to, at)| slot("clip_copy", own, scene, to, at)),
        2 => (track.clone(), 1..4_usize, track.clone(), 1..4_usize).prop_map(|(own, scene, to, at)| slot("clip_move", own, scene, to, at)),
        2 => (track.clone(), 1..4_usize).prop_map(|(own, scene)| Command::ClipClear { track: own.into(), scene: scene.into() }),
        3 => (track.clone(), 0..6_u32).prop_map(|(own, note)| add_pad(own, note)),
        3 => (track.clone(), 1..4_usize, any::<bool>())
            .prop_map(|(own, pad, side)| pan_pad(own, pad, if side { 0.5 } else { -0.5 })),
        1 => track.clone().prop_map(|own| Command::PadsClear { track: own.into() }),
        1 => Just(Command::SceneAdd { name: "B".into() }),
        1 => (1..4_usize).prop_map(|scene| Command::SceneRemove { scene: scene.into() }),
        3 => (track, any::<bool>()).prop_map(|(own, side)| Command::TrackSetMix {
            track: own.into(),
            param: MixParam::Pan,
            value: if side { 0.5 } else { -0.5 },
        }),
    ];
    // まとめて実行すると、途中で失敗するものもある: 何も変わらず、次の答えにも付かない。
    let batch = prop::collection::vec(edit.clone(), 2..4).prop_map(|commands| Request::Batch {
        commands,
        expected: Expected::NOTHING,
        gesture: None,
    });
    prop_oneof![
        20 => edit.prop_map(Request::dispatch),
        6 => batch,
        1 => Just(Request::New { expected: Expected::NOTHING }),
        2 => Just(Request::Show),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(300))]

    /// 答えがなくなっても、入れ替わって届いても、画面のトラックは、全部を渡した表示と番号まで同じか、並びを持っていないと分かる。
    /// 読み直せば、そろう。番号が同じなら、いつも同じ並び。
    #[test]
    fn a_window_has_every_list_or_knows_that_it_has_not(
        steps in prop::collection::vec((requests(), 0..10_u8), 1..40)
    ) {
        let mut sender = Sender::new(long_song(3, 2, false));
        let mut window = Window::default();
        let mut late: Vec<Value> = Vec::new();
        let mut heard_all = true;
        let mut contents: HashMap<(String, Place, u64), Value> = HashMap::new();
        for (request, fate) in steps {
            let Some((answer, mut whole)) = sender.send_beside(&request) else { continue };
            let document = answer["document"].as_str().expect("document").to_owned();
            for (place, own) in lists_in(&mut whole) {
                let at = own["at"].as_u64().expect("a number");
                let known = contents.entry((document.clone(), place, at)).or_insert_with(|| own.clone());
                prop_assert_eq!(&*known, &*own, "1 つの番号に、2 つの並び");
            }
            heard_all &= fate > 3;
            match fate {
                0 => {} // 届かない
                1..=3 => late.push(answer),
                _ => {
                    window.hear(&answer);
                    let own = window.tracks.clone();
                    prop_assert!(window.missing == 0 || !heard_all, "どれも届いたのに、持っていない並びがある");
                    if window.missing == 0 {
                        prop_assert_eq!(&own, &whole["project"]["tracks"]);
                    }
                    if !late.is_empty() && fate % 2 == 0 {
                        window.hear(&late.remove(0));
                        prop_assert_eq!(&own, &window.tracks, "古い答えは、出ているものを変えない");
                    }
                }
            }
        }
        let (answer, whole) = sender.send_beside(&Request::Show).expect("show");
        window.hear(&answer);
        prop_assert_eq!(window.missing, 0);
        prop_assert_eq!(&window.tracks, &whole["project"]["tracks"]);
    }
}
