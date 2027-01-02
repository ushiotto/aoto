//! 古い版のペイロードを、いまの版まで 1 つずつ上げる手順。
//!
//! 手順は型のない JSON ([`Value`]) を書き換える (値を読み直さないので、数は 1 ビットも変わらない)。
//! いまの版まで上げたあとで、[`crate::format`] が型つきで読み、検査する。
//!
//! # 版の言い分は、確かめる
//!
//! 封筒に版 N と書いてあるファイルは、版 N の中身でなければならない。手順は、自分より新しい形の部分を触らずに残す
//! (版 0 のはずの裸の `Session` が、すでに ID や `history` を持っていても壊さない) が、それは版 4 までの話:
//! 版 4 → 5 の手順は、書き換える前に、ペイロードを版 4 の型で読んで版 4 の aoto と同じ検査を通す ([`crate::v4`])。
//! だから、版 4 以下と名乗るファイルは、版 4 の aoto が開けたものだけが通る (版 5 の形の中身に版 4 と書いても、断る)。
//! 中身を作り直す手順を足すときは、同じように、作り直す前の版の型を凍結して検査する。
//!
//! # 版を上げる (ファイルの形を変える) とき
//!
//! 1. `vN_to_vM.rs` を足す。中身は `pub const STEP` と、ペイロードを書き換える関数 1 つ。
//!    入力だけで結果が決まるようにする (時計・乱数・環境を見ない)。形が合わないところは触らずに残す
//!    (あとの型つきの読み取りが、場所つきで断る)。
//! 2. [`STEPS`] の末尾に足す。[`crate::format::CURRENT_VERSION`] は `STEPS` の長さなので、自動で上がる。
//! 3. その版で新しくなったものを使うファイルを、新しい版で保存し、`tests/fixtures/vM-<名前>.aoto` として 1 個だけ足す
//!    (`tests/fixtures/README.md`)。前からある名前のものは、テストのたびにいまの aoto で作って比べるので、足さない。
//!
//! 出したことのある手順は書き換えない。直したいときは、次の版の手順として足す。

mod v0_to_v1;
mod v10_to_v11;
mod v11_to_v12;
mod v12_to_v13;
mod v13_to_v14;
mod v14_to_v15;
mod v15_to_v16;
mod v16_to_v17;
mod v17_to_v18;
mod v18_to_v19;
mod v19_to_v20;
mod v1_to_v2;
mod v20_to_v21;
mod v21_to_v22;
mod v22_to_v23;
mod v23_to_v24;
mod v24_to_v25;
mod v25_to_v26;
mod v26_to_v27;
mod v27_to_v28;
mod v28_to_v29;
mod v29_to_v30;
mod v2_to_v3;
mod v30_to_v31;
mod v31_to_v32;
mod v32_to_v33;
mod v33_to_v34;
mod v34_to_v35;
mod v35_to_v36;
mod v36_to_v37;
mod v37_to_v38;
mod v38_to_v39;
mod v39_to_v40;
mod v3_to_v4;
mod v40_to_v41;
mod v41_to_v42;
mod v42_to_v43;
mod v43_to_v44;
mod v44_to_v45;
mod v45_to_v46;
mod v46_to_v47;
mod v47_to_v48;
mod v48_to_v49;
mod v49_to_v50;
mod v4_to_v5;
mod v50_to_v51;
mod v51_to_v52;
mod v52_to_v53;
mod v53_to_v54;
mod v54_to_v55;
mod v55_to_v56;
mod v5_to_v6;
mod v6_to_v7;
mod v7_to_v8;
mod v8_to_v9;
mod v9_to_v10;

use serde_json::Value;

/// 手順が、その版のペイロードを運べない理由 ([`Step::check`])。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// その版にない項目がある。場所 (JSON pointer)。
    UnknownField(String),
    /// その版に要る項目がない。場所 (JSON pointer)。
    MissingField(String),
    /// その版の形をしていない (型が違う、など)。
    Shape(String),
    /// 形は合っているが、その版の aoto が作れない中身 (範囲の外の値、状態に合わない履歴、など)。
    Invalid(String),
}

