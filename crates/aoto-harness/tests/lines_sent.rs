//! 開いている曲の時間の線の点は、読んだときと、変わったときにだけ画面へ渡る (`aoto_ipc::Opened`)。ほかの線は、先と点の数と番号だけ。

#![cfg(test)]

use std::collections::HashMap;

use aoto_app::App;
use aoto_core::{
    line_to, Command, EnvelopePoint, Host, HostRef, LineHome, MixParam, PointShape, Session,
};
use aoto_ipc::{Expected, LineDetail, Numbers, Opened, Request};
use proptest::prelude::*;
use serde_json::Value;

const PAN: &str = "track_mix/pan";
const VOLUME: &str = "track_mix/volume_db";

/// 線の持ち主。0 は、マスター。
fn host(track: usize) -> HostRef {
    if track == 0 {
        Host::Master
    } else {
        track.into()
    }
}

/// 点が `count` 個の線を書く。`shift` は、中身の違い。
fn draw(track: usize, to: &str, count: u32, shift: f32) -> Command {
    let point = |at: u32| EnvelopePoint {
        beat: f64::from(at) * 0.25,
        value: aoto_core::ParamValue::Number(shift * (at % 2) as f32),
        shape: PointShape::Linear,
    };
    Command::EnvelopeSet {
        track: host(track),
        scene: LineHome::Song,
        target: to.parse().expect("a target"),
        points: (0..count).map(point).collect(),
    }
}

fn clear(track: usize, to: &str) -> Command {
    Command::EnvelopeClear {
        track: host(track),
        scene: LineHome::Song,
        target: to.parse().expect("a target"),
    }
}

fn pan(track: usize, value: f32) -> Command {
    Command::TrackSetMix {
        track: track.into(),
        param: MixParam::Pan,
        value,
    }
}

fn read(track: usize, to: &str) -> Request {
    Request::LineDetail {
        track: host(track),
        target: to.parse().expect("a target"),
    }
}

/// トラック 2 つと、リターン 1 つ。どれにも、線が 2 つ。マスターには、音量の線。
fn session(points: u32) -> Session {
    let mut session = Session::default();
    let mut steps = vec![
        Command::TrackAdd { name: "a".into() },
        Command::TrackAdd { name: "b".into() },
        Command::ReturnAdd { name: "r".into() },
    ];
    for track in 1..=3 {
        steps.extend([PAN, VOLUME].map(|to| draw(track, to, points, -0.5)));
    }
    steps.push(draw(0, VOLUME, points, -0.5));
    for step in &steps {
        session.dispatch(step).expect("setup");
    }
    session
}

/// アプリと、画面へ送る口 (`src-tauri` の `give` と同じ分け方)。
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

    fn send(&mut self, request: &Request) -> Option<Value> {
        let view = self.app.execute(request).ok()?;
        let view = self.numbers.number(view);
        let shown = match request {
            Request::LineDetail { .. } => self.opened.read(view),
            Request::Show => self.opened.read_all(view),
            _ => self.opened.show(view),
        };
        Some(serde_json::to_value(shown).expect("json"))
    }

    fn run(&mut self, command: Command) -> Value {
        self.send(&Request::dispatch(command)).expect("ran")
    }
}

/// 付いてきた線。
fn sent(view: &Value) -> Option<LineDetail> {
    let own = view["project"].get("open_line")?;
    Some(serde_json::from_value(own.clone()).expect("a line"))
}

/// 要約の並びにある、線 `track` (ID) の `target` の番号と点の数。
fn listed(view: &Value, track: &Value, target: &Value) -> Option<(u64, u64)> {
    let project = &view["project"];
    let mut tracks = project["tracks"].as_array()?.iter();
    let own = if track == "master" {
        &project["master"]
    } else {
        tracks.find(|own| own["id"] == *track)?
    };
    let mut lines = own.get("lines")?.as_array()?.iter();
    let line = lines.find(|line| line["target"] == *target)?;
    Some((line["at"].as_u64()?, line["points"].as_u64()?))
}

/// つまみを 1 段回した答えの大きさは、点の数によらない。開いていても同じ。
#[test]
fn turning_a_knob_never_sends_a_line() {
    let size = |points: u32| {
        let mut sender = Sender::new(session(points));
        let opened = sender.send(&read(3, PAN)).expect("read");
        let line = sent(&opened).expect("the line");
        assert_eq!(line.line.points.len(), points as usize);
        assert!(opened.get("line_detail").is_none(), "画面には 1 度だけ");
        let turned = sender.run(pan(1, 0.25));
        assert_eq!(sent(&turned), None);
        turned.to_string().len()
    };
    let (few, many) = (size(1), size(4096));
    assert!(many < few + 100, "{many} bytes, {few} with one point");
}

