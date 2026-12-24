//! 起動中のアプリと CLI をつなぐ Unix ドメインソケット。1 行 1 JSON で話す。
//!
//! 1 つの接続は、こう進む。
//!
//! 1. **版を交わす。** クライアントの最初の 1 行は [`Greeting::Hello`] (`{"hello":{"protocol":4}}`)。
//!    サーバーは、自分の版 ([`PROTOCOL_VERSION`]) と同じなら同じ形の 1 行で答え、違えば
//!    [`Failure::ProtocolMismatch`] を返して閉じる。最初の 1 行が版でなければ (版を交わさない古いクライアント)、
//!    それも同じ断りになる。ここまで、依頼は 1 つも読まれない。
//! 2. **依頼。** 1 行に [`Envelope`] (`{"id":"…","request":{…}}`) を 1 つ。応答は [`Response`] が 1 行。
//!    何かを変える依頼には `id` が要る。サーバーは答え終えた `id` と応答を覚えていて、同じ `id` がもう 1 度来たら、
//!    実行せずに前の応答を返す (応答を受け取る前に接続が切れても、送り直せば 2 度は実行されない。[`call`])。
//!
//! サーバーが使う資源には、すべて上限がある ([`Limits`])。
//!
//! - 1 行の長さ: 上限を超えた分は読まずに [`Failure::LineTooLong`] を返して閉じる。
//! - 同時に開いている接続の数: 超えた接続には [`Failure::Busy`] を返して閉じる。
//! - 受け取りかけの行に使うメモリの合計: 足りなくなった接続には [`Failure::Busy`] を返して閉じる。
//! - 1 つの接続の寿命: リクエストの数と、1 行がそろうまで・応答を書き終えるまでの時間に上限がある。
//! - 覚えておく `id` の数と、応答のバイト数。
//!
//! 接続ごとに読み書きのスレッドを持つので、黙っている接続がほかの接続を待たせることはない。
//! 依頼を読み解いてハンドラーを呼ぶのは 1 本のスレッドだけで、リクエストは届いた順に 1 つずつ渡る。

mod identity;
mod recorded;
mod server;
#[cfg(feature = "proptest")]
pub mod strategies;

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aoto_core::{Command, CommandClass, Project, ProjectView, Revision, Runtime};
use serde::{Deserialize, Serialize};

pub use identity::{DocumentId, InvalidDocumentId, InvalidRequestId, RequestId};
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
    /// `expected` (`expected_document` / `expected_revision`) があれば、アプリが開いている文書と、その revision が
    /// それと同じときだけ実行する (違えば何も変えずにエラー。[`Expected`])。
    /// `gesture` は、つまみを動かしているあいだの編集に付ける合言葉。同じ合言葉で続けた、同じものの値の書き換えは、
    /// Undo の履歴で 1 段にまとまる (`aoto_core::Session::dispatch_with`)。編集にだけ付けられる。
    Dispatch {
        command: Command,
        #[serde(flatten)]
        expected: Expected,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        gesture: Option<String>,
    },
    /// 編集コマンドの並びを、1 つのまとまりとして実行する (`aoto_core::Session::transact`)。
    /// すべて通ったときだけ確定し、Undo の履歴は 1 段、revision は 1 だけ進む。1 つでも通らなければ、何も変わらない。
    /// 並べられるのは編集だけ (Undo / Redo と再生のコマンドは入れられない)。
    /// `expected` と `gesture` は `dispatch` と同じ。
    Batch {
        commands: Vec<Command>,
        #[serde(flatten)]
        expected: Expected,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        gesture: Option<String>,
    },
    /// 空のプロジェクトにする (保存していない変更は捨てる)。
    /// `expected` があれば、捨てることになる文書が、見ていたものと同じときだけ実行する。
    New {
        #[serde(flatten)]
        expected: Expected,
    },
    /// プロジェクトファイルを開く (保存していない変更は捨てる)。再生は止まった状態で開く。
    /// `expected` は `new` と同じ。
    Open {
        path: PathBuf,
        #[serde(flatten)]
        expected: Expected,
    },
    /// プロジェクトファイルに保存する。`path` がなければ、いま開いているファイルに上書きする。
    /// `expected` があれば、保存することになる文書が、見ていたものと同じときだけ実行する。
    Save {
        path: Option<PathBuf>,
        #[serde(flatten)]
        expected: Expected,
    },
}

