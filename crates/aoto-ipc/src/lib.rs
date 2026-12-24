//! 起動中のアプリと CLI をつなぐ Unix ドメインソケット。
//! 1 行 1 JSON のリクエストに、1 行 1 JSON で答える。
//!
//! サーバーが使う資源には、すべて上限がある ([`Limits`])。
//!
//! - 1 行の長さ: 上限を超えた分は読まずに [`Failure::LineTooLong`] を返して閉じる。
//! - 同時に開いている接続の数: 超えた接続には [`Failure::Busy`] を返して閉じる。
//! - 1 つの接続の寿命: リクエストの数と、1 行がそろうまで・応答を書き終えるまでの時間に上限がある。
//!
//! 接続ごとに読み書きのスレッドを持つので、黙っている接続がほかの接続を待たせることはない。
//! ハンドラーを呼ぶのは 1 本のスレッドだけで、リクエストは届いた順に 1 つずつ渡る。

mod server;
#[cfg(feature = "proptest")]
pub mod strategies;

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aoto_core::{Command, CommandClass, Project, ProjectView, Revision, Runtime};
use serde::{Deserialize, Serialize};

pub use server::{serve, serve_with, Server};

const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);

/// アプリに頼めることのすべて。画面も CLI も、これを `aoto_app::App::execute` に渡す。
///
/// 状態を変える操作を足すときは、プロジェクトの中身か再生なら [`Command`] に、
/// 文書そのもの (どのファイルか、保存) や設定なら、ここに variant を足す。
/// 足した variant は [`Request::class`] で分類を選ぶまでコンパイルできない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// 現在のプロジェクトを返す (状態は変えない)
    Show,
    /// コマンドを実行し、変更後のプロジェクトを返す。
    /// `expected_revision` があれば、アプリのプロジェクトがその revision のときだけ実行する
    /// (違えば何も変えずにエラー)。
    /// `gesture` は、つまみを動かしているあいだの編集に付ける合言葉。同じ合言葉で続けた、同じものの値の書き換えは、
    /// Undo の履歴で 1 段にまとまる (`aoto_core::Session::dispatch_with`)。編集にだけ付けられる。
    Dispatch {
        command: Command,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        expected_revision: Option<Revision>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        gesture: Option<String>,
    },
    /// 編集コマンドの並びを、1 つのまとまりとして実行する (`aoto_core::Session::transact`)。
    /// すべて通ったときだけ確定し、Undo の履歴は 1 段、revision は 1 だけ進む。1 つでも通らなければ、何も変わらない。
    /// 並べられるのは編集だけ (Undo / Redo と再生のコマンドは入れられない)。
    /// `expected_revision` と `gesture` は `dispatch` と同じ。
    Batch {
        commands: Vec<Command>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        expected_revision: Option<Revision>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        gesture: Option<String>,
    },
    /// 空のプロジェクトにする (保存していない変更は捨てる)
    New,
    /// プロジェクトファイルを開く (保存していない変更は捨てる)。再生は止まった状態で開く
    Open { path: PathBuf },
    /// プロジェクトファイルに保存する。`path` がなければ、いま開いているファイルに上書きする
    Save { path: Option<PathBuf> },
}

/// [`Request`] が何を変えるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestClass {
    /// 読むだけ。何も変えない。
    Read,
    /// プロジェクト (編集) か再生の状態を変える [`Command`]。
    Command(CommandClass),
    /// 文書そのものの操作 (新規・開く・保存)。プロジェクトファイルに対しては実行できず、起動中のアプリが要る。
    Document,
}

impl Request {
    /// この依頼の分類。
    #[must_use]
    #[deny(
        clippy::wildcard_enum_match_arm,
        clippy::match_wildcard_for_single_variants,
        reason = "variant を足したら、ここで分類を選ぶ (「それ以外」の腕を書かない)"
    )]
    pub fn class(&self) -> RequestClass {
        match self {
            Self::Show => RequestClass::Read,
            Self::Dispatch { command, .. } => RequestClass::Command(command.class()),
            // バッチに入るのは編集だけ (ほかのコマンドが入っていれば、実行のときに断られる)。
            Self::Batch { .. } => RequestClass::Command(CommandClass::Edit),
            Self::New | Self::Open { .. } | Self::Save { .. } => RequestClass::Document,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Ok(Answer),
    Error(Failure),
}

/// 通ったリクエストへの答え。JSON では、[`ProjectView`] の項目と同じ階層に `path` が並ぶ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// プロジェクトと、その revision、再生の状態。
    #[serde(flatten)]
    pub view: ProjectView,
    /// アプリが開いているファイル。まだ保存していなければ null。
    /// CLI は、書き出し先がこのファイルでないことを確かめるのに使う (`aoto --live render`)。
    pub path: Option<PathBuf>,
}

/// リクエストが通らなかった理由。`kind` で見分ける (`{"error":{"kind":"busy"}}`)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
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
    /// 同時に開ける接続の数を超えた。サーバーは接続を閉じる。
    #[error("the app is serving too many connections; try again")]
    Busy,
    /// アプリがリクエストを断った (存在しないトラック、読めないファイルなど)。状態は変わっていない。
    #[error("{message}")]
    Rejected { message: String },
}