/// 付くのは、開いている線が変わったときだけ。消えて戻っても、付く。別の線を開けば、前のものは付かない。
#[test]
fn only_the_open_line_is_sent_and_only_when_it_changed() {
    let mut sender = Sender::new(session(2));
    let points = |view: &Value| sent(view).map(|own| own.line.points.len());
    assert_eq!(points(&sender.send(&Request::Show).expect("show")), None);
    assert_eq!(points(&sender.send(&read(1, PAN)).expect("read")), Some(2));
    assert_eq!(points(&sender.run(draw(1, VOLUME, 5, -1.0))), None);
    assert_eq!(points(&sender.run(draw(2, PAN, 5, -1.0))), None);
    assert_eq!(points(&sender.run(draw(1, PAN, 3, -0.5))), Some(3));
    assert_eq!(
        points(&sender.run(pan(1, 0.25))),
        None,
        "渡したものは、もう付かない"
    );
    assert_eq!(points(&sender.run(Command::Undo)), None, "戻ったのは、パン");
    assert_eq!(points(&sender.run(Command::Undo)), Some(2));
    assert_eq!(points(&sender.run(clear(1, PAN))), None);
    assert_eq!(points(&sender.run(Command::Undo)), Some(2));
    assert_eq!(points(&sender.send(&read(2, PAN)).expect("read")), Some(5));
    assert_eq!(points(&sender.run(draw(1, PAN, 4, -0.5))), None);
    // 線のない先は、読めない。開いているものは、そのまま。
    sender.run(clear(1, VOLUME));
    assert!(sender.send(&read(1, VOLUME)).is_none());
    assert_eq!(points(&sender.run(draw(2, PAN, 1, -0.5))), Some(1));
}

/// 開いた文書の線は、どれも同じ番号から始まる。別の文書の線は、開いていることにならない。
#[test]
fn a_line_of_another_document_is_not_the_open_one() {
    let mut sender = Sender::new(session(2));
    let first = sender.send(&read(1, PAN)).expect("read");
    sender.app = App::new(session(3), |_| {});
    let other = sender.run(draw(1, PAN, 4, -0.5));
    assert_ne!(first["document"], other["document"]);
    assert_eq!(sent(&other), None);
}

fn requests() -> impl Strategy<Value = Request> {
    let track = || 1..=3_usize;
    let to = || prop_oneof![Just(PAN), Just(VOLUME)];
    let edit = prop_oneof![
        5 => (0..=3_usize, to(), 1..5_u32, any::<bool>())
            .prop_map(|(own, to, count, side)| draw(own, to, count, if side { -0.5 } else { -0.25 })),
        2 => (0..=3_usize, to()).prop_map(|(own, to)| clear(own, to)),
        3 => Just(Command::Undo),
        3 => Just(Command::Redo),
        1 => track().prop_map(|own| Command::TrackRemove { track: own.into() }),
        2 => (track(), any::<bool>()).prop_map(|(own, side)| pan(own, if side { 0.5 } else { -0.5 })),
    ];
    prop_oneof![
        16 => edit.prop_map(Request::dispatch),
        5 => (0..=3_usize, to()).prop_map(|(own, to)| read(own, to)),
        1 => Just(Request::New { expected: Expected::NOTHING }),
        1 => Just(Request::Show),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// 画面役は、付いてきた点を番号と一緒に持つ。番号が合うあいだ、持っている点は、アプリのものと同じ。どの答えも届くなら、読んだ線は、
    /// 読み直さなくても、いつもそろっている。
    #[test]
    fn a_window_that_hears_everything_always_has_the_open_line(
        steps in prop::collection::vec(requests(), 1..40)
    ) {
        let mut sender = Sender::new(session(2));
        // 開いている線: 文書、トラック、先。
        let mut open: Option<(Value, Value, Value)> = None;
        let mut held: Option<(u64, LineDetail)> = None;
        let mut contents: HashMap<(String, u64), LineDetail> = HashMap::new();
        for request in steps {
            let Some(answer) = sender.send(&request) else { continue };
            if let Some(own) = sent(&answer) {
                let json = serde_json::to_value(&own).expect("json");
                let place = (answer["document"].clone(), json["track"].clone(), json["line"]["target"].clone());
                let (at, count) = listed(&answer, &place.1, &place.2).expect("listed");
                prop_assert_eq!(count, own.line.points.len() as u64);
                let known = contents.entry((format!("{place:?}"), at)).or_insert_with(|| own.clone());
                prop_assert_eq!(&*known, &own, "1 つの番号に、2 つの中身");
                open = Some(place);
                held = Some((at, own));
            }
            let Some((document, track, target)) = &open else { continue };
            if answer["document"] != *document {
                continue;
            }
            let Some((at, _)) = listed(&answer, track, target) else { continue };
            let (held_at, held) = held.as_ref().expect("held");
            prop_assert_eq!(*held_at, at, "開いている線が、付いてこなかった");
            let project = sender.app.view().project;
            let lines = project.lines_of(held.track).expect("the track");
            prop_assert_eq!(line_to(lines, held.line.target), Some(&held.line));
        }
    }
}