/// 依頼が前提にする、文書とその revision。どちらも、見たもの (`show` や前の応答の `document` / `revision`) を
/// そのまま添える。添えたものがいまと違えば、依頼は何も変えずに断られる ([`Failure::Stale`])。
///
/// revision だけでは足りない: 文書 A の revision 0 を見たあとに「新規」が挟まると、別の文書 B も revision 0 から始まる。
/// 文書も添えれば、見ていない文書に編集を当てることも、見ていない文書を「新規」「開く」で捨てることもない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Expected {
    /// この文書のときだけ。JSON では `expected_document`。
    #[serde(
        default,
        rename = "expected_document",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub document: Option<DocumentId>,
    /// プロジェクトがこの revision のときだけ。JSON では `expected_revision`。
    #[serde(
        default,
        rename = "expected_revision",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub revision: Option<Revision>,
}

impl Expected {
    /// 前提なし。
    pub const NOTHING: Self = Self {
        document: None,
        revision: None,
    };

    /// revision だけを前提にする。
    #[must_use]
    pub fn revision(revision: Revision) -> Self {
        Self {
            document: None,
            revision: Some(revision),
        }
    }

    /// 文書と revision の両方を前提にする (見た表示の `document` と `revision`)。
    #[must_use]
    pub fn seen(document: DocumentId, revision: Revision) -> Self {
        Self {
            document: Some(document),
            revision: Some(revision),
        }
    }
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
            Self::New { .. } | Self::Open { .. } | Self::Save { .. } => RequestClass::Document,
        }
    }
}

/// 接続の最初に交わす 1 行。クライアントが先に [`Greeting::Hello`] を送り、サーバーが同じ形で答える。
/// 版が合わないときのサーバーの答えは [`Greeting::Error`] ([`Failure::ProtocolMismatch`])。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Greeting {
    Hello(Hello),
    Error(Failure),
}

/// 自分が話す版。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// [`PROTOCOL_VERSION`]。
    pub protocol: u32,
}

/// 依頼 1 つを包む封筒。依頼そのもの ([`Request`]) の外側に、送り直しを見分けるための `id` を持つ。
///
/// 何かを変える依頼 ([`Request::class`] が [`RequestClass::Read`] でないもの) には `id` が要る
/// (なければ、実行せずに [`Failure::BadRequest`])。読むだけの依頼には要らない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<RequestId>,
    pub request: Request,
}

impl Envelope {
    /// `request` を包む。何かを変える依頼には、新しい `id` を付ける。
    #[must_use]
    pub fn new(request: Request) -> Self {
        let id = (request.class() != RequestClass::Read).then(RequestId::fresh);
        Self { id, request }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Ok(Answer),
    Error(Failure),
}

/// 通ったリクエストへの答え。JSON では、[`ProjectView`] の項目と同じ階層に、ほかの項目が並ぶ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// プロジェクトと、その revision、再生の状態。
    #[serde(flatten)]
    pub view: ProjectView,
    /// アプリが開いているファイル。まだ保存していなければ null。
    /// CLI は、書き出し先がこのファイルでないことを確かめるのに使う (`aoto --live render`)。
    pub path: Option<PathBuf>,
    /// どの文書か ([`View::document`])。
    pub document: DocumentId,
    /// アプリの状態の通し番号 ([`View::sequence`])。
    pub sequence: u64,
}

