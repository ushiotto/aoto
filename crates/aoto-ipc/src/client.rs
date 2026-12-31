//! 依頼を送る側。ソケットの場所を決め、版を交わし、答えを待つ。送り直しの決まりは、クレートの説明にある。

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::version;
use crate::{
    Envelope, Failure, Greeting, Hello, InstanceId, Request, Response, PROTOCOL_MADE,
    PROTOCOL_VERSION,
};

/// クライアントが、1 度の読み書きを待つ時間。版を交わす 1 行は、全体でこの時間まで。
const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);

/// クライアントが、版を交わす 1 行への答えとして読む長さの上限。これより長い 1 行は、版の答えではない。
const GREETING_BYTES: usize = 4096;

#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// アプリが待ち受けていない。
    #[error("cannot connect: {0}")]
    Connect(#[source] io::Error),
    /// 送受信の失敗。時間切れもここ。
    #[error(transparent)]
    Io(#[from] io::Error),
    /// 応答の 1 行がそろう前に、アプリが接続を閉じた (1 バイトも来なかったときも、行の途中で切れたときも)。
    #[error("the app closed the connection before its response was complete")]
    NoResponse,
    #[error("cannot read the response: {0}")]
    BadResponse(#[from] serde_json::Error),
    /// 版を交わす 1 行に、アプリが版で答えなかった (版を交わさない古いアプリ)。依頼は送っていない。
    #[error(
        "the app did not answer the handshake: it is older than this aoto command line \
         (IPC protocol {}). Nothing was sent. Update the app, or use the aoto that came with it",
        version::written(PROTOCOL_VERSION)
    )]
    NoHandshake,
}

/// 版 `version` のアプリが、既定で待ち受けるソケットの名前。版が違えば名前も違う。
/// 版 1 (この数ができる前) の名前は `aoto.sock`。
#[must_use]
pub fn default_socket_name(version: u32) -> String {
    format!("aoto-v{}.sock", version::written(version))
}

/// `AOTO_SOCKET` がないときのソケットの場所 (一時フォルダの [`default_socket_name`])。
#[must_use]
pub fn default_socket_path() -> PathBuf {
    #[expect(
        clippy::disallowed_methods,
        reason = "テストではなく製品の場所: 利用者ごとの一時フォルダに、アプリの待ち受けを置く"
    )]
    let folder = std::env::temp_dir();
    folder.join(default_socket_name(PROTOCOL_VERSION))
}

/// ソケットの場所。`AOTO_SOCKET` で上書きできる (版は、どの場所でも接続の最初に確かめる)。
#[must_use]
pub fn socket_path() -> PathBuf {
    std::env::var_os("AOTO_SOCKET").map_or_else(default_socket_path, PathBuf::from)
}

