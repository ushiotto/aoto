//! 待ち受ける側。スレッドは 3 種類ある。
//!
//! - 受付 (1 本): 接続を受け取り、空きがあれば接続のスレッドを起こす。空きがなければ断る。
//! - 接続 (`Limits::max_connections` 本まで): 版を交わし、1 行読み、実行係に渡し、応答を書く。
//! - 実行係 (1 本): 行を依頼として読み解き、ハンドラーを呼ぶ。リクエストは届いた順に 1 つずつ。
//!   答え終えた依頼の `id` と応答を覚えていて、同じ `id` がもう 1 度来たら、その依頼を実行せずに前の応答を返す。
//!   送り直しの印 (`Envelope::retry`) の付いた依頼は、覚えていなくても実行しない (`answer`)。
//!
//! # 使うメモリ
//!
//! - 受け取りかけの行: 接続 1 つにつき、バッファが 1 つ。大きさは [`Room`] が数えていて、
//!   すべての接続を合わせて `max_connections * reserved_bytes_per_connection + shared_request_bytes` を超えない。
//! - 読み解いた依頼 ([`Envelope`]) と、ハンドラーが返した応答: 実行係が 1 つずつ扱うので、同時にあるのは 1 つ。
//! - 書きかけの応答: 接続 1 つにつき 1 つ。大きさはプロジェクトの大きさで決まる。
//! - 覚えている `id` と応答: `max_recorded_requests` 個と `max_recorded_bytes` バイトまで ([`Recorded`])。

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::value::RawValue;

use crate::recorded::{Known, Outcome, Recorded};
use crate::{
    Failure, Greeting, Hello, InstanceId, Limits, Request, RequestClass, RequestId, Response,
    ServeError, ServerPanicked, PROTOCOL_MADE, PROTOCOL_VERSION,
};

#[cfg(doc)]
use crate::Envelope;

/// 版を交わす 1 行の長さの上限。これより長い最初の 1 行は、版ではない。
const HELLO_BYTES: usize = 256;
/// 受け取りのバッファの、最初の大きさ。
const FIRST_CAPACITY: usize = 4096;

/// 受付のスレッドが止まったと知らせてくるまで、`Server::shutdown` が待つ時間。
const STOP_TIMEOUT: Duration = Duration::from_secs(1);

/// [`Server::drain`] が、開いている接続を数え直す間隔。
const DRAIN_POLL: Duration = Duration::from_millis(5);

/// 待ち受け中のサーバー。手放す (drop する) と止まる。
#[derive(Debug)]
pub struct Server {
    path: PathBuf,
    shared: Arc<Shared>,
    threads: Option<Threads>,
}

#[derive(Debug)]
struct Threads {
    acceptor: JoinHandle<()>,
    dispatcher: JoinHandle<()>,
}

#[derive(Debug)]
struct Shared {
    stopping: AtomicBool,
    /// 受付のスレッドが、もう接続を受け取らなくなったら `true`。
    stopped: Mutex<bool>,
    stopped_changed: Condvar,
    /// 開いている接続。長さは `Limits::max_connections` で、空きは `None`。
    connections: Mutex<Vec<Option<UnixStream>>>,
    /// 受け取りのバッファのうち、接続ごとの取り分を超えた分の合計 (`Limits::shared_request_bytes` まで)。
    borrowed_bytes: AtomicUsize,
    /// この待ち受けの名前。版を交わす 1 行で名乗る。覚えている `id` は、この名前のあいだだけのもの。
    instance: InstanceId,
}

/// ハンドラーの答え: 応答と、それを接続に書き終えたときにすること。
///
/// 応答だけでよければ、[`Response`] をそのまま返せばよい。
#[derive(Debug)]
pub struct Reply {
    response: Response,
    written: Written,
}

impl Reply {
    #[must_use]
    pub fn new(response: Response) -> Self {
        Self {
            response,
            written: Written(None),
        }
    }

    /// 応答を書き終えたら、`run` をちょうど 1 度呼ぶ (接続のスレッドから)。
    ///
    /// 渡すのは、最後のバイトまで渡し終えたか。渡し終えた応答は、そのあとこのプロセスが終わっても、相手に届く。
    /// `false` になるのは、相手がもういないときと、[`Limits::write_timeout`] を過ぎても読み切らないとき
    /// (クライアントは、途中で切れた 1 行を応答として扱わない。[`crate::call`])。
    ///
    /// 同じ `id` の送り直しに、覚えていた応答を返すときは、呼ばない (ハンドラーが呼ばれないため)。
    #[must_use]
    pub fn then(mut self, run: impl FnOnce(bool) + Send + 'static) -> Self {
        self.written = Written(Some(Box::new(run)));
        self
    }
}