/// CLI が `show` とコマンドの結果として書き出すもの。プロジェクトと revision、再生の状態に、文書の名前が並ぶ。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub view: ProjectView,
    /// どの文書か。`--expected-document` に書ける。
    pub document: DocumentId,
    /// 起動中のアプリの、状態の通し番号 ([`View::sequence`])。プロジェクトファイルにはない。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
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
    /// 同時に開ける接続の数か、受け取りかけの行に使えるメモリを超えた。サーバーは接続を閉じる。
    #[error("the app is busy with other connections; try again")]
    Busy,
    /// アプリがリクエストを断った (存在しないトラック、読めないファイルなど)。状態は変わっていない。
    #[error("{message}")]
    Rejected { message: String },
    /// 依頼が前提にした文書か revision ([`Expected`]) が、いまと違う。状態は変わっていない。
    #[error("{message}")]
    Stale { message: String },
    /// 版が合わない。`client` は、クライアントが名乗った版 (版を交わさずに依頼を送ってきたら null)。
    /// サーバーは、依頼を 1 つも読まずに接続を閉じる。
    #[error("{}", mismatch(*.server, *.client))]
    ProtocolMismatch { server: u32, client: Option<u32> },
    /// 同じ `id` の依頼は、もう実行してある (`succeeded` は、通ったかどうか)。応答は、覚えておく量の上限
    /// ([`Limits::max_recorded_bytes`]) を超えたので残っていない。送り直しは実行されていない。
    #[error(
        "this request was already carried out ({}), but its response is no longer kept: \
         nothing was done again. Read the current state with show",
        if *.succeeded { "it succeeded" } else { "it failed and changed nothing" }
    )]
    AlreadyDone { succeeded: bool },
}

/// 版が合わないときの文。どちらが古いかを言う。
fn mismatch(server: u32, client: Option<u32>) -> String {
    let Some(client) = client else {
        return format!(
            "the app speaks IPC protocol {server} and expects a handshake before any request: \
             the client is older than the app (nothing was carried out). \
             Use the aoto command line that came with the running app"
        );
    };
    let older = if client < server {
        "the aoto command line is older than the app: use the one that came with the running app"
    } else {
        "the app is older than the aoto command line: update the app, or use the aoto that came with it"
    };
    format!(
        "the app speaks IPC protocol {server}, the aoto command line speaks {client} \
         (nothing was carried out). {older}"
    )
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
    /// 受け取りかけの行のために、接続 1 つがいつでも使えるバイト数。これより短い行は、ほかの接続に関係なく受け取れる。
    pub reserved_bytes_per_connection: usize,
    /// それを超える分として、すべての接続が分け合うバイト数。足りなければ [`Failure::Busy`] で断る。
    /// 受け取りかけの行に使うメモリは、合わせて
    /// `max_connections * reserved_bytes_per_connection + shared_request_bytes` を超えない。
    /// 上限いっぱいの 1 行を受け取るには、`reserved_bytes_per_connection + shared_request_bytes` が
    /// `max_request_bytes + 1` 以上であること。
    pub shared_request_bytes: usize,
    /// 答え終えた依頼の `id` を覚えておく数。古いものから忘れる (忘れた `id` の送り直しは、新しい依頼として実行される)。
    pub max_recorded_requests: usize,
    /// 覚えておく応答の合計バイト数。超えたら、古い応答から捨てる (`id` は残り、送り直しには
    /// [`Failure::AlreadyDone`] と答える)。
    pub max_recorded_bytes: usize,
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
            reserved_bytes_per_connection: 64 * 1024,
            // 上限いっぱいの行を、同時に 4 つまで。
            shared_request_bytes: 4 * 1024 * 1024,
            max_recorded_requests: 1024,
            max_recorded_bytes: 4 * 1024 * 1024,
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
    /// 版を交わす 1 行に、アプリが版で答えなかった (版を交わさない古いアプリ)。依頼は送っていない。
    #[error(
        "the app did not answer the handshake: it is older than this aoto command line \
         (IPC protocol {PROTOCOL_VERSION}). Nothing was sent. Update the app, or use the aoto that came with it"
    )]
    NoHandshake,
}

/// アプリと CLI が交わす JSON ([`Greeting`] / [`Envelope`] / [`Response`] と、その中の型) の形の版。
///
/// 接続の最初に交わし、違えばサーバーが依頼を読まずに断る ([`Failure::ProtocolMismatch`])。
/// 既定のソケットの名前にも入る ([`default_socket_name`]) ので、版の違う CLI とアプリは、ふつうは互いを見つけない。
///
/// 形を変えたら 1 上げる。上げ忘れると `tests/protocol.rs` が落ちる。
pub const PROTOCOL_VERSION: u32 = 4;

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

/// ソケットの場所。`AOTO_SOCKET` で上書きできる (版は、どの場所でも接続の最初に確かめる)。
#[must_use]
pub fn socket_path() -> PathBuf {
    std::env::var_os("AOTO_SOCKET").map_or_else(default_socket_path, PathBuf::from)
}