/// 依頼を 1 つ実行してもらう。
///
/// 実行されうるのは、最初に送った 1 通だけ。その応答がそろう前に接続が切れたら:
///
/// - 読むだけの依頼は、もう 1 度送る (何も変えないので、何度読んでもよい)。
/// - 何かを変える依頼は、同じ `id` に送り直しの印 ([`Envelope::retry`]) を付けて、もう 1 度だけ尋ねる。
///   アプリは印の付いた依頼を実行しないので、返ってくるのは、最初の 1 通の応答か、「結果は分からない」。
///   つなぎ直した相手が、最初の 1 通を送った待ち受けと同じ名前 ([`Hello::instance`]) を名乗らなければ、送り直しは送らない。
///
/// 最初の 1 通がどうなったか分からないときは、`Ok(Response::Error(Failure::OutcomeUnknown { .. }))` を返す
/// (つなぎ直せない、別の待ち受けだった、混んでいて断られた、アプリがその `id` を覚えていない、のどれでも)。
///
/// 版を交わしている途中で切れたときは、まだ依頼を送っていないので、1 度だけつなぎ直す。
///
/// # Errors
///
/// 依頼を送る前に失敗したとき ([`send`] と同じ)、応答が JSON として読めないとき。
pub fn call(path: &Path, request: &Request) -> Result<Response, SendError> {
    let mut envelope = Envelope::new(request.clone());
    let greeted = match Connection::greet(path, CLIENT_TIMEOUT) {
        Err(SendError::Io(_) | SendError::NoResponse) => Connection::greet(path, CLIENT_TIMEOUT),
        greeted => greeted,
    };
    let mut first = match greeted? {
        Ok(connection) => connection,
        Err(refusal) => return Ok(refusal),
    };
    let lost = match first.exchange(&envelope) {
        Err(lost @ (SendError::Io(_) | SendError::NoResponse)) => lost,
        answered => return answered,
    };
    if envelope.id.is_none() {
        return send(path, &envelope);
    }
    let unknown = |message: String| Ok(Response::Error(Failure::OutcomeUnknown { message }));
    let mut second = match Connection::greet(path, CLIENT_TIMEOUT) {
        Ok(Ok(connection)) => connection,
        Ok(Err(Response::Error(refusal))) => {
            return unknown(format!(
                "the connection broke ({lost}), and the app refused the connection made to ask again ({refusal})"
            ))
        }
        Ok(Err(Response::Ok(_))) => {
            return unknown(format!(
                "the connection broke ({lost}), and what answered afterwards did not answer the handshake"
            ))
        }
        Err(error) => {
            return unknown(format!(
                "the connection broke ({lost}), and the app could not be reached again ({error})"
            ))
        }
    };
    match (first.instance, second.instance) {
        (Some(before), Some(now)) if before == now => {}
        _ => {
            return unknown(format!(
                "the connection broke ({lost}), and the app that answers now is not the one the request was sent to \
                 (it was restarted, or another app listens at the same place), so it was not asked"
            ))
        }
    }
    envelope.retry = true;
    match second.exchange(&envelope) {
        Ok(Response::Error(failure)) if !failure.tells_about_the_first_attempt() => unknown(
            format!("the connection broke ({lost}), and asking again was refused ({failure})"),
        ),
        Ok(response) => Ok(response),
        Err(error) => unknown(format!(
            "the connection broke ({lost}), and asking again failed too ({error})"
        )),
    }
}

/// 接続して版を交わし、封筒を 1 つ送って、応答を待つ。送り直しはしない ([`call`] がする)。
///
/// 版が合わなければ、封筒は送らずに [`Failure::ProtocolMismatch`] を返す。
///
/// # Errors
///
/// アプリが待ち受けていないとき、時間内に応答がないとき、応答の 1 行がそろう前に接続が切れたとき
/// ([`SendError::NoResponse`])、そろった 1 行が読めないとき ([`SendError::BadResponse`])、アプリが版を交わさないとき。
pub fn send(path: &Path, envelope: &Envelope) -> Result<Response, SendError> {
    match Connection::greet(path, CLIENT_TIMEOUT)? {
        Ok(mut connection) => connection.exchange(envelope),
        Err(refusal) => Ok(refusal),
    }
}

/// 版を交わし終えた接続。
pub(crate) struct Connection {
    lines: Lines,
    /// 相手の待ち受けの名前。
    instance: Option<InstanceId>,
}

