//! 保存と復旧用の記録が、どこで止まっても・何が失敗しても、ファイルを壊さないこと。
//!
//! ファイルシステムの操作に失敗を差し込んで確かめる ([`faults::Faulty`])。

#![cfg(test)]

mod assets;
mod bundle;
mod contested;
mod export;
mod faults;
mod journal;
mod keys;
mod library;
mod made;
mod save;
mod saving;
mod sounds;
mod sounds_outlines;
mod sounds_paging;
mod sounds_safety;
mod sounds_tempos;
mod takes;
mod takes_owned;
