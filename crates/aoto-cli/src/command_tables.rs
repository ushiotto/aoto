//! 画面が読む、`Command` の表 (`apps/desktop/src/bindings/COMMANDS.ts`)。`scripts/gen-types.sh` が書き出す。
//!
//! - `CLI_ORDER`: 引数を CLI に渡す順。CLI が実際に読む定義 (clap) から取る。
//! - `PLAYBACK`: 再生のコマンド ([`CommandClass::Runtime`])。Undo の段にならない。
//! - `MERGES`: 同じ合言葉で続けると、Undo の 1 段にまとまるコマンド。**実際に続けて動かして** 調べる: どの種類のコマンドも
//!   1 度は通る表 ([`table`]) を進めながら、通った行の値を少しずつ変えて、2 度続ける。
//!
//! 画面 (`src/logic/gesture.ts`) は、`MERGES` にあるものだけ、まとめるかを決める。まとまるのに見つけられないと、
//! 決めることを頼まれない。そのときは、まとまる行を [`table`] に足す。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use aoto_core::{Command, CommandClass, Session};
use aoto_ipc::Request;
use clap::Subcommand as _;
use serde_json::{json, Value};

use super::parity::{table, Rig};

/// `Command` の種類ごとの、CLI の定義。
fn definitions() -> Vec<(String, clap::Command)> {
    let all = Command::augment_subcommands(clap::Command::new("aoto"));
    let named = |own: &clap::Command| (own.get_name().replace('-', "_"), own.clone());
    all.get_subcommands().map(named).collect()
}

/// 種類ごとの、順に書く引数 (`words`) と、名前で渡す引数 (`flags`)。
fn cli_order() -> Value {
    let order = definitions().into_iter().map(|(name, own)| {
        let (words, flags): (Vec<_>, Vec<_>) =
            own.get_arguments().partition(|own| own.is_positional());
        let ids = |own: &[&clap::Arg]| -> Vec<String> {
            own.iter().map(|own| own.get_id().to_string()).collect()
        };
        let own = json!({"words": ids(&words), "flags": ids(&flags)});
        (name, own)
    });
    order.collect::<serde_json::Map<_, _>>().into()
}

/// JSON のコマンドの種類。
fn kind(command: &Value) -> &str {
    command["type"].as_str().expect("type")
}

/// 1 つの値の、近くの値。
fn near(value: &Value) -> Vec<Value> {
    match value {
        Value::Bool(own) => vec![(!own).into()],
        Value::Number(own) => {
            let whole = own.as_i64().map(|own| [own + 1, own - 1, own + 5]);
            let whole = whole.into_iter().flatten().map(Value::from);
            let real = own.as_f64().map(|own| [own + 0.25, own - 0.25, own * 0.5]);
            whole
                .chain(real.into_iter().flatten().map(Value::from))
                .collect()
        }
        Value::Array(own) => {
            let each = own.iter().enumerate().flat_map(|(at, value)| {
                near(value).into_iter().map(move |value| {
                    let mut changed = own.clone();
                    changed[at] = value;
                    changed.into()
                })
            });
            each.collect()
        }
        Value::Object(own) => {
            let each = own.iter().flat_map(|(key, value)| {
                near(value).into_iter().map(move |value| {
                    let mut changed = own.clone();
                    changed.insert(key.clone(), value);
                    changed.into()
                })
            });
            each.collect()
        }
        Value::Null | Value::String(_) => Vec::new(),
    }
}

/// 項目の名前ごとの、書ける値。表のどこかに書いてある値と、CLI が知っている選択肢。
fn written(rows: &[Value]) -> BTreeMap<String, Vec<Value>> {
    let mut values: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let fields = rows.iter().filter_map(Value::as_object).flatten();
    let choices = definitions().into_iter().flat_map(|(_, own)| {
        let each = own.get_arguments().flat_map(|own| {
            let name = own.get_id().to_string();
            let choices = own.get_possible_values().into_iter();
            choices.map(move |choice| (name.clone(), choice.get_name().replace('-', "_").into()))
        });
        each.collect::<Vec<_>>()
    });
    let fields = fields.map(|(field, value)| (field.clone(), value.clone()));
    for (field, value) in fields.chain(choices) {
        let own = values.entry(field).or_default();
        if !own.contains(&value) {
            own.push(value);
        }
    }
    values
}

/// `command` の、項目を 1 つだけ変えたもの。
fn varied<'a>(
    command: &'a Value,
    values: &'a BTreeMap<String, Vec<Value>>,
) -> impl Iterator<Item = Value> + 'a {
    let fields = command.as_object().into_iter().flatten();
    fields
        .filter(|(field, _)| *field != "type")
        .flat_map(move |(field, now)| {
            let far = values.get(field).into_iter().flatten();
            let far = far.filter(move |own| *own != now).take(30).cloned();
            near(now).into_iter().take(12).chain(far).map(move |value| {
                let mut changed = command.clone();
                changed[field] = value;
                changed
            })
        })
}

/// `session` で、決まった合言葉を付けて実行したあと。通らないか、何も変えなければ `None`。
fn held(session: &Session, command: &Value) -> Option<Session> {
    let command: Command = serde_json::from_value(command.clone()).ok()?;
    let mut after = session.clone();
    after.dispatch_with(&command, None, Some("held")).ok()?;
    (after.project() != session.project()).then_some(after)
}

/// `command` を少し変えたものを 2 度続けたら、どうなったか。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Twice {
    /// 続けて 2 度は、何かを変えられなかった (消すものが、もうないなど)。
    Unreached,
    /// 2 度とも何かを変えて、どれも別々の段になった。
    Apart,
    /// まとまった。
    Merged,
}

