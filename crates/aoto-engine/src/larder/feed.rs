//! 書き出すときの、読む側 ([`Feeder`])。待ってよいので、ブロックの合間に、要る塊をその場で読む。だから、いつも間に合う。
//! それでも遅れたら、欠けた音を書かずに、書き出しをやめる ([`Late`])。

use std::collections::BTreeSet;

use aoto_core::MAX_TRACKS;
use aoto_pcm::{Piece, SoundKey};

use super::starts::Stretch;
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
    /// これから鳴るところ。始まるのが遅い順 (次のものが最後)。
    coming: Vec<Stretch>,
    /// いま鳴っているか、もうすぐ鳴るところ。
    now: Vec<Stretch>,
}

impl<R> Feeder<R> {
    /// `stretches` は、始まる順。
    pub(crate) fn new(mut stretches: Vec<Stretch>, read: R) -> (Self, Larder) {
        // 列の長さだけを決める数。塊は、要るときにしか読まない。
        let places = stretches.iter().flat_map(|own| &own.places);
        let room = places.collect::<BTreeSet<_>>().len() + PLAYING;
        let (keeper, kept) = larder(room);
        stretches.reverse();
        let own = Self {
            keeper,
            room,
            read,
            coming: stretches,
            now: Vec::new(),
        };
        (own, kept)
    }

    /// `frame` フレームめからのブロックを鳴らす前に呼ぶ。もうすぐ鳴り始めるところの塊と、前のブロックで頼まれたものを読む。
    /// 欠けた音があれば、断る。
    pub(crate) fn feed<E: From<Late>>(&mut self, frame: u64) -> Result<(), E>
    where
        R: FnMut(Place) -> Result<Piece, E>,
    {
        while self.keeper.reclaim().is_some() {}
        let soon = frame.saturating_add(SOON);
        while let Some(own) = self.coming.pop_if(|own| own.from < soon) {
            self.now.push(own);
        }
        // 終わった配置の音は、交代のあいだ (1 ms) まだ読まれるが、読まれている塊は返らない。
        let over: Vec<_> = self.now.extract_if(.., |own| own.until <= frame).collect();
        for place in over.iter().flat_map(|own| &own.places) {
            self.keeper.recall(place);
        }
        // ほかで要るものは、返してと頼んだばかりでも、ここで置いておくことになる。
        for place in self.now.iter().flat_map(|own| &own.places) {
            if !self.keeper.keep(place) {
                let _ = self.keeper.lend(*place, (self.read)(*place)?, Stay::Kept);
            }
        }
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
