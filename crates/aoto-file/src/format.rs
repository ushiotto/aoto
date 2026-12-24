//! `.aoto` の中身の形: 版つきの封筒と、古い版からの読み取り。ここは文字列だけを扱い、ファイルには触れない。
//!
//! ```json
//! {"format":"aoto-project","version":4,"payload":{"project":{…},"history":{"base":0,"undo":[…],"redo":[…],"next_position":13},"revision":12,"next_id":40}}
//! ```
//!
//! - `format` — aoto のプロジェクトファイルであることの印 ([`FORMAT`])。
//! - `version` — ペイロードの形の版 (1 以上の整数)。保存はいつも [`CURRENT_VERSION`] で書く。
//! - `payload` — [`Session`] (プロジェクト + Undo/Redo 履歴 + revision + 次に配る ID)。
//!   履歴 (`history`) は、プロジェクトの写しではなく変更の並び (`aoto_core` の履歴。1 段が `{"position":…,"changes":[…]}`)。
//!   ファイルの大きさは、編集の数に比例する (編集の数 × プロジェクトの大きさ、にはならない)。
//!   続いているジェスチャーがあれば、その合言葉も履歴に入る (`"gesture":"…"`)。
//!   再生の状態 (何が鳴っているか) は入らない。
//!
//! 封筒ができる前のファイルは、裸の `Session` だった。`format` のない JSON オブジェクトは、その「版 0」として読む。
//!
//! 読み取りの順番は [`decode`] にある: JSON → 封筒を開く → いまの版まで上げる ([`crate::migrations`]) →
//! 型つきで読む → 項目の過不足を見る。値の範囲の検査 ([`crate::validation`]) はそのあと。

use aoto_core::Session;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::migrations;
use crate::unique::Unique;

/// 封筒の `format` に書く印。
pub const FORMAT: &str = "aoto-project";

/// いまの版。保存はいつもこの版で書く。手順 ([`migrations::STEPS`]) を足すと、自動で上がる。
pub const CURRENT_VERSION: u64 = migrations::STEPS.len() as u64;

/// ファイルに書く封筒。
///
/// # 知らない項目は断る
///
/// 封筒にもペイロードにも、いまの版が知らない項目があれば読み込まない ([`FormatError::UnknownField`])。
/// 読み飛ばして開くと、次に保存したときにその項目が黙って消えるため。
/// 項目を足すときは版を上げる。そうすれば、古い aoto は [`FormatError::Newer`] で断り、新しい aoto は手順で補う。
/// 同じ理由で、いまの版のファイルに項目が足りないときも、既定値で補わずに断る ([`FormatError::MissingField`])。
/// 既定値で補うのは、古い版からの手順の仕事。
#[derive(Serialize)]
struct Envelope<'a, T> {
    format: &'a str,
    version: u64,
    payload: &'a T,
}

/// 中身が、読めるプロジェクトファイルの形をしていない理由。
#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("not an aoto project ({0})")]
    Json(serde_json::Error),
    #[error("not an aoto project (expected a JSON object at the top)")]
    NotAnObject,
    #[error("not an aoto project (the format is {found}, expected \"{FORMAT}\")")]
    WrongFormat { found: String },
    #[error("not an aoto project (the version must be a whole number from 1, found {found})")]
    BadVersion { found: String },
    /// いまの aoto より新しい版。読める部分だけ読んで開くと、保存したときに新しい版の中身を壊すので、開かない。
    #[error(
        "this file is in project format version {found}, but this aoto reads up to version {CURRENT_VERSION}: \
         it was saved by a newer aoto. Update aoto to open it (the file was not opened and not changed)"
    )]
    Newer { found: u64 },
    #[error("not an aoto project (the envelope has no payload)")]
    NoPayload,
    #[error("not an aoto project ({0})")]
    Shape(serde_json::Error),
    #[error(
        "not an aoto project (unknown field at {at}: project format version {CURRENT_VERSION} has no such field, \
         and opening the file would drop it on the next save)"
    )]
    UnknownField { at: String },
    #[error(
        "not an aoto project (missing field at {at}: project format version {CURRENT_VERSION} requires it)"
    )]
    MissingField { at: String },
}

