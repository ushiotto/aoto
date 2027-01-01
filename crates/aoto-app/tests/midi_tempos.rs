//! MIDI ファイルの途中のテンポの変化を、曲に置く (`MidiOrder::tempos_at`)。時間がファイルと同じか、いまある変化をどうするか、断ったら何も変わらない
//! か、Undo 1 回で戻るか。
//!
//! 時間の正解は、ファイルの出来事から、整数 (tick × マイクロ秒) で足したもの。アプリの計算は使わない。

#![cfg(test)]

use std::path::PathBuf;

use aoto_app::{App, Error, MidiFileError};
use aoto_core::{Beats, Command, Project, Session, SongPosition, TimeSignature, TICKS_PER_BEAT};
use aoto_ipc::{Expected, MidiOrder, MidiPlaced, MidiTempos, Request};
use aoto_midifile::{Event, Format, Kind, MidiFile, Track};
use proptest::prelude::*;

struct Desk {
    app: App,
    dir: aoto_cases::Folder,
}

impl Desk {
    fn new() -> Self {
        let app = App::new(Session::default(), |_| {});
        let dir = aoto_cases::Folder::new("midi-tempos");
        let mut desk = Self { app, dir };
        let name = || "T".to_owned();
        desk.run(Command::SceneAdd { name: name() });
        desk.run(Command::TrackAdd { name: name() });
        desk
    }

    fn run(&mut self, command: Command) {
        let request = Request::dispatch(command);
        self.app.execute(&request).expect("done");
    }

    fn change(&mut self, at: f64, bpm: f64) {
        let at = SongPosition::Beats(at);
        self.run(Command::TempoChangeSet { at, bpm });
    }

    fn project(&self) -> &Project {
        self.app.document().session().project()
    }

    /// 曲のテンポのぜんぶ: 始まる拍と、BPM。
    fn tempos(&self) -> Vec<(f64, f64)> {
        let tempo = self.project().song_tempo();
        let changes = tempo.after(Beats::ZERO).iter();
        let changes = changes.map(|own| (own.at.to_f64(), own.bpm.get()));
        let first = (0.0, self.project().tempo_at_start());
        std::iter::once(first).chain(changes).collect()
    }

    fn put(&self, content: &MidiFile) -> PathBuf {
        let path = self.dir.join("a.mid");
        let mut bytes = Vec::new();
        aoto_midifile::write(&mut bytes, content, true).expect("encoded");
        std::fs::write(&path, bytes).expect("written");
        path
    }

    fn told(&mut self, file: &MidiFile) -> Option<MidiTempos> {
        let path = self.put(file);
        let view = self.app.execute(&Request::MidiRead { path }).expect("read");
        view.midi_listing.expect("a listing").changes
    }

    fn import(&mut self, file: &MidiFile, at: Option<SongPosition>) -> Result<MidiPlaced, Error> {
        let path = self.put(file);
        let view = self.app.execute(&request(path, at))?;
        Ok(*view.midi_placed.expect("placed"))
    }

    /// 断られて、文書が何も変わらない。
    fn refused(&mut self, file: &MidiFile, at: SongPosition) -> String {
        let before = self.app.document().clone();
        let error = self.import(file, Some(at)).expect_err("refused");
        assert_eq!(self.app.document(), &before);
        error.to_string()
    }
}

fn request(path: PathBuf, tempos_at: Option<SongPosition>) -> Request {
    Request::MidiImport {
        order: MidiOrder {
            path,
            from: 2,
            channel: None,
            track: 1.into(),
            scene: 1.into(),
            tempos_at,
        },
        expected: Expected::NOTHING,
    }
}

const START: SongPosition = SongPosition::START;
const PPQ: u16 = 480;

/// 120 BPM と 60 BPM。四分音符のマイクロ秒。
const FAST: u32 = 500_000;
const SLOW: u32 = 1_000_000;

