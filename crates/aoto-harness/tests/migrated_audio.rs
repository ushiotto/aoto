//! 前の版のファイルが、いまどう鳴るか。書き出したサンプルのビットそのもので確かめる。
//!
//! 音の指紋 (`golden_audio.rs`) は、OS による最下位ビットの違いを許すために、小数 6 桁までしか見ない。
//! ここでは、ビット列のハッシュを比べる。確かめるのは 2 つ:
//!
//! 1. **版を上げても、音は変わらない。** 版 0 から 4 の aoto が保存した見本 (`aoto-file/tests/fixtures/v*-*.aoto`) を
//!    いまの版に上げて鳴らした音は、どの版から上げても、どのシーンでも 1 ビットも違わない。同じ名前の版 5 の見本とは、
//!    ノートの ID をそろえれば 1 ビットも違わない (記録を使わずに、その場で比べる)。そろえないと違うのは、hat の雑音の列だけ:
//!    種がノートの ID で、版 4 までの見本を上げたものと版 5 の見本は、ID の振り方が違う。
//! 2. **その音が、意図せず変わらない。** 音の指紋のプロジェクトと、版 4 の見本を上げたもの・版 5 の見本のすべてのシーンのハッシュを、
//!    OS と CPU ごとに `tests/migrated/bits.txt` に記録してある (三角関数などの最下位ビットが違うため。
//!    幅を持たせて比べることはしない)。鳴らしながら編集したチェーン (`migrated/edited.rs`) も、同じ記録に入る。**記録のない環境では、テストが落ちる** (何も比べずに通ることはない)。
//!
//! 版 4 までの aoto が鳴らした音そのものとの比較は、音源を作り直したとき (#26) に終わった (前のテストは
//! `legacy_audio.rs`)。いまの記録は、作り直したあとの音。チェーンの加工が前のエンジンと同じビットであることは、
//! `aoto-engine/src/chain/tests.rs` のテストが確かめ続ける。
//!
//! 音を意図して変えたら、`scripts/update-golden.sh` が、この環境の記録も書き直す。ほかの環境の記録は、
//! CI の落ちたジョブのログに出る行で置き換える (`scripts/update-golden.sh --from-ci`)。

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use aoto_core::{Command, Project, Session};
use aoto_engine::render_offline;
use aoto_harness::{projects, sounds};

#[path = "migrated/edited.rs"]
mod edited;

const SAMPLE_RATE: u32 = 48_000;
const FRAMES: usize = 96_000;
/// 見本の名前と、その見本がある最初の版より前の、音が同じはずの版。
const FIXTURES: [&str; 2] = ["early", "history"];
const OLDER_VERSIONS: std::ops::Range<u32> = 0..5;
/// デバイスチェーンにする前の、最後の版。ここまでの見本は、上げると ID まで同じになる。
const LAST_OLDER_VERSION: u32 = 4;
const DEVICES_VERSION: u32 = 5;
/// チャンネルストリップとマスターを足した版。版 5 の見本を上げたものと、ID まで同じ。
const MIXER_VERSION: u32 = 6;
/// この環境の記録を書き直すときだけ立てる (`scripts/update-golden.sh` が立てる)。
const RECORD_ENV: &str = "AOTO_RECORD_AUDIO_BITS";

fn here(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// 版 `version` の見本 `name` を、いまの版に上げて、シーンごとに起動したもの。
fn scenes(version: u32, name: &str) -> Vec<Session> {
    let path = here(&format!(
        "../aoto-file/tests/fixtures/v{version}-{name}.aoto"
    ));
    let stopped = aoto_file::load(&path).expect("load the fixture");
    (1..=stopped.project().scenes.len())
        .map(|scene| {
            let mut session = stopped.clone();
            session
                .dispatch(&Command::SceneLaunch {
                    scene: scene.into(),
                })
                .expect("launch");
            session
        })
        .collect()
}

fn rendered(session: &Session) -> Vec<f32> {
    sounds::render(session, SAMPLE_RATE, FRAMES)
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

/// 鳴らしたもの 1 つ。音そのものは持たない。
struct Heard {
    name: String,
    hash: u64,
    sounding: bool,
    finite: bool,
}

impl Heard {
    fn of((name, samples): (String, Vec<f32>)) -> Self {
        Self {
            name,
            hash: hash(&samples),
            sounding: samples.iter().any(|sample| *sample != 0.0),
            finite: samples.iter().all(|sample| sample.is_finite()),
        }
    }
}

/// 互いに関わらない仕事を、並べて進める。答えの順は `items` の順。
fn side_by_side<T: Send, R: Send>(items: Vec<T>, work: impl Fn(T) -> R + Sync) -> Vec<R> {
    let workers = std::thread::available_parallelism().map_or(1, |cores| cores.get().min(4));
    let left = Mutex::new(items.into_iter().enumerate());
    let next = || left.lock().expect("lock").next();
    let work_on = || std::iter::from_fn(|| next().map(|(at, item)| (at, work(item)))).collect();
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..workers).map(|_| scope.spawn(work_on)).collect();
        let done = workers
            .into_iter()
            .map(|worker| worker.join().expect("a worker"));
        done.flat_map(|own: Vec<_>| own).collect()
    });
    done.sort_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, answer)| answer).collect()
}

