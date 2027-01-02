//! 依頼が通らなかった理由と、その種類。画面と CLI は、同じ断りを同じ名前で見分ける。

use aoto_core::{CommandError, Revision};
use serde::{Deserialize, Serialize};

use crate::version;
use crate::{AppReason, AudioRefusalReason, DocumentId, FileIdentity};

#[cfg(doc)]
use crate::call;
#[cfg(doc)]
use crate::{Envelope, Expected, ImportTarget, Limits, Request, PROTOCOL_MADE};

/// リクエストが通らなかった理由。`kind` で見分ける (`{"error":{"kind":"busy"}}`)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireFailure"))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Failure {
    /// 1 行が長すぎる。サーバーは残りを読まずに接続を閉じる。
    #[error("the request line is longer than {limit} bytes")]
    LineTooLong { limit: usize },
    /// 行が `Request` の JSON として読めない。接続は続く。
    #[error("bad request: {message}")]
    BadRequest { message: String },
    /// 時間内に 1 行がそろわなかった。サーバーは接続を閉じる。
    #[error("no complete request line arrived in time")]
    Timeout,
    /// 同時に開ける接続の数か、受け取りかけの行に使えるメモリを超えた。サーバーは接続を閉じる。
    #[error("the app is busy with other connections; try again")]
    Busy,
    /// アプリがリクエストを断った (存在しないトラック、読めないファイルなど)。状態は変わっていない。
    #[error("{message}")]
    Rejected {
        message: String,
        /// コマンドが通らなかったのなら、その理由。`message` は、これを英語にしたもの。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        why: Option<Box<CommandError>>,
        /// コマンドの理由ではないもの (ファイル、書き出し、プリセットなど) のうち、画面が言えるもの。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        app: Option<Box<AppReason>>,
    },
    /// 依頼が前提にした文書か revision ([`Expected`]) が、いまと違う。状態は変わっていない。
    #[error("{message}")]
    Stale { message: String },
    /// 保存していない変更があるので、アプリを終えなかった ([`Request::Quit`] に `discard` が付いていない)。
    /// 何も変わっていない。
    #[error("{message}")]
    Unsaved { message: String },
    /// アプリを終えると決めたあとに届いた ([`Request::Quit`] が通って、プロセスが終わるまでのあいだ)。
    /// 読むだけの依頼のほかは、もう 1 度の終了も含めて、どれも断る。何も変わっていない。
    #[error("{message}")]
    Quitting { message: String },
    /// ディスクのファイルが、アプリの信じていた中身と違う (ほかの誰かが、そのあいだに保存した。保存先にもうファイルがある。
    /// 取り戻そうとした記録が、いまのファイルのものではない)。状態もファイルも変わっていない。
    /// それでも進めるなら、`save` は `overwrite` に `found` (そのときディスクにあった版の指紋) を書いて、
    /// `recover` は `force` を付けて送り直す。`found` がないのは、ファイルがなかったときと、記録の競合。
    #[error("{message}")]
    Conflict {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        found: Option<FileIdentity>,
    },
    /// **依頼は実行された** (ファイルは置き換わった・記録は消えた・テイクは捨てた) が、そのことをディスクに書き出せなかったか、
    /// 片づけが途中で終わった。電源が切れると、元に戻るかもしれない。もう 1 度同じ依頼を送ると 2 度実行することになるので、
    /// 送り直さない (保存なら、もう 1 度保存すれば書き出しをやり直す。テイクを捨てるのは、もう 1 度頼めば片づけが続く)。アプリの状態は、ディスクにいまあるものと合っている。
    #[error("{message}")]
    NotDurable { message: String },
    /// ほかの aoto がそのファイルを書き換えている最中で、待つ時間を過ぎた。状態もファイルも変わっていない。
    #[error("{message}")]
    Locked { message: String },
    /// 別の仕事が進んでいるので、仕事になる依頼を始めなかった (1 度に 1 つ)。何も変わっていない。
    #[error("{message}")]
    JobRunning {
        message: String,
        /// どの仕事が、どこで進んでいるか。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        app: Option<Box<AppReason>>,
    },
    /// 仕事をやめた (頼まれた、別のプロジェクトに替わった、別の場所に保存した、アプリを終える)。
    /// 参照も、書きかけも残っていない。
    #[error("{message}")]
    Cancelled {
        message: String,
        /// 頼んだ人がやめたのでなければ、その理由。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        app: Option<Box<AppReason>>,
    },
    /// 見つけた音を読む仕事 (`sound_outline`) に、あとから来た頼みが代わった。音に悪いところはない。何も変わっていない。
    #[error("{message}")]
    Replaced { message: String },
    /// 見つけた音を読もうとしたが、ディスクが答えない。答えるまで、次の `sound_outline` も、すぐにこう断る。何も変わっていない。
    #[error("{message}")]
    NotAnswering { message: String },
    /// 索引で見つけた音が、もうその場所にない (動かした、消した、ディスクを外した)。何も変わっていない。`sound_scan` で調べ直す。
    #[error("{message}")]
    SoundGone { message: String },
    /// 索引で見つけた音の場所に、いまは別の中身のファイルがある。使っていない。`sound_scan` で調べ直す。
    #[error("{message}")]
    SoundChanged { message: String },
    /// 索引で見つけた音の中身が、この Mac にない (iCloud など)。aoto は取りに行かない。Finder で取ってきてから、調べ直す。
    #[error("{message}")]
    SoundNotDownloaded { message: String },
    /// 取り込みながら切り分ける音 ([`ImportTarget::Sliced`]) に、切るところがない: 打音が 1 つだけか、見つからない。何も変わっていない。
    #[error("{message}")]
    NothingToSlice { message: String },
    /// 取り込みながら切り分けると、ドラムのパッドの数の上限を超える。何も変わっていない。
    #[error("{message}")]
    TooManySlices { message: String },
    /// その名前の仕事を知らない (終わってから時間がたった、アプリが起動し直した)。やめる仕事がないときも。
    #[error("{message}")]
    NoSuchJob { message: String },
    /// 録音を頼まれたトラックが、録音の対象ではない。何も変わっていない。
    #[error("{message}")]
    NotArmed { message: String },
    /// もう録音している。先に終える (`record_stop`)。何も変わっていない。
    #[error("{message}")]
    AlreadyRecording { message: String },
    /// 終える録音がない。何も変わっていない。
    #[error("{message}")]
    NotRecording { message: String },
    /// そのテイクは、いま録っている・プロジェクトに入れている途中。何も変わっていない。
    #[error("{message}")]
    TakeInUse { message: String },
    /// その名前のテイクを知らない (捨てた、ほかのもので埋まって忘れた、アプリが起動し直した)。何も変わっていない。
    #[error("{message}")]
    NoSuchTake { message: String },
    /// 音声の依頼を断った (知らないデバイス、受け付けないレート、など。`reason` が種類)。何も変わっていない。
    #[error("{message}")]
    Audio {
        reason: AudioRefusalReason,
        message: String,
    },
    /// 版が合わない。`client` は、クライアントが名乗った版 (版を交わさずに依頼を送ってきたら null)。
    /// サーバーは、依頼を 1 つも読まずに接続を閉じる。
    /// `server_made` と `client_made` は、それぞれの形が最後に変わった日時 ([`PROTOCOL_MADE`])。分からなければ、項目ごとない。
    #[error("{}", version::mismatch((*.server, *.server_made), .client.map(|own| (own, *.client_made))))]
    ProtocolMismatch {
        server: u32,
        client: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "number", optional))]
        server_made: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "number", optional))]
        client_made: Option<u64>,
    },
    /// 同じ `id` の依頼は、もう実行してある。応答そのものは残っていない (覚えておく量の上限
    /// [`Limits::max_recorded_bytes`] を超えたか、そのあとで文書が替わった) ので、分かっていることだけを答える:
    /// 通ったか (`succeeded`)、通らなかったならその種類 (`failure`。[`Failure::kind`])、通ったなら、
    /// そのあとの文書・revision・通し番号。今回は何も実行していない。
    #[error("{}", already_done(*.succeeded, .failure.as_deref(), *.document, *.revision, *.sequence))]
    AlreadyDone {
        succeeded: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        failure: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        document: Option<DocumentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        revision: Option<Revision>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "number", optional))]
        sequence: Option<u64>,
    },
    /// 最初に送った依頼がどうなったか、分からない (実行されたかもしれないし、されなかったかもしれない)。
    /// 送り直しは実行されていない。サーバーが答えるのは、送り直しの印 ([`Envelope::retry`]) の付いた `id` を
    /// 覚えていないとき。クライアント ([`call`]) が作るのは、送り直しを尋ねられなかったとき
    /// (つなぎ直せない、別の待ち受けが答えた、混んでいて断られた、など)。`message` は、その理由。
    #[error(
        "the request was sent, but whether it was carried out is unknown: {message}. \
         It was not carried out a second time. Look at the current state (`aoto --live show`) before repeating it"
    )]
    OutcomeUnknown { message: String },
}

