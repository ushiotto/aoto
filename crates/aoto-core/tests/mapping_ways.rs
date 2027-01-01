//! 値の、CC の別の送り方: 2 つの CC で送る 14 bit の位置と、回した量で送るつまみ。書き方、読み方、いまの値からの動き方、断ること。

#![cfg(test)]

use aoto_core::{
    share_of_pair, Command, CommandError, MapControl, MapSource, Mapping, ParamValue, Session,
    ValueError,
};
use proptest::prelude::*;

const WAYS: [(&str, MapControl); 4] = [
    ("cc14", MapControl::Cc14(7)),
    ("cc-twos", MapControl::CcTwos(7)),
    ("cc-sign", MapControl::CcSign(7)),
    ("cc-offset", MapControl::CcOffset(7)),
];
/// 値の先: 直線、対数、整数、選択肢、マスター。
const DIALS: [&str; 6] = [
    "track_mix/1/volume_db",
    "track_mix/1/pan",
    "device_param/1/4/cutoff_hz",
    "device_param/1/4/filter",
    "device_param/1/3/crush_rate_hz",
    "master_volume",
];

fn map(session: &mut Session, source: &str, to: &str) -> Result<(), CommandError> {
    session.dispatch(&Command::MappingAdd {
        source: source.parse().expect("source"),
        target: to.parse().expect("target"),
    })
}

fn mapped(to: &str, range: Option<(f32, f32)>) -> (Session, Mapping) {
    let mut session = Session::demo();
    map(&mut session, "1/cc-twos/7", to).unwrap_or_else(|error| panic!("{to}: {error}"));
    if let Some((from, to)) = range {
        let mapping = 1.into();
        session
            .dispatch(&Command::MappingSetRange { mapping, from, to })
            .expect("range");
    }
    let mapping = session.project().mappings[0].clone();
    (session, mapping)
}

fn number(value: Option<ParamValue>) -> f32 {
    value.and_then(ParamValue::number).expect("a number")
}

#[test]
fn every_way_reads_back_as_written_in_words_and_in_json() {
    for (word, control) in WAYS {
        for input in ["", "/101", "/a/b"] {
            let text = format!("3/{word}/7{input}");
            let source: MapSource = text.parse().expect("source");
            assert_eq!((source.control, source.channel), (control, 3));
            assert_eq!(source.to_string(), text);
            let json = serde_json::to_string(&source).expect("json");
            assert!(
                json.contains(&format!("\"{}\":7", word.replace('-', "_"))),
                "{json}"
            );
            assert_eq!(
                serde_json::from_str::<MapSource>(&json).expect("read"),
                source
            );
        }
    }
    assert!("1/cc-what/7".parse::<MapSource>().is_err());
}

#[test]
fn fourteen_bits_reach_both_ends_and_the_exact_middle() {
    let ends = [(0, 0), (64, 0), (127, 127)].map(|(upper, lower)| share_of_pair(upper, lower));
    assert_eq!(ends, [0.0, 0.5, 1.0]);
    let all = (0..128u8).flat_map(|upper| (0..128u8).map(move |lower| share_of_pair(upper, lower)));
    let all: Vec<f64> = all.collect();
    assert!(all.windows(2).all(|pair| pair[0] < pair[1]));
}

/// 同じ数でも、送り方で、進むか戻るかが違う。
#[test]
fn the_same_byte_turns_each_kind_of_encoder_its_own_way() {
    let of = |way: fn(u8) -> MapControl| [0, 1, 2, 63, 64, 65, 126, 127].map(|v| way(7).steps(v));
    let some = |steps: [i32; 8]| steps.map(Some);
    assert_eq!(
        of(MapControl::CcTwos),
        some([0, 1, 2, 63, -64, -63, -2, -1])
    );
    assert_eq!(of(MapControl::CcSign), some([0, 1, 2, 63, 0, -1, -62, -63]));
    assert_eq!(
        of(MapControl::CcOffset),
        some([-64, -63, -62, -1, 0, 1, 62, 63])
    );
    assert_eq!(of(MapControl::Cc), [None; 8]);
    assert_eq!(of(MapControl::Cc14), [None; 8]);
}

#[test]
fn what_makes_no_sense_is_refused_and_changes_nothing() {
    let mut session = Session::demo();
    let volume = "track_mix/1/volume_db";
    map(&mut session, "1/cc14/7", volume).expect("map");
    let before = session.project().clone();
    let mut refused = |source: &str, to: &str| {
        let error = map(&mut session, source, to).expect_err(source);
        assert_eq!(session.project(), &before);
        match error {
            CommandError::InvalidValue(why) => why,
            other => panic!("{source}: {other}"),
        }
    };
    assert_eq!(
        refused("1/cc14/32", "track_mix/1/pan"),
        ValueError::MidiPairedCc { found: 32 }
    );
    assert_eq!(
        refused("1/cc-sign/120", "track_mix/1/pan"),
        ValueError::MidiCc { found: 120 }
    );
    for (word, _) in WAYS {
        let why = refused(&format!("1/{word}/7"), "track_mute/1");
        assert_eq!(why, ValueError::KnobPressesNothing);
    }
    // 同じ先に、同じつまみを別の読み方で。14 bit の下の番号も、同じつまみ。言うのは、もうあるほう。
    let there: MapSource = "1/cc14/7".parse().expect("source");
    for source in [
        "1/cc14/7",
        "1/cc/7",
        "1/cc/39",
        "1/cc-twos/7",
        "1/cc-offset/39",
    ] {
        assert_eq!(
            refused(source, volume),
            ValueError::AlreadyMapped(there.clone())
        );
    }
}

