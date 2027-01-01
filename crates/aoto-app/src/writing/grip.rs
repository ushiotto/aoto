//! 手が動かしたものを、線の先で: つまみと、それを回したマクロ。クリップに書くとき ([`super`]) も、曲に書くとき ([`crate::knobs`]) も、ここから。
//!
//! マクロを回した動きは、マクロの線 1 本になる。線は先ごとに開くので ([`aoto_core::opened`])、それで聞こえたとおりになる先には、もう何も
//! 要らない。ならない先だけが、自分の線を持つ ([`Riding::needs_own`]):
//!
//! - もう自分の線がある: マクロの線より勝つので、そちらに書く。
//! - マクロの置くところからずれていて、マクロの線もまだない: 触っていないところでは、ずれた値が聞こえていた。
//! - 触っているあいだに、先のほうだけも動いた。
//!
//! 先ごとの動きは、いつもと同じに溜めておき、線を作るときに、要らないものをやめる。だから、どの先にも、自分の線に戻る道がある。

use aoto_core::{
    line_to, mover, Envelope, Hand, Host, LineTarget, MacroId, ParamValue, Project, Rack, Through,
    TrackId,
};

/// 手が動かしたもの 1 つ。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Grip {
    /// 並びの何番めのコマンドか (0 始まり)。
    pub(crate) command: usize,
    pub(crate) host: Host<TrackId>,
    pub(crate) target: LineTarget,
    pub(crate) before: ParamValue,
    pub(crate) moved: bool,
    /// つまみを、マクロだけが動かしたなら。
    pub(crate) by: Option<Riding>,
    /// 手の動きの値を、つまみの値に直す道。マクロそのものと、じかに動かしたつまみには、ない。
    through: Option<Through>,
}

/// マクロに回された先。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Riding {
    pub(crate) through: Through,
    /// 触る前に、マクロの置くところにあったか。
    pub(crate) aligned: bool,
}

impl Riding {
    pub(crate) const fn r#macro(&self) -> LineTarget {
        LineTarget::Macro {
            r#macro: self.through.r#macro,
        }
    }

    /// `lines` (クリップ 1 つか、曲のもの) で、自分の線が要るか。要らなければ、マクロの線で、聞こえたとおりになる。
    pub(crate) fn needs_own(&self, lines: &[Envelope]) -> bool {
        let own = self.through.target.place();
        line_to(lines, own.into()).is_some()
            || !self.aligned && line_to(lines, self.r#macro()).is_none()
    }

    /// マクロが、いまも同じ範囲で回しているか。
    pub(crate) fn still(&self, racks: &[Rack]) -> bool {
        let mut macros = racks.iter().flat_map(|own| &own.macros);
        let own = macros.find(|own| own.id == self.through.r#macro);
        own.is_some_and(|own| own.targets.contains(&self.through.target))
    }

    /// マクロが `share` にあるとき、先が `value` か。
    pub(crate) fn puts(&self, share: ParamValue, value: ParamValue) -> bool {
        let share = share.number();
        share.and_then(|share| reached(&self.through, share)) == Some(value)
    }
}

impl Grip {
    pub(crate) const fn at(&self) -> (Host<TrackId>, LineTarget) {
        (self.host, self.target)
    }

    /// 手の動きの値 `value` にしたときの、この値。
    pub(crate) fn reached(&self, value: ParamValue) -> Option<ParamValue> {
        match self.through {
            None => self.target.accept(value).ok(),
            Some(through) => reached(&through, value.number()?),
        }
    }

    /// 手 `hand` の、つまみのほうか。
    pub(crate) fn is_of(&self, hand: &Hand) -> bool {
        (self.command, self.host, self.target) == (hand.command, hand.track, hand.target.into())
    }

    pub(crate) fn is_whole(&self) -> bool {
        self.target.straight().is_err()
    }
}

/// マクロが `share` にあるときの、先の値。
fn reached(through: &Through, share: f32) -> Option<ParamValue> {
    let own = through.target;
    own.place().accept(own.at(share).into()).ok()
}

/// 手 `hands` が動かしたもの。マクロは、その先のすぐ前に入る。`project` は、動かしたあとの文書。
pub(crate) fn grips(project: &Project, hands: &[Hand]) -> Vec<Grip> {
    let mut all = Vec::with_capacity(hands.len() + 1);
    let mut last: Option<(usize, MacroId)> = None;
    let mut turned = false;
    for hand in hands {
        let target = hand.target.into();
        let grip = Grip {
            command: hand.command,
            host: hand.track,
            target,
            before: hand.before,
            moved: hand.moved,
            by: None,
            through: hand.through,
        };
        let Some(through) = hand.through else {
            all.push(grip);
            continue;
        };
        let riding = Riding {
            through,
            aligned: through.target.is_at(through.before, hand.before),
        };
        let share = project.line_value(hand.track, riding.r#macro());
        if last != Some((hand.command, through.r#macro)) {
            last = Some((hand.command, through.r#macro));
            let before = ParamValue::Number(through.before);
            let same = |own: &&Hand| {
                let by = own.through.map(|own| own.r#macro);
                own.command == hand.command && by == Some(through.r#macro)
            };
            turned = share != Some(before) || hands.iter().filter(same).any(|own| own.moved);
            all.push(Grip {
                target: riding.r#macro(),
                before,
                moved: turned,
                through: None,
                ..grip
            });
        }
        // 同じ依頼で、先のほうも動いていたら、マクロだけが動かしたのではない。
        let now = project.stored(hand.track, hand.target);
        let only = share.zip(now).is_some_and(|(at, own)| riding.puts(at, own));
        all.push(Grip {
            by: only.then_some(riding),
            moved: turned,
            ..grip
        });
    }
    all
}

/// 手 `hands` が触る、つまみと、マクロ。
pub(crate) fn touched(hands: impl Iterator<Item = Hand>) -> Vec<(Host<TrackId>, LineTarget)> {
    let mut all = Vec::new();
    for hand in hands {
        all.push((hand.track, hand.target.into()));
        let turned = hand.through.map(|own| own.r#macro);
        let turned = turned.map(|r#macro| (hand.track, LineTarget::Macro { r#macro }));
        all.extend(turned.filter(|own| !all.contains(own)));
    }
    all
}

/// `lines` の中で、`target` を動かす線。マクロの位置なら、マクロの線。
pub(crate) fn driving<'a>(
    lines: &'a [Envelope],
    racks: &[Rack],
    target: LineTarget,
) -> Option<&'a Envelope> {
    target
        .straight()
        .map_or_else(|_| line_to(lines, target), |own| mover(lines, racks, own))
}