/// [`Failure`] の種類だけを取り出したもの。JSON では、`Failure` の `kind` と同じ名前 (`"stale"`)。
///
/// 画面は、これで断りへの反応を選ぶ (`apps/desktop/src/logic/refusal.ts`。文面は読まない)。
/// `Failure` に variant を足すと [`Failure::class`] がコンパイルできなくなるので、ここにも足す。
/// 足すと、生成される TypeScript の型が変わり、画面が反応を選ぶまで `tsc` が通らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    LineTooLong,
    BadRequest,
    Timeout,
    Busy,
    Rejected,
    Stale,
    Unsaved,
    Quitting,
    Conflict,
    NotDurable,
    Locked,
    JobRunning,
    Cancelled,
    Replaced,
    NotAnswering,
    SoundGone,
    SoundChanged,
    SoundNotDownloaded,
    NothingToSlice,
    TooManySlices,
    NoSuchJob,
    NotArmed,
    AlreadyRecording,
    NotRecording,
    TakeInUse,
    NoSuchTake,
    Audio,
    ProtocolMismatch,
    AlreadyDone,
    OutcomeUnknown,
}

impl FailureKind {
    /// JSON に書かれる名前。
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::LineTooLong => "line_too_long",
            Self::BadRequest => "bad_request",
            Self::Timeout => "timeout",
            Self::Busy => "busy",
            Self::Rejected => "rejected",
            Self::Stale => "stale",
            Self::Unsaved => "unsaved",
            Self::Quitting => "quitting",
            Self::Conflict => "conflict",
            Self::NotDurable => "not_durable",
            Self::Locked => "locked",
            Self::JobRunning => "job_running",
            Self::Cancelled => "cancelled",
            Self::Replaced => "replaced",
            Self::NotAnswering => "not_answering",
            Self::SoundGone => "sound_gone",
            Self::SoundChanged => "sound_changed",
            Self::SoundNotDownloaded => "sound_not_downloaded",
            Self::NothingToSlice => "nothing_to_slice",
            Self::TooManySlices => "too_many_slices",
            Self::NoSuchJob => "no_such_job",
            Self::NotArmed => "not_armed",
            Self::AlreadyRecording => "already_recording",
            Self::NotRecording => "not_recording",
            Self::TakeInUse => "take_in_use",
            Self::NoSuchTake => "no_such_take",
            Self::Audio => "audio",
            Self::ProtocolMismatch => "protocol_mismatch",
            Self::AlreadyDone => "already_done",
            Self::OutcomeUnknown => "outcome_unknown",
        }
    }
}

