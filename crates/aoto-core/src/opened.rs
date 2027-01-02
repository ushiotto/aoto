//! マクロの線を、先ごとの線に開く。開くのは、ここだけ: 計画を作るときと、ラックをほどくとき。
//!
//! マクロは、つまみの目盛りの上で、まっすぐに回す ([`crate::MacroTarget::at`])。線も、同じ目盛りの上で動く。だから、点の値を範囲に写すだけで、点の
//! あいだも、マクロの線を写したものと同じになる。逆向きの範囲では、線の曲がりも逆になる。
//!
//! クリップ 1 つか、曲の中では、先の線があれば、それが勝つ。クリップの終わりに隠れて、いまは鳴らない線でも同じ: だれが動かすかは、線が
//! あるかだけで決まる。

use std::sync::Arc;

use crate::curve::Bend;
use crate::envelope::{line_to, order, Envelope, EnvelopePoint, PointShape};
use crate::ids::MacroId;
use crate::macros::{Macro, MacroTarget};
use crate::parameters::ParamValue;
use crate::racks::Rack;
use crate::target::{Automated, LineTarget};

/// 先 1 つを動かす線。マクロの線ではない。
#[derive(Debug, Clone, PartialEq)]
pub struct OpenLine {
    pub target: Automated,
    pub points: Arc<Vec<EnvelopePoint>>,
    /// マクロの線から開いたなら、そのマクロ。
    pub r#macro: Option<MacroId>,
}

/// `lines` (クリップ 1 つか、曲のもの) を、先ごとの線に開いたもの。先の順。
#[must_use]
pub fn opened(lines: &[Envelope], racks: &[Rack]) -> Vec<OpenLine> {
    let mut all = Vec::with_capacity(lines.len());
    for line in lines {
        match line.target.straight() {
            Ok(target) => all.push(OpenLine {
                target,
                points: Arc::clone(&line.points),
                r#macro: None,
            }),
            Err(id) => {
                let mut macros = racks.iter().flat_map(|own| &own.macros);
                let own = macros.find(|own| own.id == id);
                let free = own.into_iter().flat_map(|own| turned(own, lines));
                all.extend(free.map(|target| OpenLine {
                    target: target.place(),
                    points: Arc::new(through(target, &line.points)),
                    r#macro: Some(id),
                }));
            }
        }
    }
    all.sort_by_key(|own| order(own.target.into()));
    all
}

/// `lines` の線が動かす先。[`opened`] の先と同じもので、点は写さない。
pub fn aims<'a>(lines: &'a [Envelope], racks: &'a [Rack]) -> impl Iterator<Item = Automated> + 'a {
    lines.iter().flat_map(move |line| {
        let own = line.target.straight();
        let id = own.err();
        let mut macros = racks.iter().flat_map(|own| &own.macros);
        let found = macros.find(|own| Some(own.id) == id);
        let free = found.into_iter().flat_map(move |own| turned(own, lines));
        own.ok().into_iter().chain(free.map(MacroTarget::place))
    })
}

/// `lines` のマクロの線が回すもの: マクロと、その先。これと線が同じなら、[`opened`] も同じ。
#[must_use]
pub fn turned_by_lines(lines: &[Envelope], racks: &[Rack]) -> Vec<(MacroId, Vec<MacroTarget>)> {
    let ids = lines.iter().filter_map(|own| own.target.straight().err());
    ids.filter_map(|id| {
        let mut macros = racks.iter().flat_map(|own| &own.macros);
        let own = macros.find(|own| own.id == id)?;
        Some((id, own.targets.clone()))
    })
    .collect()
}

/// マクロ `own` の線が `lines` にあるとき、それが動かす先: `lines` に、自分の線のないもの。
pub(crate) fn turned<'a>(
    own: &'a Macro,
    lines: &'a [Envelope],
) -> impl Iterator<Item = &'a MacroTarget> {
    let free = |target: &&MacroTarget| line_to(lines, target.place().into()).is_none();
    own.targets.iter().filter(free)
}

/// `lines` の中で、`target` を動かす線: その先の線か、なければ、それを回すマクロの線。
#[must_use]
pub fn mover<'a>(lines: &'a [Envelope], racks: &[Rack], target: Automated) -> Option<&'a Envelope> {
    line_to(lines, target.into()).or_else(|| {
        let r#macro = crate::macros::turning(racks, target)?.id;
        line_to(lines, LineTarget::Macro { r#macro })
    })
}

/// `lines` の中で `target` を動かす線 ([`mover`]) を、`target` の値の線にしたもの。
#[must_use]
pub fn opened_to(lines: &[Envelope], racks: &[Rack], target: Automated) -> Option<Envelope> {
    let line = mover(lines, racks, target)?;
    let own = line.target.straight().err().and_then(|_| {
        let turning = crate::macros::turning(racks, target)?;
        turning.targets.iter().find(|own| own.place() == target)
    });
    Some(own.map_or_else(
        || line.clone(),
        |own| Envelope {
            target: target.into(),
            points: Arc::new(through(own, &line.points)),
        },
    ))
}

/// マクロの位置の点 `points` を、そのマクロが回す `target` の値にしたもの。だれも回していなければ、空。
pub(crate) fn through_to(
    racks: &[Rack],
    target: Automated,
    points: &[EnvelopePoint],
) -> Vec<EnvelopePoint> {
    let turning = crate::macros::turning(racks, target);
    let own = turning.and_then(|own| own.targets.iter().find(|own| own.place() == target));
    own.map_or_else(Vec::new, |own| through(own, points))
}

/// マクロの位置の点 `points` を、`target` の値にしたもの。
fn through(target: &MacroTarget, points: &[EnvelopePoint]) -> Vec<EnvelopePoint> {
    let flips = target.to < target.from;
    let point = |own: &EnvelopePoint| EnvelopePoint {
        beat: own.beat,
        // 位置は、いつも数 (線の検査)。
        value: own
            .value
            .number()
            .map_or(own.value, |share| ParamValue::Number(target.at(share))),
        shape: match own.shape {
            PointShape::Line(bend) if flips => PointShape::Line(Bend::written(-bend.get())),
            shape => shape,
        },
    };
    points.iter().map(point).collect()
}
