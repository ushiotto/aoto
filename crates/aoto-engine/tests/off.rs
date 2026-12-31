//! オフのトラック (`track-set-off`、#361) の、エンジン全体を通した決まり。
//!
//! - オフのトラックは、鳴らしていないトラックと同じ: ほかのトラックの音は 1 ビットも違わず、仕事も増えない。
//! - 切ると、出ていく音のすべて (出力、センド、鍵) が 5 ms で閉じる。リターンの余韻は、最後まで鳴る。
//! - 戻すと、余韻のない状態で、いまの位置から鳴る。いつ切ったかは、音に残らない。
//! - いつ、どれだけ速く切り替えても、ブロックの切り方と、同じ中身の計画が何度届くかによらない。

#![cfg(test)]

use aoto_core::{
    Command, DeviceKind, Generation, LaunchQuantize, MidiMessage, ParamId, Session, TrackRef,
};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use proptest::prelude::*;

const RATE: u32 = 48_000;
/// 5 ms。
const SWITCH: usize = 240;
/// 120 BPM での 1 拍。
const BEAT: usize = 24_000;

fn edited(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

fn off(track: usize, off: bool) -> Command {
    Command::TrackSetOff {
        track: track.into(),
        off,
    }
}

fn mute(track: usize) -> Command {
    Command::TrackSetMute {
        track: track.into(),
        muted: true,
    }
}

fn launch(track: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: 1.into(),
    }
}

fn insert(track: usize, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    }
}

fn send(track: usize, to: usize, pre: bool) -> [Command; 2] {
    let (track, to): (TrackRef, TrackRef) = (track.into(), to.into());
    [
        Command::SendSet {
            track,
            to,
            level_db: -3.0,
        },
        Command::SendSetPre { track, to, pre },
    ]
}

/// ノートのトラックを `tracks` 本。どれも 4 拍のクリップに、長いノートと短いノート。まだ起動していない。
fn voices(tracks: usize) -> Session {
    let mut all = vec![
        Command::SceneAdd { name: "A".into() },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        Command::TempoSet { bpm: 120.0 },
    ];
    for track in 1..=tracks {
        let at: TrackRef = track.into();
        all.push(Command::TrackAdd { name: "V".into() });
        all.push(Command::ClipSet {
            track: at,
            scene: 1.into(),
            name: "c".into(),
        });
        let notes = [(0.0, 0.1), (0.2, 1.5), (2.0, 0.05), (3.0, 0.9)];
        all.extend(notes.map(|(start, length)| Command::NoteAdd {
            track: at,
            scene: 1.into(),
            pitch: 40 + 5 * u8::try_from(track).expect("pitch"),
            start,
            length,
            velocity: 100,
        }));
    }
    edited(&Session::default(), &all)
}

/// トラック 1 が、あらゆる道で音を出すもの: 前からと後ろからのセンド (3 と 4)、トラック 2 のコンプレッサーの鍵、グループ 5 への出力。
/// 自分のチェーンにも、リターン 3 にも、余韻の長いディレイがある。
fn studio() -> Session {
    let mut all = vec![
        Command::ReturnAdd { name: "R".into() },
        Command::ReturnAdd { name: "S".into() },
        Command::GroupAdd { name: "G".into() },
        Command::TrackSetOutput {
            track: 1.into(),
            group: Some(5.into()),
        },
        insert(1, 2, DeviceKind::Delay),
        insert(2, 2, DeviceKind::Compressor),
        Command::DeviceSetKey {
            track: 2.into(),
            device: 2.into(),
            source: Some(1.into()),
        },
        insert(3, 1, DeviceKind::Delay),
        insert(4, 1, DeviceKind::Saturator),
    ];
    all.extend(send(1, 3, true));
    all.extend(send(1, 4, false));
    edited(&voices(2), &all)
}

fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        RATE,
    )
}