/// 鳴らしながら編集したチェーンの音。2 つのテストが見るので、鳴らすのは 1 度だけ。
static EDITED: LazyLock<Vec<Heard>> = LazyLock::new(|| {
    let of_kind = |kind| edited::cases(kind).into_iter().map(Heard::of).collect();
    let by_kind: Vec<Vec<Heard>> = side_by_side(edited::kinds(), of_kind);
    std::iter::once(Heard::of(edited::plain()))
        .chain(by_kind.into_iter().flatten())
        .collect()
});

fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// `session` のプロジェクトのノートの ID を、`like` の同じ場所のノートの ID にしたもの。
/// 音が読む ID は、ノートの ID だけ (hat の雑音の種)。
fn with_note_ids_of(session: &Session, like: &Session) -> Project {
    let mut project = session.project().clone();
    for (track, other) in project.tracks.iter_mut().zip(&like.project().tracks) {
        assert_eq!(track.clips.len(), other.clips.len());
        for (clip, other) in track.clips.iter_mut().zip(&other.clips) {
            let (Some(clip), Some(other)) = (clip.as_mut(), other.as_ref()) else {
                assert_eq!(clip.is_some(), other.is_some());
                continue;
            };
            assert_eq!(clip.notes().len(), other.notes().len());
            for (note, other) in clip
                .notes_mut()
                .expect("notes")
                .iter_mut()
                .zip(other.notes().iter())
            {
                note.id = other.id;
            }
        }
    }
    project
}

fn first_difference(actual: &[f32], expected: &[f32]) -> Option<usize> {
    assert_eq!(actual.len(), expected.len());
    let pairs = actual.iter().zip(expected);
    pairs
        .into_iter()
        .position(|(a, b)| a.to_bits() != b.to_bits())
}

/// 版 0 から 4 の見本を上げた音は、どの版から上げても同じビット。同じ名前の版 5 の見本とは、ID の振り方だけが違う
/// (`aoto-file/tests/fixtures/README.md`): ノートの ID をそろえれば、音は 1 ビットも違わない。
/// そろえないと違うのは、hat の雑音だけ (種がノートの ID)。
#[test]
fn a_migrated_fixture_sounds_bit_identical_to_the_same_project_saved_by_the_current_version() {
    let mut sounding = 0;
    for name in FIXTURES {
        let current = scenes(DEVICES_VERSION, name);
        let last = scenes(LAST_OLDER_VERSION, name);
        assert_eq!(last.len(), current.len(), "{name}: シーンの数");
        let last_heard: Vec<Vec<f32>> = last.iter().map(rendered).collect();
        for (scene, (old, new)) in last.iter().zip(&current).enumerate() {
            let expected = rendered(new);
            sounding += usize::from(expected.iter().any(|sample| *sample != 0.0));
            let aligned = render_offline(
                &with_note_ids_of(old, new),
                old.runtime(),
                SAMPLE_RATE,
                FRAMES,
            );
            let first = first_difference(&aligned, &expected);
            assert!(
                first.is_none(),
                "v{LAST_OLDER_VERSION}-{name} のシーン {} を上げた音が、ノートの ID をそろえても、v{DEVICES_VERSION}-{name} の音と                  違います (最初の違いは、サンプル {first:?})。\n版を上げる手順 (aoto-file/src/migrations) が、音を変えています:                  値をチェーンのどのデバイスに置くか、デバイスの並び、既定値を見てください。",
                scene + 1
            );
        }
        for version in OLDER_VERSIONS.start..LAST_OLDER_VERSION {
            let migrated = scenes(version, name);
            assert_eq!(migrated.len(), last.len(), "v{version}-{name}: シーンの数");
            for (scene, (session, expected)) in migrated.iter().zip(&last_heard).enumerate() {
                let first = first_difference(&rendered(session), expected);
                assert!(
                    first.is_none(),
                    "v{version}-{name} のシーン {} を上げた音が、v{LAST_OLDER_VERSION}-{name} を上げた音と違います                      (最初の違いは、サンプル {first:?})。\n同じコマンド列から作った見本は、どの版から上げても同じ音で                      鳴らなければいけません (aoto-file/src/migrations)。",
                    scene + 1
                );
            }
        }
    }
    assert!(sounding >= 3, "ほとんどが無音です。比べる意味がありません");
}

/// ストリップとマスターを足した版の見本は、足す前の版の見本を上げたものと、1 ビットも違わない音で鳴る:
/// 何も動かしていないミキサーは、ないのと同じ。
#[test]
fn an_untouched_mixer_is_bit_identical_to_the_version_without_one() {
    for name in FIXTURES {
        let (old, new) = (scenes(DEVICES_VERSION, name), scenes(MIXER_VERSION, name));
        assert_eq!(old.len(), new.len(), "{name}: シーンの数");
        for (scene, (old, new)) in old.iter().zip(&new).enumerate() {
            let first = first_difference(&rendered(old), &rendered(new));
            assert!(first.is_none(), "{name} のシーン {}: {first:?}", scene + 1);
        }
    }
}