/// 画面への断り: 種類と、人が読む文。アプリ本体の `execute` コマンドが、失敗として画面に返す。
///
/// CLI への応答 ([`Failure`]) と同じ種類を使うので、画面と CLI は、同じ断りを同じ名前で見分ける。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Refusal {
    pub kind: FailureKind,
    pub message: String,
    /// 保存の競合 ([`Failure::Conflict`]) で、そのときディスクにあった版の指紋。確かめたうえで置き換えるなら、
    /// これを [`Request::Save`] の `overwrite` に書いて送り直す。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub found: Option<FileIdentity>,
    /// コマンドが通らなかったのなら ([`Failure::Rejected`])、その理由。画面は、これから日本語の文を作る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub why: Option<Box<CommandError>>,
    /// コマンドの理由ではないものなら ([`Failure::Rejected`])、こちら。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub app: Option<Box<AppReason>>,
}

impl From<&Failure> for Refusal {
    fn from(failure: &Failure) -> Self {
        Self {
            kind: failure.class(),
            message: failure.to_string(),
            found: match failure {
                Failure::Conflict { found, .. } => found.clone(),
                _ => None,
            },
            why: match failure {
                Failure::Rejected { why, .. } => why.clone(),
                _ => None,
            },
            app: match failure {
                Failure::Rejected { app, .. }
                | Failure::Cancelled { app, .. }
                | Failure::JobRunning { app, .. } => app.clone(),
                Failure::Audio { reason, .. } => Some(Box::new(AppReason::Audio { why: *reason })),
                _ => None,
            },
        }
    }
}