impl Connection {
    /// 接続して、版を交わす。断られたら (版が合わない、混んでいる)、その断りを `Ok(Err(..))` で返す。
    /// どの場合も、依頼は送っていない。
    /// 版の答えは、全体で `limit` まで待つ。
    pub(crate) fn greet(path: &Path, limit: Duration) -> Result<Result<Self, Response>, SendError> {
        let stream = UnixStream::connect(path).map_err(SendError::Connect)?;
        // 相手がすでに閉じた接続では、待ち時間の設定を OS が断る (macOS)。
        // その接続の読み書きは待たずに戻るので、設定できなくても待ち続けることはない。
        let _ = stream.set_write_timeout(Some(limit));
        let mut lines = Lines::new(stream);
        let hello = Greeting::Hello(Hello::ours(None));
        // 版の答えは短い 1 行。長さと、全体の時間を限る (細かく送られても、待つ時間は延びない)。
        let deadline = Instant::now().checked_add(limit);
        let line = match lines.exchange(&hello, GREETING_BYTES, deadline)? {
            Received::Line(line) => line,
            Received::TooLong => return Err(SendError::NoHandshake),
        };
        match serde_json::from_slice(&line) {
            Ok(Greeting::Hello(hello)) if hello.protocol == PROTOCOL_VERSION => Ok(Ok(Self {
                lines,
                instance: hello.instance,
            })),
            Ok(Greeting::Hello(hello)) => Ok(Err(Response::Error(Failure::ProtocolMismatch {
                server: hello.protocol,
                client: Some(PROTOCOL_VERSION),
                server_made: hello.made,
                client_made: PROTOCOL_MADE,
            }))),
            // 版を交わさないアプリは、最初の 1 行を依頼として読もうとして、こう答える。
            Ok(Greeting::Error(Failure::BadRequest { .. })) | Err(_) => Err(SendError::NoHandshake),
            Ok(Greeting::Error(failure)) => Ok(Err(Response::Error(failure))),
        }
    }

    /// 封筒を 1 つ送って、応答の 1 行を待つ。
    fn exchange(&mut self, envelope: &Envelope) -> Result<Response, SendError> {
        match self.lines.exchange(envelope, usize::MAX, None)? {
            Received::Line(line) => Ok(serde_json::from_slice(&line)?),
            // 長さを限っていない。
            Received::TooLong => Err(SendError::NoResponse),
        }
    }
}

/// 読めたもの。
#[derive(Debug, PartialEq, Eq)]
enum Received {
    /// 改行までの 1 行 (改行は含まない)。
    Line(Vec<u8>),
    /// 上限を超えても改行が来ない。
    TooLong,
}

/// 1 行ずつ読み書きする、クライアントの側の接続。
struct Lines {
    stream: UnixStream,
    /// 読んだが、まだ行として返していないバイト。
    buffer: Vec<u8>,
}

