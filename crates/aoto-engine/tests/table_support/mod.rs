//! 音声ファイルから作った表のテストの下ごしらえ。

use aoto_core::Identity;
use aoto_pcm::{Cut, Pcm};

use super::sampler_support::Studio;

/// 音を足して、表にしたものだけを、置き場に入れる。アセットの番号を返す。
pub fn add_table(studio: &mut Studio, pcm: &Pcm) -> usize {
    let (asset, content) = studio.declare(pcm);
    put_table(studio, content, pcm);
    asset
}

/// 参照だけだった音を、表にして、置き場に入れる。
pub fn put_table(studio: &mut Studio, content: Identity, pcm: &Pcm) {
    let cut = Cut::of(content, pcm).expect("a length that fits");
    let room = studio.shelf.reserve(1 << 25).expect("room");
    studio.shelf.insert_table(room, cut).expect("its room");
}
