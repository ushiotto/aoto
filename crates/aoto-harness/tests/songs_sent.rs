//! 曲の並びは、変わったときにだけ画面へ渡る (`aoto_ipc::Opened`)。画面役は、届いた並びを番号と一緒に持つだけのもの
//! (アプリ本体の画面の `logic/heldSongs.ts` と同じ決まり)。

#![cfg(test)]

use std::collections::{BTreeMap, HashMap};

use aoto_app::App;
use aoto_core::{
    Command, EnvelopePoint, EnvelopeTarget, MixParam, PointShape, Project, Session, SongPosition,
};
use aoto_ipc::{Expected, Numbers, Opened, Request, View};
use proptest::prelude::*;
use serde_json::Value;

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

/// どのトラックにも `each` 個ずつ配置を並べる。`lines` なら、どの配置にもエンベロープが 2 本ある。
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
                    shape: PointShape::Linear,
                }],
            };
            if lines {
                session.dispatch(&set).expect("a line");
            }
        }
        let adds: Vec<Command> = (0..each)
            .map(|nth| add(track, f64::from(nth) * 4.0))
            .collect();
        if !adds.is_empty() {
            session.transact(&adds, None, None).expect("a song");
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
        let view = self.app.execute(request).ok()?;
        let view = self.numbers.number(view);
        let shown = match request {
            Request::Show => self.opened.read_all(view),
            _ => self.opened.show(view),
        };
        Some(serde_json::to_value(shown).expect("json"))
    }

    fn view(&self) -> View {
        self.app.view()
    }
}

fn pan(track: usize, value: f32) -> Request {
    Request::dispatch(Command::TrackSetMix {
        track: track.into(),
        param: MixParam::Pan,
        value,
    })
}

/// `json` に並びの付いているトラックの番号 (0 始まり)。
fn sent_in(json: &Value) -> Vec<usize> {
    let tracks = json["project"]["tracks"].as_array().expect("tracks");
    let sent = |track: &Value| track["song"].get("placements").is_some();
    (0..tracks.len()).filter(|at| sent(&tracks[*at])).collect()
}

/// つまみを 1 段回した答えの大きさは、配置の数によらない: 上限の 4,096 個でも、回したトラック 1 本に線つきの 512 個があっても。
#[test]
fn turning_a_knob_never_sends_a_song() {
    for (tracks, each, lines) in [(64, 64, false), (1, 512, true)] {
        let size = |each: u32| {
            let mut sender = Sender::new(long_song(tracks, each, lines));
            let whole = sender.send(&Request::Show).expect("show");
            let songs = if each == 0 { 0 } else { tracks };
            assert_eq!(sent_in(&whole).len(), songs);
            let turned = sender.send(&pan(1, 0.5)).expect("a turn");
            assert_eq!(sent_in(&turned), [0_usize; 0]);
            turned.to_string().len()
        };
        let (none, long) = (size(0), size(each));
        // 残るのは、トラックごとの番号と、revision の桁。
        assert!(long < none + tracks * 32, "{long} bytes, {none} without");
    }
}

/// 送るのは、変わったトラックの並びだけ。クリップの中身・取り消し・やり直しも、番号を進める。
#[test]
fn only_the_track_that_changed_is_sent_and_a_restored_one_is_new() {
    let mut sender = Sender::new(long_song(3, 2, false));
    let run = |command: Command| Request::dispatch(command);
    let mut sent = |request: Request| sent_in(&sender.send(&request).expect("ran"));
    assert_eq!(sent(Request::Show), [0, 1, 2]);
    assert_eq!(sent(run(add(2, 40.0))), [1]);
    assert_eq!(sent(run(Command::Undo)), [1]);
    assert_eq!(sent(run(Command::Redo)), [1]);
    assert_eq!(sent(pan(2, 0.25)), [0_usize; 0]);
    let remove = Command::TrackRemove { track: 2.into() };
    assert_eq!(sent(run(remove)), [0_usize; 0]);
    assert_eq!(sent(run(Command::Undo)), [1], "戻ったトラックは、もう 1 度");
    assert_eq!(sent(Request::Show), [0, 1, 2], "読み直せば、すべて");
    let new = Request::New {
        expected: Expected::NOTHING,
    };
    assert_eq!(sent(new), [0_usize; 0]);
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
        (own["id"].clone(), own["song"]["at"].clone())
    };
    assert_ne!(first["document"], other["document"]);
    assert_eq!(
        track(&first),
        track(&other),
        "番号が重ならないと、試したことにならない"
    );
    assert_eq!((sent_in(&first), sent_in(&other)), (vec![0], vec![0]));
}

