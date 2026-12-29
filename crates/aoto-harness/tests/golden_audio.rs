//! 音の回帰テスト。決まったプロジェクトを書き出し、コミット済みの指紋 (`tests/golden/*.txt`) と比べる。
//!
//! 音が変わる変更は、指紋の差分として PR に現れる。意図して音を変えたときは
//! `scripts/update-golden.sh` で指紋を書き直し、その差分ごとコミットする。
//!
//! 指紋はブロックごとの ピーク / RMS / 平均 / 隣り合うサンプルの差の RMS。
//! 三角関数などの最下位ビットは OS によって違うので、完全一致ではなく [`TOLERANCE`] 以内かを見る。

#![cfg(test)]

use std::fmt::Write as _;
use std::path::PathBuf;

use aoto_core::Session;
use aoto_engine::Play;
use aoto_harness::{projects, sounds};

const SAMPLE_RATE: u32 = 48_000;
const FRAMES: usize = 96_000;
const BLOCK_FRAMES: usize = 2_048;
/// 指紋は小数 6 桁で書く。これを超えて違えば、音が変わったとみなす。
const TOLERANCE: f64 = 2e-5;
const COLUMNS: [&str; 4] = ["peak", "rms", "mean", "diff_rms"];
const UPDATE_ENV: &str = "AOTO_UPDATE_GOLDEN";

/// 指紋を取るプロジェクト (と、そこで鳴らすもの)。
fn cases() -> Vec<(&'static str, Session)> {
    projects::golden().expect("build the golden projects")
}

/// 指紋を取る曲: 配置だけのものと、曲の時間の線のあるものと、マスターの線のあるもの。
fn songs() -> [(&'static str, Session); 3] {
    [
        ("demo_song", projects::demo_song().expect("the song")),
        (
            "demo_song_lines",
            projects::demo_song_with_lines().expect("the song with lines"),
        ),
        (
            "demo_song_master_lines",
            projects::demo_song_with_a_moving_master().expect("the song with a moving master"),
        ),
    ]
}

/// ブロックごとの [ピーク, RMS, 平均, 隣り合うサンプルの差の RMS]。左チャンネルで測る。
fn fingerprint(samples: &[f32]) -> Vec<[f64; 4]> {
    let left: Vec<f64> = samples.iter().step_by(2).map(|s| f64::from(*s)).collect();
    left.chunks(BLOCK_FRAMES)
        .map(|block| {
            let n = block.len() as f64;
            let peak = block.iter().fold(0.0f64, |peak, x| peak.max(x.abs()));
            let rms = (block.iter().map(|x| x * x).sum::<f64>() / n).sqrt();
            let mean = block.iter().sum::<f64>() / n;
            let diff = block.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>();
            [peak, rms, mean, (diff / n).sqrt()]
        })
        .collect()
}

fn to_text(rows: &[[f64; 4]]) -> String {
    let mut text = format!(
        "# aoto の音の指紋。{SAMPLE_RATE} Hz、{BLOCK_FRAMES} フレームごとに {}\n\
         # 手で書き換えない。更新は scripts/update-golden.sh\n",
        COLUMNS.join(" ")
    );
    for [peak, rms, mean, diff] in rows {
        writeln!(text, "{peak:.6} {rms:.6} {mean:.6} {diff:.6}").expect("write to a String");
    }
    text
}

fn parse(text: &str) -> Vec<Vec<f64>> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            line.split_whitespace()
                .map(|value| value.parse().expect("a number"))
                .collect()
        })
        .collect()
}

/// 指紋が違うところを、人が読める文にする。同じなら `None`。
fn difference(expected: &[Vec<f64>], actual: &[[f64; 4]]) -> Option<String> {
    if expected.len() != actual.len() {
        return Some(format!(
            "ブロック数が違う (指紋 {}、今回 {})",
            expected.len(),
            actual.len()
        ));
    }
    let mut lines = Vec::new();
    for (block, (old, new)) in expected.iter().zip(actual).enumerate() {
        for (index, (column, new)) in COLUMNS.iter().zip(new).enumerate() {
            let old = old.get(index).copied().unwrap_or(f64::NAN);
            // NaN (列が足りない、音が発散した) も違いとして拾う。
            if (old - new).abs().partial_cmp(&TOLERANCE) != Some(std::cmp::Ordering::Less) {
                let seconds = (block * BLOCK_FRAMES) as f64 / f64::from(SAMPLE_RATE);
                lines.push(format!(
                    "  {seconds:.3} 秒から (ブロック {block}) の {column}: {old:.6} -> {new:.6}"
                ));
            }
        }
    }
    (!lines.is_empty()).then(|| {
        let shown: Vec<_> = lines.iter().take(8).cloned().collect();
        format!("{} か所 (先頭 8 か所)\n{}", lines.len(), shown.join("\n"))
    })
}