/// ペイロードが、その手順の版 ([`Step::from`]) のファイルとして運べるものかを見る。
pub type Check = fn(&Value) -> Result<(), Refusal>;

/// 版 `from` のペイロードを、版 `from + 1` のペイロードに書き換える手順。
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub from: u64,
    /// 書き換える前に、ペイロードがこの手順で運べるものかを見る。運べなければ、読み込みは断られ、ファイルは変わらない。
    ///
    /// 手順が中身を作り直す (写しを変更に直す、項目をデバイスに移す、など) とき、作り直したあとでは確かめられないことを、
    /// ここで確かめる: その版にない項目 (作り直すと黙って消える)、その版の aoto が断る値や履歴 (作り直すと見えなくなる)。
    /// 中身をそのまま運ぶ手順は `None`: 知らない項目も運ばれ、あとの版の検査が断る。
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
    v5_to_v6::STEP,
    v6_to_v7::STEP,
    v7_to_v8::STEP,
    v8_to_v9::STEP,
    v9_to_v10::STEP,
    v10_to_v11::STEP,
    v11_to_v12::STEP,
    v12_to_v13::STEP,
    v13_to_v14::STEP,
    v14_to_v15::STEP,
    v15_to_v16::STEP,
    v16_to_v17::STEP,
    v17_to_v18::STEP,
    v18_to_v19::STEP,
    v19_to_v20::STEP,
    v20_to_v21::STEP,
    v21_to_v22::STEP,
    v22_to_v23::STEP,
    v23_to_v24::STEP,
    v24_to_v25::STEP,
    v25_to_v26::STEP,
    v26_to_v27::STEP,
    v27_to_v28::STEP,
    v28_to_v29::STEP,
    v29_to_v30::STEP,
    v30_to_v31::STEP,
    v31_to_v32::STEP,
    v32_to_v33::STEP,
    v33_to_v34::STEP,
    v34_to_v35::STEP,
    v35_to_v36::STEP,
    v36_to_v37::STEP,
    v37_to_v38::STEP,
    v38_to_v39::STEP,
    v39_to_v40::STEP,
    v40_to_v41::STEP,
    v41_to_v42::STEP,
    v42_to_v43::STEP,
    v43_to_v44::STEP,
    v44_to_v45::STEP,
    v45_to_v46::STEP,
    v46_to_v47::STEP,
    v47_to_v48::STEP,
    v48_to_v49::STEP,
    v49_to_v50::STEP,
    v50_to_v51::STEP,
    v51_to_v52::STEP,
    v52_to_v53::STEP,
    v53_to_v54::STEP,
    v54_to_v55::STEP,
    v55_to_v56::STEP,
];

/// 版 `version` のペイロードを、いまの版まで上げる。
///
/// # Errors
///
/// 途中の手順が、ペイロードを運べないとき。その手順の版 ([`Step::from`]) と、理由を返す。
pub(crate) fn upgrade(version: u64, payload: &mut Value) -> Result<(), (u64, Refusal)> {
    upgrade_by(STEPS, version, payload)
}

