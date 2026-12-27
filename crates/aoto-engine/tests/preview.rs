//! 試し聞きの声 ([`aoto_engine::preview`]): 鳴らさなければ 1 ビットも変えず、鳴らせば足すだけで、古い番号の音は 1 フレームも鳴らさない。

#![cfg(test)]

use aoto_core::{Generation, SampleRate};
use aoto_engine::preview::{preview, Booth, Dial, Feeder, Level, Phase, Refused, Stage, LENT};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use proptest::prelude::*;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// 48 kHz での、上げる長さ・下げる長さ・鳴り始めるのに要る長さ。
const RISE: usize = 48;
const FALL: usize = 240;
const READY: usize = 2_400;
const DOC: Generation = Generation::FIRST;

fn rate(hz: u32) -> SampleRate {
    SampleRate::new(hz).expect("a rate")
}

/// 0 dB で鳴らす組。
fn stage() -> (Booth, Stage) {
    let (booth, stage) = preview(rate(48_000));
    booth.set_level(Level::new(0.0).expect("a level"));
    (booth, stage)
}

/// `value` が `frames` フレーム続く音を渡して、口を返す。
fn play(booth: &mut Booth, value: [f32; 2], frames: usize) -> (Feeder, Dial) {
    let (mut feeder, reel, dial) = booth.reel();
    assert_eq!(feeder.pour(&vec![value; frames]), frames);
    booth.play(DOC, reel).expect("played");
    (feeder, dial)
}

/// コールバック 1 度ぶん。確保も解放もしない。
fn call(stage: &mut Stage, document: Generation, frames: usize) -> Vec<[f32; 2]> {
    let mut out = vec![0.0; frames * 2];
    assert_no_alloc(|| stage.mix(document, &mut out));
    out.as_chunks::<2>().0.to_vec()
}

fn share(step: usize, of: usize) -> f32 {
    let part = |count: usize| f32::from(u16::try_from(count).expect("short"));
    part(step.min(of)) / part(of)
}

/// 門の開き。`step` は、上げはじめ・下げはじめから何フレームめか (1 始まり)。
fn rising(step: usize) -> f32 {
    share(step, RISE)
}

fn falling(step: usize) -> f32 {
    1.0 - share(step, FALL)
}

fn close(got: f32, wanted: f32) -> bool {
    (got - wanted).abs() < 1e-6
}

#[test]
fn nothing_playing_leaves_every_bit_as_it_was() {
    let odd = [0.0, -0.0, f32::NAN, f32::INFINITY, 1e-40, -3.5, 1e30, 0.1];
    let (mut booth, mut stage) = stage();
    let same = |stage: &mut Stage| {
        let mut out = odd;
        stage.mix(DOC, &mut out);
        assert_eq!(out.map(f32::to_bits), odd.map(f32::to_bits));
    };
    same(&mut stage);
    let (feeder, dial) = play(&mut booth, [0.5; 2], 100);
    feeder.finish();
    call(&mut stage, DOC, 200);
    assert_eq!(dial.look().phase, Phase::Over);
    same(&mut stage);
    // 待っているだけのもの (まだ足りない) も、触らない。
    let _waiting = play(&mut booth, [0.5; 2], READY - 1);
    same(&mut stage);
}

#[test]
fn a_sound_starts_on_the_first_frame_and_is_only_added() {
    let (mut booth, mut stage) = stage();
    let (feeder, dial) = play(&mut booth, [0.5, -0.25], 1_000);
    feeder.finish();
    let base = [0.125_f32, 0.0625];
    let mut out: Vec<f32> = base.repeat(1_200);
    stage.mix(DOC, &mut out);
    for (at, [left, right]) in out.as_chunks::<2>().0.iter().enumerate() {
        let gate = if at < 1_000 { rising(at + 1) } else { 0.0 };
        assert!(close(*left, base[0] + 0.5 * gate), "{at}: {left}");
        assert!(close(*right, base[1] - 0.25 * gate), "{at}: {right}");
    }
    // 開ききったら、足した値はちょうど。
    assert_eq!(out[RISE * 2], base[0] + 0.5);
    let look = dial.look();
    assert_eq!((look.phase, look.frames), (Phase::Over, 1_000));
    assert_eq!((look.peak, look.over, look.gaps), (0.5, 0, 0));
}

