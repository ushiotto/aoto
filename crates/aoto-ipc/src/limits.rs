//! 待ち受ける側が使う資源の上限と、待ち受けの失敗。

use std::io;
use std::path::PathBuf;
use std::time::Duration;

#[cfg(doc)]
use crate::{Envelope, Failure};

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
    /// 答え終えた依頼の `id` を覚えておく数。枠は 2 列あり、それぞれこの数: 何かを変えた依頼 (通った、読むだけでない依頼) の列と、
    /// 何も変えなかった依頼 (通らなかった依頼、`id` を付けた読むだけの依頼) の列。それぞれ、古いものから忘れる。
    /// 忘れた `id` の送り直し ([`Envelope::retry`]) は実行されず、答えは [`Failure::OutcomeUnknown`]。
    pub max_recorded_requests: usize,
    /// 覚えておく依頼と応答の 1 行の、合計バイト数。超えたら、古いものから捨てる (結果は残り、同じ `id` には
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