impl From<Response> for Reply {
    fn from(response: Response) -> Self {
        Self::new(response)
    }
}

/// 応答を書き終えたときにすること ([`Reply::then`])。書かれないまま手放されたら、書けなかったと知らせる。
struct Written(Option<Box<dyn FnOnce(bool) + Send>>);

impl Written {
    fn tell(&mut self, complete: bool) {
        if let Some(run) = self.0.take() {
            run(complete);
        }
    }
}

impl Drop for Written {
    fn drop(&mut self) {
        self.tell(false);
    }
}

impl std::fmt::Debug for Written {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Written").field(&self.0.is_some()).finish()
    }
}

/// 実行係に渡す 1 件。
struct Job {
    /// 接続のバッファ。先頭の `end` バイトが、依頼の 1 行 (改行は含まない)。
    /// 写しを作らずに済むよう、バッファごと渡して、応答と一緒に返してもらう。
    bytes: Vec<u8>,
    end: usize,
    reply: SyncSender<Done>,
}

/// 実行係の答え。
struct Done {
    /// 応答の 1 行 (改行つき)。
    response: Arc<[u8]>,
    /// 書き終えたら知らせる。
    written: Written,
    /// 渡したバッファ。
    bytes: Vec<u8>,
}

/// 既定の上限 ([`Limits::default`]) で待ち受ける。
///
/// # Errors
///
/// [`serve_with`] と同じ。
pub fn serve<F, R>(path: &Path, handler: F) -> Result<Server, ServeError>
where
    F: Fn(Request) -> R + Send + 'static,
    R: Into<Reply>,
{
    serve_with(path, Limits::default(), handler)
}

/// `path` で待ち受け、リクエストを 1 つずつ `handler` に渡す。`handler` は、[`Response`] か [`Reply`] を返す。
///
/// # Errors
///
/// すでに別のアプリが同じ場所で待ち受けているとき、ソケットやスレッドを作れないとき。
pub fn serve_with<F, R>(path: &Path, limits: Limits, handler: F) -> Result<Server, ServeError>
where
    F: Fn(Request) -> R + Send + 'static,
    R: Into<Reply>,
{
    if UnixStream::connect(path).is_ok() {
        return Err(ServeError::AlreadyRunning {
            path: path.to_owned(),
        });
    }
    let io = |source| ServeError::Io {
        path: path.to_owned(),
        source,
    };
    // 前回の異常終了で残ったソケットファイルを片付ける。
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path).map_err(io)?;

    let shared = Arc::new(Shared {
        stopping: AtomicBool::new(false),
        stopped: Mutex::new(false),
        stopped_changed: Condvar::new(),
        connections: Mutex::new((0..limits.max_connections).map(|_| None).collect()),
        borrowed_bytes: AtomicUsize::new(0),
        instance: InstanceId::fresh(),
    });
    // 接続 1 つが同時に持つリクエストは 1 つなので、この長さで足りる (送る側は待たされない)。
    let (jobs, queue) = mpsc::sync_channel::<Job>(limits.max_connections);

    let dispatcher = thread::Builder::new()
        .name("aoto-ipc-dispatch".to_owned())
        .spawn(move || {
            let mut recorded =
                Recorded::new(limits.max_recorded_requests, limits.max_recorded_bytes);
            for job in queue {
                let line = job.bytes.get(..job.end).unwrap_or_default();
                let mut written = Written(None);
                let handler = |request| {
                    let reply: Reply = handler(request).into();
                    (reply.response, reply.written)
                };
                let response = answer(&handler, &mut recorded, line, &mut written);
                // 接続が先に閉じていたら、応答の行き先がないだけ (`written` は、書けなかったと知らせる)。
                let _ = job.reply.send(Done {
                    response,
                    written,
                    bytes: job.bytes,
                });
            }
        })
        .map_err(io)?;
    let acceptor = thread::Builder::new()
        .name("aoto-ipc-accept".to_owned())
        .spawn({
            let shared = Arc::clone(&shared);
            move || {
                accept_loop(&listener, limits, &shared, &jobs);
            }
        })
        .map_err(io)?;

    Ok(Server {
        path: path.to_owned(),
        shared,
        threads: Some(Threads {
            acceptor,
            dispatcher,
        }),
    })
}

impl Server {
    /// 受け取りのバッファのうち、接続ごとの取り分を超えて、分け合う分 (`Limits::shared_request_bytes`) から
    /// いま借りているバイト数。大きな行を受け取っている接続があるあいだだけ、0 より大きい。
    #[must_use]
    pub fn borrowed_request_bytes(&self) -> usize {
        self.shared.borrowed_bytes.load(Ordering::SeqCst)
    }