/// サーバーが 1 つの接続・1 つのリクエストに使う資源の上限。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// リクエスト 1 行のバイト数 (改行は数えない)。
    pub max_request_bytes: usize,
    /// 同時に開いておく接続の数。接続ごとのスレッドの数でもある。
    pub max_connections: usize,
    /// 1 つの接続で答えるリクエストの数。答え終えたら閉じる。
    pub max_requests_per_connection: usize,
    /// 接続してから (または前の応答から) 次の 1 行がそろうまでの時間。
    pub request_timeout: Duration,
    /// 応答 1 つを書き終えるまでの時間。
    pub write_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            // 4096 ノートのクリップを 1 度に作るバッチ (400 KiB ほど) が 1 行に収まる大きさ。
            max_request_bytes: 1024 * 1024,
            max_connections: 16,
            max_requests_per_connection: 64,
            request_timeout: Duration::from_secs(2),
            write_timeout: Duration::from_secs(2),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("another aoto is already listening on {}", path.display())]
    AlreadyRunning { path: PathBuf },
    #[error("cannot listen on {}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
}

/// サーバーのスレッドが panic で終わっていた。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the ipc server thread panicked")]
pub struct ServerPanicked;

#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// アプリが待ち受けていない。
    #[error("cannot connect: {0}")]
    Connect(#[source] io::Error),
    /// 送受信の失敗。時間切れもここ。
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("the app closed the connection without answering")]
    NoResponse,
    #[error("cannot read the response: {0}")]
    BadResponse(#[from] serde_json::Error),
}

/// アプリと CLI が交わす JSON ([`Request`] / [`Response`] と、その中の型) の形の版。
///
/// 既定のソケットの名前に入る ([`default_socket_name`])。版の違う CLI とアプリは互いを見つけられないので、
/// 読めない応答が返るのは、依頼が実行されたあとではなく、何も変わる前になる。
///
/// 形を変えたら 1 上げる。上げ忘れると `tests/protocol.rs` が落ちる。
pub const PROTOCOL_VERSION: u32 = 3;

/// 版 `version` のアプリが、既定で待ち受けるソケットの名前。版が違えば名前も違う。
/// 版 1 (この数ができる前) の名前は `aoto.sock`。
#[must_use]
pub fn default_socket_name(version: u32) -> String {
    format!("aoto-v{version}.sock")
}

/// `AOTO_SOCKET` がないときのソケットの場所 (一時フォルダの [`default_socket_name`])。
#[must_use]
pub fn default_socket_path() -> PathBuf {
    std::env::temp_dir().join(default_socket_name(PROTOCOL_VERSION))
}

/// ソケットの場所。`AOTO_SOCKET` で上書きできる (そのときは、版が合っているかを確かめない)。
#[must_use]
pub fn socket_path() -> PathBuf {
    std::env::var_os("AOTO_SOCKET").map_or_else(default_socket_path, PathBuf::from)
}

/// リクエストを 1 つ送り、応答を待つ。
///
/// # Errors
///
/// アプリが待ち受けていないとき、時間内に応答がないとき、応答が読めないとき。
pub fn send(path: &Path, request: &Request) -> Result<Response, SendError> {
    let stream = UnixStream::connect(path).map_err(SendError::Connect)?;
    // 相手がすでに閉じた接続では、待ち時間の設定を OS が断る (macOS)。
    // その接続の読み書きは待たずに戻るので、設定できなくても待ち続けることはない。
    let _ = stream.set_read_timeout(Some(CLIENT_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CLIENT_TIMEOUT));
    let mut text = serde_json::to_string(request)?;
    text.push('\n');
    // サーバーが先に断って閉じる (busy など) と、書き込みは失敗するが、断りの応答は届いている。
    // 書けなくても応答を読み、応答がなかったときにだけ書き込みの失敗を返す。
    let written = (&stream).write_all(text.as_bytes());
    let mut line = String::new();
    match (written, BufReader::new(&stream).read_line(&mut line)) {
        (_, Ok(read)) if read > 0 => Ok(serde_json::from_str(&line)?),
        (Err(e), _) | (Ok(()), Err(e)) => Err(e.into()),
        (Ok(()), Ok(_)) => Err(SendError::NoResponse),
    }
}

/// 画面が描くのに必要なものすべて。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct View {
    pub project: Project,
    /// `project` の revision。成功した編集 1 つごとに増える (`aoto_core::Session::revision`)。
    /// 再生 (起動・停止) では増えない。そちらは `runtime.revision` が数える。
    pub revision: Revision,
    /// 何が鳴っているか。2 つの表示のどちらが新しいかは、`revision` が大きいほう、同じなら `runtime.revision` が大きいほう。
    pub runtime: Runtime,
    /// 開いているファイル。まだ保存していなければ null。
    pub path: Option<String>,
    /// 保存していない変更があるか。再生 (起動・停止) では変わらない。
    pub dirty: bool,
}

/// CLI など、画面の外から来た操作をフロントエンドに知らせるイベント。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ExternalChange {
    pub view: View,
    pub request: Request,
}