/// テンポのトラックと、ノート 1 つのトラック。どちらも `end` で終わる。
fn file(ppq: u16, tempos: &[(u64, u32)], end: u64) -> MidiFile {
    let event = |tick, kind| Event { tick, kind };
    let tempos = tempos
        .iter()
        .map(|(tick, own)| event(*tick, Kind::Tempo(*own)));
    let (channel, key) = (0, 60);
    let on = Kind::NoteOn {
        channel,
        key,
        velocity: 90,
    };
    let off = Kind::NoteOff {
        channel,
        key,
        velocity: 0,
    };
    let track = |events| Track {
        events,
        end_tick: end,
    };
    MidiFile {
        format: Format::Parallel,
        ppq,
        tracks: vec![
            track(tempos.collect()),
            track(vec![event(0, on), event(1, off)]),
        ],
    }
}

/// ファイルの頭から `tick` までのマイクロ秒に、`ppq` を掛けたもの。書いてあるとおりに足す。
fn file_time(tempos: &[(u64, u32)], tick: u64) -> u128 {
    let (mut at, mut own, mut sum) = (0, FAST, 0);
    for (next, after) in tempos.iter().filter(|own| own.0 <= tick) {
        sum += u128::from(next - at) * u128::from(own);
        (at, own) = (*next, *after);
    }
    sum + u128::from(tick - at) * u128::from(own)
}

/// 曲の `from` から `to` (拍) までの秒。並びから足す。
fn song_time(tempos: &[(f64, f64)], from: f64, to: f64) -> f64 {
    let ends = tempos.iter().skip(1).map(|own| own.0);
    let ends = ends.chain(std::iter::once(f64::INFINITY));
    let parts = tempos.iter().zip(ends).map(|((at, bpm), end)| {
        let beats = end.min(to) - at.max(from);
        beats.max(0.0) * 60.0 / bpm
    });
    parts.sum()
}

#[test]
fn nothing_changes_unless_it_is_asked() {
    let own = file(PPQ, &[(0, FAST), (960, SLOW)], 1_920);
    let mut desk = Desk::new();
    desk.change(3.0, 90.0);
    let before = desk.tempos();
    let placed = desk.import(&own, None).expect("placed");
    assert_eq!((desk.tempos(), placed.tempo_changes), (before, 1));
    let json = serde_json::to_value(&placed).expect("json");
    assert!(json.get("tempos").is_none(), "{json}");
}

/// 途中で変わらないファイルは、頼んでも、頼まないときと同じ文書になる。
#[test]
fn a_file_without_changes_touches_no_tempo_even_when_asked() {
    for tempos in [&[][..], &[(0, SLOW)], &[(0, SLOW), (480, SLOW)]] {
        let own = file(PPQ, tempos, 1_920);
        let (mut asked, mut plain) = (Desk::new(), Desk::new());
        assert_eq!(asked.told(&own), None);
        let placed = asked.import(&own, Some(START)).expect("placed");
        assert_eq!(placed, plain.import(&own, None).expect("placed"));
        assert_eq!(asked.project(), plain.project());
        assert_eq!(placed.tempos, None);
    }
}

#[test]
fn the_changes_of_the_file_become_changes_of_the_song_in_one_step() {
    // 四分音符 2 つめから 60、4 つめから 240。頭には何も書いていない。
    let own = file(PPQ, &[(960, SLOW), (1_920, 250_000)], 3_840);
    let mut desk = Desk::new();
    desk.run(Command::TempoSet { bpm: 100.0 });
    let told = desk.told(&own).expect("changes");
    assert_eq!(
        (told.first, told.written, told.changes, told.merged),
        (120.0, false, 2, 0)
    );
    let before = desk.project().clone();
    let placed = desk.import(&own, Some(START)).expect("placed");
    let tempos = placed.tempos.expect("tempos");
    assert_eq!(
        (tempos.at, tempos.placed, tempos.replaced),
        (0.0, 2, 0),
        "{tempos:?}"
    );
    assert_eq!(desk.tempos(), [(0.0, 120.0), (2.0, 60.0), (4.0, 240.0)]);
    desk.run(Command::Undo);
    assert_eq!(desk.project(), &before);
}