/// 取り替え: 前の音は 5 ms で下げきり、次の音は、そのすぐあとのフレームから。下げているあいだ、次の音の列は読まない。
#[test]
fn a_new_sound_waits_for_the_fall_of_the_old_one() {
    let (mut booth, mut stage) = stage();
    let (_old, old) = play(&mut booth, [0.5, 0.0], READY * 2);
    call(&mut stage, DOC, 500);
    let (feeder, new) = play(&mut booth, [0.0, 0.5], READY);
    let room = feeder.room();
    let out = call(&mut stage, DOC, 100);
    assert_eq!(feeder.room(), room, "下げている途中");
    let rest = call(&mut stage, DOC, 400);
    for (at, [left, right]) in out.iter().chain(&rest).enumerate() {
        assert!(close(*left, 0.5 * falling(at + 1)), "{at}: {left}");
        let wanted = if at < FALL {
            0.0
        } else {
            0.5 * rising(at + 1 - FALL)
        };
        assert!(close(*right, wanted), "{at}: {right}");
    }
    assert_eq!(old.look().phase, Phase::Over);
    assert_eq!(old.look().frames, 500 + FALL as u64);
    assert_eq!(new.look().frames, 500 - FALL as u64);
}

/// 下げている途中にもう 1 度頼まれても、下げ直さず、間のものは鳴らさない。
#[test]
fn a_sound_asked_for_during_the_fall_takes_the_place_of_the_one_before_it() {
    let (mut booth, mut stage) = stage();
    let _old = play(&mut booth, [0.5, 0.0], READY * 2);
    call(&mut stage, DOC, 500);
    let (_a, between) = play(&mut booth, [1.0, 1.0], READY);
    call(&mut stage, DOC, 100);
    let (_b, last) = play(&mut booth, [0.0, 0.5], READY);
    let out = call(&mut stage, DOC, 300);
    for (at, [left, right]) in out.iter().enumerate() {
        assert!(close(*left, 0.5 * falling(at + 101)), "{at}: {left}");
        let wanted = if at < FALL - 100 {
            0.0
        } else {
            0.5 * rising(at + 101 - FALL)
        };
        assert!(close(*right, wanted), "{at}: {right}");
    }
    assert_eq!(
        (between.look().phase, between.look().frames),
        (Phase::Over, 0)
    );
    assert_eq!(last.look().phase, Phase::Playing);
}

#[test]
fn of_three_presses_before_one_callback_only_the_last_is_heard() {
    let (mut booth, mut stage) = stage();
    let presses = [1.0, 2.0, 0.5].map(|value| play(&mut booth, [value; 2], READY));
    let out = call(&mut stage, DOC, 100);
    assert!(out.iter().flatten().all(|value| *value <= 0.5));
    assert_eq!(out[99], [0.5; 2]);
    let frames = presses.each_ref().map(|(_, dial)| dial.look().frames);
    assert_eq!(frames, [0, 0, 100]);
    booth.reclaim();
    assert_eq!(booth.lent(), 1, "鳴らさなかったものも、戻ってくる");
}

/// 読む側が止まっていても、止めれば 5 ms で終わる。止めたあとに、待っていたものが鳴りだすこともない。
#[test]
fn stopping_needs_nothing_from_the_reader() {
    let (mut booth, mut stage) = stage();
    let (_stuck, dial) = play(&mut booth, [0.5; 2], READY);
    call(&mut stage, DOC, 500);
    booth.stop();
    let out = call(&mut stage, DOC, FALL + 100);
    assert!(out[FALL - 2][0] > 0.0);
    assert!(out[FALL - 1..].iter().all(|frame| *frame == [0.0; 2]));
    assert_eq!(dial.look().phase, Phase::Over);
    let (_waiting, dial) = play(&mut booth, [0.5; 2], READY);
    booth.stop();
    assert!(call(&mut stage, DOC, 500)
        .iter()
        .all(|frame| *frame == [0.0; 2]));
    assert_eq!((dial.look().phase, dial.look().frames), (Phase::Over, 0));
}

/// 足りなくなったら、残りで下げきって黙り、50 ms たまったら続きから。
#[test]
fn a_gap_is_faded_counted_and_continued() {
    let (mut booth, mut stage) = stage();
    let (mut feeder, dial) = play(&mut booth, [0.5; 2], READY);
    let out = call(&mut stage, DOC, READY + 500);
    for (at, [left, _]) in out.iter().enumerate().skip(RISE) {
        let wanted = 0.5 * falling((at + 1 + FALL).saturating_sub(READY));
        assert!(close(*left, wanted), "{at}: {left}");
    }
    let look = dial.look();
    assert_eq!(
        (look.phase, look.gaps, look.frames),
        (Phase::Waiting, 1, READY as u64)
    );
    feeder.pour(&vec![[0.5; 2]; READY - 1]);
    assert!(call(&mut stage, DOC, 100)
        .iter()
        .all(|frame| *frame == [0.0; 2]));
    feeder.pour(&[[0.5; 2]]);
    let out = call(&mut stage, DOC, 100);
    assert!(close(out[0][0], 0.5 * rising(1)));
    assert_eq!(out[99], [0.5; 2]);
    // 読むのをやめたら、残りで下げきって終わる。途切れには数えない。
    drop(feeder);
    let out = call(&mut stage, DOC, READY);
    assert!(close(out[READY - 102][0], 0.5 * falling(FALL - 1)));
    assert_eq!((dial.look().phase, dial.look().gaps), (Phase::Over, 1));
}