/// 記録するもの: 音の指紋のプロジェクトと、版 4 (上げたもの) と版 5 の見本のシーンそれぞれ。このあとに、鳴らしながら編集したチェーン ([`EDITED`]) が続く。
fn recorded_cases() -> Vec<Heard> {
    let golden = projects::golden().expect("build the golden projects");
    let mut cases: Vec<(String, Session)> = golden
        .into_iter()
        .map(|(name, session)| (name.to_owned(), session))
        .collect();
    for version in [LAST_OLDER_VERSION, DEVICES_VERSION] {
        for name in FIXTURES {
            for (scene, session) in scenes(version, name).into_iter().enumerate() {
                cases.push((format!("v{version}-{name}/scene-{}", scene + 1), session));
            }
        }
    }
    side_by_side(cases, |(name, session)| {
        Heard::of((name, rendered(&session)))
    })
}

/// 編集したチェーンの場面は、どれも別の音。同じ音が 2 つあれば、その場面は何も確かめていない。
#[test]
fn every_edited_chain_sounds_of_its_own() {
    let mut heard: BTreeMap<u64, &str> = BTreeMap::new();
    for Heard {
        name, hash, finite, ..
    } in EDITED.iter()
    {
        assert!(finite, "{name}");
        if let Some(twin) = heard.insert(*hash, name) {
            panic!("{name} は {twin} と同じ音です");
        }
    }
}

/// どの環境の記録にも、同じ名前が並ぶ。1 つの環境だけに足した記録は、その環境の CI を待たずに、ここで見つかる。
#[test]
fn every_platform_has_a_record_of_the_same_cases() {
    let text = std::fs::read_to_string(here("tests/migrated/bits.txt")).expect("read the record");
    let mut names: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let mut words = line.split(' ');
        let (on, name) = (words.next(), words.next());
        let (on, name) = on.zip(name).expect("platform, name and hash");
        names.entry(on).or_default().insert(name);
    }
    assert!(names.len() > 1, "{names:?}");
    let all: BTreeSet<&str> = names.values().flatten().copied().collect();
    for (platform, own) in &names {
        let missing: Vec<_> = all.difference(own).collect();
        assert!(
            missing.is_empty(),
            "bits.txt の {platform} に、ほかの環境にはある記録がありません: {missing:?}\n\
             push して、CI の test の 4 組と desktop が終わったら、scripts/update-golden.sh --from-ci で足してください。"
        );
    }
}

/// 音の指紋のプロジェクトと、版 5 の見本の音は、この環境の記録と同じビット。
#[test]
fn the_rendered_bits_match_the_record_for_this_platform() {
    let path = here("tests/migrated/bits.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let platform = platform();
    let own = recorded_cases();
    let actual: Vec<&Heard> = own.iter().chain(EDITED.iter()).collect();
    assert!(
        actual.iter().filter(|case| case.sounding).count() >= 8,
        "ほとんどが無音です。比べる意味がありません"
    );
    let lines: Vec<String> = actual
        .iter()
        .map(|Heard { name, hash, .. }| format!("{platform} {name} {hash:016x}"))
        .collect();
    if std::env::var_os(RECORD_ENV).is_some() {
        // この環境の行だけを置き換える。ほかの環境の行は、このテストからは書き換えない。
        let kept = text
            .lines()
            .filter(|line| line.split(' ').next() != Some(platform.as_str()));
        let all: Vec<&str> = kept.chain(lines.iter().map(String::as_str)).collect();
        std::fs::write(&path, format!("{}\n", all.join("\n"))).expect("write the record");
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
    let how = format!(
        "音を意図して変えたのなら、記録を書き直します:\n\
         - 手元の環境: scripts/update-golden.sh ({RECORD_ENV}=1 をつけて、このテストを実行する)。\n\
         - CI の環境: test の 4 組と desktop の両方が終わってから、scripts/update-golden.sh --from-ci \
         (下の行で、crates/aoto-harness/tests/migrated/bits.txt の {platform} の行を置き換える)。\n\
         意図していないのなら、いまの変更が音を変えています (記録は直さない)。\n\n{}\n",
        lines.join("\n")
    );
    assert!(
        !recorded.is_empty(),
        "\nこの環境 ({platform}) には、書き出した音のビットの記録がありません。記録のない環境では、何も確かめられません。\n\
         記録のある環境でこのテストが通る commit を、この環境で動かして出た下の行を、bits.txt に足してください。\n\n{how}"
    );
    let mut different = Vec::new();
    for Heard { name, hash, .. } in &actual {
        let now = format!("{hash:016x}");
        match recorded.get(name.as_str()) {
            Some(before) if *before == now => {}
            Some(before) => different.push(format!("  {name}: {before} -> {now}")),
            None => different.push(format!("  {name}: 記録がありません")),
        }
    }
    assert!(
        different.is_empty() && recorded.len() == actual.len(),
        "\n書き出した音のビットが、記録 ({} 個) と違います ({} 個を鳴らした)。\n{}\n\n{how}",
        recorded.len(),
        actual.len(),
        different.join("\n")
    );
}