impl Failure {
    /// 種類だけ。
    #[must_use]
    pub fn class(&self) -> FailureKind {
        match self {
            Self::LineTooLong { .. } => FailureKind::LineTooLong,
            Self::BadRequest { .. } => FailureKind::BadRequest,
            Self::Timeout => FailureKind::Timeout,
            Self::Busy => FailureKind::Busy,
            Self::Rejected { .. } => FailureKind::Rejected,
            Self::Stale { .. } => FailureKind::Stale,
            Self::Unsaved { .. } => FailureKind::Unsaved,
            Self::Quitting { .. } => FailureKind::Quitting,
            Self::Conflict { .. } => FailureKind::Conflict,
            Self::NotDurable { .. } => FailureKind::NotDurable,
            Self::Locked { .. } => FailureKind::Locked,
            Self::JobRunning { .. } => FailureKind::JobRunning,
            Self::Cancelled { .. } => FailureKind::Cancelled,
            Self::Replaced { .. } => FailureKind::Replaced,
            Self::NotAnswering { .. } => FailureKind::NotAnswering,
            Self::SoundGone { .. } => FailureKind::SoundGone,
            Self::SoundChanged { .. } => FailureKind::SoundChanged,
            Self::SoundNotDownloaded { .. } => FailureKind::SoundNotDownloaded,
            Self::NothingToSlice { .. } => FailureKind::NothingToSlice,
            Self::TooManySlices { .. } => FailureKind::TooManySlices,
            Self::NoSuchJob { .. } => FailureKind::NoSuchJob,
            Self::NotArmed { .. } => FailureKind::NotArmed,
            Self::AlreadyRecording { .. } => FailureKind::AlreadyRecording,
            Self::NotRecording { .. } => FailureKind::NotRecording,
            Self::TakeInUse { .. } => FailureKind::TakeInUse,
            Self::NoSuchTake { .. } => FailureKind::NoSuchTake,
            Self::Audio { .. } => FailureKind::Audio,
            Self::ProtocolMismatch { .. } => FailureKind::ProtocolMismatch,
            Self::AlreadyDone { .. } => FailureKind::AlreadyDone,
            Self::OutcomeUnknown { .. } => FailureKind::OutcomeUnknown,
        }
    }

    /// JSON の `kind` に書かれる名前。
    #[must_use]
    pub fn kind(&self) -> &'static str {
        self.class().name()
    }

    /// 送り直しへの答えとして届いたとき、これが最初の 1 通について何かを言っているか。
    /// 接続そのものへの断り (混んでいる、版が合わない、時間切れ…) は、最初の 1 通が通らなかったことを意味しない。
    pub(crate) fn tells_about_the_first_attempt(&self) -> bool {
        match self {
            Self::Rejected { .. }
            | Self::Stale { .. }
            | Self::Unsaved { .. }
            | Self::Quitting { .. }
            | Self::Conflict { .. }
            | Self::NotDurable { .. }
            | Self::Locked { .. }
            | Self::JobRunning { .. }
            | Self::Cancelled { .. }
            | Self::Replaced { .. }
            | Self::NotAnswering { .. }
            | Self::SoundGone { .. }
            | Self::SoundChanged { .. }
            | Self::SoundNotDownloaded { .. }
            | Self::NothingToSlice { .. }
            | Self::TooManySlices { .. }
            | Self::NoSuchJob { .. }
            | Self::NotArmed { .. }
            | Self::AlreadyRecording { .. }
            | Self::NotRecording { .. }
            | Self::TakeInUse { .. }
            | Self::NoSuchTake { .. }
            | Self::Audio { .. }
            | Self::AlreadyDone { .. }
            | Self::OutcomeUnknown { .. } => true,
            Self::LineTooLong { .. }
            | Self::BadRequest { .. }
            | Self::Timeout
            | Self::Busy
            | Self::ProtocolMismatch { .. } => false,
        }
    }
}

/// [`Failure::AlreadyDone`] の文。分かっていることを、すべて言う。
fn already_done(
    succeeded: bool,
    failure: Option<&str>,
    document: Option<DocumentId>,
    revision: Option<Revision>,
    sequence: Option<u64>,
) -> String {
    use std::fmt::Write as _;
    let mut known = if succeeded {
        "it succeeded".to_owned()
    } else {
        format!(
            "it failed ({}) and changed nothing",
            failure.unwrap_or("the kind of failure is not kept")
        )
    };
    // `String` への書き込みは失敗しない。
    if let Some(document) = document {
        let _ = write!(known, ", document {document}");
    }
    if let Some(revision) = revision {
        let _ = write!(known, ", revision {revision}");
    }
    if let Some(sequence) = sequence {
        let _ = write!(known, ", sequence {sequence}");
    }
    format!(
        "this request was already carried out ({known}), but its response is no longer kept: \
         nothing was done again. Read the current state with show"
    )
}
