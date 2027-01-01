//! 表に書く数の桁。
//!
//! OS の数学関数 (`exp_m1`、`exp2`、`log10` …) の答えは、最後の桁が OS で違う。そのまま書くと、作り直した OS によって表が変わり、
//! `scripts/check.sh types` が片方でだけ落ちる。だから、そういう答えは [`steady`] を通して書く。通し忘れは、表を書くところで
//! [`unsteady`] が見つける。

/// 数学関数の答えを、どの OS でも同じに書く桁 (有効数字)。画面の式との突き合わせ (小数 11 桁) より細かい。丸める境目のすぐそばの値は、丸めても
/// OS で変わるので、表の側で、境目から離れていることも確かめる (`bends.rs`)。
const DIGITS: usize = 12;

/// それより長い数を、そのまま書いてよい表と、そのわけ。`f32` の値は、書かなくても通る。
const AS_THEY_ARE: [(&str, &str); 6] = [
    ("LFO_SWINGS.ts", "秒は、フレーム数をレートで割っただけ。値は f32"),
    ("QUANTIZE_GRIDS.ts", "3 で割っただけの拍。画面が、そのまま使う"),
    ("WARP_ROOMS.ts", "マーカーの拍は、四則だけ"),
    ("WARP_TEMPOS.ts", "定数の写し"),
    ("CLIP_REGIONS.ts", "移調に exp2 を使う数もある。これまでは、どの OS でも同じ。違ったら、ここから外して steady を通す"),
    ("WARP_JOIN.ts", "画面がそのまま使う写し。exp2 の答えもある。これまでは、どの OS でも同じ"),
];

/// 数学関数の答えの書き方: 有効数字 12 桁に丸める。
pub fn steady(number: f64) -> f64 {
    format!("{number:.*e}", DIGITS - 1)
        .parse()
        .expect("a number")
}

/// 表 `name` の中の、そのまま書いてはいけない長い数。
fn unsteady(name: &str, text: &str) -> Vec<String> {
    if AS_THEY_ARE.iter().any(|(own, _)| *own == name) {
        return Vec::new();
    }
    long(text)
}

/// 有効数字が 12 桁より長く、`f32` をそのまま書いたのでもない数。
fn long(text: &str) -> Vec<String> {
    text.split(|own: char| !(own.is_ascii_digit() || "+-.e".contains(own)))
        .filter(|own| own.contains('.'))
        .filter(|own| {
            let Ok(number) = own.parse::<f64>() else {
                return false;
            };
            #[expect(clippy::cast_possible_truncation, reason = "f32 の値かを見る")]
            let single = f64::from(number as f32);
            steady(number).to_bits() != number.to_bits() && single.to_bits() != number.to_bits()
        })
        .map(str::to_owned)
        .collect()
}

/// どの表も、書く前にここを通る。
pub fn check(name: &str, text: &str) {
    let found = unsteady(name, text);
    assert!(
        found.is_empty(),
        "{name} に、桁の長い数があります: {:?} ほか {} 個。数学関数 (exp、log、pow、sin など) の答えは、最後の桁が OS で違うので、\
         digits::steady を通して書いてください。四則だけの数なら、digits.rs の AS_THEY_ARE に、わけと一緒に足してください。",
        &found[..found.len().min(3)],
        found.len()
    );
}

/// 長い数がもうない表を、いつまでも見逃さない。
pub fn check_the_list(tables: &[(&str, String)]) {
    for (name, why) in AS_THEY_ARE {
        let text = tables.iter().find(|(own, _)| *own == name);
        let used = text.is_some_and(|(_, text)| !long(text).is_empty());
        assert!(
            used,
            "digits.rs の AS_THEY_ARE の {name} ({why}) は、もう要りません。消してください。"
        );
    }
}

#[test]
fn a_raw_answer_of_a_function_is_found_and_a_rounded_one_is_not() {
    let raw = 0.3_f64.exp_m1();
    let row = |number: f64| format!("  [0.3, true, {number}],\n");
    assert_eq!(unsteady("NEW.ts", &row(raw)), [raw.to_string()]);
    assert_eq!(unsteady("NEW.ts", &row(steady(raw))), [""; 0]);
    // f32 の値と、短い数は、そのままでよい。
    assert_eq!(unsteady("NEW.ts", &row(f64::from(0.1_f32))), [""; 0]);
    assert_eq!(
        unsteady("NEW.ts", "// engine_tables.rs 1.5 -0.25 1e-9"),
        [""; 0]
    );
}
