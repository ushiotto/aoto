//! 音声ファイルの依頼を、アプリの入口から。
//!
//! ファイルの手順そのもの (どこで止まっても書きかけを残さない、など) は `aoto-file/tests/durable/assets.rs` が見る。

#![cfg(test)]

mod ahead;
mod bound;
mod cuts;
mod file_mode;
mod jobs;
mod looks;
mod loss;
mod opens;
mod placed;
mod purging;
mod quarantine;
mod reachable;
mod requests;
mod samples;
mod several;
mod storing;
mod studio;
mod targets;
mod touches;