/// どちらを先に割り当てても、同じ。
#[test]
fn a_doubled_knob_is_refused_in_either_order() {
    let knobs = [
        "1/cc14/7",
        "1/cc/7",
        "1/cc/39",
        "1/cc-sign/39",
        "1/cc-twos/7",
    ];
    for (first, second) in knobs.iter().flat_map(|a| knobs.map(|b| (*a, b))) {
        let mut session = Session::demo();
        map(&mut session, first, "master_volume").expect("the first");
        let [a, b]: [MapSource; 2] = [first, second].map(|own| own.parse().expect("source"));
        let doubled = a.control.overlaps(b.control);
        assert_eq!(doubled, b.control.overlaps(a.control), "{first} {second}");
        let second = map(&mut session, second, "master_volume");
        assert_eq!(second.is_err(), doubled, "{first} {second:?}");
    }
    let of = |text: &str| text.parse::<MapSource>().expect("source").control;
    assert!(of("1/cc/39").overlaps(of("1/cc14/7")));
    assert!(of("1/cc14/7").overlaps(of("1/cc-sign/39")));
    assert!(!of("1/cc/39").overlaps(of("1/cc/7")));
}

#[test]
fn another_knob_another_target_or_a_chosen_input_is_no_double() {
    let mut session = Session::demo();
    let volume = "track_mix/1/volume_db";
    for (source, to) in [
        ("1/cc14/7", volume),
        ("1/cc14/8", volume),
        ("2/cc14/7", volume),
        ("1/cc-twos/16", volume),
        ("1/cc14/7/101", volume),
        ("1/cc/39", "track_mix/1/pan"),
    ] {
        map(&mut session, source, to).unwrap_or_else(|error| panic!("{source}: {error}"));
    }
    // 出どころを替えるときも、同じ決まり。
    let set = |source: &str| Command::MappingSetSource {
        mapping: 2.into(),
        source: source.parse().expect("source"),
    };
    assert!(session.dispatch(&set("1/cc/39")).is_err());
    session
        .dispatch(&set("1/cc-sign/8"))
        .expect("another way of its own knob");
}

/// 1 目盛りは範囲の 1/128。整数と選択肢は、少なくとも 1 つ。
#[test]
fn a_step_is_a_share_of_the_range_and_at_least_one_choice() {
    let (_, pan) = mapped("track_mix/1/pan", None);
    let step = |mapping: &Mapping, from: f32, steps| number(mapping.stepped(from.into(), steps));
    assert_eq!(step(&pan, 0.0, 64), 1.0);
    assert!((step(&pan, 0.0, 1) - 1.0 / 64.0).abs() < 1e-4);
    let (session, mode) = mapped("device_param/1/4/filter", None);
    let first = mode.value_at(0).expect("the first");
    let next = mode.stepped(first, 1).expect("the next");
    assert_ne!(next, first);
    assert_eq!(mode.stepped(next, -1), Some(first));
    assert_eq!(mode.stepped(first, -1), Some(first));
    assert_eq!(mode.stepped(first, 127), mode.value_at(127));
    assert!(mode.current(session.project()).is_some());
}

/// 1 目盛りずつ回しても、まとめて回しても同じところに着き、同じだけ戻せば、もとの値と 1 ビットも違わない。
#[test]
fn many_small_turns_do_not_drift() {
    let (_, pan) = mapped("track_mix/1/pan", None);
    let step = |now: f32, steps| number(pan.stepped(now.into(), steps));
    for hundredth in -50i8..=50 {
        let start = f32::from(hundredth) / 100.0;
        for steps in [1, 7, 30] {
            assert_eq!(step(step(start, steps), -steps), start, "{start} {steps}");
        }
    }
    let one_by_one = (0..50).fold(-1.0, |now, _| step(now, 1));
    assert_eq!(one_by_one, step(-1.0, 50));
    assert_eq!(one_by_one, -1.0 + 50.0 / 64.0);
}