/// [`upgrade`] を、手順 `steps` でする。いつもは [`STEPS`]。テストだけが、1 つ壊したものを渡す。
fn upgrade_by(steps: &[Step], version: u64, payload: &mut Value) -> Result<(), (u64, Refusal)> {
    for step in steps.iter().filter(|step| step.from >= version) {
        if let Some(check) = step.check {
            check(payload).map_err(|refusal| (step.from, refusal))?;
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

/// 手順を 1 つずつわざと壊して、置いてある見本が、どれも見つけることを確かめる。見本を減らしても、足し忘れても、見張りが薄くなれば落ちる。
#[cfg(test)]
mod broken {
    use aoto_cases::stored::{stored, Stored};
    use serde_json::Value;

    use super::{upgrade_by, Refusal, Step, STEPS};

    /// 壊し方。
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Break {
        /// 書き換えない。
        NoRun,
        /// 書き換えたあとで、ノートを 1 つ、半音ずらす。
        Damage,
        /// その版のものかを見ない。
        NoCheck,
        /// その版のものでも断る。
        RefuseAll,
    }

    fn damage(value: &mut Value) -> bool {
        match value {
            Value::Object(own) => {
                if let Some(pitch) = own.get("pitch").and_then(Value::as_u64) {
                    own.insert("pitch".to_owned(), (pitch ^ 1).into());
                    return true;
                }
                own.values_mut().any(damage)
            }
            Value::Array(own) => own.iter_mut().any(damage),
            _ => false,
        }
    }

    impl Break {
        const ALL: [Self; 4] = [Self::NoRun, Self::Damage, Self::NoCheck, Self::RefuseAll];

        /// 手順 `step` を壊したもの。
        fn of(self, step: Step) -> Step {
            match self {
                Self::NoRun => Step {
                    run: |_| {},
                    ..step
                },
                // 書き換えそのものは、この前に、元の手順がする (`steps`)。
                Self::Damage => Step {
                    check: None,
                    run: |payload| {
                        damage(payload);
                    },
                    ..step
                },
                Self::NoCheck => Step {
                    check: None,
                    ..step
                },
                Self::RefuseAll => Step {
                    check: Some(|_| Err(Refusal::Shape("broken".to_owned()))),
                    ..step
                },
            }
        }

        /// 版 `at` の手順だけを壊した、すべての手順。
        fn steps(self, at: u64) -> Vec<Step> {
            let mut steps = Vec::new();
            for step in STEPS.iter().copied() {
                if step.from != at {
                    steps.push(step);
                    continue;
                }
                if self == Self::Damage {
                    steps.push(step);
                }
                steps.push(self.of(step));
            }
            steps
        }
    }

    /// 上げた結果。断ったなら、断ったことだけ。
    fn outcome(steps: &[Step], own: &Stored) -> Option<Value> {
        let mut file: Value = serde_json::from_str(&own.text).expect("json");
        let mut payload = match own.version {
            0 => file,
            _ => file["payload"].take(),
        };
        upgrade_by(steps, own.version, &mut payload).ok()?;
        Some(payload)
    }

    /// 版 `at` の手順を通るもの: その版までの見本と、次の版の見本に版 `at` と書いたもの (新しいものを持っていれば、断られる)。
    fn cases(all: &[Stored], at: u64) -> Vec<Stored> {
        let next = all.iter().filter(|own| own.version == at + 1 && at > 0);
        let mut cases: Vec<_> = next.map(|own| own.labelled(at)).collect();
        if at == 3 {
            // 写しにだけある、版 3 が知らない項目。写しは変更に作り直されるので、手順の検査が見なければ、黙って消える。
            let before = all.iter().filter(|own| own.version == at);
            cases.extend(before.cloned().map(|mut own| {
                let mut file: Value = serde_json::from_str(&own.text).expect("json");
                file["payload"]["undo"][0]["unheard_of"] = true.into();
                own.text = file.to_string();
                own
            }));
        }
        // 近い版から。ほとんどの壊れ方は、すぐに見つかる。
        cases.extend(all.iter().rev().filter(|own| own.version <= at).cloned());
        cases
    }

    /// その手順が、見本のどれかを書き換えるか。
    fn rewrites(step: &Step, cases: &[Stored]) -> bool {
        let before: Vec<_> = STEPS
            .iter()
            .copied()
            .filter(|own| own.from < step.from)
            .collect();
        cases.iter().any(|own| {
            outcome(&before, own).is_some_and(|payload| {
                let mut after = payload.clone();
                (step.run)(&mut after);
                after != payload
            })
        })
    }

    #[test]
    fn the_stored_files_notice_every_broken_step() {
        let all = stored();
        let mut unseen = Vec::new();
        for step in STEPS {
            let cases = cases(&all, step.from);
            for how in Break::ALL {
                let idle = match how {
                    Break::NoRun => !rewrites(step, &cases),
                    Break::NoCheck => step.check.is_none(),
                    Break::Damage | Break::RefuseAll => false,
                };
                let steps = how.steps(step.from);
                let seen = |own: &Stored| outcome(&steps, own) != outcome(STEPS, own);
                if !idle && !cases.iter().any(seen) {
                    unseen.push((step.from, how));
                }
            }
        }
        assert_eq!(unseen, [], "この手順を壊しても、どの見本も気づきません");
    }
}