fn twice(session: &Session, command: &Value, values: &BTreeMap<String, Vec<Value>>) -> Twice {
    let firsts = varied(command, values)
        .filter_map(|command| held(session, &command).map(|after| (command, after)));
    let mut seen = Twice::Unreached;
    // どれか 1 組で見えればよい。はじめのいくつかで見えなければ、次の行のあとで、また試す。
    for (command, first) in firsts.take(6) {
        for second in varied(&command, values).filter_map(|next| held(&first, &next)) {
            if second.undo_depth() == first.undo_depth() {
                return Twice::Merged;
            }
            seen = Twice::Apart;
        }
    }
    seen
}

/// 編集のコマンドの種類ごとの、続けて 2 度動かした結果。
fn merging() -> BTreeMap<String, Twice> {
    /// 1 度まとまらなかった行を、そのあとの何行めまで、また試すか。
    const AGAIN: usize = 40;
    let rows = table();
    let edit = |(request, passes): &(Request, bool)| match request {
        Request::Dispatch { command, .. }
            if *passes
                && command.class() == CommandClass::Edit
                && !matches!(command, Command::Undo | Command::Redo) =>
        {
            Some(serde_json::to_value(command).expect("json"))
        }
        _ => None,
    };
    let edits: Vec<Option<Value>> = rows.iter().map(edit).collect();
    let values = written(&edits.iter().flatten().cloned().collect::<Vec<_>>());
    let mut rig = Rig::start();
    let mut found: BTreeMap<String, Twice> = BTreeMap::new();
    let mut tried: Vec<(&Value, usize)> = Vec::new();
    for ((request, _), own) in rows.iter().zip(&edits) {
        let mut session = rig.direct(request).clone();
        // 前の行のジェスチャーの続きにしない。
        let ended = session.end_gesture_with::<(), ()>(|_| Ok(()));
        ended.expect("nothing to write");
        tried.extend(own.iter().map(|own| (own, 0)));
        for (command, times) in &mut tried {
            *times += 1;
            let seen = found.entry(kind(command).to_owned());
            let seen = seen.or_insert(Twice::Unreached);
            if *seen != Twice::Merged {
                *seen = twice(&session, command, &values).max(*seen);
            }
        }
        tried.retain(|(command, times)| {
            *times <= AGAIN && found.get(kind(command)) != Some(&Twice::Merged)
        });
    }
    found
}

/// 続けて 2 度は動かせなかったコマンド。まとまるかどうかを、ここでは確かめていない (画面では 1 回が 1 段)。
/// どれも、値を変えるのではなく、あるものを消す・外す・よそへ移すか、空いているところに置く。同じものに 2 度めはない。
const UNREACHED: &[&str] = &[
    "clip_clear_follow",
    "clip_move",
    "clip_set_audio",
    "lfo_clear_target",
    "lfo_remove",
    "macro_remove",
    "macro_unmap",
    "mapping_remove",
    "notes_clear",
    "pad_remove",
    "pads_clear",
    "placements_remove",
    "rack_remove",
    "rack_ungroup",
    "scene_clear_follow",
    "send_remove",
    "signature_change_move",
    "signature_change_remove",
    "tempo_change_move",
    "tempo_change_remove",
    "track_clear_sample",
    "track_clear_table",
    "warp_marker_remove",
];

/// 再生のコマンドの種類。表には、どの種類もある。
fn playback() -> BTreeSet<String> {
    let rows = table()
        .into_iter()
        .filter_map(|(request, _)| match request {
            Request::Dispatch { command, .. } if command.class() == CommandClass::Runtime => {
                Some(kind(&serde_json::to_value(&command).expect("json")).to_owned())
            }
            _ => None,
        });
    rows.collect()
}

/// `scripts/gen-types.sh` は、この名前のテストを、書き出す場所を渡して実行する。
#[test]
fn export_bindings_commands() {
    let Some(out) = std::env::var_os("TS_RS_EXPORT_DIR") else {
        return;
    };
    let line = |doc: &str, name: &str, value: &Value| {
        let value = serde_json::to_string_pretty(value).expect("json");
        format!("\n/** {doc} */\nexport const {name} = {value} as const;\n")
    };
    let merging = merging();
    let of = |own: Twice| -> Vec<&str> {
        let own = merging.iter().filter(|(_, seen)| **seen == own);
        own.map(|(name, _)| name.as_str()).collect()
    };
    assert_eq!(
        of(Twice::Unreached),
        UNREACHED,
        "左は、続けて 2 度動かせなかったコマンドです。UNREACHED に書いていないものがあれば、2 度続けて何かを変える行を、\
         crates/aoto-cli/src/parity/examples/ の合う章に足してください (値だけを変えて、もう 1 度通るように)。\
         もともと 2 度めがない操作 (消す・外す) なら、UNREACHED に書きます。"
    );
    let text = [
        "// This file was generated by scripts/gen-types.sh (crates/aoto-cli/src/command_tables.rs). Do not edit this file manually.\n".to_owned(),
        line("Command の引数の、CLI での順 (words) と、名前で渡すもの (flags)。", "CLI_ORDER", &cli_order()),
        line("再生のコマンド。Undo の段にならない。", "PLAYBACK", &json!(playback())),
        line("同じ合言葉で続けると、Undo の 1 段にまとまるコマンド。", "MERGES", &json!(of(Twice::Merged))),
    ]
    .concat();
    std::fs::write(Path::new(&out).join("COMMANDS.ts"), text).expect("write");
}
