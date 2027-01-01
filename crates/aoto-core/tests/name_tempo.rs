//! 音のファイルの名前から読むテンポ。

use aoto_core::Bpm;
use proptest::prelude::*;

fn read(name: &str) -> Option<f64> {
    Bpm::in_file_name(name).map(Bpm::get)
}

#[test]
fn a_number_beside_the_word_is_the_tempo() {
    for (name, bpm) in [
        ("174bpm.wav", 174.0),
        ("Amen 174 BPM.wav", 174.0),
        ("bpm_174.wav", 174.0),
        ("break-bpm-174-02.wav", 174.0),
        ("BPM174.wav", 174.0),
        ("amen174bpm.wav", 174.0),
        ("loop_172.5bpm.wav", 172.5),
        ("bpm172.5.wav", 172.5),
        ("01_174bpm_Amin.wav", 174.0),
        // 隣のほかの数は、テンポではない。
        ("174bpm_24bit.wav", 174.0),
        ("174 bpm 24bit 44.1k.wav", 174.0),
        ("174bpm_48.wav", 174.0),
        ("kick808 bpm 140.wav", 140.0),
        ("01 bpm 174.wav", 174.0),
        // 2 度書いてあっても、同じなら迷わない。
        ("174bpm/174 BPM", 174.0),
        ("ループ 174bpm 太鼓.wav", 174.0),
        ("20bpm", 20.0),
        ("999bpm", 999.0),
    ] {
        assert_eq!(read(name), Some(bpm), "{name}");
    }
}

#[test]
fn what_is_not_clearly_a_tempo_is_not_read() {
    for name in [
        "",
        "bpm",
        "amen.wav",
        "174.wav",
        "amen_174.wav",
        "808 kick.wav",
        "loop 174 dnb.wav",
        // 違うテンポが 2 つ。
        "120bpm to 174bpm.wav",
        "120 bpm 174.wav",
        // 範囲の外。
        "19bpm.wav",
        "1000bpm.wav",
        "0bpm.wav",
        // 数として読めない。
        "174,50bpm.wav",
        "bpm 174,5.wav",
        "1.2.174bpm.wav",
        // 離れすぎ・ほかの言葉の一部。
        "174  bpm.wav",
        "174 at bpm.wav",
        "174xbpm.wav",
        "174 bpmx.wav",
        "bpm 24bit.wav",
        "１７４bpm.wav",
    ] {
        assert_eq!(read(name), None, "{name}");
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どんな名前でも落ちない。読めたなら、`bpm` があり、そのテンポの数も名前の中にある。
    #[test]
    fn any_name_is_read_without_trouble(name in "([0-9]{1,4}|[bB][pP][mM]|[ _.,-]|[a-zé音]|\\PC){0,12}") {
        if let Some(bpm) = read(&name) {
            prop_assert!(name.to_ascii_lowercase().contains("bpm"));
            let numbers = name.split(|letter: char| !letter.is_ascii_digit() && letter != '.');
            let mut numbers = numbers.filter_map(|number| number.trim_matches('.').parse::<f64>().ok());
            prop_assert!(numbers.any(|number| (number - bpm).abs() < 1e-6), "{bpm}");
        }
    }

    /// 書き方によらず、書いたテンポがそのまま読める。
    #[test]
    fn a_written_tempo_comes_back(
        tenths in 200_u32..=9990,
        between in prop::sample::select(vec!["", " ", "_", "-"]),
        first in any::<bool>(),
    ) {
        let bpm = f64::from(tenths) / 10.0;
        let name = if first {
            format!("x_{bpm}{between}BPM_y.wav")
        } else {
            format!("x_bpm{between}{bpm}_y.wav")
        };
        prop_assert_eq!(read(&name), Some(bpm), "{}", name);
    }
}