#[test]
fn rendered_audio_matches_the_committed_fingerprints() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let update = std::env::var_os(UPDATE_ENV).is_some();
    let mut failures = Vec::new();
    let songs = songs().into_iter().map(|(name, session)| {
        let song = sounds::render_as(Play::Song, &session, SAMPLE_RATE, FRAMES);
        (name, song)
    });
    let clips = cases().into_iter();
    let clips = clips.map(|(name, session)| (name, sounds::render(&session, SAMPLE_RATE, FRAMES)));
    for (name, rendered) in clips.chain(songs) {
        let actual = fingerprint(&rendered);
        assert!(
            actual.iter().any(|row| row[0] > 0.0),
            "{name}: 無音です。指紋を取る意味がありません"
        );
        let path = dir.join(format!("{name}.txt"));
        if update {
            std::fs::write(&path, to_text(&actual)).expect("write fingerprint");
            continue;
        }
        let expected = std::fs::read_to_string(&path).unwrap_or_default();
        if let Some(what) = difference(&parse(&expected), &actual) {
            failures.push(format!("{name} ({}): {what}", path.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "\n書き出した音が、コミット済みの指紋と違います。\n\n{}\n\n\
         - 音を変えるつもりがなかった: いまの変更が音を変えています。直してください。\n\
         - 意図して音を変えた / 指紋を取るプロジェクトを足した: scripts/update-golden.sh を実行し、\n  \
         tests/golden/ の差分をコミットして、PR の「検証」に何がどう変わったかを書いてください。\n",
        failures.join("\n\n")
    );
}

#[test]
fn there_is_no_fingerprint_without_a_case() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .expect("tests/golden")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let mut expected: Vec<String> = cases()
        .iter()
        .map(|(name, _)| *name)
        .chain(songs().iter().map(|(name, _)| *name))
        .map(|name| format!("{name}.txt"))
        .collect();
    expected.sort();
    assert_eq!(
        files, expected,
        "tests/golden/ のファイルと cases() が合いません。scripts/update-golden.sh を実行し、\
         使われなくなった指紋は消してください"
    );
}

// 旧 CLI の一括エンコードを比較用に残す。
fn wav_bytes(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    // WAV はデータの大きさを 32 bit で持つ。
    let data_len = u32::try_from(samples.len() * 4).unwrap();
    let mut b = Vec::with_capacity(44 + samples.len() * 4);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    b.extend_from_slice(&2u16.to_le_bytes()); // channels
    b.extend_from_slice(&sample_rate.to_le_bytes());
    b.extend_from_slice(&(sample_rate * 8).to_le_bytes()); // bytes per second
    b.extend_from_slice(&8u16.to_le_bytes()); // bytes per frame
    b.extend_from_slice(&32u16.to_le_bytes()); // bits per sample
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

#[test]
fn streamed_export_matches_legacy_wav_and_json() {
    use aoto_audiofile::{Format, WavWriter};
    use aoto_engine::{analyze, render_blocks, Export};
    for (name, session) in cases() {
        let (project, runtime) = (session.project(), session.runtime());
        let samples = sounds::render(&session, SAMPLE_RATE, FRAMES);
        let mut writer = WavWriter::new(
            std::io::Cursor::new(Vec::new()),
            2,
            SAMPLE_RATE,
            Format::F32,
        )
        .unwrap();
        let stats = render_blocks(
            project,
            runtime,
            SAMPLE_RATE,
            FRAMES,
            Export {
                samples: sounds::samples(),
                ..Export::PLAIN
            },
            |block| writer.write(block),
        )
        .unwrap();
        assert!(
            writer.finish().unwrap().into_inner() == wav_bytes(&samples, SAMPLE_RATE),
            "{name}"
        );
        assert_eq!(
            serde_json::to_string_pretty(&stats).unwrap(),
            serde_json::to_string_pretty(&analyze(&samples, SAMPLE_RATE)).unwrap(),
            "{name}"
        );
    }
}
