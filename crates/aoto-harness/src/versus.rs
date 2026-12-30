//! 計測のプログラムを 2 つ、交互に動かして比べた結果の判定。動かすのは `aoto-bench --against` (`scripts/bench-compare.sh`)。
//!
//! 時間ではなく、CPU の周期の数を比べる: ほかの仕事に順番を譲っているあいだは数えないので、静かでない Mac でも、比なら言える。
//! どこまで言えるかは、毎回、前のプログラムを自分自身とも比べて確かめる ([`Verdict::Unsure`])。
//! 締め切りに間に合うかは、ここからは言えない (`scripts/bench.sh`)。

use std::fmt::Write;

/// 前のプログラムが自分自身と、これより離れたら、判定しない。
pub const UNSURE: f64 = 0.02;
/// 後のほうが、これだけ多くの周期を使ったら、遅くなったとみなす。
pub const SLOWER: f64 = 0.03;

/// 1 つのプロジェクトを、回ごとに 3 回 (前、前をもう 1 度、後) 動かした周期の数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rounds {
    pub name: String,
    pub before: Vec<u64>,
    /// 前と同じプログラム。
    pub itself: Vec<u64>,
    pub after: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// 遅くなっていない。
    Same,
    Slower,
    /// 前のプログラムどうしが離れている: いまの Mac では、判定できない。
    Unsure,
}

/// いちばん小さい値どうしの比。外乱は、周期を増やす方向にしか働かない。
fn ratio(of: &[u64], to: &[u64]) -> f64 {
    let least = |own: &[u64]| own.iter().min().map_or(f64::NAN, |least| *least as f64);
    least(of) / least(to)
}

impl Rounds {
    #[must_use]
    pub const fn new(name: String) -> Self {
        Self {
            name,
            before: Vec::new(),
            itself: Vec::new(),
            after: Vec::new(),
        }
    }

    /// 前のプログラムの、自分自身との比。
    #[must_use]
    pub fn doubt(&self) -> f64 {
        ratio(&self.itself, &self.before)
    }

    /// 後の、前との比。1 より大きければ、周期が増えた。
    #[must_use]
    pub fn change(&self) -> f64 {
        let before: Vec<u64> = self.before.iter().chain(&self.itself).copied().collect();
        ratio(&self.after, &before)
    }

    #[must_use]
    pub fn verdict(&self) -> Verdict {
        let doubt = self.doubt().max(1.0 / self.doubt());
        let change = self.change();
        // 値がなければ比は NaN になる。遅くなっていないとは言わない。
        if doubt.is_nan() || change.is_nan() || doubt > 1.0 + UNSURE {
            Verdict::Unsure
        } else if change >= 1.0 + SLOWER {
            Verdict::Slower
        } else {
            Verdict::Same
        }
    }
}

/// PR の「検証」に貼る表。
#[must_use]
pub fn table(cases: &[Rounds]) -> String {
    let mut text =
        "| 計測 | 前どうし (揺れ) | 後 / 前 (周期) | |\n| --- | --- | --- | --- |\n".to_owned();
    for case in cases {
        let word = match case.verdict() {
            Verdict::Same => "",
            Verdict::Slower => "**遅くなった**",
            Verdict::Unsure => "判定できない",
        };
        let (name, doubt, change) = (&case.name, case.doubt(), case.change());
        // 文字列に書くのは失敗しない。
        let _ = writeln!(text, "| `{name}` | {doubt:.3} | {change:.3} | {word} |");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rounds(before: &[u64], itself: &[u64], after: &[u64]) -> Rounds {
        Rounds {
            name: "x".to_owned(),
            before: before.to_vec(),
            itself: itself.to_vec(),
            after: after.to_vec(),
        }
    }

    #[test]
    fn three_percent_more_cycles_are_slower_and_less_is_not() {
        assert_eq!(rounds(&[1000], &[1000], &[1030]).verdict(), Verdict::Slower);
        assert_eq!(rounds(&[1000], &[1000], &[1029]).verdict(), Verdict::Same);
        assert_eq!(rounds(&[1000], &[1000], &[500]).verdict(), Verdict::Same);
    }

    /// 1 回だけの外乱は、どちら側にあっても、判定を変えない。
    #[test]
    fn one_disturbed_round_changes_nothing() {
        let calm = rounds(&[1000, 1000], &[1001, 1000], &[1010, 1009]);
        let disturbed = rounds(&[1900, 1000], &[1000, 3000], &[1009, 2500]);
        assert_eq!(calm.verdict(), Verdict::Same);
        assert_eq!(disturbed.verdict(), Verdict::Same);
        assert_eq!(
            rounds(&[1000], &[1000], &[1040, 9000]).verdict(),
            Verdict::Slower
        );
    }

    #[test]
    fn nothing_is_judged_when_the_same_program_differs_from_itself() {
        for (before, itself) in [(1000, 1021), (1021, 1000)] {
            for after in [900, 1000, 2000] {
                let own = rounds(&[before], &[itself], &[after]);
                assert_eq!(own.verdict(), Verdict::Unsure, "{before} {itself} {after}");
            }
        }
        assert_eq!(rounds(&[1000], &[1020], &[1000]).verdict(), Verdict::Same);
        assert_eq!(rounds(&[], &[], &[]).verdict(), Verdict::Unsure);
    }

    #[test]
    fn the_table_names_what_is_slower_and_what_is_unsure() {
        let table = table(&[
            rounds(&[1000], &[1000], &[1100]),
            rounds(&[1000], &[1500], &[1100]),
            rounds(&[1000], &[1000], &[1000]),
        ]);
        assert!(
            table.contains("| `x` | 1.000 | 1.100 | **遅くなった** |"),
            "{table}"
        );
        assert!(
            table.contains("| `x` | 1.500 | 1.100 | 判定できない |"),
            "{table}"
        );
        assert!(table.contains("| `x` | 1.000 | 1.000 |  |"), "{table}");
    }
}