/// 画面役: 届いた並びを、番号と一緒に持つ。
#[derive(Default)]
struct Window {
    /// 出している表示の通し番号。
    sequence: Option<u64>,
    document: Option<String>,
    held: HashMap<u64, (u64, Value)>,
    missing: bool,
    /// 出している曲。持っていないものは `None`。
    songs: BTreeMap<u64, Option<Value>>,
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
        let mut songs = BTreeMap::new();
        for track in view["project"]["tracks"].as_array().expect("tracks") {
            let Some(song) = track.get("song") else {
                continue;
            };
            let id = track["id"].as_u64().expect("an id");
            let at = song["at"].as_u64().expect("a number");
            if let Some(placements) = song.get("placements") {
                if self.held.get(&id).is_none_or(|(held, _)| *held < at) {
                    self.held.insert(id, (at, placements.clone()));
                }
            }
            let held = self.held.get(&id).filter(|(held, _)| *held == at);
            let own = song.get("placements").cloned();
            songs.insert(id, own.or_else(|| held.map(|(_, own)| own.clone())));
        }
        if newer {
            self.sequence = Some(sequence);
            self.missing = songs.values().any(Option::is_none);
            self.songs = songs;
        }
    }
}

/// 配置 1 つ: 始まり、終わり、ずらし、クリップの ID・名前・長さ。
type Placed = (f64, f64, f64, u64, String, f64);

/// プロジェクトの曲を、画面に渡す形で。番号は除く。
fn songs_of(project: &Project) -> BTreeMap<u64, Vec<Placed>> {
    let number = |id: Value| id.as_u64().expect("an id");
    let json = |id| serde_json::to_value(id).expect("json");
    let tracks = project.tracks.iter().filter(|own| !own.song.is_empty());
    let placed = |own: &aoto_core::Placement| {
        (
            own.start.to_f64(),
            own.end.to_f64(),
            own.offset.to_f64(),
            number(json(own.clip.id)),
            own.clip.name.clone(),
            own.clip.length_beats,
        )
    };
    tracks
        .map(|own| {
            let id = serde_json::to_value(own.id).expect("json");
            (number(id), own.song.iter().map(placed).collect())
        })
        .collect()
}

fn read(song: &Value) -> Vec<Placed> {
    let placed = song.as_array().expect("placements").iter();
    let number = |own: &Value| own.as_f64().expect("a number");
    placed
        .map(|own| {
            let clip = &own["clip"];
            (
                number(&own["start"]),
                number(&own["end"]),
                number(&own["offset"]),
                clip["id"].as_u64().expect("an id"),
                clip["name"].as_str().expect("a name").to_owned(),
                number(&clip["length_beats"]),
            )
        })
        .collect()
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
            scene: serde_json::from_value(serde_json::json!({ "clip": clip })).expect("a clip"),
            beats: f64::from(beats),
        }),
        3 => Just(Command::Undo),
        3 => Just(Command::Redo),
        1 => track.clone().prop_map(|own| Command::TrackRemove { track: own.into() }),
        3 => (track, any::<bool>()).prop_map(|(own, side)| Command::TrackSetMix {
            track: own.into(),
            param: MixParam::Pan,
            value: if side { 0.5 } else { -0.5 },
        }),
    ];
    prop_oneof![
        20 => edit.prop_map(Request::dispatch),
        1 => Just(Request::New { expected: Expected::NOTHING }),
        2 => Just(Request::Show),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// 答えがなくなっても、入れ替わって届いても、画面の曲はアプリのものと同じか、持っていないと分かる。読み直せば、そろう。
    /// 番号が同じなら、いつも同じ並び。
    #[test]
    fn a_window_has_the_song_or_knows_that_it_has_not(
        steps in prop::collection::vec((requests(), 0..10_u8), 1..40)
    ) {
        let mut sender = Sender::new(long_song(3, 2, false));
        let mut window = Window::default();
        let mut late: Vec<Value> = Vec::new();
        let mut contents: HashMap<(String, u64, u64), Value> = HashMap::new();
        for (request, fate) in steps {
            let Some(answer) = sender.send(&request) else { continue };
            let document = answer["document"].as_str().expect("document").to_owned();
            for track in answer["project"]["tracks"].as_array().expect("tracks") {
                if let Some(own) = track["song"].get("placements") {
                    let id = track["id"].as_u64().expect("an id");
                    let at = track["song"]["at"].as_u64().expect("a number");
                    let known = contents.entry((document.clone(), id, at)).or_insert_with(|| own.clone());
                    prop_assert_eq!(&*known, own, "1 つの番号に、2 つの並び");
                }
            }
            match fate {
                0 => {} // 届かない
                1..=3 => late.push(answer),
                _ => {
                    window.hear(&answer);
                    if !late.is_empty() && fate % 2 == 0 {
                        window.hear(&late.remove(0));
                    }
                }
            }
            let now = sender.view();
            if window.sequence == Some(now.sequence) {
                let wanted = songs_of(&now.project);
                prop_assert_eq!(window.songs.len(), wanted.len());
                for (id, song) in &window.songs {
                    match song {
                        Some(song) => prop_assert_eq!(&read(song), &wanted[id]),
                        None => prop_assert!(window.missing),
                    }
                }
            }
        }
        window.hear(&sender.send(&Request::Show).expect("show"));
        prop_assert!(!window.missing);
        let shown: BTreeMap<_, _> = window.songs.iter().map(|(id, own)| (*id, read(own.as_ref().expect("whole")))).collect();
        prop_assert_eq!(shown, songs_of(&sender.view().project));
    }
}
