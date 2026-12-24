//! 古い版のペイロードを、いまの版まで 1 つずつ上げる手順。
//!
//! 手順は型のない JSON ([`Value`]) を書き換える。古い版の形を Rust の型として残さなくてよいようにするため。
//! いまの版まで上げたあとで、[`crate::format`] が型つきで読み、検査する。
//!
//! # 版を上げる (ファイルの形を変える) とき
//!
//! 1. `vN_to_vM.rs` を足す。中身は `pub const STEP` と、ペイロードを書き換える関数 1 つ。
//!    入力だけで結果が決まるようにする (時計・乱数・環境を見ない)。形が合わないところは触らずに残す
//!    (あとの型つきの読み取りが、場所つきで断る)。
//! 2. [`STEPS`] の末尾に足す。[`crate::format::CURRENT_VERSION`] は `STEPS` の長さなので、自動で上がる。
//! 3. 新しい版で保存したファイルを `tests/fixtures/vM-<名前>.aoto` として足す (`tests/fixtures/README.md`)。
//!
//! 出したことのある手順は書き換えない。直したいときは、次の版の手順として足す。

mod v0_to_v1;
mod v1_to_v2;
mod v2_to_v3;
mod v3_to_v4;
mod v4_to_v5;

use serde_json::Value;

/// ペイロードに、手順が運べない項目があれば、その場所 (JSON pointer) を返す ([`Step::check`])。
pub type Check = fn(&Value) -> Result<(), String>;

/// 版 `from` のペイロードを、版 `from + 1` のペイロードに書き換える手順。
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub from: u64,
    /// 書き換える前に、この手順が運べない項目 (その版にない項目) がペイロードにないかを見る。
    /// あれば、その場所 (JSON pointer) を返す。読み込みは「知らない項目」として断られ、ファイルは変わらない。
    ///
    /// 手順が中身を作り直す (写しを変更に直す、など) とき、作り直したあとには残らない項目を、ここで見つける。
    /// 中身をそのまま運ぶ手順は `None`: 知らない項目も運ばれ、いまの版の型つきの読み取りが断る。
    pub check: Option<Check>,
    pub run: fn(&mut Value),
}

/// すべての手順。`STEPS[n]` が版 n を版 n + 1 にする。
pub const STEPS: &[Step] = &[
    v0_to_v1::STEP,
    v1_to_v2::STEP,
    v2_to_v3::STEP,
    v3_to_v4::STEP,
    v4_to_v5::STEP,
];

/// 版 `version` のペイロードを、いまの版まで上げる。
///
/// # Errors
///
/// 途中の手順が運べない項目があるとき。その場所 (その手順の版のペイロードの中の JSON pointer) を返す。
pub(crate) fn upgrade(version: u64, payload: &mut Value) -> Result<(), String> {
    for step in STEPS.iter().filter(|step| step.from >= version) {
        if let Some(check) = step.check {
            check(payload)?;
        }
        (step.run)(payload);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chain_has_no_gap() {
        let from: Vec<u64> = STEPS.iter().map(|step| step.from).collect();
        let expected: Vec<u64> = (0..STEPS.len() as u64).collect();
        assert_eq!(
            from, expected,
            "STEPS は版 0 から順に、抜けなく並べてください (STEPS[n].from == n)。\
             新しい手順は末尾に足し、from には 1 つ前の版の番号を書きます"
        );
    }

    #[test]
    fn every_step_has_its_own_file() {
        let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/src/migrations");
        let mut files: Vec<String> = std::fs::read_dir(directory)
            .expect("list src/migrations")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .into_string()
                    .expect("name")
            })
            .filter(|name| name != "mod.rs")
            .collect();
        files.sort();
        let mut expected: Vec<String> = STEPS
            .iter()
            .map(|step| format!("v{}_to_v{}.rs", step.from, step.from + 1))
            .collect();
        expected.sort();
        assert_eq!(
            files, expected,
            "src/migrations/ のファイルと STEPS が合いません。\
             手順 1 つにつき vN_to_vM.rs を 1 つ置き、その STEP を STEPS に並べてください"
        );
    }
}