/// 小節で言った位置は、曲の拍子で読む。置く位置のテンポも、変化になる。
#[test]
fn a_bar_is_read_with_the_signatures_of_the_song() {
    let own = file(PPQ, &[(0, SLOW), (480, FAST)], 960);
    let mut desk = Desk::new();
    desk.run(Command::SignatureChangeSet {
        at: SongPosition::Beats(4.0),
        numerator: 3,
        denominator: 4,
    });
    let at = SongPosition::Bar {
        bar: 3,
        beat: 2,
        tick: 0,
    };
    desk.import(&own, Some(at)).expect("placed");
    assert_eq!(desk.tempos(), [(0.0, 120.0), (8.0, 60.0), (9.0, 120.0)]);
    let signature = TimeSignature::new(3, 4).expect("a signature");
    let meter = desk.project().meter();
    assert_eq!(meter.at(Beats::whole(8)), signature);
}

/// 置き換わるのは、置く位置から、ファイルの終わりの手前まで。
#[test]
fn changes_up_to_the_end_of_the_file_are_replaced_and_the_later_ones_stay() {
    let own = file(PPQ, &[(0, SLOW), (480, FAST)], 1_920);
    let mut desk = Desk::new();
    for at in [1.0, 4.0, 6.0, 7.5, 8.0, 20.0] {
        desk.change(at, 200.0 + at);
    }
    let placed = desk.import(&own, Some(SongPosition::Beats(4.0)));
    let tempos = placed.expect("placed").tempos.expect("tempos");
    assert_eq!((tempos.placed, tempos.replaced), (2, 3), "{tempos:?}");
    let wanted = [
        (0.0, 120.0),
        (1.0, 201.0),
        (4.0, 60.0),
        (5.0, 120.0),
        (8.0, 208.0),
        (20.0, 220.0),
    ];
    assert_eq!(desk.tempos(), wanted);
}

/// 1/16 拍 (30 tick) の中の変化は平均になり、ちょうど終わりで変わるものは、次の区切りの頭になる: 余分な変化は増えない。
#[test]
fn a_change_at_the_end_of_a_merged_stretch_starts_the_next_one() {
    // 半分が 120 BPM、半分が 60 BPM なら、1 拍 0.75 秒。
    let own = file(PPQ, &[(0, FAST), (15, SLOW), (30, 250_000)], 1_920);
    let mut desk = Desk::new();
    let placed = desk.import(&own, Some(START)).expect("placed");
    let tempos = placed.tempos.expect("tempos");
    assert_eq!((tempos.placed, tempos.merged), (1, 1));
    assert_eq!(desk.tempos(), [(0.0, 80.0), (0.0625, 240.0)]);
}

/// ファイルの変化と重ならない、あいだの変化も、1 つ残らず消える。
#[test]
fn no_change_of_the_song_stays_between_those_of_the_file() {
    let own = file(PPQ, &[(0, SLOW), (1_920, FAST)], 3_840);
    for at in [0.0, 2.0] {
        let mut desk = Desk::new();
        for own in [1.0, 2.5, 6.5] {
            desk.change(at + own, 200.0);
        }
        let placed = desk.import(&own, Some(SongPosition::Beats(at)));
        let tempos = placed.expect("placed").tempos.expect("tempos");
        assert_eq!(tempos.replaced, 3);
        let found = desk.tempos();
        assert_eq!(found[found.len() - 2..], [(at, 60.0), (at + 4.0, 120.0)]);
        assert_eq!(found.len(), if at > 0.0 { 3 } else { 2 });
    }
}

