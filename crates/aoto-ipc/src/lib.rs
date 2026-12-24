//! 起動中のアプリと CLI をつなぐ Unix ドメインソケット。
//! 1 行 1 JSON のリクエストに、1 行 1 JSON で答える。

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::Duration;

use aoto_core::{Command, Project, ProjectView, Revision, Runtime};
use serde::{Deserialize, Serialize};

const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);
/// 何も送ってこない接続に、サーバーが付き合う上限。
const IDLE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// 現在のプロジェクトを返す (状態は変えない)
    Show,
    /// コマンドを実行し、変更後のプロジェクトを返す。
    /// `expected_revision` があれば、アプリのプロジェクトがその revision のときだけ実行する
    /// (違えば何も変えずにエラー)。
    Dispatch {
        command: Command,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        expected_revision: Option<Revision>,
    },
    /// 空のプロジェクトにする (保存していない変更は捨てる)
    New,
    /// プロジェクトファイルを開く (保存していない変更は捨てる)。再生は止まった状態で開く
    Open { path: PathBuf },
    /// プロジェクトファイルに保存する。`path` がなければ、いま開いているファイルに上書きする
    Save { path: Option<PathBuf> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    /// プロジェクトと、その revision、再生の状態。
    Ok(ProjectView),
    Error(String),
}

/// 既定のソケットの場所。`AOTO_SOCKET` で上書きできる。
#[must_use]
pub fn socket_path() -> PathBuf {
    std::env::var_os("AOTO_SOCKET")
        .map_or_else(|| std::env::temp_dir().join("aoto.sock"), PathBuf::from)
}

/// `path` で待ち受け、リクエストを 1 つずつ `handler` に渡す。
///
/// # Errors
///
/// すでに別のアプリが同じ場所で待ち受けているとき、ソケットを作れないとき。
pub fn serve<F>(path: &Path, handler: F) -> io::Result<JoinHandle<()>>
where
    F: Fn(Request) -> Response + Send + 'static,
{
    if UnixStream::connect(path).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("another aoto is already listening on {}", path.display()),
        ));
    }
    // 前回の異常終了で残ったソケットファイルを片付ける。
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    Ok(std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // 1 つの接続の失敗でサーバーを止めない。
            let _ = handle_connection(stream, &handler);
        }
    }))
}

fn handle_connection<F>(stream: UnixStream, handler: &F) -> io::Result<()>
where
    F: Fn(Request) -> Response,
{
    stream.set_read_timeout(Some(IDLE_TIMEOUT))?;
    stream.set_write_timeout(Some(IDLE_TIMEOUT))?;
    let mut writer = stream.try_clone()?;
    for line in BufReader::new(stream).lines() {
        let line = line?;
        let response = match serde_json::from_str::<Request>(&line) {
            Ok(request) => handler(request),
            Err(e) => Response::Error(format!("bad request: {e}")),
        };
        let mut text = serde_json::to_string(&response)?;
        text.push('\n');
        writer.write_all(text.as_bytes())?;
    }
    Ok(())
}

/// リクエストを 1 つ送り、応答を待つ。
///
/// # Errors
///
/// アプリが待ち受けていないとき、時間内に応答がないとき、応答が読めないとき。
pub fn send(path: &Path, request: &Request) -> io::Result<Response> {
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(CLIENT_TIMEOUT))?;
    stream.set_write_timeout(Some(CLIENT_TIMEOUT))?;
    let mut text = serde_json::to_string(request)?;
    text.push('\n');
    (&stream).write_all(text.as_bytes())?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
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
