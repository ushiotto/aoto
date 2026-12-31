//! 重ねて弾いた音を、録り終える前に、次の周からクリップから鳴らす。
//!
//! - **置くものと同じ道から取る。** 「いま終えたら置くもの」([`Live::noted`]) から、もう鳴らしてよいものだけを抜く。だから、聞こえたものと
//!   置かれるものは食い違わない。文書・Undo・revision・ファイルには触らず、鳴らす側へ渡す計画だけが替わる ([`Dub`])。
//! - **鳴らしてよいのは、手の音が、置くところでも終わってから** ([`Noting::is_over`](crate::noting::Noting::is_over))。同じ 1 度を、
//!   手とクリップの両方では鳴らさない。押さえたままの鍵は、離すまで足さない。1 度足したものは、終えるまで抜かない。
//! - **計画は、次に鳴る番が [`MARGIN_MS`] より近づいたときに 1 度作る。** そのときまでに弾いたものを、まとめて足す: 鍵 1 つごとではなく、
//!   1 周から [`MARGIN_MS`] を引いた長さに、多くて 1 度になる (それより短い周なら、離すたびに、見回りごとに 1 度まで)。周の頭で作ると、頭のノートに間に合わない。
//! - **間に合わなければ、1 周あとから鳴る。** 鳴らしているクリップに足したノートは、次の発音の拍から鳴るだけで、途中からは決して鳴らない。
//! - **置いたら、文書の ID で鳴る。** 仮の ID は、置いた瞬間に鳴っていた発音が、文書の ID をもらうまでのもの。1 周したら忘れる。

use std::collections::BTreeSet;
use std::sync::Arc;

use aoto_core::{Beats, ClipContent, ClipId, Note, NoteId, Noted, Project};
use aoto_engine::plan::Dub;

use crate::note_recording::{Live, NoteRecordings};
use crate::noting::From;
use crate::{App, Document};

/// 次に鳴る番の、どれだけ前に計画を渡すか。見回り (50 ms ごと) と音のバッファより、ずっと長い。
const MARGIN_MS: f64 = 250.0;
/// 置いたあと、仮の ID を覚えておく、いちばん短い時間。
const LEAST_MS: u64 = 1_000;

/// 重ねて聞かせているもの。
#[derive(Debug, Default)]
pub(crate) struct Overdub {
    /// 足したノートの並びと、もとにした文書の並び。
    added: Option<Added>,
    /// 前に見たときの、離した鍵の数。すべて足してあれば、次の鍵を離すまで、見るものはない。
    seen: Option<usize>,
    settled: Option<Settled>,
}

#[derive(Debug)]
struct Added {
    base: Arc<Vec<Note>>,
    /// 足したものだけ。
    own: Vec<Note>,
    /// `base` のうしろに `own`。
    all: Arc<Vec<Note>>,
    /// `own` の ID の順。
    ids: Vec<NoteId>,
}

/// 置いたもの。
#[derive(Debug)]
struct Settled {
    clip: ClipId,
    passed: Vec<(NoteId, NoteId)>,
    /// 忘れる時刻 (鳴らす側の時計、ミリ秒)。
    until_ms: u64,
}

fn id_of(take: u32, of: From) -> NoteId {
    // 鍵の数は、クリップ 1 つのノートの数まで。
    let press = u32::try_from(of.press).unwrap_or(u32::MAX);
    NoteId::passing(take, press, of.second)
}

impl Overdub {
    fn has(&self, id: NoteId) -> bool {
        let own = self.added.as_ref();
        own.is_some_and(|own| own.ids.binary_search(&id).is_ok())
    }
}

impl NoteRecordings {
    /// いまの文書に置くなら入るもののうち、もう鳴らしてよいもの。`now` がなければ (音が止まっている)、もう足してあるものだけ。
    /// 返すのは、ノートと、その鍵の数。
    fn ripe(&self, live: &Live, project: &Project, now: Option<Beats>) -> (Vec<Note>, usize) {
        let clip = live.into.and_then(|clip| project.clip_wherever(clip));
        let Some(clip) = clip else {
            return (Vec::new(), 0);
        };
        let placing = live.now(now.unwrap_or(Beats::ZERO)).noted(project);
        let notes = placing.noted.notes.iter().zip(&placing.of);
        // 長さより後ろのものは、置くときにも落ちる ([`Noted::commands`])。
        let notes = notes.filter(|(note, _)| note.start < clip.length_beats);
        let notes = notes.map(|(note, of)| (note, *of, id_of(live.number, *of)));
        let ripe = notes.filter(|(_, of, id)| {
            now.is_some_and(|now| live.own.is_over(*of, now)) || self.over.has(*id)
        });
        let (own, presses): (Vec<Note>, BTreeSet<usize>) = ripe
            .map(|(note, of, id)| (note.with_id(id), of.press))
            .unzip();
        (own, presses.len())
    }