/// `sizes` をくり返す長さのブロックで、`frames` フレーム鳴らす。`again` なら、ブロックのたびに、同じ中身の計画を新しく渡す。
fn render(
    engine: &mut Engine,
    session: &Session,
    frames: usize,
    (sizes, again): (&[usize], bool),
) -> Vec<u32> {
    let mut out = vec![0.0f32; frames * 2];
    let mut rest = out.as_mut_slice();
    let mut own = plan(session);
    for size in sizes.iter().cycle() {
        if rest.is_empty() {
            break;
        }
        let (now, later) = rest.split_at_mut((size * 2).min(rest.len()));
        engine.render(&own, now);
        if again {
            own = plan(session);
        }
        rest = later;
    }
    out.iter().map(|x| x.to_bits()).collect()
}

const WHOLE: (&[usize], bool) = (&[512], false);

fn silent(bits: &[u32]) -> bool {
    bits.iter().all(|x| f32::from_bits(*x) == 0.0)
}

/// `edits` の (フレーム, 編集) を順に当てながら、`total` フレームまで。
fn perform(
    base: &Session,
    edits: &[(usize, Command)],
    total: usize,
    how: (&[usize], bool),
) -> (Vec<u32>, Engine) {
    let (mut session, mut engine) = (base.clone(), Engine::new(RATE));
    let (mut heard, mut now) = (Vec::new(), 0);
    for (at, command) in edits {
        heard.extend(render(&mut engine, &session, at - now, how));
        session = edited(&session, std::slice::from_ref(command));
        now = *at;
    }
    heard.extend(render(&mut engine, &session, total - now, how));
    (heard, engine)
}

/// はじめからオフのトラックは、起動していないトラックと、1 ビットも違わない。前からのセンドも、鍵も黙る。仕事も同じ。
#[test]
fn a_track_that_is_off_is_a_track_that_was_never_launched() {
    let studio = studio();
    let absent = edited(&studio, &[launch(2)]);
    let both = edited(&studio, &[launch(1), launch(2)]);
    let gone = edited(&both, &[off(1, true)]);
    let (mut one, mut other, mut loud) = (Engine::new(RATE), Engine::new(RATE), Engine::new(RATE));
    let mut differs = false;
    for _ in 0..200 {
        let heard = render(&mut one, &gone, 512, WHOLE);
        assert_eq!(heard, render(&mut other, &absent, 512, WHOLE));
        assert_eq!(one.work(), other.work());
        differs |= heard != render(&mut loud, &both, 512, WHOLE);
    }
    assert!(differs);
    // ミュートでは、前からのセンドと鍵が残る。
    let muted = edited(&both, &[mute(1)]);
    assert_ne!(
        perform(&muted, &[], BEAT, WHOLE).0,
        perform(&gone, &[], BEAT, WHOLE).0
    );
}

/// 切った音は、続いていた音に、1 から 0 への 5 ms の直線をかけたもの。そのあとはちょうど 0 で、計算もしない。
#[test]
fn every_way_out_closes_in_five_milliseconds() {
    let base = edited(&voices(1), &[insert(1, 2, DeviceKind::Delay), launch(1)]);
    let at = BEAT;
    let on = perform(&base, &[], at + 4_800, WHOLE).0;
    let (cut, mut engine) = perform(&base, &[(at, off(1, true))], at + 4_800, WHOLE);
    assert_eq!(cut[..at * 2], on[..at * 2]);
    for index in 0..SWITCH {
        let (was, now) = (
            f32::from_bits(on[(at + index) * 2]),
            f32::from_bits(cut[(at + index) * 2]),
        );
        let gate = 1.0 - (index + 1) as f32 / SWITCH as f32;
        assert!(
            (now - was * gate).abs() <= was.abs() * 1e-4 + 1e-7,
            "{index}"
        );
    }
    assert!(!silent(&on[(at + SWITCH) * 2..]) && silent(&cut[(at + SWITCH) * 2..]));
    let quiet = edited(&base, &[off(1, true)]);
    render(&mut engine, &quiet, 512, WHOLE);
    let work = engine.work();
    assert_eq!(
        (work.mixed_frames, work.voice_visits, work.events),
        (0, 0, 0)
    );
}