    /// 開いている接続がなくなるのを、`limit` まで待つ。なくなったら `true`。
    ///
    /// アプリを終える前に、ほかの接続 (終える依頼より前に実行した依頼の応答を、まだ書いているかもしれない) が
    /// 片づくのを待つためのもの。終える依頼そのものの応答は、[`Reply::then`] で待つ。ハンドラーの中 (実行係のスレッド) から
    /// 呼ぶと、自分の応答が書かれるのを待つことになるので、別のスレッドから呼ぶ。新しい接続は断らない。
    #[must_use]
    pub fn drain(&self, limit: Duration) -> bool {
        let deadline = Instant::now().checked_add(limit);
        loop {
            if self.shared.connections().iter().all(Option::is_none) {
                return true;
            }
            if deadline.is_none_or(|deadline| Instant::now() >= deadline) {
                return false;
            }
            thread::sleep(DRAIN_POLL);
        }
    }

    /// 新しい接続を断り、開いている接続を閉じ、実行中のリクエストが終わるのを待って止まる。
    ///
    /// # Errors
    ///
    /// サーバーのスレッドが panic で終わっていたとき。
    pub fn shutdown(mut self) -> Result<(), ServerPanicked> {
        self.stop()
    }

    fn stop(&mut self) -> Result<(), ServerPanicked> {
        let Some(threads) = self.threads.take() else {
            return Ok(());
        };
        self.shared.stopping.store(true, Ordering::SeqCst);
        // accept で待っている受付のスレッドを、自分で接続して起こす。
        let woke = UnixStream::connect(&self.path).is_ok();
        if !(woke && self.shared.wait_until_stopped()) {
            // ソケットファイルを消されたなどで起こせない。待つと止まるので、待たない。
            return Ok(());
        }
        let _ = std::fs::remove_file(&self.path);
        let acceptor = threads.acceptor.join();
        let dispatcher = threads.dispatcher.join();
        if acceptor.is_err() || dispatcher.is_err() {
            return Err(ServerPanicked);
        }
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

impl Shared {
    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    fn mark_stopped(&self) {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.stopped_changed.notify_all();
    }

    /// 受付のスレッドが止まるのを [`STOP_TIMEOUT`] まで待つ。止まったら `true`。
    fn wait_until_stopped(&self) -> bool {
        let stopped = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        let (stopped, _) = self
            .stopped_changed
            .wait_timeout_while(stopped, STOP_TIMEOUT, |stopped| !*stopped)
            .unwrap_or_else(PoisonError::into_inner);
        *stopped
    }

    fn connections(&self) -> MutexGuard<'_, Vec<Option<UnixStream>>> {
        // 中身は `Option` の出し入れだけなので、途中で panic しても壊れた状態は残らない。
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// 空きがあれば接続を登録する。なければ `None`。
    fn admit(&self, stream: &UnixStream) -> Option<Slot<'_>> {
        let stream = stream.try_clone().ok()?;
        let mut connections = self.connections();
        let (index, free) = connections
            .iter_mut()
            .enumerate()
            .find(|(_, connection)| connection.is_none())?;
        *free = Some(stream);
        Some(Slot {
            shared: self,
            index,
        })
    }

    /// 開いている接続をすべて閉じる。読み書きで待っているスレッドは、そこで戻ってくる。
    fn close_all(&self) {
        for stream in self.connections().iter().flatten() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// 登録した接続の場所。手放すと空きに戻る。
struct Slot<'a> {
    shared: &'a Shared,
    index: usize,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        if let Some(connection) = self.shared.connections().get_mut(self.index) {
            *connection = None;
        }
    }
}

fn accept_loop(listener: &UnixListener, limits: Limits, shared: &Shared, jobs: &SyncSender<Job>) {
    thread::scope(|scope| {
        for stream in listener.incoming() {
            if shared.stopping() {
                break;
            }
            let Ok(stream) = stream else { continue };
            let Some(slot) = shared.admit(&stream) else {
                refuse(&stream);
                continue;
            };
            let jobs = jobs.clone();
            // スレッドを作れなければ、接続は応答なしで閉じる (slot と stream がここで手放される)。
            let _ = thread::Builder::new()
                .name("aoto-ipc-connection".to_owned())
                .spawn_scoped(scope, move || {
                    let _slot = slot;
                    // 1 つの接続の失敗でサーバーを止めない。
                    let _ = serve_connection(&stream, limits, shared, &jobs);
                });
        }
        shared.mark_stopped();
        shared.close_all();
    });
}

/// 空きがない接続に、待たずに断りを書いて閉じる。
fn refuse(stream: &UnixStream) {
    let text = encode(&Response::Error(Failure::Busy));
    // 受付のスレッドを止めないよう、書き込めなければあきらめる。
    if stream.set_nonblocking(true).is_ok() {
        let _ = (&*stream).write(&text);
    }
}

/// 1 行 (改行つき) にする。
fn encode(message: &impl serde::Serialize) -> Arc<[u8]> {
    let mut text = serde_json::to_vec(message).unwrap_or_else(|_| {
        // 文字列と数だけの型なので、JSON にできないことはない。
        br#"{"error":{"kind":"rejected","message":"the response could not be written as JSON"}}"#
            .to_vec()
    });
    text.push(b'\n');
    text.into()
}

/// 届いた封筒。形は [`crate::Envelope`] と同じで、依頼は、届いたバイト列のまま持つ
/// (覚えている依頼と、1 バイトずつ比べるため)。知らない項目があれば、読めない。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arrived<'a> {
    #[serde(default)]
    id: Option<RequestId>,
    #[serde(default)]
    retry: bool,
    #[serde(borrow)]
    request: &'a RawValue,
}

