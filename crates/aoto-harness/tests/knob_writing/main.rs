//! つまみの動きを、鳴っているクリップのエンベロープに書く (#50)。アプリの入口 (`aoto-app`) と本物のエンジンを、音を出さずにつなぐ。
//!
//! 時計は、書いたフレームの数で進む。名前のついた場合 ([`cases`]) と、いつ・だれが・どこで触っていたかを 1 ミリ秒ずつ数える単純な
//! 数え方と比べるもの ([`model`]) がある。演奏を曲に録るときの、曲の線は [`song`]、マクロを回したときは [`macros`] と [`macro_song`]。
//! 手で弾いた音をノートに録るのは [`notes`]。

#![cfg(test)]

mod again;
mod cases;
mod crash;
mod expected;
mod found;
mod macro_song;
mod macros;
mod model;
mod moving;
mod notes;
mod overdub;
mod punch;
mod rig;
mod saves;
mod song;
mod taken;