/// 送ってあった音の、リターンの余韻は鳴り続ける。止まるのは、新しく送る音だけ。
#[test]
fn the_tail_of_a_return_rings_on() {
    let base = edited(
        &voices(1),
        &[
            Command::ReturnAdd { name: "R".into() },
            insert(2, 1, DeviceKind::Delay),
            Command::DeviceSetParam {
                track: 2.into(),
                device: 1.into(),
                param: ParamId::DelayFeedback,
                value: 0.8.into(),
            },
            launch(1),
        ],
    );
    let base = edited(&base, &send(1, 2, false));
    let at = BEAT;
    let (heard, _) = perform(&base, &[(at, off(1, true))], at + 2 * BEAT, WHOLE);
    let after = &heard[(at + SWITCH) * 2..];
    assert!(!silent(after));
    // 止めたトラック (音源はすぐに離れる) の余韻とは違い、オフの前に送った音だけでできている: リターンもオフにすれば、何もない。
    let both = [(at, off(1, true)), (at, off(2, true))];
    let (heard, _) = perform(&base, &both, at + 2 * BEAT, WHOLE);
    assert!(silent(&heard[(at + SWITCH) * 2..]));
}

/// 戻した音は、いつ切ったかによらない。切る前の余韻も残らない。
#[test]
fn a_track_comes_back_without_its_past_and_in_time() {
    let base = edited(&studio(), &[launch(1), off(3, true)]);
    let (back, end) = (BEAT + BEAT / 2, 6 * BEAT);
    let from = |cut: usize| {
        let edits = [(cut, off(1, true)), (back, off(1, false))];
        perform(&base, &edits, end, WHOLE).0.split_off(back * 2)
    };
    let fresh = from(0);
    assert!(!silent(&fresh));
    // 最後のものは、リターン 4 の短い余韻が終わるだけ前。
    for cut in [100, BEAT / 3, BEAT, back - 4_800] {
        assert_eq!(from(cut), fresh, "{cut}");
    }
    // リターンがなければ、閉じきったそのフレームで戻しても、同じ。閉じきる前なら、続きが鳴る。
    let own = edited(&voices(1), &[insert(1, 2, DeviceKind::Delay), launch(1)]);
    let alone = |cut: usize| {
        let edits = [(cut, off(1, true)), (back, off(1, false))];
        perform(&own, &edits, end, WHOLE).0.split_off(back * 2)
    };
    assert_eq!(alone(back - SWITCH), alone(0));
    assert_ne!(alone(back - SWITCH + 1), alone(0));
    // オフのあいだも拍は進む。前の音が終わったあとに始まるノートは、切らなかったときと同じフレームから、同じ音で鳴る。
    let plain = edited(&voices(1), &[launch(1)]);
    let edits = [(BEAT, off(1, true)), (back, off(1, false))];
    let cut = perform(&plain, &edits, 4 * BEAT, WHOLE).0;
    let on = perform(&plain, &[], 4 * BEAT, WHOLE).0;
    let starts = |heard: &[u32]| {
        let from = 3 * BEAT - 2_000;
        heard[from * 2..]
            .iter()
            .position(|x| f32::from_bits(*x) != 0.0)
    };
    assert_eq!(starts(&cut), starts(&on));
    assert_ne!(starts(&on), None);
}