/// 行を依頼として読み解き、実行して、応答の 1 行にする。実行係のスレッドだけが呼ぶ。
///
/// `id` のある依頼は、答えを `recorded` に覚える。同じ `id` がもう 1 度来たら、その依頼は実行せずに、
/// 覚えている応答をそのまま返す。
///
/// **送り直しの印 (`retry`) の付いた依頼は、決して実行しない。** 覚えていれば前の応答を返し、覚えていなければ
/// [`Failure::OutcomeUnknown`] と答える。最初の 1 通がまだ順番を待っている・実行中のときは、実行係が 1 本なので、
/// 送り直しはそのあとに読まれる (最初の 1 通の応答が返る)。最初の 1 通がまだ実行係に届いていなければ、
/// 答えは「結果は分からない」で、あとから届いた最初の 1 通が 1 度だけ実行される。
///
/// `written` には、書き終えたときにすること ([`Reply::then`]) が入る。
fn answer<F>(handler: &F, recorded: &mut Recorded, line: &[u8], written: &mut Written) -> Arc<[u8]>
where
    F: Fn(Request) -> (Response, Written),
{
    let bad = |message: String| encode(&Response::Error(Failure::BadRequest { message }));
    let Arrived { id, retry, request } = match serde_json::from_slice(line) {
        Ok(arrived) => arrived,
        Err(e) => return bad(e.to_string()),
    };
    let raw = request.get().as_bytes();
    let request: Request = match serde_json::from_slice(raw) {
        Ok(request) => request,
        Err(e) => return bad(e.to_string()),
    };
    let Some(id) = id else {
        if retry {
            return bad(
                "a retry needs the \"id\" of the request it asks about: nothing was carried out"
                    .to_owned(),
            );
        }
        if request.class() == RequestClass::Read {
            let (response, then) = run(handler, recorded, request);
            *written = then;
            return encode(&response);
        }
        return bad(
            "a request that changes something needs an \"id\" next to \"request\" \
             (a fresh random string; to ask again after a lost response, send the same id with \"retry\":true): \
             nothing was carried out"
                .to_owned(),
        );
    };
    let mut known = recorded.find(&id, raw);
    if matches!(known, Some(Known::Response(_))) {
        // 覚えている応答には、そのときの文書の内容が入っている。画面の操作で文書が替わっていないかを、
        // 渡す前に確かめる (読むだけ)。替わっていたら、中身は捨てられて、結果だけが残る。
        run(handler, recorded, Request::Show);
        known = recorded.find(&id, raw);
    }
    match known {
        Some(Known::Response(response)) => response,
        Some(Known::Outcome(outcome)) => encode(&Response::Error(outcome.already_done())),
        Some(Known::Different) => bad(format!(
            "request id {id} was already used for a different request: nothing was carried out. \
             Use a fresh id for each new request"
        )),
        None if retry => encode(&Response::Error(Failure::OutcomeUnknown {
            message: format!(
                "the app has no record of request id {id} (the first attempt may not have arrived, \
                 or too many requests were answered since)"
            ),
        })),
        None => {
            let reads = request.class() == RequestClass::Read;
            let (response, then) = run(handler, recorded, request);
            *written = then;
            let changed = !reads && matches!(response, Response::Ok(_));
            let outcome = Outcome::of(&response);
            let response = encode(&response);
            recorded.insert(id, raw, changed, outcome, &response);
            response
        }
    }
}

/// ハンドラーを呼ぶ。答えから、いまの文書を `recorded` に知らせる (替わっていたら、前の文書の応答は捨てられる)。
fn run<F>(handler: &F, recorded: &mut Recorded, request: Request) -> (Response, Written)
where
    F: Fn(Request) -> (Response, Written),
{
    let (response, written) = handler(request);
    if let Response::Ok(answer) = &response {
        recorded.observe(answer.document);
    }
    (response, written)
}

