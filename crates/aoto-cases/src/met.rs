//! ランダムな例が、見たい場面に何度当たったか。

/// ランダムなテストのあとで、見たい場面に、それぞれ決めた回数から上だけ当たったことを確かめる。`(場面, 当たった回数, 下限)` を並べる。
/// 回数は、通ったときも出す。多すぎてはいけないものは、残り (全体から引いた数) の下限として書く。
///
/// 下限は、いつもの回数よりずっと小さくする。例は毎回違うので、近いと、何も壊れていないのに、ときどき落ちる。目安は、何十回か回した平均から、
/// 標準偏差の 5 倍より下。
///
/// # Panics
///
/// 下限に届かない場面があるとき。性質が破れたのではないことと、直し方を言う。
#[track_caller]
pub fn met<Name: AsRef<str>>(counts: impl IntoIterator<Item = (Name, usize, usize)>) {
    let told = told(counts);
    #[expect(clippy::print_stdout, reason = "テストの出力。下限を決めるときに読む")]
    {
        println!("{}", told.all);
    }
    assert!(
        told.short.is_empty(),
        "性質は、どの例でも成り立った。足りないのは、場面に当たった回数: {}。\n\
         同じテストがもう 1 度で通るなら、下限がいつもの回数に近すぎる。下限を下げる前に、作る例 (strategy) を、その場面に当たりやすくする。\n\
         何度でも落ちるなら、変更で、その場面が作られなくなっている。\n{}",
        told.short,
        told.all
    );
}

struct Told {
    all: String,
    short: String,
}

fn told<Name: AsRef<str>>(counts: impl IntoIterator<Item = (Name, usize, usize)>) -> Told {
    let (mut all, mut short) = (Vec::new(), Vec::new());
    for (name, count, floor) in counts {
        let own = format!("{} {count} (下限 {floor})", name.as_ref());
        if count < floor {
            short.push(own.clone());
        }
        all.push(own);
    }
    Told {
        all: format!("当たった回数: {}", all.join("、")),
        short: short.join("、"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_scenes_below_their_floor_are_named() {
        let told = told([("a", 5, 5), ("b", 4, 5), ("c", 0, 1), ("d", 9, 0)]);
        assert_eq!(told.short, "b 4 (下限 5)、c 0 (下限 1)");
        assert_eq!(
            told.all,
            "当たった回数: a 5 (下限 5)、b 4 (下限 5)、c 0 (下限 1)、d 9 (下限 0)"
        );
        met([("a", 5, 5)]);
    }

    #[test]
    #[should_panic(expected = "性質は、どの例でも成り立った")]
    fn a_missed_floor_says_that_the_property_held() {
        met([("a", 5, 5), ("b", 4, 5)]);
    }
}
