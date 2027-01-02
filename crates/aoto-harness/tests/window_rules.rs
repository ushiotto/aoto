//! 画面が、アプリに尋ねる前に自分で答えている決まりの、答えの表。
//!
//! 答えは、本物の `Command` を、写しのセッションで実行したもの。画面のテストが、同じ問いの答えをこれと比べるので、どちらかの
//! 決まりだけが変わると落ちる。テストだけが読み (`apps/desktop/src/test/rules/`)、アプリには入らない。
//!
//! - `clipPlaces.ts` — クリップを、そのスロットへ移せるか・写せるか (`logic/clipMoves.ts`)。
//! - `rackEdits.ts` — ラックを直す操作が通るか (`logic/rackEdit.ts`)。
//! - `trackMoves.ts` — トラックを動かしたあとの並びと、複製の入るところ (`logic/trackDrag.ts`)。
//! - `assetUses.ts` — 音声ファイルを使っているトラック (`logic/assetUse.ts`)。
//! - `padChains.ts` — パッドの音の入るチェーンと、名指しできるチェーン (`logic/padExits.ts`)。
//! - `cutClips.ts` — 音より短いオーディオクリップ (`logic/clipWave.ts`)。
//! - `fileTempos.ts` — MIDI ファイルのテンポの変化を曲に置くと、どうなるか (`logic/midiTempos.ts`)。
//! - `noteTargets.ts` — ノート 1 つずつの頭から始まる LFO が動かせる値 (`logic/lfoStart.ts`)。
//! - `positions.ts` — 曲の位置の読み書き (`logic/transport.ts`)。
//! - `sendLevels.ts` — センドの量の範囲 (`logic/chain.ts`、`logic/routing.ts`)。
//!
//! 作り直すには: `scripts/update-window-rules.sh`

#![cfg(test)]

#[path = "window_rules/assets.rs"]
mod assets;
#[path = "window_rules/clips.rs"]
mod clips;
#[path = "window_rules/cuts.rs"]
mod cuts;
#[path = "window_rules/exits.rs"]
mod exits;
#[path = "window_rules/file_tempos.rs"]
mod file_tempos;
#[path = "window_rules/note_targets.rs"]
mod note_targets;
#[path = "window_rules/positions.rs"]
mod positions;
#[path = "window_rules/racks.rs"]
mod racks;
#[path = "window_rules/sends.rs"]
mod sends;
#[path = "window_rules/tracks.rs"]
mod tracks;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use aoto_core::{AssetSource, Command, CommandError, Identity, Revision, Session};
use aoto_ipc::{Changes, ProjectSummary};
use serde_json::{json, Value};

const UPDATE_ENV: &str = "AOTO_UPDATE_WINDOW_RULES";
const GENERATED: &str =
    "// このファイルは crates/aoto-harness/tests/window_rules.rs が作る。手で書き換えない。\n\
     // 作り直すには: scripts/update-window-rules.sh\n";

/// 決まり 1 つについて尋ねたこと 1 つ。
struct Row {
    rule: &'static str,
    /// 断られたなら、その理由の名前 ([`name_of`])。
    refused: Option<String>,
    /// 画面のテストが読む 1 行。
    told: Value,
}

fn run(session: &mut Session, command: Command) {
    session
        .dispatch(&command)
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
}

/// 音声ファイル `number` を足す。
fn add_asset(session: &mut Session, number: u8) {
    let source = AssetSource {
        name: format!("{number}.wav"),
        content: Identity::from_digest(1 << 20, [number; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: 48_000,
    };
    run(
        session,
        Command::AssetAdd {
            source: Box::new(source),
        },
    );
}

/// `command` を実行したあとのセッション。`session` は変えない。
fn after(session: &Session, command: &Command) -> Result<Session, CommandError> {
    let mut copy = session.clone();
    copy.dispatch(command).map(|()| copy)
}

/// 理由の名前。`Rack(OnlyChain { .. })` なら `Rack.OnlyChain`。
fn name_of(error: &CommandError) -> String {
    // 履歴の食い違いは、決まりではない: どの決まりで断ったかを、コマンドが言えていない。
    assert!(!matches!(error, CommandError::BrokenHistory(_)), "{error}");
    let text = format!("{error:?}");
    let name = text
        .split(|c: char| !c.is_alphanumeric() && c != '(')
        .next();
    name.unwrap_or_default().replace('(', ".")
}

fn refusal(session: &Session, command: &Command) -> Option<String> {
    after(session, command).err().map(|error| name_of(&error))
}

/// 画面に届く形のプロジェクト。
fn shown(session: &Session) -> Value {
    let changes = Changes::since(Revision::default());
    json!(ProjectSummary::of(session.project(), None, &changes))
}

/// 表の行。
fn lined<'a>(rows: impl Iterator<Item = &'a Value>) -> String {
    rows.flat_map(|own| ["  ".to_owned(), own.to_string(), ",\n".to_owned()])
        .collect()
}

fn lines(rows: &[Row]) -> String {
    lined(rows.iter().map(|own| &own.told))
}

/// どの決まりにも、通るものと断られるものが、両方ある。片方しかない表は、もう片方がずれても落ちない。
fn check_both_sides(file: &str, rows: &[Row]) {
    let mut sides: BTreeMap<&str, BTreeSet<bool>> = BTreeMap::new();
    for own in rows {
        sides
            .entry(own.rule)
            .or_default()
            .insert(own.refused.is_some());
    }
    assert!(!sides.is_empty(), "{file}");
    for (rule, found) in sides {
        assert_eq!(found.len(), 2, "{file}: {rule} has only one side");
    }
}

#[test]
fn the_window_reads_the_answers_of_the_model() {
    let files = [
        clips::table(),
        racks::table(),
        tracks::table(),
        assets::table(),
        cuts::table(),
        exits::table(),
        file_tempos::table(),
        note_targets::table(),
        positions::table(),
        sends::table(),
    ];
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/test/rules");
    let update = std::env::var_os(UPDATE_ENV).is_some();
    let mut stale = Vec::new();
    for (name, text, rows) in files {
        check_both_sides(name, &rows);
        let (path, text) = (dir.join(name), format!("{GENERATED}{text}"));
        if update {
            std::fs::create_dir_all(&dir).expect("the folder of the tables");
            std::fs::write(&path, text).expect("write the table");
        } else if std::fs::read_to_string(&path).unwrap_or_default() != text {
            stale.push(name);
        }
    }
    assert!(
        stale.is_empty(),
        "\n画面の決まりの答え合わせの表 (apps/desktop/src/test/rules/) が、いまのモデルの答えと違います: {}\n\n\
         決まりを変えたなら、scripts/update-window-rules.sh で作り直し、\n\
         落ちた画面のテストに合わせて src/logic/ を直してください。\n",
        stale.join(", ")
    );
}
