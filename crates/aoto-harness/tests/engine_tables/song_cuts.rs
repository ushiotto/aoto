//! 曲の配置を動かす・縮める・別のトラックへ移すと、下にあるものがどう切られるか。コマンドを実行した答えそのもの。

use std::fmt::Write as _;

use aoto_core::{ClipId, Command, Session, SongPosition, MIN_PLACEMENT};
use serde_json::{json, Value};

const CASES: u64 = 160;

/// 種で決まる数 (xorshift)。依存を足さずに、いつも同じ表を作る。
struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % sides
    }
}

/// 1/32 拍を単位にした位置。残りが下限 (1/16 拍) をまたぐ場合も、ちょうどの場合も出る。
fn at(steps: u64) -> f64 {
    f64::from(u32::try_from(steps).expect("small")) / 32.0
}

fn run(session: &mut Session, command: &Command) {
    session.dispatch(command).expect("the command is valid");
}

fn spans(session: &Session, track: usize) -> Vec<(ClipId, f64, f64)> {
    let song = session.project().tracks[track].song.iter();
    song.map(|own| (own.clip.id, own.start.to_f64(), own.end.to_f64()))
        .collect()
}

/// 配置を並べたトラック 2 本。どちらも 1 つめのシーンにクリップがある。
fn stage(dice: &mut Dice) -> Session {
    let mut session = Session::default();
    while session.project().tracks.len() < 2 {
        run(
            &mut session,
            &Command::TrackAdd {
                name: "T".parse().expect("a name"),
            },
        );
    }
    while session.project().scenes.is_empty() {
        run(
            &mut session,
            &Command::SceneAdd {
                name: "S".parse().expect("a name"),
            },
        );
    }
    for track in 1..=2_usize {
        run(
            &mut session,
            &Command::ClipSet {
                track: track.into(),
                scene: 1.into(),
                name: "C".parse().expect("a name"),
            },
        );
        let mut place = dice.below(40);
        for _ in 0..=dice.below(5) {
            let length = 2 + dice.below(120);
            run(
                &mut session,
                &Command::ArrangeAdd {
                    track: track.into(),
                    scene: 1.into(),
                    start: SongPosition::from(at(place)),
                    length: Some(at(length)),
                },
            );
            place += length + [0, 0, 1, 2, 50][usize::try_from(dice.below(5)).expect("small")];
        }
    }
    session
}

/// 置くところ。半分は曲の中のどこか、半分は、どれかの始まりのすぐ近く (下限より短い残りが出る)。
fn aimed(dice: &mut Dice, song: &[(ClipId, f64, f64)]) -> f64 {
    let end = song.last().map_or(0.0, |(.., end)| *end);
    if dice.below(2) == 0 {
        return at(dice.below(500)) % end;
    }
    let chosen = usize::try_from(dice.below(song.len() as u64)).expect("small");
    song[chosen].1 + at(dice.below(4))
}

/// 1 つの場合: 前の並び `song`、その中の動かすもの `held` (別のトラックから来たなら null)、置くところ `to`、置いたあとに残るもの
/// `left` (`[もとの番号, 始まり, 終わり]`)。
fn case(seed: u64) -> Value {
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut session = stage(&mut dice);
    let from = spans(&session, 0);
    let chosen = usize::try_from(dice.below(from.len() as u64)).expect("small");
    let (id, start, end) = from[chosen];
    let crosses = dice.below(3) == 0;
    let before = spans(&session, usize::from(crosses));
    let first = aimed(&mut dice, &before);
    let command = if !crosses && dice.below(2) == 0 {
        Command::ArrangeTrim {
            track: 1.into(),
            placement: id.into(),
            start: SongPosition::from(first),
            end: SongPosition::from(first + at(2 + dice.below(200))),
        }
    } else {
        // 半分は、いまのすぐ近くへ: 自分のいたところに重なる。
        let near = (start + first / 16.0 - 8.0).max(0.0);
        let near = (near * 32.0).round() / 32.0;
        let start = if dice.below(2) == 0 { near } else { first };
        Command::ArrangeMove {
            track: 1.into(),
            placement: id.into(),
            start: SongPosition::from(start),
            to_track: crosses.then(|| 2.into()),
        }
    };
    run(&mut session, &command);
    let after = spans(&session, usize::from(crosses));
    let new = after.iter().find(|(own, ..)| *own == id).expect("placed");
    let origin = |start: f64| {
        let mut all = before.iter().enumerate();
        all.position(|(_, (own, from, to))| (*own != id) && *from <= start && start < *to)
            .expect("a rest of something")
    };
    let left: Vec<Value> = after
        .iter()
        .filter(|(own, ..)| *own != id)
        .map(|(_, start, end)| json!([origin(*start), start, end]))
        .collect();
    let song: Vec<Value> = before.iter().map(|(_, a, b)| json!([a, b])).collect();
    let held = before.iter().position(|(own, ..)| *own == id);
    assert!(end > start);
    json!({ "song": song, "held": held, "to": [new.1, new.2], "left": left })
}

pub fn song_cuts(header: &str) -> String {
    let mut rows = String::new();
    for seed in 1..=CASES {
        writeln!(rows, "  {},", case(seed)).expect("a string");
    }
    format!(
        "{header}\n/**\n * 曲の配置の並び `song` (`[始まり, 終わり]`、拍) の `held` 番め (別のトラックから来たなら null) を、`to` に置いたあとに残るもの: \
         `[もとの番号, 始まり, 終わり]`。\n * コマンドを実行した答え。画面の式 (src/logic/songCut.ts) を突き合わせるためのもので、アプリには入らない。\n */\n\
         export const SONG_CUTS: readonly {{\n  readonly song: readonly (readonly [number, number])[];\n  readonly held: number | null;\n  \
         readonly to: readonly [number, number];\n  readonly left: readonly (readonly [number, number, number])[];\n}}[] = [\n{rows}];\n"
    )
}

pub fn min_placement(header: &str) -> String {
    format!(
        "{header}\n/** 曲の配置の、いちばん短い長さ (拍)。切られて、これより短くなった残りは消える。 */\nexport const MIN_PLACEMENT = {};\n",
        MIN_PLACEMENT.to_f64()
    )
}

/// 表が、画面の式の間違いを見つけられるだけの場合を持っている。
#[test]
fn the_table_covers_every_way_to_cut() {
    let (mut split, mut gone, mut short, mut own, mut free, mut crossed) = (0, 0, 0, 0, 0, 0);
    for seed in 1..=CASES {
        let case = case(seed);
        let number = |value: &Value| value.as_f64().expect("a number");
        let song = case["song"].as_array().expect("a list");
        let left = case["left"].as_array().expect("a list");
        let held = case["held"].as_u64();
        let (from, to) = (number(&case["to"][0]), number(&case["to"][1]));
        crossed += u32::from(held.is_none());
        let mut touched = false;
        for (at, under) in song.iter().enumerate() {
            let (start, end) = (number(&under[0]), number(&under[1]));
            if start >= to || from >= end {
                continue;
            }
            if held == Some(at as u64) {
                own += 1;
                continue;
            }
            touched = true;
            let rests = left.iter().filter(|rest| rest[0] == json!(at)).count();
            split += u32::from(rests == 2);
            gone += u32::from(rests == 0 && from <= start && end <= to);
            short += u32::from(rests == 0 && !(from <= start && end <= to));
        }
        free += u32::from(!touched);
    }
    let seen = [split, gone, short, own, free, crossed];
    assert!(seen.iter().all(|count| *count >= 3), "{seen:?}");
}
