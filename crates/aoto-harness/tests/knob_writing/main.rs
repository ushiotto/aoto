//! つまみの動きを、鳴っているクリップのエンベロープに書く (#50)。アプリの入口 (`aoto-app`) と本物のエンジンを、音を出さずにつなぐ。
//!
//! 時計は、書いたフレームの数で進む。名前のついた場合 ([`cases`]) と、いつ・だれが・どこで触っていたかを 1 ミリ秒ずつ数える単純な
//! 数え方と比べるもの ([`model`]) がある。演奏を曲に録るときの、曲の線は [`song`]。

#![cfg(test)]

mod again;
mod cases;
mod crash;
mod expected;
mod found;
mod macros;
mod model;
mod punch;
mod rig;
mod song;