/// 保存するファイルの中身。いつも [`CURRENT_VERSION`] の封筒。
///
/// # Errors
///
/// JSON にできないとき。
pub fn encode(session: &Session) -> Result<String, serde_json::Error> {
    seal(session)
}

fn seal<T: Serialize>(payload: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string(&Envelope {
        format: FORMAT,
        version: CURRENT_VERSION,
        payload,
    })
}

/// ファイルの中身を読む。古い版は、いまの版まで上げてから読む。
/// 値の範囲は見ない ([`crate::validation::validate`] が見る)。
///
/// # Errors
///
/// JSON でないとき、封筒が正しくないとき、いまの aoto より新しい版のとき、
/// いまの版の形と合わない (型が違う、知らない項目がある、項目が足りない) とき。
pub fn decode(text: &str) -> Result<Session, FormatError> {
    let payload = current_payload(text)?;
    let session = Session::deserialize(&payload).map_err(FormatError::Shape)?;
    let written = serde_json::to_value(&session).map_err(FormatError::Shape)?;
    same_fields(&payload, &written, &mut String::new())?;
    Ok(session)
}

/// ファイルの中身を、いまの版の封筒に書き直す。同じ入力からは、いつも同じ文字列ができる。
/// 型つきの読み取りと検査はしない。
///
/// # Errors
///
/// JSON でないとき、封筒が正しくないとき、いまの aoto より新しい版のとき、
/// 古い版の中身に、上げる手順が運べない項目 (その版にない項目) があるとき。
pub fn migrate(text: &str) -> Result<String, FormatError> {
    seal(&current_payload(text)?).map_err(FormatError::Json)
}

/// いまの版まで上げたペイロード。
fn current_payload(text: &str) -> Result<Value, FormatError> {
    let Unique(document) = serde_json::from_str(text).map_err(FormatError::Json)?;
    let (version, mut payload) = open(document)?;
    migrations::upgrade(version, &mut payload).map_err(|at| FormatError::UnknownField { at })?;
    Ok(payload)
}

/// 封筒を開いて、版とペイロードを取り出す。`format` のないオブジェクトは版 0 (裸の `Session`)。
fn open(document: Value) -> Result<(u64, Value), FormatError> {
    let Value::Object(mut fields) = document else {
        return Err(FormatError::NotAnObject);
    };
    let Some(format) = fields.remove("format") else {
        return Ok((0, Value::Object(fields)));
    };
    if format != FORMAT {
        return Err(FormatError::WrongFormat {
            found: format.to_string(),
        });
    }
    let version = fields.remove("version").unwrap_or(Value::Null);
    let version = version
        .as_u64()
        .filter(|version| *version >= 1)
        .ok_or_else(|| FormatError::BadVersion {
            found: version.to_string(),
        })?;
    // 新しい版の封筒には、ここが知らない項目があるかもしれない。ほかの何よりも先に版を見る。
    if version > CURRENT_VERSION {
        return Err(FormatError::Newer { found: version });
    }
    let payload = fields.remove("payload").ok_or(FormatError::NoPayload)?;
    match fields.keys().next() {
        Some(key) => Err(FormatError::UnknownField {
            at: format!("/{key}"),
        }),
        None => Ok((version, payload)),
    }
}

/// `file` (読んだペイロード) と `written` (それを型つきで読んで書き直したもの) で、
/// オブジェクトの項目が過不足なく一致するか。値そのものは比べない。`at` は、いま見ている場所 (JSON pointer)。
fn same_fields(file: &Value, written: &Value, at: &mut String) -> Result<(), FormatError> {
    let here = at.len();
    match (file, written) {
        (Value::Object(file), Value::Object(written)) => {
            for (key, value) in file {
                at.push('/');
                at.push_str(key);
                let known = written
                    .get(key)
                    .ok_or_else(|| FormatError::UnknownField { at: at.clone() })?;
                same_fields(value, known, at)?;
                at.truncate(here);
            }
            match written.keys().find(|key| !file.contains_key(*key)) {
                Some(key) => Err(FormatError::MissingField {
                    at: format!("{at}/{key}"),
                }),
                None => Ok(()),
            }
        }
        (Value::Array(file), Value::Array(written)) => {
            for (index, (value, known)) in file.iter().zip(written).enumerate() {
                at.push('/');
                at.push_str(&index.to_string());
                same_fields(value, known, at)?;
                at.truncate(here);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
