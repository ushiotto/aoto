//! 書き出すときの、読む側 ([`Feeder`])。待ってよいので、ブロックの合間に、要る塊をその場で読む。だから、いつも間に合う。
//! それでも遅れたら、欠けた音を書かずに、書き出しをやめる ([`Late`])。

use std::collections::BTreeSet;

use aoto_core::MAX_TRACKS;
use aoto_pcm::{Piece, SoundKey};

use super::{larder, Keeper, Larder, News, Place, Stay};

/// 塊から鳴らすときに、1 度に書くフレーム数。いちばん速く読む音 (16 倍) でも、先に貸した 2 つの塊のうちに、次を読める。
pub(crate) const FED_BLOCK: usize = 512;

/// あと何フレームで要るものまで読むか。頼むのはブロックの頭なので、次のブロックの終わりまでと、消えるのに先を見るぶん
/// (192 kHz で 5 ms = 960 フレーム)。
const SOON: u64 = 2 * FED_BLOCK as u64 + 1_024;

/// 鳴らしている発音のための塊の数: トラックごとに、交代の途中の 2 つが、いまのものと次のもの。
const PLAYING: usize = 4 * MAX_TRACKS;

/// 塊が間に合わず、`frames` フレーム鳴らせなかった。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Late {
    pub sound: SoundKey,
    pub frames: u64,
}

/// 塊を読んでは貸す。`read` は、塊 1 つを読むもの。
pub(crate) struct Feeder<R> {
    keeper: Keeper,
    room: usize,
    read: R,
}

impl<R> Feeder<R> {
    /// 鳴り始めうるところの塊 `starts` を、先に貸す。
    pub(crate) fn new<E>(starts: &BTreeSet<Place>, mut read: R) -> Result<(Self, Larder), E>
    where
        R: FnMut(Place) -> Result<Piece, E>,
    {
        let room = starts.len() + PLAYING;
        let (mut keeper, kept) = larder(room);
        for place in starts {
            // 場所は、ちょうどある。
            let _ = keeper.lend(*place, read(*place)?, Stay::Kept);
        }
        let own = Self { keeper, room, read };
        Ok((own, kept))
    }

    /// 前のブロックで頼まれたものを読む。欠けた音があれば、断る。
    pub(crate) fn feed<E: From<Late>>(&mut self) -> Result<(), E>
    where
        R: FnMut(Place) -> Result<Piece, E>,
    {
        while self.keeper.reclaim().is_some() {}
        while let Some(news) = self.keeper.news() {
            match news {
                News::Late { sound, frames } => return Err(Late { sound, frames }.into()),
                News::Wanted { place, due } => {
                    let there = self.keeper.has_lent(&place);
                    if due <= SOON && !there && self.keeper.lent() < self.room {
                        let piece = (self.read)(place)?;
                        let _ = self.keeper.lend(place, piece, Stay::Passing);
                    }
                }
            }
        }
        Ok(())
    }
}
