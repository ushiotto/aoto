//! ステム: 1 本ずつのトラック (リターンとグループも) の、出力へ出ていく音 (書き出しのときだけ。[`crate::Export::stems`])。
//!
//! 取り出すのは、ストリップ (音量・パン・ミュート・ソロ) を通って、出力の先 (グループかマスター) に入るところ。ミックスの足し算と同じ
//! 32 ビットの値なので、出力がマスターのトラックのステムを、計画の並び順に足すと、マスターに入る音と 1 ビットも違わない。
//!
//! # 頭をそろえる
//!
//! 出力の先に入る音は、道ごとに違うだけ遅れていて ([`crate::route`])、マスターの遅れより長く遅れているものはない。マスターを出る音との
//! 差だけ待たせれば、どのステムの頭も、ミックスの頭と同じ、曲の同じフレームになる。待たせる量は決まっているので、メモリは長さによらない。
//!
//! ふだんの再生では、取り出し口 ([`Taps`]) は空のまま。

use crate::chain::Frame;
use crate::plan::RenderPlan;
use crate::to_sample;

/// 出力に入る音の写し (計画の並び順)。空なら、何も写さない。
#[derive(Debug, Default)]
pub(crate) struct Taps {
    tracks: Vec<Vec<[f32; 2]>>,
    /// 次に書くフレーム。
    at: usize,
}

impl Taps {
    /// 次の `frames` フレームを、無音から書き始める。前より長くなければ、確保しない。
    fn begin(&mut self, frames: usize) {
        self.at = 0;
        for own in &mut self.tracks {
            own.clear();
            own.resize(frames, [0.0; 2]);
        }
    }

    /// 計画の `position` 番めのトラックの、いま処理しているところの頭からの音。
    pub(crate) fn hear(&mut self, position: usize, wet: &[Frame]) {
        let own = self.tracks.get_mut(position);
        let own = own.and_then(|own| own.get_mut(self.at..));
        for (own, wet) in own.unwrap_or_default().iter_mut().zip(wet) {
            *own = wet.map(to_sample);
        }
    }

    /// `frames` フレーム進んだ。
    pub(crate) const fn pass(&mut self, frames: usize) {
        self.at = self.at.saturating_add(frames);
    }
}

/// 決まったフレーム数だけ待たせる。
#[derive(Debug)]
struct Hold {
    ring: Vec<[f32; 2]>,
    next: usize,
}

impl Hold {
    fn pass(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            let Some(held) = self.ring.get_mut(self.next) else {
                return;
            };
            std::mem::swap(held, frame);
            self.next += 1;
            if self.next == self.ring.len() {
                self.next = 0;
            }
        }
    }
}

/// 頭のそろったステム。
#[derive(Debug, Default)]
pub(crate) struct Stems {
    /// プロジェクトの並び順の、計画の中の位置と、待たせるもの。
    order: Vec<(usize, Hold)>,
}

impl Stems {
    /// `plan` のトラックすべての、取り出し口と、待たせるもの。
    pub(crate) fn of(project: &aoto_core::Project, plan: &RenderPlan) -> (Self, Taps) {
        let place = |id| plan.tracks().iter().position(|track| track.id == id);
        let order = project.tracks.iter().filter_map(|track| {
            let position = place(track.id)?;
            let late = plan.tracks().get(position)?.out_late();
            let wait = plan.latency_frames().saturating_sub(late);
            let ring = vec![[0.0; 2]; usize::try_from(wait).unwrap_or(0)];
            Some((position, Hold { ring, next: 0 }))
        });
        let tracks = plan.tracks().iter().map(|_| Vec::new()).collect();
        let order = order.collect();
        (Self { order }, Taps { tracks, at: 0 })
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// 次の `frames` フレームを鳴らす前に。
    pub(crate) fn begin(taps: &mut Taps, frames: usize) {
        taps.begin(frames);
    }

    /// 鳴らしたあとに: 頭をそろえる。
    pub(crate) fn align(&mut self, taps: &mut Taps) {
        for (position, hold) in &mut self.order {
            if let Some(own) = taps.tracks.get_mut(*position) {
                hold.pass(own);
            }
        }
    }

    /// いま鳴らしたぶん (プロジェクトの並び順。ステレオ interleaved)。
    pub(crate) fn heard<'a>(&'a self, taps: &'a Taps) -> impl Iterator<Item = &'a [f32]> {
        let own = self.order.iter().filter_map(|(at, _)| taps.tracks.get(*at));
        own.map(|own| own.as_flattened())
    }
}