/// 短い音は、50 ms たまらなくても、終わりまで入っていれば鳴る。最後の 1 フレームまで、そのまま。
#[test]
fn a_whole_sound_is_played_to_its_last_frame() {
    let (mut booth, mut stage) = stage();
    let (feeder, dial) = play(&mut booth, [0.5; 2], 60);
    assert!(call(&mut stage, DOC, 10)
        .iter()
        .all(|frame| *frame == [0.0; 2]));
    feeder.finish();
    let out = call(&mut stage, DOC, 100);
    assert_eq!((out[59], out[60]), ([0.5; 2], [0.0; 2]));
    assert_eq!((dial.look().phase, dial.look().gaps), (Phase::Over, 0));
    let (feeder, dial) = play(&mut booth, [0.5; 2], 0);
    feeder.finish();
    call(&mut stage, DOC, 1);
    assert_eq!(
        (dial.look().phase, dial.look().frames),
        (Phase::Over, 0),
        "空の音"
    );
}

/// 別の文書の計画が鳴っているあいだは、始めない。鳴っているうちに文書が替わったら下げ、戻っても続けない。
#[test]
fn a_sound_belongs_to_the_document_it_was_asked_for_in() {
    let next = DOC.next();
    let (mut booth, mut stage) = stage();
    let (_feeder, dial) = play(&mut booth, [0.5; 2], READY * 2);
    assert!(call(&mut stage, next, 100)
        .iter()
        .all(|frame| *frame == [0.0; 2]));
    assert_eq!(dial.look().phase, Phase::Waiting);
    assert_eq!(call(&mut stage, DOC, 100)[99], [0.5; 2]);
    call(&mut stage, next, 10);
    let out = call(&mut stage, DOC, FALL);
    assert!(close(out[0][0], 0.5 * falling(11)));
    assert_eq!(dial.look().phase, Phase::Over);
}

/// 大きさは、鳴っているあいだは 5 ms で移り、0 dBFS を超える値も止めない。数でない値は 0。
#[test]
fn the_level_moves_without_a_step_and_never_judges() {
    let (mut booth, mut stage) = stage();
    let (mut feeder, reel, dial) = booth.reel();
    feeder.pour(&[[f32::NAN, f32::INFINITY]]);
    feeder.pour(&vec![[100.0, 0.5]; READY]);
    booth.play(DOC, reel).expect("played");
    let out = call(&mut stage, DOC, 100);
    assert_eq!((out[0], out[99]), ([0.0; 2], [100.0, 0.5]));
    booth.set_level(Level::new(-20.0).expect("a level"));
    let out = call(&mut stage, DOC, 300);
    for (at, [left, _]) in out.iter().enumerate() {
        let wanted = 100.0 - 90.0 * (1.0 - falling(at + 1));
        assert!((left - wanted).abs() < 1e-3, "{at}: {left} {wanted}");
    }
    // 移っている途中で替えたら、そこから移る。
    booth.set_level(Level::new(0.0).expect("a level"));
    assert!((call(&mut stage, DOC, FALL / 2)[FALL / 2 - 1][0] - 55.0).abs() < 1e-3);
    booth.set_level(Level::new(-20.0).expect("a level"));
    let out = call(&mut stage, DOC, FALL);
    assert!(out[0][0] < 55.0 && out[0][0] > 54.0, "{}", out[0][0]);
    assert_eq!(out[FALL - 1][0], 10.0);
    let look = dial.look();
    assert_eq!((look.peak, look.over), (100.0, 759), "大きさを掛ける前の値");
    for db in [f64::NAN, 0.1, -70.1] {
        assert_eq!(Level::new(db), None);
    }
}