/// ファイルの最後の変化が、残る曲の変化と同じところか、すぐ手前に来たら、曲のものが残る。
#[test]
fn the_song_keeps_its_change_where_the_last_one_of_the_file_would_crowd_it() {
    for end in [960, 970] {
        let own = file(PPQ, &[(480, SLOW), (960, 250_000)], end);
        let mut desk = Desk::new();
        let later = 2.0 + f64::from(u32::try_from(end - 960).expect("small")) / 480.0;
        desk.change(later, 90.0);
        let placed = desk.import(&own, Some(START)).expect("placed");
        let tempos = placed.tempos.expect("tempos");
        assert_eq!(
            (tempos.placed, tempos.merged, tempos.replaced),
            (1, 1, 0),
            "{end}"
        );
        assert_eq!(desk.tempos().len(), 3);
        assert_eq!(desk.tempos()[1], (1.0, 60.0));
        assert!((desk.tempos()[2].1 - 90.0).abs() < 1e-9);
    }
}

#[test]
fn what_cannot_be_placed_is_refused_and_told_before() {
    let mut desk = Desk::new();
    // 1/8 拍ごとに 1,001 個。
    let many: Vec<_> = (1..=1_001)
        .map(|at| (at * 60, if at % 2 == 0 { FAST } else { SLOW }))
        .collect();
    let many = file(PPQ, &many, 70_000);
    let slow = file(
        PPQ,
        &[(480, 4_000_000), (960, FAST), (1_440, 5_000_000)],
        2_000,
    );
    for (own, why) in [
        (&many, "the file has 1001 tempo changes to place beside 0"),
        (
            &slow,
            "at 2 places, first to 15.00 BPM at beat 1 of the file",
        ),
    ] {
        let told = desk.told(own).expect("changes");
        assert!(told.refused.is_some(), "{told:?}");
        let error = desk.refused(own, START);
        assert!(error.contains(why), "{error}");
        assert!(error.contains("without the tempos"), "{error}");
    }

    // ファイルだけなら入るが、曲に残るものと合わせると多い。
    let own = file(PPQ, &[(0, SLOW), (480, FAST)], 960);
    for at in 0..999 {
        desk.change(100.0 + f64::from(at), 90.0);
    }
    assert!(desk.told(&own).expect("changes").refused.is_none());
    let error = desk.refused(&own, SongPosition::Beats(10.0));
    assert!(
        error.contains("has 2 tempo changes to place beside 999"),
        "{error}"
    );
    // 頭からなら、頭のテンポは数えないので、ちょうど入る。
    desk.import(&own, Some(START)).expect("placed");

    let mut desk = Desk::new();
    for (at, why) in [
        (1_000_000.0, "a position must be between"),
        (-1.0, "a position must be between"),
    ] {
        let error = desk.refused(&own, SongPosition::Beats(at));
        assert!(error.contains(why), "{at}: {error}");
    }
    // ノートだけなら、どれも置ける。
    for own in [&many, &slow] {
        desk.import(own, None).expect("placed");
        desk.run(Command::Undo);
    }
    let error = desk.import(&slow, Some(START)).expect_err("refused");
    let mut inner = &error;
    while let Error::Job(own) = inner {
        inner = own;
    }
    assert!(matches!(
        inner,
        Error::MidiFile(MidiFileError::TempoOutside { .. })
    ));
}

/// 置く位置のすぐ手前に曲の変化があるか、曲の頭から近すぎれば、ノートも置かず、どことどこが近いかを言う。
#[test]
fn a_place_just_after_a_change_of_the_song_is_refused_with_both_places() {
    let own = file(PPQ, &[(0, SLOW), (480, FAST)], 960);
    let mut desk = Desk::new();
    desk.change(9.95, 90.0);
    for (at, before) in [(10.0, "at beat 9.95"), (0.05, "at beat 0 ")] {
        let error = desk.refused(&own, SongPosition::Beats(at));
        let place = format!("the tempo change at beat {at} is less than 0.0625 beats after");
        assert!(
            error.contains(&place) && error.contains(before),
            "{at}: {error}"
        );
    }
    // ちょうど 1/16 拍なら、置ける。
    let at = SongPosition::Beats(9.95 + 0.0625);
    desk.import(&own, Some(at)).expect("placed");
}

