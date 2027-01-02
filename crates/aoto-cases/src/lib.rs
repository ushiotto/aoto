//! ランダムなテストを、何通り回すか。数を決めるのは、ここだけ。古い版のファイルの見本を読む道具は [`stored`]。
//! テスト 1 つだけのフォルダは [`Folder`]、音声ファイルの中身は [`wav()`]。見たい場面に何度当たったかは [`met()`]。
//!
//! どのテストも、普段の数を [`usual`] に渡す。普段はそのまま、夜の実行ではその何十倍かになる。ほかの決め方
//! (`with_cases`、`cases:`、設定のない `proptest!`) は、夜に増えないので `scripts/tests/ci_test.py` が止める。
//! テストだけが使うクレート (`[dev-dependencies]` にだけ書く)。

mod bent;
mod drums;
mod folder;
mod met;
pub mod stored;
mod wav;

pub use bent::bent;
pub use drums::drums;
pub use folder::{Folder, Held, KEEP};
pub use met::met;
pub use wav::{wav, Shape};

use proptest::test_runner::Config;

/// 普段の数に掛ける倍率を入れる環境変数。
pub const TIMES: &str = "AOTO_CASES_TIMES";

/// ここに名前のあるファイルへ、呼ばれるたびに 1 行足す。`scripts/nightly.py` が、どれがランダムなテストかを、これで見つける。
pub const LOG: &str = "AOTO_CASES_LOG";

/// 普段 `cases` 通り回すテストの設定。ほかの欄も決めるなら `Config { max_shrink_iters: 300, ..usual(96) }`。
///
/// # Panics
///
/// 倍率が 1 以上の整数でないときと、[`LOG`] に書けないとき。黙って普段の数に戻すと、増やしたつもりの実行が、増えていないまま通る。
#[must_use]
pub fn usual(cases: u32) -> Config {
    if let Some(path) = std::env::var_os(LOG) {
        #[expect(
            clippy::expect_used,
            reason = "書けないと、夜の実行が、このテストを見落とす"
        )]
        note(&path, cases).expect(LOG);
    }
    let times = std::env::var_os(TIMES).map(|own| own.to_string_lossy().into_owned());
    match times_of(times.as_deref()) {
        Ok(times) => scaled(cases, times),
        #[expect(clippy::panic, reason = "テストの設定の間違いは、そのテストを落とす")]
        Err(wrong) => panic!("{TIMES}={wrong}: 1 以上の整数にしてください"),
    }
}

fn note(path: &std::ffi::OsStr, cases: u32) -> std::io::Result<()> {
    use std::io::Write;
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    log.write_all(format!("{cases}\n").as_bytes())
}

/// `prop_assume!` などで捨ててよい例の数も、同じだけ増やす。元のままだと、前提のあるテストは、数を増やしただけで途中で止まる。
fn scaled(cases: u32, times: u32) -> Config {
    let usual = Config::with_cases(cases);
    Config {
        cases: cases.saturating_mul(times),
        max_global_rejects: usual.max_global_rejects.saturating_mul(times),
        max_local_rejects: usual.max_local_rejects.saturating_mul(times),
        ..usual
    }
}

fn times_of(told: Option<&str>) -> Result<u32, &str> {
    let Some(told) = told else { return Ok(1) };
    told.parse().ok().filter(|times| *times > 0).ok_or(told)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_is_what_proptest_does_and_more_leaves_room_for_the_dropped() {
        assert_eq!(scaled(96, 1), Config::with_cases(96));
        let many = scaled(96, 50);
        assert_eq!(many.cases, 4_800);
        assert_eq!(
            many.max_global_rejects,
            50 * Config::default().max_global_rejects
        );
        assert_eq!(scaled(96, u32::MAX).cases, u32::MAX);
    }

    #[test]
    fn the_usual_number_is_multiplied_only_when_asked() {
        assert_eq!(times_of(None), Ok(1));
        assert_eq!(times_of(Some("64")), Ok(64));
        for wrong in ["", "0", "-1", "1.5", "many"] {
            assert_eq!(times_of(Some(wrong)), Err(wrong));
        }
    }
}