fn serve_connection(
    stream: &UnixStream,
    limits: Limits,
    shared: &Shared,
    jobs: &SyncSender<Job>,
) -> io::Result<()> {
    let mut buffer = LineBuffer::new(Room::new(shared, limits));
    let write = |message: &Arc<[u8]>| write_line(stream, message, limits.write_timeout);
    let fail = |failure: Failure| write(&encode(&Response::Error(failure)));

    // 版を交わす。合うまで、依頼は読まない。
    let deadline = Instant::now().checked_add(limits.request_timeout);
    let greeting = match read_line(stream, &mut buffer, HELLO_BYTES, deadline)? {
        Line::Complete(end) => serde_json::from_slice::<Greeting>(buffer.line(end)).ok(),
        Line::Closed => return Ok(()),
        // 版より長い 1 行は、版を交わさないクライアントの依頼。残りは読まない。
        Line::TooLong | Line::NoRoom => None,
        Line::TimedOut => return fail(Failure::Timeout),
    };
    let client = match greeting {
        Some(Greeting::Hello(hello)) if hello.protocol == PROTOCOL_VERSION => {
            buffer.consume_line();
            write(&encode(&Greeting::Hello(Hello::ours(Some(
                shared.instance,
            )))))?;
            None
        }
        Some(Greeting::Hello(hello)) => Some((Some(hello.protocol), hello.made)),
        Some(Greeting::Error(_)) | None => Some((None, None)),
    };
    if let Some((client, client_made)) = client {
        return fail(Failure::ProtocolMismatch {
            server: PROTOCOL_VERSION,
            client,
            server_made: PROTOCOL_MADE,
            client_made,
        });
    }

    for _ in 0..limits.max_requests_per_connection {
        let deadline = Instant::now().checked_add(limits.request_timeout);
        let failure = match read_line(stream, &mut buffer, limits.max_request_bytes, deadline)? {
            Line::Complete(end) => {
                if shared.stopping() {
                    return Ok(());
                }
                let Some((response, mut written)) = dispatch(jobs, &mut buffer, end) else {
                    return Ok(());
                };
                buffer.consume_line();
                let result = write(&response);
                written.tell(result.is_ok());
                result?;
                continue;
            }
            Line::Closed => return Ok(()),
            Line::TooLong => Failure::LineTooLong {
                limit: limits.max_request_bytes,
            },
            Line::NoRoom => Failure::Busy,
            Line::TimedOut => Failure::Timeout,
        };
        return fail(failure);
    }
    Ok(())
}

/// 実行係に渡して応答を待つ。実行係がもういなければ `None`。
fn dispatch(
    jobs: &SyncSender<Job>,
    buffer: &mut LineBuffer<'_>,
    end: usize,
) -> Option<(Arc<[u8]>, Written)> {
    let (reply, done) = mpsc::sync_channel(1);
    let bytes = std::mem::take(&mut buffer.bytes);
    jobs.send(Job { bytes, end, reply }).ok()?;
    let done = done.recv().ok()?;
    buffer.bytes = done.bytes;
    Some((done.response, done.written))
}

enum Line {
    /// 改行までの 1 行がそろった。バッファの先頭の、この長さ (改行は含まない)。
    /// 改行なしで相手が書き終えたときは、そこまで。
    Complete(usize),
    /// 何も送らずに相手が閉じた。
    Closed,
    /// `max` バイトを超えても改行が来ない。
    TooLong,
    /// 期限までに改行が来ない。
    TimedOut,
    /// 受け取るためのメモリが、いまは足りない ([`Room`])。
    NoRoom,
}

/// 接続 1 つが受け取りのバッファに使ってよいバイト数の勘定。
///
/// `Limits::reserved_bytes_per_connection` までは、いつでも使える。それを超える分は、すべての接続で分け合う
/// `Limits::shared_request_bytes` から借りる。借りられなければ、バッファを大きくしない。手放すと、借りた分を返す。
struct Room<'a> {
    shared: &'a Shared,
    limits: Limits,
    /// いま数に入れているバッファの大きさ。
    held: usize,
}

impl<'a> Room<'a> {
    fn new(shared: &'a Shared, limits: Limits) -> Self {
        Self {
            shared,
            limits,
            held: 0,
        }
    }

    /// 分け合う分から借りている量。
    fn borrowed(&self, capacity: usize) -> usize {
        capacity.saturating_sub(self.limits.reserved_bytes_per_connection)
    }

