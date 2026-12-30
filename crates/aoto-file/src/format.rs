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
//! 読み取りの順番は [`decode`] にある: JSON → 封筒を開く → いまの版まで上げる ([`crate::migrations`]。
//! 版 4 以下のファイルは、途中で版 4 の型で読み、版 4 の aoto と同じ検査を通す) →
//! 型つきで読む → 項目の過不足を見る。いまの版の aoto が書いたままのファイルは、先に、型のない木を作らずに読む ([`as_written`])。値の範囲の検査 ([`crate::validation`]) はそのあと。

use std::io::Write;

use aoto_core::Session;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::migrations::{self, Refusal};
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
    /// `version` は、その項目を知らない版 (いまの版か、ファイルが名乗っている古い版)。
    #[error(
        "not an aoto project (unknown field at {at}: project format version {version} has no such field, \
         and opening the file would drop it on the next save)"
    )]
    UnknownField { at: String, version: u64 },
    #[error(
        "not an aoto project (missing field at {at}: project format version {version} requires it)"
    )]
    MissingField { at: String, version: u64 },
    /// 古い版と名乗っているのに、その版の形をしていない。
    #[error(
        "not an aoto project (the file says it is in project format version {version} or older, \
         but it does not have the shape of that version: {problem})"
    )]
    OldShape { version: u64, problem: String },
    /// 古い版のファイルで、その版の aoto が作れない (その版の aoto も開かなかった) 中身。
    #[error("not a valid aoto project: {problem}")]
    OldInvalid { version: u64, problem: String },
}

impl FormatError {
    /// 版 `version` のペイロードが断られた理由。
    fn refused(version: u64, refusal: Refusal) -> Self {
        match refusal {
            Refusal::UnknownField(at) => Self::UnknownField { at, version },
            Refusal::MissingField(at) => Self::MissingField { at, version },
            Refusal::Shape(problem) => Self::OldShape { version, problem },
            Refusal::Invalid(problem) => Self::OldInvalid { version, problem },
        }
    }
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
    if let Some(session) = as_written(text) {
        return Ok(session);
    }
    let payload = current_payload(text)?;
    let session = Session::deserialize(&payload).map_err(FormatError::Shape)?;
    let written = serde_json::to_value(&session).map_err(FormatError::Shape)?;
    same_fields(&payload, &written, &mut String::new())
        .map_err(|refusal| FormatError::refused(CURRENT_VERSION, refusal))?;
    Ok(session)
}

/// いまの版の aoto が書いたままのファイルなら、型のない木を作らずに読む。
///
/// 木は、大きい曲では、ファイルの何十倍ものメモリになる。木が要るのは、古い版を上げるためと、項目の過不足を見るため
/// ([`same_fields`])。書き直したものがファイルと 1 バイトも違わなければ、どちらもいらない: 版はいまのもので、知らない項目も、
/// 足りない項目も、別の書き方も、2 度書いた項目もない。違うか、読めなければ `None`: 断る理由は、木を作って言う。
fn as_written(text: &str) -> Option<Session> {
    let head = format!(r#"{{"format":"{FORMAT}","version":{CURRENT_VERSION},"payload":"#);
    let payload = text.strip_prefix(&head)?.strip_suffix('}')?;
    let session = serde_json::from_str(payload).ok()?;
    let mut rest = Same(payload.as_bytes());
    serde_json::to_writer(&mut rest, &session).ok()?;
    rest.0.is_empty().then_some(session)
}

/// 書かれたものが、残りの頭と同じかだけを見る書き先。違えば失敗する。
struct Same<'a>(&'a [u8]);

impl Write for Same<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = (self.0.strip_prefix(bytes)).ok_or(std::io::ErrorKind::InvalidData)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// ファイルの中身を、いまの版の封筒に書き直す。同じ入力からは、いつも同じ文字列ができる。
/// いまの版のファイルは、型つきの読み取りも検査もせずに、そのまま返す。古い版のファイルは、上げる手順が検査する。
///
/// # Errors
///
/// JSON でないとき、封筒が正しくないとき、いまの aoto より新しい版のとき、
/// 古い版の中身を、上げる手順が運べない (その版にない項目がある、その版の aoto が断る中身) とき。
pub fn migrate(text: &str) -> Result<String, FormatError> {
    seal(&current_payload(text)?).map_err(FormatError::Json)
}

