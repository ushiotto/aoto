//! パッドが名指ししたチェーンへ向かう音 ([`Sides`])。
//!
//! 発音は、鳴り始めに名指ししていたチェーンを、終わりまで覚えていて、その ID の置き場に足す。置き場の音をどこに入れるかは、
//! 通すほうの並び ([`super::Layout`]) が、それぞれに決める: そのチェーンの道があれば、そこへ。なければ、いつもの入口へ。だから、ラックの形が
//! 替わるときに、前の並びと新しい並びが同じ置き場を読んでも、どちらも正しい音になる。

use aoto_core::RackChainId;

use super::Frame;

/// 置き場の数: ラック 1 つのチェーン (4 本) と、もうないチェーンに向かって鳴り終わりかけている音のぶん。溢れた音は、いつもの入口に入る。
const MAX_SIDES: usize = 8;

#[derive(Debug)]
struct Side {
    chain: Option<RackChainId>,
    frames: Vec<Frame>,
}

/// トラック 1 本ぶんの置き場。トラックごとに、区切りの頭で空にして使い回す。
#[derive(Debug)]
pub(crate) struct Sides {
    places: Vec<Side>,
    /// どれかを使っているか。
    used: bool,
    /// いまの区切りのフレーム数。置き場のうち、ここまでだけを使う。
    frames: usize,
}

impl Sides {
    /// `frames` フレームまでの置き場。確保する (制御側で呼ぶ)。
    pub(crate) fn new(frames: usize) -> Self {
        let side = || Side {
            chain: None,
            frames: vec![[0.0; 2]; frames],
        };
        Self {
            places: (0..MAX_SIDES).map(|_| side()).collect(),
            used: false,
            frames,
        }
    }

    /// 空にして、`frames` フレームの区切りを始める。
    pub(crate) fn begin(&mut self, frames: usize) {
        self.frames = frames;
        if self.used {
            for side in &mut self.places {
                side.chain = None;
            }
            self.used = false;
        }
    }

    /// `chain` に向かう音を足すところ。`from` フレームめから `frames` フレーム。置き場がなければ `None`。
    pub(crate) fn bus(
        &mut self,
        chain: RackChainId,
        from: usize,
        frames: usize,
    ) -> Option<&mut [Frame]> {
        let held = self.places.iter().position(|own| own.chain == Some(chain));
        let at = held.or_else(|| self.places.iter().position(|own| own.chain.is_none()))?;
        let side = self.places.get_mut(at)?;
        if held.is_none() {
            side.chain = Some(chain);
            // 使うところだけ: 全部を消すと、短い区切りでは、足す仕事よりずっと重い。
            side.frames.get_mut(..self.frames)?.fill([0.0; 2]);
            self.used = true;
        }
        side.frames
            .get_mut(..self.frames)?
            .get_mut(from..from + frames)
    }

    /// `chain` に向かう音の、`from` フレームめから。
    pub(super) fn to(&self, chain: RackChainId, from: usize) -> Option<&[Frame]> {
        let own = self.places.iter().filter(|_| self.used);
        let mut own = own.filter(|own| own.chain == Some(chain));
        own.next()?.frames.get(from..self.frames)
    }

    /// `is_there` でないチェーンに向かう音を、`from` フレームめから `buf` に足す。足す順は ID の順: 置き場の順は、ブロックの切り方で変わる。
    pub(super) fn add_strays(
        &self,
        from: usize,
        buf: &mut [Frame],
        is_there: impl Fn(RackChainId) -> bool,
    ) {
        if !self.used {
            return;
        }
        let mut last = None;
        while let Some(chain) = {
            let chains = self.places.iter().filter_map(|own| own.chain);
            chains.filter(|own| Some(*own) > last).min()
        } {
            last = Some(chain);
            let stray = self.to(chain, from).filter(|_| !is_there(chain));
            for (own, stray) in buf.iter_mut().zip(stray.unwrap_or_default()) {
                for (own, stray) in own.iter_mut().zip(stray) {
                    *own += stray;
                }
            }
        }
    }
}
