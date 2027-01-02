//! 長い仕事: 音声ファイルの中身を読み書きする依頼を、アプリがほかの依頼を止めずに進めているもの。
//!
//! 仕事になる依頼 (`asset_import` など) への答えは、始めたところで返る ([`crate::View::started`] に、仕事の名前)。
//! 結果は [`crate::Request::JobStatus`] で尋ねる: 終わっていれば、その依頼への答え (か断り) そのもの。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{DocumentId, Refusal, Request, Windowed};

#[cfg(doc)]
use crate::View;

/// 仕事 1 つの名前。書き方は [`DocumentId`] と同じ (`<起動 1 回ごとの乱数 16 桁の 16 進>.<番号>`)。
/// アプリを起動し直しても、前の起動のどの仕事とも重ならない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
pub struct JobId(DocumentId);

impl JobId {
    /// 新しい起動の、最初の仕事。
    #[must_use]
    pub fn fresh() -> Self {
        Self(DocumentId::fresh())
    }

    /// 同じ起動の、次の仕事。
    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0.next())
    }

    #[cfg(any(test, feature = "proptest"))]
    pub(crate) fn unknown() -> Self {
        Self(DocumentId::named(b"a job that nobody started"))
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// [`JobId`] として読めない文字列。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a job id: copy the \"id\" of the \"job\" that show prints (like 9f3c2a1b00e4d571.2)")]
pub struct InvalidJobId(String);

impl FromStr for JobId {
    type Err = InvalidJobId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let id = text.parse().map(Self);
        id.map_err(|_| InvalidJobId(text.to_owned()))
    }
}

impl TryFrom<String> for JobId {
    type Error = InvalidJobId;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<JobId> for String {
    fn from(id: JobId) -> Self {
        id.to_string()
    }
}

/// 何の仕事か。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Import,
    Locate,
    Collect,
    Verify,
    Unused,
    Purge,
    Restore,
    /// 音声ファイルを持っていく、別の場所への保存。
    Save,
    /// 音声ファイルを写す、前の起動の作業の取り戻し。
    Recover,
    /// 録音したテイクを、プロジェクトに入れる。
    Take,
    /// 置いてあるテイクの記録を読む。
    Takes,
    /// 利用者のライブラリを読み書きする (プリセットの一覧・保存・名前の変更・削除、フォルダの選択)。
    Library,
    /// プリセットを読んで、プロジェクトに当てる。
    Preset,
    /// 音の索引を読む・見るフォルダから外す。
    Sounds,
    /// 音のフォルダを調べる・足す。ほかの仕事と並んで進む ([`View::scan`])。
    Scan,
    /// 見つけた音を読んで、波形の絵にする。ほかの仕事とも、音のフォルダの仕事とも並んで進む ([`View::read`])。
    Outline,
    /// 見つけた音を読んで、テンポを推定する。波形の絵と同じ列 ([`View::read`])。
    Tempo,
    /// 音を書き出す。ほかのどの仕事とも並んで進む ([`View::export`])。
    Export,
    /// トラックの音を書き出して、新しいオーディオトラックにする。
    Bounce,
    /// 音から波形を切って、ウェーブテーブルの表にする。
    TableCut,
    /// 切るところを答えるだけで、何も変えない。ほかの仕事が始まると、場所を譲ってやめる。
    TableAsk,
    /// MIDI ファイルを読む・クリップにする・書く。
    Midi,
}

impl JobKind {
    /// JSON に書かれる名前。
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Midi => "midi",
            Self::Locate => "locate",
            Self::Collect => "collect",
            Self::Verify => "verify",
            Self::Unused => "unused",
            Self::Purge => "purge",
            Self::Restore => "restore",
            Self::Save => "save",
            Self::Recover => "recover",
            Self::Take => "take",
            Self::Takes => "takes",
            Self::Library => "library",
            Self::Preset => "preset",
            Self::Sounds => "sounds",
            Self::Scan => "scan",
            Self::Outline => "outline",
            Self::Tempo => "tempo",
            Self::Export => "export",
            Self::Bounce => "bounce",
            Self::TableCut => "table_cut",
            Self::TableAsk => "table_ask",
        }
    }
}

/// 仕事がどこまで来たか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Running,
    /// やめると決まった。書きかけを片付けている。この仕事が、このあとプロジェクトを変えることはない。
    Cancelling,
    /// 終わって、結果が入った ([`Request::JobStatus`] の答えにだけ出る)。
    Done,
}

/// 仕事と、その進み具合。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Job {
    pub id: JobId,
    pub kind: JobKind,
    pub state: JobState,
    /// 読み終えた・写し終えたバイト数。合計を超えない。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub done_bytes: u64,
    /// 合計。まだ分からなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub total_bytes: Option<u64>,
    /// 音のフォルダを調べる仕事が、ここまでに見つけた音の数。ほかの仕事では、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub found: Option<u64>,
}

/// 長びいている保存。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Saving {
    /// やめるときに書く名前 ([`crate::Request::JobCancel`])。
    pub job: JobId,
    /// 書いている先。
    pub path: String,
}

/// いま進んでいる仕事を、画面に知らせるイベント。知らせるのは 1 か所 (アプリの刻み) だけなので、起きた順に届く。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct JobChange {
    /// いま進んでいる仕事。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub job: Option<Job>,
    /// 並んで進んでいる、音のフォルダの仕事。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub scan: Option<Job>,
    /// 答えを待っている、見つけた音を読む仕事。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub read: Option<Job>,
    /// 進んでいる書き出し。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub export: Option<Job>,
    /// いまの文書の、長びいている保存。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub saving: Option<Saving>,
}

/// 画面が始めた仕事が終わったことを、画面に知らせるイベント。`view` か `refusal` の、どちらか 1 つがある。
/// CLI が始めた仕事の結果は、ほかの CLI の依頼と同じく [`crate::ExternalChange`] で届く。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct JobEnd {
    pub id: JobId,
    /// 仕事を始めた依頼。
    pub request: Request,
    /// 通ったあとの状態。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Box<crate::View>>", optional))]
    pub view: Option<Box<Windowed>>,
    /// 通らなかった理由 (やめたときは `cancelled`)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub refusal: Option<Refusal>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_id_reads_back_from_what_it_prints_and_nothing_else_is_read() {
        let id = JobId::fresh().next();
        assert_eq!(id.to_string().parse(), Ok(id));
        let json = serde_json::to_string(&id).expect("json");
        assert_eq!(json, format!("\"{id}\""));
        assert_eq!("x".parse::<JobId>(), Err(InvalidJobId("x".to_owned())));
    }
}