/// 依頼を 1 つ実行してもらう。何かを変える依頼には `id` を付け、接続が途中で切れたら、同じ `id` で 1 度だけ送り直す
/// (アプリは同じ `id` を 2 度は実行しないので、応答を受け取り損ねた依頼が 2 度実行されることはない)。
///
/// # Errors
///
/// [`send`] と同じ。送り直しても届かなければ、2 度めの失敗を返す。
pub fn call(path: &Path, request: &Request) -> Result<Response, SendError> {
    let envelope = Envelope::new(request.clone());
    match send(path, &envelope) {
        Err(SendError::Io(_) | SendError::NoResponse) => send(path, &envelope),
        result => result,
    }
}

/// 接続して版を交わし、封筒を 1 つ送って、応答を待つ。送り直しはしない ([`call`] がする)。
///
/// 版が合わなければ、封筒は送らずに [`Failure::ProtocolMismatch`] を返す。
///
/// # Errors
///
/// アプリが待ち受けていないとき、時間内に応答がないとき、応答が読めないとき、アプリが版を交わさないとき。
pub fn send(path: &Path, envelope: &Envelope) -> Result<Response, SendError> {
    let stream = UnixStream::connect(path).map_err(SendError::Connect)?;
    // 相手がすでに閉じた接続では、待ち時間の設定を OS が断る (macOS)。
    // その接続の読み書きは待たずに戻るので、設定できなくても待ち続けることはない。
    let _ = stream.set_read_timeout(Some(CLIENT_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CLIENT_TIMEOUT));
    let mut reader = BufReader::new(&stream);

    let hello = Greeting::Hello(Hello {
        protocol: PROTOCOL_VERSION,
    });
    match serde_json::from_str(&exchange(&stream, &mut reader, &hello)?) {
        Ok(Greeting::Hello(hello)) if hello.protocol == PROTOCOL_VERSION => {}
        Ok(Greeting::Hello(hello)) => {
            return Ok(Response::Error(Failure::ProtocolMismatch {
                server: hello.protocol,
                client: Some(PROTOCOL_VERSION),
            }))
        }
        // 版を交わさないアプリは、最初の 1 行を依頼として読もうとして、こう答える。
        Ok(Greeting::Error(Failure::BadRequest { .. })) | Err(_) => {
            return Err(SendError::NoHandshake)
        }
        Ok(Greeting::Error(failure)) => return Ok(Response::Error(failure)),
    }
    Ok(serde_json::from_str(&exchange(
        &stream,
        &mut reader,
        envelope,
    )?)?)
}

/// 1 行書いて、1 行読む。
fn exchange(
    stream: &UnixStream,
    reader: &mut BufReader<&UnixStream>,
    message: &impl Serialize,
) -> Result<String, SendError> {
    let mut text = serde_json::to_string(message)?;
    text.push('\n');
    // サーバーが先に断って閉じる (busy など) と、書き込みは失敗するが、断りの応答は届いている。
    // 書けなくても応答を読み、応答がなかったときにだけ書き込みの失敗を返す。
    let mut to = stream;
    let written = to.write_all(text.as_bytes());
    let mut line = String::new();
    match (written, reader.read_line(&mut line)) {
        (_, Ok(read)) if read > 0 => Ok(line),
        (Err(e), _) | (Ok(()), Err(e)) => Err(e.into()),
        (Ok(()), Ok(_)) => Err(SendError::NoResponse),
    }
}

/// 画面が描くのに必要なものすべて。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct View {
    /// どの文書か。アプリが別のプロジェクトに替わる (新規・開く) たびに変わる。依頼の前提に添えられる
    /// ([`Expected::document`])。
    pub document: DocumentId,
    /// アプリの状態の通し番号。何かを変えうる依頼 (編集・再生・新規・開く・保存) が通るたびに 1 増える。
    /// 読むだけの依頼と、通らなかった依頼では増えない。だから、同じ番号の表示は同じ中身で、
    /// 2 つの表示のどちらが新しいかは、この番号が大きいほう。文書が替わっても戻らない。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub sequence: u64,
    pub project: Project,
    /// `project` の revision。成功した編集 1 つごとに増える (`aoto_core::Session::revision`)。
    /// 再生 (起動・停止) では増えない。そちらは `runtime.revision` が数える。
    pub revision: Revision,
    /// 何が鳴っているか。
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