    /// バッファの大きさを `capacity` にすると申し出る。借りられなければ `false` (何も変わらない)。
    fn resize(&mut self, capacity: usize) -> bool {
        let (had, want) = (self.borrowed(self.held), self.borrowed(capacity));
        let pool = &self.shared.borrowed_bytes;
        if want > had {
            let more = want.saturating_sub(had);
            let limit = self.limits.shared_request_bytes;
            let taken = pool.try_update(Ordering::SeqCst, Ordering::SeqCst, |used| {
                used.checked_add(more).filter(|total| *total <= limit)
            });
            if taken.is_err() {
                return false;
            }
        } else {
            pool.fetch_sub(had.saturating_sub(want), Ordering::SeqCst);
        }
        self.held = capacity;
        true
    }
}

impl Drop for Room<'_> {
    fn drop(&mut self) {
        self.resize(0);
    }
}

/// 接続 1 つの、読んだがまだ処理していないバイト。
///
/// 改行は、まだ探していないところからだけ探す (`searched` より前に改行はない)。読むたびに先頭から探し直すと、
/// 長い 1 行を細かく送られたときに、行の長さの 2 乗に比例する仕事になる (1 MiB を 4 KiB ずつで、のべ 129 MiB)。
///
/// 確保する大きさは自分で決め、[`Room`] に数えてもらってから大きくする (`Vec` に任せると、最大で必要な量の 2 倍になる)。
struct LineBuffer<'a> {
    bytes: Vec<u8>,
    /// `bytes` のうち、改行がないと分かっている先頭の長さ。
    searched: usize,
    /// 見つけた行の長さ (改行は含まない)。その行を処理し終えるまで覚えておく。
    line: Option<usize>,
    room: Room<'a>,
    /// 改行を探して見たバイトの、のべ数。
    #[cfg(test)]
    examined: usize,
}

impl<'a> LineBuffer<'a> {
    fn new(room: Room<'a>) -> Self {
        Self {
            bytes: Vec::new(),
            searched: 0,
            line: None,
            room,
            #[cfg(test)]
            examined: 0,
        }
    }

    fn len(&self) -> usize {
        self.bytes.len()
    }

    /// あと `more` バイト入るようにする。`max + 1` バイトより大きくはしない。メモリを借りられなければ `false`。
    fn reserve(&mut self, more: usize, max: usize) -> bool {
        let needed = self.bytes.len().saturating_add(more);
        if needed <= self.bytes.capacity() {
            return true;
        }
        // 倍々に大きくする。ただし、1 行の上限 (と改行 1 つ) を超える大きさにはしない。
        let ceiling = max.saturating_add(1).max(needed);
        let capacity = needed
            .max(self.bytes.capacity().saturating_mul(2))
            .max(FIRST_CAPACITY)
            .min(ceiling);
        // 倍にするぶんを借りられなければ、要るぶんだけ。
        let Some(capacity) = [capacity, needed]
            .into_iter()
            .find(|capacity| self.room.resize(*capacity))
        else {
            return false;
        };
        self.bytes
            .reserve_exact(capacity.saturating_sub(self.bytes.len()));
        true
    }