    /// まだ足していないもののうち、次に鳴る番が近いものがあるか。
    pub(crate) fn is_due(&mut self, project: &Project, now: Option<Beats>) -> bool {
        let (Some(live), Some(now)) = (&self.live, now) else {
            return false;
        };
        let released = live.own.released();
        let lap = live.own.lap().map_or(0, Beats::ticks);
        if lap == 0 || self.over.seen == Some(released) {
            return false;
        }
        let tempo = project.time().tempo().at(now).get();
        let margin = Beats::from_f64(MARGIN_MS / 60_000.0 * tempo).unwrap_or(Beats::ZERO);
        // 置くところを決めるのは、弾いた数だけ重い。見回りのたびには、しない。
        let id = |press| NoteId::passing(live.number, press, false);
        let added = |press| u32::try_from(press).is_ok_and(|press| self.over.has(id(press)));
        let by = now.saturating_add(margin);
        if !live.own.may_come_round(by, live.quantize, added) {
            return false;
        }
        let (ripe, _) = self.ripe(live, project, Some(now));
        let at = now.ticks() % lap;
        let mut new = ripe.iter().filter(|note| !self.over.has(note.id));
        new.any(|note| {
            let start = Beats::from_f64(note.start).map_or(0, Beats::ticks);
            let wait = if start > at {
                start - at
            } else {
                (start + lap).saturating_sub(at)
            };
            wait <= margin.ticks()
        })
    }

    /// `document` に重ねるもの。渡すたびに作り直す: 録っているあいだに文書が変わっても、重ねたものは残る。
    pub(crate) fn dub(&mut self, document: &Document, now: Option<Beats>) -> Option<Dub> {
        let project = document.session().project();
        let live = self.live.as_ref();
        let live = live.filter(|own| own.document == document.id());
        let clip = live.and_then(|own| project.clip_wherever(own.into?));
        let (Some(live), Some(clip)) = (live, clip) else {
            (self.over.added, self.over.seen) = (None, None);
            return self.settled(None, None);
        };
        let ClipContent::Notes(base) = &clip.content else {
            return None;
        };
        let (own, presses) = self.ripe(live, project, now);
        let released = live.own.released();
        let id = clip.id;
        let same = |added: &Added| Arc::ptr_eq(&added.base, base) && added.own == own;
        // 変わっていなければ、同じ並びを渡す: 鳴らす側は、索引を作り直さない。
        let added = self.over.added.take().filter(same).unwrap_or_else(|| {
            let all = base.iter().chain(&own).cloned().collect();
            let mut ids: Vec<NoteId> = own.iter().map(|note| note.id).collect();
            ids.sort_unstable();
            Added {
                base: Arc::clone(base),
                own,
                all: Arc::new(all),
                ids,
            }
        });
        let all = (!added.own.is_empty()).then(|| Arc::clone(&added.all));
        self.over.added = Some(added);
        self.over.seen = (presses == released).then_some(released);
        self.settled(Some(id), all)
    }

    fn settled(&self, clip: Option<ClipId>, notes: Option<Arc<Vec<Note>>>) -> Option<Dub> {
        let settled = self.over.settled.as_ref();
        match (clip, notes) {
            (Some(clip), Some(notes)) => {
                let own = settled.filter(|own| own.clip == clip);
                Some(Dub::new(
                    clip,
                    Some(notes),
                    own.map_or_default(|own| own.passed.clone()),
                ))
            }
            _ => settled.map(|own| Dub::new(own.clip, None, own.passed.clone())),
        }
    }
}

impl App {
    /// 録っていた `live` を置いた: `noted` の先頭から `count` 個 (長さ `length` より後ろのものを除く) が、クリップの並びの最後にある。
    /// 聞かせていたものが、鳴っている途中で切れないように、置いた ID を覚える。
    pub(crate) fn settle_the_dub(
        &mut self,
        live: &Live,
        (noted, of): (&Noted, &[From]),
        (count, length): (usize, f64),
    ) {
        let project = self.document.session().project();
        let clip = live.into.and_then(|clip| project.clip_wherever(clip));
        // 音の流れがなければ、鳴っている発音もない。
        let heard = self.sound.playhead(&self.document);
        let (Some(clip), Some(heard)) = (clip, heard) else {
            return;
        };
        let there = clip.notes();
        let placed = there.iter().skip(there.len().saturating_sub(count));
        let from = noted.notes.iter().zip(of);
        let from = from.filter(|(note, _)| note.start < length);
        let passed: Vec<_> = from
            .zip(placed)
            .map(|((_, of), note)| (id_of(live.number, *of), note.name()))
            .filter(|(id, _)| self.notes.over.has(*id))
            .collect();
        let tempo = project.time().tempo().at(heard.position).get();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "クリップの長さは 1,024 拍まで、テンポは正: u64 に入る"
        )]
        let lap_ms = (length * 60_000.0 / tempo).ceil() as u64;
        self.notes.over.settled = (!passed.is_empty()).then(|| Settled {
            clip: clip.id,
            passed,
            until_ms: heard.at_ms.saturating_add(lap_ms.max(LEAST_MS)),
        });
    }

    /// 置いてから 1 周したら、仮の ID を忘れる。計画は作り直さない: もう、どの発音も使っていない。
    pub(crate) fn let_the_dub_go(&mut self) {
        let Some(until) = self.notes.over.settled.as_ref().map(|own| own.until_ms) else {
            return;
        };
        let heard = self.sound.playhead(&self.document);
        if heard.is_none_or(|heard| heard.at_ms >= until) {
            self.notes.over.settled = None;
            // まだ録っているほうの、足したノートは残す。
            let dub = self.document.dub();
            let dub =
                dub.and_then(|own| Some(Dub::new(own.clip(), Some(own.notes()?.clone()), vec![])));
            self.document.dub_over(dub);
        }
    }
}