#[test]
fn a_refused_sound_changes_nothing() {
    let (mut booth, mut stage) = stage();
    let (_feeder, dial) = play(&mut booth, [0.5; 2], READY * 2);
    call(&mut stage, DOC, 100);
    let (other, _) = preview(rate(44_100));
    let (_feeder, reel, _) = other.reel();
    assert_eq!(booth.play(DOC, reel), Err(Refused::Rate));
    assert_eq!(call(&mut stage, DOC, 100)[99], [0.5; 2]);
    // コールバックが呼ばれなければ、戻ってこない。
    let waiting: Vec<_> = (1..LENT)
        .map(|_| play(&mut booth, [0.25; 2], READY))
        .collect();
    let (_feeder, reel, _) = booth.reel();
    assert_eq!(booth.play(DOC, reel), Err(Refused::Busy));
    assert_eq!(booth.lent(), LENT);
    assert_eq!(call(&mut stage, DOC, FALL + 100)[FALL + 99], [0.25; 2]);
    assert_eq!(dial.look().phase, Phase::Over);
    drop(waiting);
    let (_feeder, reel, _) = booth.reel();
    booth.play(DOC, reel).expect("there is room again");
}

/// 制御側と読む側がすること。
#[derive(Debug, Clone)]
enum Deed {
    Play {
        frames: usize,
        whole: bool,
    },
    Stop,
    Level(f64),
    /// いちばん新しい音に足す。
    Pour(usize),
    Finish,
    /// 計画が替わる。
    Switch(bool),
}

fn deeds() -> impl Strategy<Value = Vec<(usize, Deed)>> {
    let deed = prop_oneof![
        4 => (0..6_000_usize, any::<bool>()).prop_map(|(frames, whole)| Deed::Play { frames, whole }),
        1 => Just(Deed::Stop),
        1 => (-70.0..=0.0).prop_map(Deed::Level),
        2 => (0..4_000_usize).prop_map(Deed::Pour),
        1 => Just(Deed::Finish),
        1 => any::<bool>().prop_map(Deed::Switch),
    ];
    let gap = prop_oneof![Just(0_usize), 1..600_usize, 600..5_000_usize];
    proptest::collection::vec((gap, deed), 1..14)
}

/// `deeds` を同じフレームで起こし、そのあいだを `block` ごとに切って鳴らす。どの音も、左右とも 1 が続く。
fn run(deeds: &[(usize, Deed)], block: usize) -> Result<Vec<u32>, TestCaseError> {
    let (mut booth, mut stage) = stage();
    let mut document = DOC;
    let mut feeder: Option<Feeder> = None;
    let mut dials: Vec<Dial> = Vec::new();
    // もう鳴り始めてはいけない音。
    let mut old: Vec<Dial> = Vec::new();
    let mut heard: Vec<f32> = Vec::new();
    for (gap, deed) in deeds
        .iter()
        .chain(&[(8_000, Deed::Stop), (FALL, Deed::Stop)])
    {
        let mut left = *gap;
        while left > 0 {
            let frames = left.min(block);
            heard.extend(call(&mut stage, document, frames).iter().flatten());
            left -= frames;
        }
        let silent = dials.iter().filter(|dial| dial.look().frames == 0);
        let silent: Vec<Dial> = silent.cloned().collect();
        match deed {
            Deed::Play { frames, whole } => {
                let (mut next, reel, dial) = booth.reel();
                next.pour(&vec![[1.0; 2]; *frames]);
                if *whole {
                    next.finish();
                    feeder = None;
                } else {
                    feeder = Some(next);
                }
                if booth.play(DOC, reel).is_ok() {
                    old.extend(silent);
                    dials.push(dial);
                }
            }
            Deed::Stop => {
                booth.stop();
                old.extend(silent);
            }
            Deed::Level(db) => booth.set_level(Level::new(*db).expect("a level")),
            Deed::Pour(frames) => {
                if let Some(feeder) = &mut feeder {
                    feeder.pour(&vec![[1.0; 2]; *frames]);
                }
            }
            Deed::Finish => {
                if let Some(feeder) = feeder.take() {
                    feeder.finish();
                }
            }
            Deed::Switch(own) => document = if *own { DOC } else { DOC.next() },
        }
    }
    for dial in &old {
        prop_assert_eq!(dial.look().frames, 0, "古い番号の音が鳴り始めた");
    }
    prop_assert!(heard.iter().all(|value| (0.0..=1.0).contains(value)));
    prop_assert!(dials.iter().all(|dial| dial.look().phase == Phase::Over));
    booth.reclaim();
    prop_assert_eq!(booth.lent(), 0);
    Ok(heard.into_iter().map(f32::to_bits).collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]
    /// でたらめな順でも、古い番号の音は鳴らず、すべて戻り、出力はブロックの切り方によらない。
    #[test]
    fn any_order_of_deeds_sounds_the_same_in_any_blocks(deeds in deeds(), block in 1..1_500_usize) {
        let whole = run(&deeds, usize::MAX)?;
        prop_assert_eq!(&run(&deeds, block)?, &whole);
        prop_assert_eq!(&run(&deeds, 7)?, &whole);
    }
}
