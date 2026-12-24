//! デバイスチェーンにする前 (ファイルの版 4、`6b233ef`) と、1 ビットも違わない音が出ること。
//!
//! 音の指紋 (`golden_audio.rs`) は、OS による最下位ビットの違いを許すために、小数 6 桁までしか見ない。
//! ここでは、書き出したサンプルのビットそのもののハッシュを比べる。比べる相手 (`tests/legacy/bits.txt`) は、
//! **デバイスチェーンにする前の aoto が、このテストと同じコードで書き出したもの**。だから、いまのエンジンに
//! 版 4 までのトラックと同じ並びのチェーン (音源、歪み、クラッシャー、フィルター、音量) を通した音が、
//! 前のエンジンの音と同じビットであることを確かめている。
//!
//! 対象は、音の指紋を取るプロジェクトすべてと、版 4 の aoto が保存した見本 (`aoto-file/tests/fixtures/v4-*.aoto`) の
//! すべてのシーン。見本は、いまの版に上げてから鳴らす (上げる手順が、値をチェーンのどこに置くかも確かめることになる)。
//!
//! ハッシュは、OS と CPU ごとに記録する (三角関数などの最下位ビットが違うため)。記録のない環境では比べられない
//! (テストは、そう書いて通る)。**記録は書き直せない**: 前の aoto は、もう手元にない。音を意図して変えるときは、
//! 変えた PR でこのテストごと外し、理由を PR に書く。

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use aoto_core::{Command, Session};
use aoto_engine::render_offline;
use aoto_harness::projects;

const SAMPLE_RATE: u32 = 48_000;
const FRAMES: usize = 96_000;
/// 記録を書くときだけ立てる (デバイスチェーンにする前の aoto で 1 度だけ使った)。
const RECORD_ENV: &str = "AOTO_RECORD_LEGACY_BITS";

fn here(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// 鳴らすもの: 音の指紋のプロジェクトと、版 4 の見本のシーンそれぞれ。
fn cases() -> Vec<(String, Session)> {
    let golden = projects::golden().expect("build the golden projects");
    let mut cases: Vec<(String, Session)> = golden
        .into_iter()
        .map(|(name, session)| (name.to_owned(), session))
        .collect();
    for name in ["v4-early", "v4-history"] {
        let path = here(&format!("../aoto-file/tests/fixtures/{name}.aoto"));
        let stopped = aoto_file::load(&path).expect("load the version 4 fixture");
        for scene in 1..=stopped.project().scenes.len() {
            let mut session = stopped.clone();
            session
                .dispatch(&Command::SceneLaunch {
                    scene: scene.into(),
                })
                .expect("launch");
            cases.push((format!("{name}/scene-{scene}"), session));
        }
    }
    cases
}

/// サンプルのビット列の FNV-1a (64 bit)。
fn hash(samples: &[f32]) -> u64 {
    let bytes = samples
        .iter()
        .flat_map(|sample| sample.to_bits().to_le_bytes());
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// いまのエンジンで書き出した、(名前, ハッシュ, 鳴っているか)。
fn rendered() -> Vec<(String, u64, bool)> {
    cases()
        .into_iter()
        .map(|(name, session)| {
            let samples = render_offline(session.project(), session.runtime(), SAMPLE_RATE, FRAMES);
            let sounding = samples.iter().any(|sample| *sample != 0.0);
            (name, hash(&samples), sounding)
        })
        .collect()
}

#[test]
fn the_device_chain_renders_the_same_bits_as_the_engine_before_it() {
    let path = here("tests/legacy/bits.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let platform = platform();
    let actual = rendered();
    assert!(
        actual.iter().filter(|(_, _, sounding)| *sounding).count() >= 8,
        "ほとんどが無音です。比べる意味がありません"
    );

    if std::env::var_os(RECORD_ENV).is_some() {
        let mut lines: Vec<String> = text
            .lines()
            .filter(|line| line.split(' ').next() != Some(platform.as_str()))
            .map(str::to_owned)
            .collect();
        for (name, hash, _) in &actual {
            lines.push(format!("{platform} {name} {hash:016x}"));
        }
        std::fs::write(&path, lines.join("\n") + "\n").expect("write the record");
        return;
    }

    let recorded: BTreeMap<&str, &str> = text
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut words = line.split(' ');
            let (on, name, hash) = (words.next()?, words.next()?, words.next()?);
            (on == platform).then_some((name, hash))
        })
        .collect();
    if recorded.is_empty() {
        // この OS / CPU では、前の aoto の音を記録していない。比べられるのは、記録のある環境だけ。
        eprintln!(
            "legacy_audio: {platform} の記録がないので、比べていません ({})",
            path.display()
        );
        return;
    }
    let mut different = Vec::new();
    for (name, hash, _) in &actual {
        let now = format!("{hash:016x}");
        match recorded.get(name.as_str()) {
            Some(before) if *before == now => {}
            Some(before) => different.push(format!("  {name}: {before} -> {now}")),
            None => different.push(format!("  {name}: 記録がありません")),
        }
    }
    assert_eq!(
        recorded.len(),
        actual.len(),
        "記録と、鳴らすものの数が合いません"
    );
    assert!(
        different.is_empty(),
        "\nデバイスチェーンにする前の aoto と、書き出した音のビットが違います。\n{}\n\n\
         版 4 までのプロジェクトは、同じ音で鳴らなければいけません。いまの変更が音を変えています。\n\
         (チェーンの並び、値の受け渡し、パラメータをなめらかに動かす処理、版 4 → 5 の手順を見てください。)\n",
        different.join("\n")
    );
}