/// 整数の値は、範囲が狭くても、1 目盛りで 1 つ。切ってある値 (0) からは、範囲に入る。
#[test]
fn a_whole_number_moves_by_one() {
    let (_, bits) = mapped("device_param/1/3/crush_bits", None);
    let step = |now: f32, steps| number(bits.stepped(now.into(), steps));
    assert_eq!(
        [step(8.0, 1), step(8.0, -3), step(8.0, 99)],
        [9.0, 5.0, 16.0]
    );
    assert_eq!(
        [step(1.0, -1), step(0.0, 1), step(0.0, -1)],
        [1.0, 1.0, 0.0]
    );
    let mut session = Session::demo();
    map(&mut session, "1/cc-twos/7", "device_param/1/3/crush_bits").expect("map");
    let (mapping, from, to) = (1.into(), 12.0, 4.0);
    session
        .dispatch(&Command::MappingSetRange { mapping, from, to })
        .expect("range");
    let turned = &session.project().mappings[0];
    let step = |now: f32, steps| number(turned.stepped(now.into(), steps));
    assert_eq!(
        [step(8.0, 1), step(8.0, -2), step(8.0, 99), step(16.0, 1)],
        [7.0, 10.0, 4.0, 15.0]
    );
}

/// 切ってある対数の値 (0) からは、いちばん小さい値から入る。下へ回しても、切れたまま。逆向きの範囲でも同じ。
#[test]
fn a_logarithmic_value_that_is_off_can_be_turned_on() {
    for (range, way) in [((50.0, 48_000.0), 1), ((48_000.0, 50.0), -1)] {
        let (_, rate) = mapped("device_param/1/3/crush_rate_hz", Some(range));
        let step = |now: f32, steps: i32| number(rate.stepped(now.into(), steps * way));
        assert_eq!([step(0.0, 1), step(0.0, -1)], [50.0, 0.0]);
        assert!(step(50.0, 1) > 50.0);
    }
}

/// 範囲の外にある値は、跳ばずに近づき、離れるほうへは動かない。逆向きの範囲でも同じ。
#[test]
fn a_value_outside_the_range_walks_in() {
    for (from, to, way) in [(-12.0, 0.0, 1), (0.0, -12.0, -1)] {
        let (_, mapping) = mapped("track_mix/1/volume_db", Some((from, to)));
        let step = |now: f32, steps: i32| number(mapping.stepped(now.into(), steps * way));
        assert_eq!(step(6.0, 5), 6.0);
        let nearer = step(6.0, -1);
        assert!((nearer - (6.0 - 12.0 / 128.0)).abs() < 1e-4, "{nearer}");
        assert_eq!(step(6.0, -1_000), -12.0);
        assert_eq!(step(-30.0, -5), -30.0);
        assert!(step(-30.0, 1) < -29.0);
        assert_eq!(step(-30.0, 1_000), 0.0);
    }
    let (_, still) = mapped("track_mix/1/volume_db", Some((-3.0, -3.0)));
    assert_eq!(number(still.stepped(0.0.into(), 9)), 0.0);
}

proptest! {
    #![proptest_config(aoto_cases::usual(512))]

    /// どの先でも: 進む向きは回した向き、遠くへは跳ばず、端で止まり、中にいれば、進んで同じだけ戻ると、もとの値。
    #[test]
    fn steps_go_the_way_they_are_turned_and_come_back(
        dial in prop::sample::select(DIALS.to_vec()),
        ends in (0u8..128, 0u8..128),
        start in 0u8..128,
        steps in -70i32..70,
    ) {
        let (_, full) = mapped(dial, None);
        let plain = |value: Option<ParamValue>| value.and_then(ParamValue::number);
        let range = match (plain(full.value_at(ends.0)), plain(full.value_at(ends.1))) {
            (Some(from), Some(to)) if from != to => Some((from, to)),
            _ => None,
        };
        let (_, mapping) = mapped(dial, range);
        let at = mapping.value_at(start).expect("a value");
        let to = mapping.stepped(at, steps).expect("a value");
        let command = mapping.set(to).expect("a command");
        prop_assert!(Session::demo().dispatch(&command).is_ok(), "{:?}", command);
        // 0 になれる先なら、範囲の外 (切ってある 0) からでも、通る値になる。
        let takes = |value: ParamValue| {
            mapping.set(value).is_some_and(|set| Session::demo().dispatch(&set).is_ok())
        };
        if takes(0.0.into()) {
            let on = mapping.stepped(0.0.into(), steps).expect("a value");
            prop_assert!(takes(on), "{:?}", on);
        }
        let Some((from, end)) = range else {
            return Ok(());
        };
        let (now, after) = (plain(Some(at)).expect("n"), plain(Some(to)).expect("n"));
        let (low, high) = (from.min(end), from.max(end));
        prop_assert!((low..=high).contains(&after));
        let forward = (end > from) == (steps > 0);
        let on = if forward { after >= now } else { after <= now };
        prop_assert!(steps == 0 || on, "{} {}", now, after);
        let share = |value: f32| {
            let of = |x: f32| if dial.contains("_hz") { f64::from(x).ln() } else { f64::from(x) };
            (of(value) - of(from)) / (of(end) - of(from))
        };
        let gone = (share(after) - share(now)).abs();
        prop_assert!(gone <= f64::from(steps.abs()) / 128.0 + 1e-3, "{gone}");
        if after != from && after != end {
            prop_assert!(gone >= f64::from(steps.abs()) / 128.0 - 1e-3, "{gone}");
            let back = plain(mapping.stepped(to, -steps)).expect("n");
            prop_assert!((share(back) - share(now)).abs() < 1e-4);
        }
    }
}