/// グループをオフにすると、中身の、自分からのセンドも鍵も黙る。どれも自分でオフにしたのと同じ。中身の切り替えは変わらない。
#[test]
fn a_group_takes_all_inside_it_along() {
    let both = edited(&studio(), &[launch(1), launch(2)]);
    let group = edited(&both, &[off(5, true)]);
    assert!(!group.project().tracks[0].strip.off);
    let one = perform(&group, &[], 2 * BEAT, WHOLE).0;
    let each = edited(&both, &[off(5, true), off(1, true)]);
    assert_eq!(one, perform(&each, &[], 2 * BEAT, WHOLE).0);
    let member = edited(&both, &[off(1, true)]);
    assert_eq!(one, perform(&member, &[], 2 * BEAT, WHOLE).0);
    let muted = edited(&both, &[mute(5)]);
    assert_ne!(one, perform(&muted, &[], 2 * BEAT, WHOLE).0);
}

/// ソロのトラックがオフでも、ソロとして数える。ほかのトラックは鳴らない。
#[test]
fn a_solo_that_is_off_still_counts() {
    let solo = Command::TrackSetSolo {
        track: 1.into(),
        soloed: true,
    };
    let session = edited(&voices(2), &[launch(1), launch(2), solo, off(1, true)]);
    assert!(silent(&perform(&session, &[], BEAT, WHOLE).0));
}

/// オフのトラックを弾いても、鳴らず、仕事もない。戻してから弾けば、鳴る。押さえたまま戻した鍵は、押し直すまで鳴らない。
#[test]
fn played_keys_stay_silent_until_the_track_is_back() {
    let strike = |key| LiveEvent {
        offset: 0,
        deed: LiveDeed::Message {
            source: LiveSource(1),
            message: MidiMessage::NoteOn {
                channel: 0,
                key,
                velocity: 100,
            },
        },
    };
    // ノートのデバイスは、なし・はじめから・オフのあいだに挿す。
    for arp in [None, Some(false), Some(true)] {
        let armed = Command::TrackSetArm {
            track: 1.into(),
            armed: true,
        };
        let arpeggiator = insert(1, 1, DeviceKind::Arpeggiator);
        let plain = edited(&voices(1), &[armed]);
        let on = match arp {
            Some(_) => edited(&plain, std::slice::from_ref(&arpeggiator)),
            None => plain.clone(),
        };
        let first = if arp == Some(true) { &plain } else { &on };
        let mut engine = Engine::new(RATE);
        let mut hear = |session: &Session, events: &[LiveEvent]| {
            // アルペジエーターは、次のステップを待つ。
            let mut out = vec![0.0f32; 2 * BEAT];
            engine.render_live(&plan(session), events, &mut out);
            (out.iter().any(|x| *x != 0.0), engine.work().mixed_frames)
        };
        let quiet = |session: &Session| edited(session, &[off(1, true)]);
        assert_eq!(hear(&quiet(first), &[strike(60)]), (false, 0));
        assert_eq!(hear(&quiet(&on), &[]), (false, 0));
        assert_eq!(hear(&on, &[]), (false, 0), "{arp:?}");
        assert!(hear(&on, &[strike(64)]).0, "{arp:?}");
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 5 ms のうちに何度切り替えても、起動や停止と重なっても、ブロックの切り方と、同じ中身の計画が届く回数によらない。
    #[test]
    fn switching_does_not_depend_on_the_blocks(
        steps in prop::collection::vec((0usize..700, 0usize..8), 1..10),
        sizes in prop::collection::vec(1usize..600, 1..5),
        again in any::<bool>(),
    ) {
        let base = edited(&studio(), &[launch(1), launch(2)]);
        let mut now = 9_000;
        let mut edits = Vec::new();
        for (gap, what) in steps {
            now += gap;
            edits.push((now, match what {
                0 | 1 => off(1, true),
                2 | 3 => off(1, false),
                4 => off(5, true),
                5 => off(5, false),
                6 => launch(1),
                _ => Command::TrackStopNow { track: 1.into() },
            }));
        }
        let total = now + 3_000;
        let whole = perform(&base, &edits, total, (&[4_096], false)).0;
        prop_assert_eq!(perform(&base, &edits, total, (&sizes, again)).0, whole);
    }
}