/// 変化の並びと、分解能。なめらかな変化のような、詰まったところも出る。
fn paces() -> impl Strategy<Value = (u16, Vec<(u64, u32)>)> {
    let gap = prop_oneof![1_u64..40, 1_u64..2_000];
    let steps = prop::collection::vec((gap, 60_100_u32..2_990_000), 1..60);
    let ppq = prop_oneof![Just(96_u16), Just(480), Just(960), 1_u16..=32_767];
    (ppq, 0_u64..3, steps).prop_map(|(ppq, head, steps)| {
        let mut at = 0;
        let tempos = steps.into_iter().enumerate().map(|(index, (gap, own))| {
            at += if index == 0 && head > 0 { 0 } else { gap };
            (at, own)
        });
        (ppq, tempos.collect())
    })
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 詰まっていないところと、そのあとのどこでも、そこまでの時間が、ファイルと同じ。
    #[test]
    fn the_time_of_the_song_is_the_time_of_the_file(
        (ppq, tempos) in paces(),
        at in prop_oneof![Just(0.0), 0.0625_f64..500.0],
    ) {
        let last = tempos.last().expect("one").0;
        let own = file(ppq, &tempos, last + 4 * u64::from(ppq));
        let mut desk = Desk::new();
        let told = desk.told(&own);
        let before = desk.project().clone();
        let placed = desk.import(&own, Some(SongPosition::Beats(at))).expect("placed");
        prop_assert_eq!(placed.tempos.is_some(), told.is_some());
        if let Some(own) = placed.tempos {
            prop_assert_eq!(own.merged + own.placed, placed.tempo_changes + usize::from(at > 0.0));
            let from = Beats::from_f64(at).expect("beats").to_f64();
            let song = desk.tempos();
            // 前の変化 (ファイルの頭も) から 1/8 拍のうちは、まとめた区切りの中かもしれない。
            let heads = || std::iter::once(0).chain(tempos.iter().map(|own| own.0));
            let near = |tick: u64| heads().any(|own| tick > own && (tick - own) * 8 <= u64::from(ppq));
            let places = tempos.iter().map(|own| own.0);
            let places = places.chain([last + u64::from(ppq) / 4 + 1, last + 2 * u64::from(ppq)]);
            for tick in places {
                #[expect(clippy::cast_precision_loss, reason = "小さい数")]
                let (beats, wanted) = (
                    tick as f64 / f64::from(ppq),
                    file_time(&tempos, tick) as f64 / f64::from(ppq) / 1e6,
                );
                let found = song_time(&song, from, from + beats);
                // BPM は 100 万分の 1 に、位置は曲の tick に丸める。
                let rounded = wanted * 5e-8 + 60.0 / 20.0 / 9_676_800.0 * 120.0;
                // 区切りの中でも、ずれるのは、いちばん遅いテンポの 1/16 拍まで。
                let slack = if near(tick) { rounded + 3.0 / 16.0 } else { rounded };
                prop_assert!((found - wanted).abs() <= slack, "{}: {} != {}", tick, found, wanted);
            }
        }
        desk.run(Command::Undo);
        prop_assert_eq!(desk.project(), &before);
    }
}

#[test]
fn the_reference_counts_as_the_format_says() {
    let tempos = [(480, SLOW), (960, FAST)];
    assert_eq!(file_time(&tempos, 1_440), 480 * 2_000_000);
    let song = [(0.0, 120.0), (1.0, 60.0), (2.0, 120.0)];
    assert!((song_time(&song, 0.5, 3.0) - 1.75).abs() < 1e-12);
    assert_eq!(TICKS_PER_BEAT, 9_676_800);
}
