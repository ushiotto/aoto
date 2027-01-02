//! 線が動かしている値を、画面に送る ([`MovingFeed`])。

use aoto_core::{ClipId, Moment, ParamValue, Revision, TrackId};
use aoto_ipc::{DocumentId, MovingChange, MovingTarget};

use crate::lines::Lines;
use crate::App;

/// 先の並びを決めるもの ([`Moment::lined`])。同じなら、並びも同じ: 作り直さない。
#[derive(PartialEq)]
struct Cause {
    document: DocumentId,
    revision: Revision,
    clips: Vec<(TrackId, ClipId)>,
    away: Vec<TrackId>,
    placed: Vec<ClipId>,
    rolling: bool,
}

impl Cause {
    fn of(app: &App, moment: &Moment<'_>) -> Self {
        let clips = moment.movers.clips.iter();
        Self {
            document: app.document().id(),
            revision: app.document().session().revision(),
            clips: clips.map(|(track, clip, _)| (*track, *clip)).collect(),
            away: moment.movers.away.clone(),
            placed: moment.placed(),
            rolling: moment.rolling,
        }
    }
}

/// 線が動かしている値のうち、画面に最後に送ったもの。変わったときにだけ送り、先の並びは、替わったときにだけ載せる。
#[derive(Default)]
pub struct MovingFeed {
    /// いまの並びを決めたもの。音声がまだ 1 度も鳴っていなければ、ない: 並びは空。
    cause: Option<Cause>,
    targets: Vec<MovingTarget>,
    /// 並びの番号。
    list: u32,
    /// 画面が持っている並びの文書と番号と、値。
    sent: Option<(DocumentId, u32, Vec<Option<ParamValue>>)>,
}

impl MovingFeed {
    /// いま送るもの。窓が見えていないあいだは、呼ばずに [`forget`](Self::forget) する: 何も数えない。見えるようになったら、変わって
    /// いなくても、並びごと 1 度送る。位置に関わる変更がまだ当たっていなければ、何も送らない: 画面は、前の値のまま。
    pub fn next(&mut self, app: &App) -> Option<MovingChange> {
        let values = match Lines::now(app) {
            Some(lines) => self.read(app, &lines.moment(app)),
            // 当たるのを待つ。
            None if app.heard().is_some() => return None,
            None => {
                self.cause = None;
                self.list_is(Vec::new());
                Vec::new()
            }
        };
        let document = app.document().id();
        let known = self.sent.as_ref();
        let known = known.filter(|own| (own.0, own.1) == (document, self.list));
        if known.is_some_and(|own| own.2 == values) {
            return None;
        }
        let targets = known.is_none().then(|| self.targets.clone());
        self.sent = Some((document, self.list, values.clone()));
        Some(MovingChange {
            document,
            list: self.list,
            targets,
            values,
        })
    }

    /// 画面が、並びを持っていない (開いた、開き直した、見えていなかった)。次は、並びごと送る。
    pub fn forget(&mut self) {
        self.sent = None;
    }

    fn read(&mut self, app: &App, moment: &Moment<'_>) -> Vec<Option<ParamValue>> {
        let cause = Cause::of(app, moment);
        if self.cause.as_ref() != Some(&cause) {
            let lined = moment.lined().into_iter();
            self.list_is(
                lined
                    .map(|(track, target)| MovingTarget { track, target })
                    .collect(),
            );
            self.cause = Some(cause);
        }
        let targets = self.targets.iter();
        targets
            .map(|own| moment.moving(own.track, own.target))
            .collect()
    }

    /// 並びを `targets` にする。替わったときにだけ、番号を進める。
    fn list_is(&mut self, targets: Vec<MovingTarget>) {
        if self.targets != targets {
            self.list = self.list.wrapping_add(1);
            self.targets = targets;
        }
    }
}
