//! 重ねて弾いた音は、録り終える前に、次の周からクリップから聞こえる (#474)。聞こえるものは、置くものと同じ。

use aoto_core::{
    Instrument, LaunchQuantize, NewNote, Note, ParamId, QuantizeGrid, MAX_COUNTER,
    MAX_NOTES_PER_CLIP,
};
use aoto_engine::live::LiveDeed;

use super::notes::{hand_over, key, session, start, STOP};
use super::rig::*;

/// クリップの 1 周 (120 BPM の 2 拍) のフレーム数と、ミリ秒。
const LAP: u64 = 48_000;
const LAP_MS: u64 = 1_000;

const BASE: NewNote = NewNote {
    pitch: 48,
    start: 0.0,
    length: 0.25,
    velocity: 100,
};

/// 2 拍のクリップが鳴り始めるところ。`keys` を弾く。
fn playing(instrument: Instrument, keys: Vec<(u64, LiveDeed)>) -> Rig {
    let mut session = session(120.0);
    for command in [
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        Command::DeviceSetParam {
            track: 1.into(),
            device: 1.into(),
            param: ParamId::Instrument,
            value: ParamValue::Instrument(instrument),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "c".into(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: 2.0,
        },
        added(vec![BASE]),
    ] {
        session.dispatch(&command).expect("setup");
    }
    let mut rig = Rig::of(session);
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.run(Command::TransportStart);
    hand_over(&rig, keys);
    rig
}

fn added(notes: Vec<NewNote>) -> Command {
    Command::NotesAdd {
        track: 1.into(),
        scene: 1.into(),
        notes,
    }
}

/// [`playing`] に、重ねて録り始めたもの。
fn dubbing(instrument: Instrument, keys: Vec<(u64, LiveDeed)>, grid: Option<QuantizeGrid>) -> Rig {
    let mut rig = playing(instrument, keys);
    let mut request = start(1);
    if let Request::RecordStart { quantize, .. } = &mut request {
        *quantize = grid;
    }
    rig.app.execute(&request).expect("started");
    rig
}

fn stop(rig: &mut Rig) {
    rig.app.execute(&STOP).expect("stopping");
}

fn sound(rig: &Rig) -> Vec<u32> {
    let stage = rig.deck.0.lock().expect("stage");
    stage.out.iter().map(|own| own.to_bits()).collect()
}

/// 違いが始まるフレーム。
fn apart(a: &[u32], b: &[u32]) -> Option<usize> {
    assert_eq!(a.len(), b.len());
    let at = a.iter().zip(b).position(|(a, b)| a != b);
    at.map(|at| at / 2)
}

fn lap(sound: &[u32], lap: usize) -> &[u32] {
    let size = usize::try_from(LAP).expect("small") * 2;
    &sound[lap * size..(lap + 1) * size]
}

/// いままでに鳴り始めた発音の数 (手で弾いたものも)。
fn started(rig: &Rig) -> u64 {
    rig.deck.0.lock().expect("stage").engine.census().started
}

fn published(rig: &Rig) -> usize {
    rig.deck.0.lock().expect("stage").published
}

type Shape = (u8, u64, u64, u8);

fn shape(note: &Note) -> Shape {
    let (start, length) = (note.start.to_bits(), note.length.to_bits());
    (note.pitch, start, length, note.velocity)
}

/// いま、文書のノートに足して鳴らしているもの。
fn heard(rig: &Rig) -> Vec<Shape> {
    let dub = rig.app.document().dub();
    let notes = dub.and_then(aoto_engine::plan::Dub::notes);
    let notes = notes.into_iter().flat_map(|own| own.iter());
    let own = notes.filter(|own| own.id.get() > MAX_COUNTER);
    own.map(shape).collect()
}

/// 2 周めに弾いた音が、3 周めから鳴る。文書のノートとして足したものと、録り終えたあとまで、1 ビットも違わない。
#[test]
fn a_lap_is_heard_in_the_next_one_as_if_it_were_in_the_clip() {
    let keys = || vec![key(60_000, 72, Some(90)), key(66_000, 72, None)];
    let mut rig = dubbing(Instrument::Saw, keys(), None);
    let mut edited = playing(Instrument::Saw, keys());
    let before = rig.app.document().session().clone();
    rig.play(1_500);
    edited.play(1_500);
    edited.run(added(vec![NewNote {
        pitch: 72,
        start: 0.5,
        length: 0.25,
        velocity: 90,
    }]));
    rig.play(2_000);
    assert_eq!(rig.app.document().session(), &before, "文書は変わらない");
    assert_eq!(heard(&rig).len(), 1);
    stop(&mut rig);
    rig.play(1_500);
    edited.play(3_500);
    assert_eq!(rig.clip(0).notes(), edited.clip(0).notes());
    let (own, other) = (sound(&rig), sound(&edited));
    assert_eq!(apart(&own, &other), None);
    let quiet = sound(&{
        let mut quiet = playing(Instrument::Saw, vec![]);
        quiet.play(5_000);
        quiet
    });
    assert_eq!(apart(&own, &quiet), Some(60_001), "手 (波形の頭は 0)");
    assert!(lap(&own, 2) != lap(&quiet, 2), "次の周");
}

/// 置いたあとの音は、書き出したものとも、開き直して鳴らしたものとも、ハットの雑音まで同じ。
#[test]
fn a_settled_hat_is_the_hat_of_the_document() {
    let keys = vec![key(60_000, 72, Some(90)), key(66_000, 72, None)];
    let mut rig = dubbing(Instrument::Hat, keys, None);
    rig.play(2_900);
    stop(&mut rig);
    rig.play(2_100);
    let live = sound(&rig);
    // 鳴らし続けた 5 周めと、頭から鳴らした 1 周め。
    let text = aoto_file::format::encode(rig.app.document().session()).expect("a file");
    let mut again = Rig::of(aoto_file::format::decode(&text).expect("the same file"));
    again.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    again.run(Command::TransportStart);
    again.play(5_000);
    let again = sound(&again);
    assert_eq!(apart(lap(&live, 4), lap(&again, 4)), None, "開き直したもの");
    let session = rig.app.document().session();
    let (project, runtime) = (session.project(), session.runtime());
    let rendered = aoto_engine::render_offline(project, runtime, RATE, again.len() / 2);
    let rendered: Vec<u32> = rendered.iter().map(|own| own.to_bits()).collect();
    assert_eq!(apart(lap(&live, 4), lap(&rendered, 4)), None, "書き出し");
}

/// 鳴っている途中で終えても、切れず、2 度鳴らない。次のブロックには、どの発音も文書の ID になっている。
#[test]
fn a_note_sounding_when_the_take_ends_goes_on_as_the_documents() {
    let keys = || vec![key(60_000, 72, Some(90)), key(90_000, 72, None)];
    let [mut ended, mut going] = [(); 2].map(|()| dubbing(Instrument::Saw, keys(), None));
    ended.play(2_700);
    let names = |rig: &Rig| -> Vec<u64> {
        let stage = rig.deck.0.lock().expect("stage");
        stage.engine.held().map(|own| own.2.get()).collect()
    };
    assert!(
        names(&ended).iter().any(|id| *id > MAX_COUNTER),
        "仮の ID で鳴っている"
    );
    let before = started(&ended);
    stop(&mut ended);
    // 終わりの印を読む見回りまでと、置いたあとの計画の、はじめのブロック。
    ended.play(50);
    ended.play(10);
    let after = names(&ended);
    assert!(
        !after.is_empty() && after.iter().all(|id| *id <= MAX_COUNTER),
        "{after:?}"
    );
    assert_eq!(started(&ended), before);
    let dub = ended.app.document().dub().expect("passed");
    assert_eq!(dub.passed().len(), 1);
    ended.play(2_240);
    assert_eq!(ended.app.document().dub(), None, "1 周したら忘れる");
    going.play(5_000);
    assert_eq!(apart(&sound(&ended), &sound(&going)), None);
}

/// アルペジエーターとコードが作った音も、もとのノートと一緒に、鳴り続けて、終わる。
#[test]
fn made_notes_go_on_as_the_documents_too() {
    use aoto_core::DeviceKind::{Arpeggiator, Chord};
    for kinds in [vec![Chord], vec![Arpeggiator], vec![Chord, Arpeggiator]] {
        let keys = || vec![key(60_000, 72, Some(90)), key(90_000, 72, None)];
        let [mut ended, mut going] = [(); 2].map(|()| {
            let mut rig = dubbing(Instrument::Saw, keys(), None);
            for kind in &kinds {
                rig.run(Command::DeviceInsert {
                    track: 1.into(),
                    kind: *kind,
                    position: 1,
                    chain: None,
                });
            }
            rig
        });
        ended.play(2_700);
        stop(&mut ended);
        ended.play(2_300);
        going.play(5_000);
        assert_eq!(apart(&sound(&ended), &sound(&going)), None, "{kinds:?}");
        assert!(ended.app.view().note_recorded.is_some());
    }
}

/// 格子がうしろへ寄せても、弾いた周では、手の 1 度だけ。
#[test]
fn a_strike_moved_later_by_the_grid_is_not_heard_twice() {
    // 0.6 拍で押し、0.65 拍で離す。置くのは 1 拍で、離してから線までに、足す見回りが入る。もう 1 つは、次の頭へ寄る。
    let from = [(48_000 + 14_400, 72), (48_000 + 42_000, 74)];
    let keys = from.map(|(at, pitch)| [key(at, pitch, Some(90)), key(at + 1_200, pitch, None)]);
    let grid = Some(QuantizeGrid::Quarter);
    let mut rig = dubbing(Instrument::Saw, keys.concat(), grid);
    let mut laps = Vec::new();
    let mut last = 0;
    for _ in 0..5 {
        rig.play(LAP_MS);
        let now = started(&rig);
        laps.push(now - last);
        last = now;
    }
    // もとのノートと、手の 2 度。3 周めの頭は、いま弾いたばかりのものなので鳴らず、4 周めから。
    assert_eq!(laps, [1, 3, 2, 3, 3]);
    let own = heard(&rig);
    let own: Vec<_> = own
        .iter()
        .map(|own| (own.0, f64::from_bits(own.1)))
        .collect();
    assert_eq!(own, [(74, 0.0), (72, 1.0)]);
}

/// 頭を越えて押さえている鍵は、離すまで足さない。離したあとは、置くときと同じ 2 つになる。
#[test]
fn a_key_held_over_the_head_waits_until_it_is_let_go() {
    let keys = vec![key(84_000, 72, Some(90)), key(108_000, 72, None)];
    let mut rig = dubbing(Instrument::Saw, keys, None);
    rig.play(2_200);
    assert_eq!(heard(&rig), []);
    assert_eq!(started(&rig), 4);
    rig.play(1_800);
    let own = heard(&rig);
    assert_eq!(own.len(), 2);
    // 1.5 拍は 2 度、頭は 1 度。
    assert_eq!(started(&rig), 4 + 1 + 3);
    stop(&mut rig);
    rig.play(100);
    let placed: Vec<_> = rig.clip(0).notes()[1..].iter().map(shape).collect();
    assert_eq!(own, placed);
}

/// 計画は、鍵 1 つごとではなく、1 周から余裕 (250 ms) を引いた長さに、多くて 1 度: 4 周 (192,000 フレーム) に、36,000 ごと。
#[test]
fn a_busy_lap_costs_one_plan() {
    let keys = (0..64_u64).flat_map(|at| {
        let (from, pitch) = (at * 3_000 + 100, 60 + u8::try_from(at % 16).expect("small"));
        [key(from, pitch, Some(90)), key(from + 1_500, pitch, None)]
    });
    let mut rig = dubbing(Instrument::Saw, keys.collect(), None);
    let before = published(&rig);
    rig.play(6 * LAP_MS);
    let plans = published(&rig) - before;
    assert_eq!(heard(&rig).len(), 64);
    assert!((4..=6).contains(&plans), "{plans}");
}

/// 画面には、鍵を離したら、次の見回りで、置くところのノートが届く。もう届いたものは、送り直さない。集めると、置いたものと同じ。
#[test]
fn a_note_is_shown_when_its_key_is_let_go() {
    // 押さえたままの鍵 (72) は、あとから弾いた 74 より後に届く。76 は、継ぎ目を越えて 2 つ。
    let keys = vec![
        key(60_000, 72, Some(90)),
        key(66_000, 74, Some(90)),
        key(70_000, 74, None),
        key(130_000, 72, None),
        key(140_000, 76, Some(90)),
        key(150_000, 76, None),
    ];
    for grid in [None, Some(QuantizeGrid::Eighth)] {
        let mut rig = dubbing(Instrument::Saw, keys.clone(), grid);
        let mut told = Vec::new();
        for turn in 1..=80_u64 {
            rig.play(50);
            told.extend(rig.app.overdub_change(false).map(|own| (turn * 2_400, own)));
        }
        let at: Vec<_> = told.iter().map(|(at, _)| *at).collect();
        assert_eq!(at.len(), 3, "鍵を離すたびに 1 度");
        for (at, up) in at.iter().zip([70_000, 130_000, 150_000]) {
            assert!((up..=up + 2 * 2_400).contains(at), "{up} に離して {at}");
        }
        for (at, (_, own)) in told.iter().enumerate() {
            assert_eq!((own.number as usize, own.whole), (at + 1, at == 0));
        }
        let mut shown: Vec<_> = told.iter().flat_map(|own| own.1.notes.clone()).collect();
        let whole = rig.app.overdub_change(true).expect("all");
        assert_eq!((whole.number, whole.whole), (4, true));
        assert_eq!(rig.app.overdub_change(false), None);
        stop(&mut rig);
        rig.play(100);
        assert_eq!(rig.app.overdub_change(true), None);
        let clip = rig.clip(0);
        let mut placed: Vec<_> = clip.notes()[1..].iter().map(NewNote::like).collect();
        for notes in [&mut shown, &mut placed] {
            notes.sort_by(|a, b| {
                (a.pitch, a.start)
                    .partial_cmp(&(b.pitch, b.start))
                    .expect("numbers")
            });
        }
        assert_eq!(shown, placed);
        assert_eq!(whole.notes.len(), placed.len());
    }
}

/// 見せたものが変わるのは、クリップを縮めたときと、入りきらないとき。そのときは、すべてを送り直す。ほかの編集では、送らない。
#[test]
fn what_was_shown_is_sent_again_only_when_it_changed() {
    let keys = vec![
        key(60_000, 72, Some(90)),
        key(66_000, 72, None),
        key(84_000, 74, Some(90)),
        key(86_000, 74, None),
    ];
    let mut rig = dubbing(Instrument::Saw, keys, None);
    rig.play(2_500);
    assert_eq!(rig.app.overdub_change(false).expect("both").notes.len(), 2);
    rig.run(added(vec![BASE]));
    assert_eq!(rig.app.overdub_change(false), None);
    rig.run(Command::ClipSetLength {
        track: 1.into(),
        scene: 1.into(),
        beats: 1.0,
    });
    let less = rig.app.overdub_change(false).expect("fewer");
    assert_eq!((less.whole, less.notes.len()), (true, 1));
    rig.run(Command::Undo);
    let again = rig.app.overdub_change(false).expect("both again");
    assert_eq!((again.whole, again.notes.len()), (true, 2));
    // ほかの編集でクリップが埋まり、あと 1 つしか入らない。
    let there = rig.clip(0).notes().len();
    rig.run(added(vec![BASE; MAX_NOTES_PER_CLIP - there - 1]));
    let cut = rig.app.overdub_change(false).expect("one");
    assert_eq!((cut.whole, cut.notes.len()), (true, 1));
}

/// クリップを鳴らし直しても押さえたままの鍵は、開き直した画面にも、離すまで出さない (そこまでの長さが、もう分かっていても)。
#[test]
fn a_key_held_over_a_relaunch_is_shown_when_let_go() {
    let keys = vec![
        key(60_000, 74, Some(90)),
        key(66_000, 74, None),
        key(84_000, 72, Some(90)),
        key(120_000, 72, None),
    ];
    let mut rig = dubbing(Instrument::Saw, keys, None);
    rig.play(2_000);
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(300);
    let whole = rig.app.overdub_change(true).expect("one");
    let pitches: Vec<_> = whole.notes.iter().map(|own| own.pitch).collect();
    assert_eq!(pitches, [74]);
    rig.play(500);
    let more = rig.app.overdub_change(false).expect("the held one");
    assert!(!more.whole && more.notes.iter().all(|own| own.pitch == 72));
}

/// ほかの編集と Undo のあいだも残る。クリップを消せば、先に置かれて、音は止まる。別の文書には、持ち越さない。
#[test]
fn what_was_added_follows_the_document() {
    let keys = || vec![key(60_000, 72, Some(90)), key(66_000, 72, None)];
    let mut rig = dubbing(Instrument::Saw, keys(), None);
    rig.play(3_100);
    let own = heard(&rig);
    assert_eq!(own.len(), 1);
    rig.run(Command::TempoSet { bpm: 121.0 });
    rig.run(added(vec![BASE]));
    assert_eq!(heard(&rig), own);
    let dub = rig
        .app
        .document()
        .dub()
        .and_then(aoto_engine::plan::Dub::notes);
    assert_eq!(dub.expect("notes").len(), 3, "新しいノートの上に重なる");
    rig.run(Command::Undo);
    rig.run(Command::Undo);
    assert_eq!(heard(&rig), own);
    rig.run(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    assert_eq!(heard(&rig), []);
    rig.play(100);
    assert_eq!(rig.deck.0.lock().expect("stage").engine.held().count(), 0);
    rig.run(Command::Undo);
    assert_eq!(rig.clip(0).notes().len(), 2, "消す前に置いてある");

    let mut rig = dubbing(Instrument::Saw, keys(), None);
    rig.play(3_100);
    let new = Request::New {
        expected: Expected::NOTHING,
    };
    rig.app.execute(&new).expect("a new document");
    assert_eq!(rig.app.document().dub(), None);
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// どう弾いても、いつ終えても、文書は終えるまで変わらず、聞こえていたものは、置かれたものと同じ。終えたときに音は変わらない。
    #[test]
    fn what_is_heard_is_what_is_placed(
        // (前の鍵からのフレーム、押さえるフレーム、高さ、強さ)
        presses in prop::collection::vec((1_u64..30_000, 1_u64..60_000, 60_u8..72, 1_u8..=127), 1..10),
        grid in prop::option::of(prop::sample::select(QuantizeGrid::ALL)),
        // 弾き終えてから 1 周より長く。10 ms の数。
        wait in 160_u64..320,
    ) {
        let mut keys = Vec::new();
        let (mut now, mut last) = (0, 0);
        let mut free = [0_u64; 128];
        for (gap, held, pitch, velocity) in presses {
            now += gap;
            let own = &mut free[usize::from(pitch)];
            if now > *own {
                *own = now + held;
                last = last.max(*own);
                keys.push(key(now, pitch, Some(velocity)));
                keys.push(key(now + held, pitch, None));
            }
        }
        let [mut ended, mut going] = [keys.clone(), keys].map(|keys| dubbing(Instrument::Saw, keys, grid));
        let before = ended.app.document().session().clone();
        let end = (last / BLOCK + wait) * BLOCK_MS + 1_000;
        // 画面に見せるものは、離すたびに集めても、置いたものと同じ。
        let mut shown = Vec::new();
        for _ in 0..end.div_ceil(50) {
            ended.play(50);
            shown.extend(ended.app.overdub_change(false).map_or_default(|own| own.notes));
        }
        prop_assert_eq!(ended.app.document().session(), &before);
        let own = heard(&ended);
        stop(&mut ended);
        ended.play(1_500);
        let clip = ended.clip(0);
        let placed: Vec<Shape> = clip.notes()[1..].iter().map(shape).collect();
        let bits = |own: &NewNote| (own.pitch, own.start.to_bits(), own.length.to_bits(), own.velocity);
        let mut shown: Vec<Shape> = shown.iter().map(bits).collect();
        let mut sorted = placed.clone();
        shown.sort_unstable();
        sorted.sort_unstable();
        prop_assert_eq!(shown, sorted);
        prop_assert_eq!(own, placed);
        prop_assert_eq!(ended.app.document().session().revision().get(), before.revision().get() + 1);
        going.play(end.div_ceil(50) * 50 + 1_500);
        prop_assert_eq!(apart(&sound(&ended), &sound(&going)), None);
    }
}