impl Lines {
    fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
        }
    }

    /// 1 行書いて、1 行読む。
    fn exchange(
        &mut self,
        message: &impl Serialize,
        max: usize,
        deadline: Option<Instant>,
    ) -> Result<Received, SendError> {
        let mut text = serde_json::to_vec(message)?;
        text.push(b'\n');
        // サーバーが先に断って閉じる (busy など) と、書き込みは失敗するが、断りの応答は届いている。
        // 書けなくても応答を読み、応答がなかったときにだけ書き込みの失敗を返す。
        let written = self.stream.write_all(&text);
        match (written, self.read_line(max, deadline)) {
            (_, Ok(Some(received))) => Ok(received),
            (Err(e), _) | (Ok(()), Err(e)) => Err(e.into()),
            (Ok(()), Ok(None)) => Err(SendError::NoResponse),
        }
    }

    /// 改行までの 1 行を読む。改行が来る前に相手が閉じたら `None` (途中まで届いていても: 途中で切れた 1 行は、応答ではない)。
    /// `max` バイトを超えても改行が来なければ、そこで読むのをやめる。`deadline` があれば、全体でその時刻まで。
    /// なければ、1 度の読み込みごとに [`CLIENT_TIMEOUT`] まで。
    fn read_line(&mut self, max: usize, deadline: Option<Instant>) -> io::Result<Option<Received>> {
        let mut chunk = [0_u8; 4096];
        let mut searched = 0;
        loop {
            let fresh = self.buffer.get(searched..).unwrap_or_default();
            if let Some(offset) = fresh.iter().position(|byte| *byte == b'\n') {
                let end = searched.saturating_add(offset);
                if end > max {
                    return Ok(Some(Received::TooLong));
                }
                let rest = self.buffer.split_off(end.saturating_add(1));
                let mut line = std::mem::replace(&mut self.buffer, rest);
                line.truncate(end);
                return Ok(Some(Received::Line(line)));
            }
            searched = self.buffer.len();
            if searched > max {
                return Ok(Some(Received::TooLong));
            }
            let timeout = match deadline {
                None => CLIENT_TIMEOUT,
                Some(deadline) => match deadline.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => left,
                    _ => return Err(io::ErrorKind::TimedOut.into()),
                },
            };
            // 設定できないのは相手が閉じたときだけで、そのときは読み込みが待たずに戻る。
            let _ = self.stream.set_read_timeout(Some(timeout));
            // 上限を 1 バイト超えるところまでしか読まない。
            let room = max.saturating_sub(searched).saturating_add(1);
            let want = chunk.get_mut(..room.min(4096)).unwrap_or_default();
            match self.stream.read(want) {
                Ok(0) => return Ok(None),
                Ok(read) => self
                    .buffer
                    .extend_from_slice(want.get(..read).unwrap_or_default()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn pair() -> (Lines, UnixStream) {
        let (ours, theirs) = UnixStream::pair().expect("pair");
        (Lines::new(ours), theirs)
    }

    #[test]
    fn lines_come_one_by_one_and_a_line_cut_short_is_not_a_line() {
        let (mut lines, mut app) = pair();
        app.write_all(b"one\ntwo\n\nthr").expect("write");
        let line = |text: &[u8]| Some(Received::Line(text.to_vec()));
        assert_eq!(lines.read_line(100, None).expect("read"), line(b"one"));
        assert_eq!(lines.read_line(100, None).expect("read"), line(b"two"));
        assert_eq!(lines.read_line(100, None).expect("read"), line(b""));
        // レビュー (#84): 行の途中で相手が閉じたものを、1 行として読んでいた。
        drop(app);
        assert_eq!(lines.read_line(100, None).expect("read"), None);
        let (mut lines, app) = pair();
        drop(app);
        assert_eq!(lines.read_line(100, None).expect("read"), None);
    }

    /// レビュー (#84): 版の答えを、長さの上限なしに読んでいた。
    #[test]
    fn a_line_longer_than_the_limit_is_given_up_without_reading_the_rest() {
        let (mut lines, mut app) = pair();
        let writer = thread::spawn(move || {
            // 読まれなくなったら、書き込みは止まるか失敗する。
            let _ = app.set_write_timeout(Some(Duration::from_millis(200)));
            let mut written = 0_usize;
            while written < 64 * 1024 * 1024 && app.write_all(&[b'x'; 4096]).is_ok() {
                written += 4096;
            }
            written
        });
        assert_eq!(
            lines.read_line(GREETING_BYTES, None).expect("read"),
            Some(Received::TooLong)
        );
        assert!(
            lines.buffer.len() <= GREETING_BYTES + 1,
            "{}",
            lines.buffer.len()
        );
        assert!(writer.join().expect("writer") < 64 * 1024 * 1024);
        // ちょうど上限の 1 行は読める。1 バイト長ければ、改行が届いていても読まない。
        for (len, fits) in [(8, true), (9, false)] {
            let (mut lines, mut app) = pair();
            app.write_all(&[&vec![b'x'; len][..], b"\n"].concat())
                .expect("write");
            let read = lines.read_line(8, None).expect("read");
            assert_eq!(matches!(read, Some(Received::Line(_))), fits, "{len}");
        }
    }

    /// レビュー (#84): 待つ時間は 1 度の読み込みごとだったので、細かく送り続ける相手を、いつまでも待った。
    #[test]
    fn trickled_bytes_do_not_extend_the_total_deadline() {
        let (mut lines, mut app) = pair();
        let writer = thread::spawn(move || {
            // 100 ms ごとに 1 バイト。改行は送らない。
            while app.write_all(b"x").is_ok() {
                thread::sleep(Duration::from_millis(100));
            }
        });
        let started = Instant::now();
        let deadline = started.checked_add(Duration::from_millis(450));
        let error = lines
            .read_line(GREETING_BYTES, deadline)
            .expect_err("期限を過ぎても読み続けた");
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ),
            "{error}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert!(lines.buffer.len() >= 2, "細かく届いていたはず");
        drop(lines);
        writer.join().expect("writer");
    }
}