    fn extend(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// 改行までの 1 行 (改行は含まない) の長さ。改行がまだなければ `None`。
    fn find_line(&mut self) -> Option<usize> {
        let fresh = self.bytes.get(self.searched..).unwrap_or_default();
        let found = fresh.iter().position(|byte| *byte == b'\n');
        #[cfg(test)]
        {
            self.examined += found.map_or(fresh.len(), |offset| offset + 1);
        }
        let Some(offset) = found else {
            self.searched = self.bytes.len();
            return None;
        };
        let end = self.searched.saturating_add(offset);
        self.line = Some(end);
        Some(end)
    }

    /// 改行なしで相手が書き終えたときの、残りすべてを 1 行とする。
    fn rest_is_the_line(&mut self) -> usize {
        self.bytes.push(b'\n');
        let end = self.bytes.len().saturating_sub(1);
        self.line = Some(end);
        end
    }

    /// 先頭の `end` バイト。
    fn line(&self, end: usize) -> &[u8] {
        self.bytes.get(..end).unwrap_or_default()
    }

    /// 見つけた行を (改行ごと) 取り除く。残りは次の行の先頭。残りが小さければ、バッファも小さくする。
    fn consume_line(&mut self) {
        let Some(end) = self.line.take() else {
            return;
        };
        self.bytes
            .drain(..end.saturating_add(1).min(self.bytes.len()));
        self.searched = 0;
        let capacity = self.bytes.len().max(FIRST_CAPACITY);
        if capacity < self.bytes.capacity() {
            self.bytes.shrink_to(capacity);
            self.room.resize(self.bytes.capacity());
        }
    }
}

/// 1 行読む。行は `buffer` の先頭に置いたままで、処理し終えたら [`LineBuffer::consume_line`] で取り除く。
/// `buffer` には次の行の先頭が続くことがあるので、同じ接続では同じものを渡す。
/// 読み足すのは `buffer` が `max + 1` バイトになるまで。前の行と一緒に届いていた分があっても、
/// 改行が `max` バイトより先にある行は、長すぎる行 (どう届いたかで、上限は変わらない)。
fn read_line(
    stream: &UnixStream,
    buffer: &mut LineBuffer<'_>,
    max: usize,
    deadline: Option<Instant>,
) -> io::Result<Line> {
    let mut chunk = [0_u8; 4096];
    loop {
        if let Some(end) = buffer.find_line() {
            return Ok(if end > max {
                Line::TooLong
            } else {
                Line::Complete(end)
            });
        }
        if buffer.len() > max {
            return Ok(Line::TooLong);
        }
        let Ok(timeout) = remaining(deadline) else {
            return Ok(Line::TimedOut);
        };
        // 相手がすでに閉じた接続では、待ち時間の設定を OS が断る (macOS)。その接続の読み書きは
        // 待たずに戻るので、設定できなくても待ち続けることはない。届いている分は読む。
        let _ = stream.set_read_timeout(timeout);
        // 上限を 1 バイト超えるところまでしか読まない。
        let room = max.saturating_sub(buffer.len()).saturating_add(1);
        let want = chunk.get_mut(..room.min(4096)).unwrap_or_default();
        match (&*stream).read(want) {
            Ok(0) if buffer.len() == 0 => return Ok(Line::Closed),
            Ok(0) => {
                if !buffer.reserve(1, max) {
                    return Ok(Line::NoRoom);
                }
                return Ok(Line::Complete(buffer.rest_is_the_line()));
            }
            Ok(read) => {
                if !buffer.reserve(read, max) {
                    return Ok(Line::NoRoom);
                }
                buffer.extend(want.get(..read).unwrap_or_default());
            }
            Err(e) if timed_out(&e) => return Ok(Line::TimedOut),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// 1 行書く。全体で `timeout` を超えたら失敗する (読まない相手を待ち続けない)。
fn write_line(stream: &UnixStream, text: &[u8], timeout: Duration) -> io::Result<()> {
    let deadline = Instant::now().checked_add(timeout);
    let mut rest = text;
    while !rest.is_empty() {
        let timeout = remaining(deadline).map_err(|Expired| io::ErrorKind::TimedOut)?;
        // 設定できないのは相手が閉じたときだけで、そのときは書き込みがすぐ失敗する (`read_line` と同じ)。
        let _ = stream.set_write_timeout(timeout);
        match (&*stream).write(rest) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => rest = rest.get(written..).unwrap_or_default(),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

struct Expired;

/// 期限までの残り。期限がなければ `None` (待ち続ける)。
fn remaining(deadline: Option<Instant>) -> Result<Option<Duration>, Expired> {
    let Some(deadline) = deadline else {
        return Ok(None);
    };
    match deadline.checked_duration_since(Instant::now()) {
        Some(left) if !left.is_zero() => Ok(Some(left)),
        _ => Err(Expired),
    }
}

fn timed_out(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared() -> Shared {
        Shared {
            stopping: AtomicBool::new(false),
            stopped: Mutex::new(false),
            stopped_changed: Condvar::new(),
            connections: Mutex::new(Vec::new()),
            borrowed_bytes: AtomicUsize::new(0),
            instance: InstanceId::fresh(),
        }
    }

    /// 届いたバイトを、ソケットから読んだときと同じ手順で入れる。
    fn feed(buffer: &mut LineBuffer<'_>, bytes: &[u8], max: usize) -> bool {
        let fits = buffer.reserve(bytes.len(), max);
        if fits {
            buffer.extend(bytes);
        }
        fits
    }

    /// 次の 1 行を取り出す。
    fn take_line(buffer: &mut LineBuffer<'_>) -> Option<Vec<u8>> {
        let end = buffer.find_line()?;
        let line = buffer.line(end).to_vec();
        buffer.consume_line();
        Some(line)
    }

    /// レビュー (#82): 読むたびに先頭から改行を探し直していた。上限いっぱいの 1 行 (1 MiB) を 4 KiB ずつ
    /// 受け取ると、のべ 129 MiB を見ることになる。見るのは、届いたバイトそれぞれ 1 度だけ。
    #[test]
    fn a_long_line_that_arrives_in_small_pieces_is_searched_once() {
        let limits = Limits::default();
        let limit = limits.max_request_bytes;
        let mut line = vec![b'x'; limit - 1];
        line.push(b'\n');
        let shared = shared();
        let mut buffer = LineBuffer::new(Room::new(&shared, limits));
        let mut found = None;
        for piece in line.chunks(4096) {
            assert!(found.is_none());
            assert!(feed(&mut buffer, piece, limit));
            found = buffer.find_line();
            // 確保した大きさは、1 行の上限 (と改行) を超えない。数えている量と同じ。
            assert!(buffer.bytes.capacity() <= limit + 1);
            assert_eq!(buffer.room.held, buffer.bytes.capacity());
        }
        assert_eq!(found, Some(limit - 1));
        assert_eq!(buffer.examined, limit, "届いたバイトの数だけ");
        buffer.consume_line();
        assert_eq!(buffer.len(), 0);
        // 行を処理し終えたら、バッファは小さく戻り、借りた分も返っている。
        assert!(buffer.bytes.capacity() <= FIRST_CAPACITY);
        assert_eq!(shared.borrowed_bytes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn lines_come_out_one_by_one_and_the_rest_stays_for_the_next_read() {
        let shared = shared();
        let mut buffer = LineBuffer::new(Room::new(&shared, Limits::default()));
        let max = 100;
        assert!(feed(&mut buffer, b"one\ntwo\nthr", max));
        assert_eq!(take_line(&mut buffer).as_deref(), Some(&b"one"[..]));
        assert_eq!(take_line(&mut buffer).as_deref(), Some(&b"two"[..]));
        assert_eq!(take_line(&mut buffer), None);
        assert_eq!(take_line(&mut buffer), None);
        assert!(feed(&mut buffer, b"ee\n\nlast", max));
        assert_eq!(take_line(&mut buffer).as_deref(), Some(&b"three"[..]));
        assert_eq!(take_line(&mut buffer).as_deref(), Some(&b""[..]));
        assert_eq!(take_line(&mut buffer), None);
        // 改行なしで相手が書き終えたら、残りが 1 行。
        assert!(buffer.reserve(1, max));
        let end = buffer.rest_is_the_line();
        assert_eq!(buffer.line(end), b"last");
        buffer.consume_line();
        assert_eq!(buffer.len(), 0);
        assert!(feed(&mut buffer, b"again\n", max));
        assert_eq!(take_line(&mut buffer).as_deref(), Some(&b"again"[..]));
        // 見たバイトは、届いたバイト (25) を超えない。
        assert!(buffer.examined <= 25, "{}", buffer.examined);
        // 行を取り除かずにもう 1 度探しても、同じ行。取り除くのは 1 度だけ。
        assert!(feed(&mut buffer, b"a\nb\n", max));
        assert_eq!(buffer.find_line(), Some(1));
        buffer.consume_line();
        buffer.consume_line();
        assert_eq!(take_line(&mut buffer).as_deref(), Some(&b"b"[..]));
    }

    /// 受け取りのバッファは、接続ごとの取り分までは必ず取れ、それを超える分は、分け合う量の中でだけ取れる。
    #[test]
    fn the_room_lends_only_what_the_connections_share_and_takes_it_back() {
        let limits = Limits {
            max_request_bytes: 1000,
            reserved_bytes_per_connection: 100,
            shared_request_bytes: 1500,
            ..Limits::default()
        };
        let shared = shared();
        let used = || shared.borrowed_bytes.load(Ordering::SeqCst);
        let mut first = Room::new(&shared, limits);
        let mut second = Room::new(&shared, limits);
        let mut third = Room::new(&shared, limits);
        // 取り分の中は、数えない。
        assert!(first.resize(100) && second.resize(100) && third.resize(100));
        assert_eq!(used(), 0);
        assert!(first.resize(1001));
        assert_eq!(used(), 901);
        // 2 つめは、残り (599) に収まらないので断られ、何も変わらない。
        assert!(!second.resize(1001));
        assert_eq!((second.held, used()), (100, 901));
        assert!(second.resize(699));
        assert_eq!(used(), 1500);
        // 分け合う分が尽きていても、取り分は取れる。
        assert!(!third.resize(101));
        assert!(third.resize(50) && third.resize(100));
        // 小さくすると返る。手放しても返る。
        assert!(first.resize(200));
        assert_eq!(used(), 699);
        drop(second);
        assert_eq!(used(), 100);
        drop(first);
        drop(third);
        assert_eq!(used(), 0);

        // バッファは、借りられなければ大きくならない。
        let mut holder = Room::new(&shared, limits);
        assert!(holder.resize(100 + 1500 - 400));
        let mut buffer = LineBuffer::new(Room::new(&shared, limits));
        assert!(feed(&mut buffer, &[b'x'; 500], 1000));
        assert!(!feed(&mut buffer, &[b'x'; 1], 1000));
        assert_eq!(buffer.len(), 500);
        assert_eq!(buffer.bytes.capacity(), 500);
        drop(holder);
        assert!(feed(&mut buffer, &[b'x'; 501], 1000));
        assert_eq!(buffer.bytes.capacity(), 1001);
        drop(buffer);
        assert_eq!(used(), 0);
    }
}