/// いまの版まで上げたペイロード。
fn current_payload(text: &str) -> Result<Value, FormatError> {
    let Unique(document) = serde_json::from_str(text).map_err(FormatError::Json)?;
    let (version, mut payload) = open(document)?;
    migrations::upgrade(version, &mut payload)
        .map_err(|(version, refusal)| FormatError::refused(version, refusal))?;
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
            version: CURRENT_VERSION,
        }),
        None => Ok((version, payload)),
    }
}

/// `file` (読んだペイロード) が、`written` (それを型つきで読んで書き直したもの) と同じ書き方か: 項目が過不足なく、値の種類
/// (オブジェクト・配列・文字列など) が同じで、文字列はそのまま同じ。数と真偽は比べない。`at` は、いま見ている場所 (JSON pointer)。
///
/// 1 つの値の書き方を 1 つに決める。serde の型は、別の書き方も同じ値として読む: 種類の名前 (役割、デバイスの種類、変更の `type` など) を
/// `{"audio": null}`、オブジェクトを、名前のない値の並び。通してしまうと、「その版にない種類」を名前で見る古い版の検査
/// ([`crate::migrations`]) を、すり抜ける。
pub(crate) fn same_fields(file: &Value, written: &Value, at: &mut String) -> Result<(), Refusal> {
    let here = at.len();
    match (file, written) {
        (Value::Object(file), Value::Object(written)) => {
            for (key, value) in file {
                at.push('/');
                at.push_str(key);
                let known = written
                    .get(key)
                    .ok_or_else(|| Refusal::UnknownField(at.clone()))?;
                same_fields(value, known, at)?;
                at.truncate(here);
            }
            match written.keys().find(|key| !file.contains_key(*key)) {
                Some(key) => Err(Refusal::MissingField(format!("{at}/{key}"))),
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
        (Value::Null, Value::Null)
        | (Value::Bool(_), Value::Bool(_))
        | (Value::Number(_), Value::Number(_)) => Ok(()),
        (Value::String(file), Value::String(written)) if file == written => Ok(()),
        (file, written) => Err(Refusal::Shape(format!(
            "{at} is {file}, but it must be written as {written}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// 保存したファイルは、どれも木を作らずに読める。1 か所でも手が入れば、そうは読まず、断る理由を木から言う。
        #[test]
        fn every_saved_file_is_read_without_the_tree_and_no_other(
            commands in proptest::collection::vec(aoto_core::strategies::any_command(), 0..40),
            pick in any::<proptest::sample::Index>(),
        ) {
            let mut session = Session::demo();
            for command in &commands {
                let _ = session.dispatch(command);
            }
            let text = encode(&session).expect("encode");
            let by_tree = decode(&format!("{text} ")).expect("open");
            prop_assert_eq!(as_written(&text), Some(by_tree));

            // 文字列の中の `"` には `\` が付くので、`{"` は、いつもオブジェクトの始まり。
            let objects: Vec<usize> = text.match_indices("{\"").map(|(at, _)| at + 1).collect();
            let (before, after) = text.split_at(*pick.get(&objects));
            let unknown = format!("{before}\"no such field\":1,{after}");
            prop_assert!(as_written(&unknown).is_none());
            prop_assert!(decode(&unknown).is_err());
            let field = after.split_inclusive([',', '}']).next().expect("a field");
            if let Some(field) = field.strip_suffix(',') {
                if serde_json::from_str::<Value>(&format!("{{{field}}}")).is_ok() {
                    let twice = format!("{before}{field},{after}");
                    prop_assert!(as_written(&twice).is_none());
                    prop_assert!(decode(&twice).is_err());
                }
            }
        }
    }
}
