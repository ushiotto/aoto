//! 触り終えたものを、線にする。

use aoto_core::{
    line_to, merged, opened_to, Automated, Beats, Clip, ClipId, Command, CommandError, Drawn, Host,
    LineTarget, Ref, ResumeScope, Track, TrackId, Written, MAX_ENVELOPES_PER_CLIP,
};
use aoto_ipc::{Expected, MacroWritten, Request, WriteRefusalReason};

use super::{clip_of, Pass, Refusal};
use crate::{App, Entry};

/// 書くばかりになった線 1 つ。
struct Ready {
    hand: Option<String>,
    track: TrackId,
    clip: ClipId,
    target: LineTarget,
    /// 新しい線か。
    is_new: bool,
    full: bool,
    line: Drawn,
}

/// 手 1 つの、書くばかりになったもの。
#[derive(Default)]
struct Group {
    lines: Vec<Ready>,
    /// 書いたマクロと、マクロの線も書いたか。
    macros: Vec<(Pass, bool)>,
    /// 書いた線が動かすようになる、手の触ったもの。
    resumed: Vec<(TrackId, Automated)>,
}

pub(super) fn length(clip: &Clip) -> Beats {
    Beats::from_f64(clip.length_beats).unwrap_or(Beats::ZERO)
}

/// いま `pass` を書いたら、`clip` のどの線になるか。
pub(super) fn needed(pass: &Pass, clip: &Clip) -> LineTarget {
    pass.by
        .filter(|own| !own.needs_own(&clip.envelopes))
        .map_or(pass.target, |own| own.r#macro())
}

/// マクロの線 `whole` が、先 `pass` の動きのすべてか。マクロが点の上限で先に止まっていても、そこまではそう。
fn is_covered(pass: &Pass, whole: &Pass, clip: &Clip) -> bool {
    needed(pass, clip) == whole.target && (pass.end == whole.end || pass.full || whole.full)
}

/// `pass` が、`whole` と一緒に、それに回されたものか。
fn rides(pass: &Pass, whole: &Pass) -> bool {
    pass.by.is_some_and(|own| own.r#macro() == whole.target)
        && (pass.clip, pass.launch, pass.from) == (whole.clip, whole.launch, whole.from)
        && pass.hand == whole.hand
}

/// 終わったものを、1 つの編集にするものどうしに分ける: 手ごとに、触った順。同じ線は、触った順に、1 つずつ重ねる。マクロと、それに回された
/// 先は、いつも一緒。
fn grouped(done: Vec<Pass>) -> Vec<Vec<Pass>> {
    let mut groups: Vec<Vec<Pass>> = Vec::new();
    let mut rest = done;
    while !rest.is_empty() {
        let first = rest.remove(0);
        let whole = first.is_whole();
        let own: Vec<Pass> = rest
            .extract_if(.., |pass| whole && rides(pass, &first))
            .collect();
        let own: Vec<Pass> = std::iter::once(first).chain(own).collect();
        let same = |known: &Pass| {
            let mut own = own.iter();
            own.any(|own| (own.clip, own.target) == (known.clip, known.target))
        };
        let again = groups.iter().flatten().any(same);
        let hand = own.first().and_then(|own| own.hand.clone());
        let hands = |group: &&mut Vec<Pass>| group.iter().all(|own| own.hand == hand);
        match groups.iter_mut().rfind(hands).filter(|_| !again) {
            Some(group) => group.extend(own),
            None => groups.push(own),
        }
    }
    groups
}

impl App {
    /// 書いてよいものを書く。1 つの手のものは、まとめて 1 つの編集にする。返すのは、記録に書き留めるもの。
    pub(super) fn draw_done(&mut self) -> Vec<Entry> {
        let passes = std::mem::take(&mut self.writer.passes);
        let (done, open): (Vec<Pass>, _) = passes.into_iter().partition(Pass::is_done);
        self.writer.passes = open;
        let before = self.document.session().revision();
        let mut entries = Vec::new();
        let mut lines = Vec::new();
        for group in grouped(done) {
            let own: Vec<_> = group.iter().map(|own| (own.clip, own.target)).collect();
            if let Some(entry) = self.draw(group) {
                entries.push(entry);
                lines.extend(own);
            }
        }
        if !entries.is_empty() {
            self.document.overtake(before, lines);
        }
        entries
    }

    /// 手 1 つの線を、まとめて書く。
    fn draw(&mut self, mut passes: Vec<Pass>) -> Option<Entry> {
        let mut group = Group::default();
        let wholes: Vec<Pass> = passes.extract_if(.., |pass| pass.is_whole()).collect();
        for whole in wholes {
            let own: Vec<Pass> = passes.extract_if(.., |pass| rides(pass, &whole)).collect();
            for refusal in self.ready_macro(&whole, &own, &mut group) {
                self.writer.refuse(refusal);
            }
        }
        for pass in passes {
            if let Err(reason) = self.add(&pass, &mut group) {
                self.writer.refuse((reason, Some(pass.own())));
            }
        }
        let own = &group.lines;
        let (Some(first), launches) = (own.first(), self.sound.launches(&self.document)) else {
            return None;
        };
        let hand = first.hand.clone();
        let lines: Vec<Drawn> = own.iter().map(|own| own.line.clone()).collect();
        if let Err(error) = self.document.draw(&lines, &launches) {
            let reason = match error {
                CommandError::TooManyParts { .. } => WriteRefusalReason::DocumentFull,
                _ => WriteRefusalReason::Gone,
            };
            for own in own {
                self.writer.refuse((reason, Some((own.track, own.target))));
            }
            return None;
        }
        for (track, target) in &group.resumed {
            // ここからは、書いた線が鳴る。先もトラックも、いま書いたところにある。
            let resume = Command::EnvelopeResume {
                scope: ResumeScope::Value {
                    track: Host::Track(Ref::Id { id: *track }),
                    target: (*target).into(),
                },
            };
            drop(self.document.dispatch(&resume, None, &launches));
        }
        for own in own.iter().filter(|own| own.full) {
            let reason = WriteRefusalReason::TooManyPoints;
            self.writer.refuse((reason, Some((own.track, own.target))));
        }
        // 同じつまみに、もう触っているもの: ここまでの値は、いまの段のもの。
        let lines_of = own
            .iter()
            .map(|own| (Host::Track(own.track), own.target))
            .chain(
                group
                    .resumed
                    .iter()
                    .map(|own| (Host::Track(own.0), own.1.into())),
            );
        let targets: Vec<(Host<TrackId>, LineTarget)> = lines_of.collect();
        self.begin_passes_anew(&targets);
        let macros = self.written_macros(&group);
        self.writer.wrote(macros);
        let mut commands: Vec<Command> = lines.iter().map(|own| own.command.clone()).collect();
        let expected = Expected::NOTHING;
        let told = match commands.pop() {
            Some(command) if commands.is_empty() => Request::Dispatch {
                command,
                expected,
                gesture: hand,
            },
            last => {
                commands.extend(last);
                Request::Batch {
                    commands,
                    expected,
                    gesture: hand,
                }
            }
        };
        self.writer.written.push(told);
        Some(Entry::Draw { lines })
    }

    /// 同じつまみ `targets` に触っているもの: ここまでの値は、いま書いた段のもの。
    pub(crate) fn begin_passes_anew(&mut self, targets: &[(Host<TrackId>, LineTarget)]) {
        let since = self.document.session().position();
        let passes = self.writer.passes.iter_mut();
        for pass in passes.filter(|pass| targets.contains(&pass.at())) {
            pass.since = since;
        }
    }

    /// マクロ `whole` と、それに回された先 `own` を書いた線を、`group` に足す。自分の線の要る先が 1 つでも入らなければ、マクロの線も書かない:
    /// マクロの線だけでは、その先が、聞こえたのと違うものになる。返すのは、書かなかったものと、その理由。
    fn ready_macro(&self, whole: &Pass, own: &[Pass], group: &mut Group) -> Vec<Refusal> {
        let Ok((_, clip)) = self.place_of(whole) else {
            return vec![(WriteRefusalReason::Gone, Some(whole.own()))];
        };
        let (covered, beside): (Vec<&Pass>, Vec<&Pass>) =
            own.iter().partition(|pass| is_covered(pass, whole, clip));
        let mut refusals = Vec::new();
        for pass in beside {
            let refused = self.add(pass, group).err();
            refusals.extend(refused.map(|reason| (reason, Some(pass.own()))));
        }
        let mut line = false;
        if let Some((reason, _)) = refusals.first() {
            refusals.push((*reason, Some(whole.own())));
        } else if !covered.is_empty() {
            match self.add(whole, group) {
                Ok(()) => line = true,
                Err(reason) => refusals.push((reason, Some(whole.own()))),
            }
        }
        if line {
            let knobs = covered.iter().filter_map(|own| own.target.straight().ok());
            group.resumed.extend(knobs.map(|own| (whole.track, own)));
        }
        group.macros.push((whole.clone(), line));
        refusals
    }

    /// `pass` を書いた線を、`group` に足す。
    fn add(&self, pass: &Pass, group: &mut Group) -> Result<(), WriteRefusalReason> {
        let ready = self.ready(pass, &group.lines)?;
        let knob = pass.target.straight().ok();
        group.resumed.extend(knob.map(|own| (pass.track, own)));
        group.lines.push(ready);
        Ok(())
    }

    /// 書いたマクロの知らせ。じかに動かした先の線も、マクロの線の横にある。
    fn written_macros(&self, group: &Group) -> Vec<MacroWritten> {
        let told = |(whole, line): &(Pass, bool)| {
            let (track, _) = self.place_of(whole).ok()?;
            let r#macro = whole.target.straight().err()?;
            let mut macros = track.racks.iter().flat_map(|own| &own.macros);
            let turned = &macros.find(|own| own.id == r#macro)?.targets;
            let lines = group.lines.iter().filter(|own| own.clip == whole.clip);
            let beside = lines.filter_map(|own| own.target.straight().ok());
            let beside: Vec<Automated> = beside
                .filter(|target| turned.iter().any(|own| own.place() == *target))
                .collect();
            (*line || !beside.is_empty()).then_some(MacroWritten {
                track: Host::Track(whole.track),
                r#macro,
                line: *line,
                beside,
            })
        };
        group.macros.iter().filter_map(told).collect()
    }

    fn place_of(&self, pass: &Pass) -> Result<(&Track, &Clip), WriteRefusalReason> {
        let project = self.document.session().project();
        let mut tracks = project.tracks.iter();
        let track = tracks.find(|own| own.id == pass.track);
        let clip = clip_of(project, pass.track, pass.clip);
        track.zip(clip).ok_or(WriteRefusalReason::Gone)
    }

    /// `pass` を書いた線。`others` は、一緒に書くもの。
    fn ready(&self, pass: &Pass, others: &[Ready]) -> Result<Ready, WriteRefusalReason> {
        let (track, clip) = self.place_of(pass)?;
        let end = Beats::from_ticks(pass.end.unwrap_or(pass.last.1));
        // 触っていないところは、いままで動かしていた線のまま。マクロの線なら、それを先の値で。
        let old = match pass.target.straight() {
            Ok(own) => opened_to(&clip.envelopes, &track.racks, own),
            Err(_) => line_to(&clip.envelopes, pass.target).cloned(),
        };
        let is_new = line_to(&clip.envelopes, pass.target).is_none();
        let new = others
            .iter()
            .filter(|own| own.is_new && own.clip == pass.clip);
        if is_new && clip.envelopes.len() + new.count() >= MAX_ENVELOPES_PER_CLIP {
            return Err(WriteRefusalReason::TooManyEnvelopes);
        }
        let old = old.as_ref();
        let (points, full) = match merged(old, pass.before, length(clip), &pass.stroke, end) {
            Written::Whole(points) => (points, pass.full),
            Written::Until(_, points) => (points, true),
            Written::Full => return Err(WriteRefusalReason::TooManyPoints),
            Written::Untouched => return Err(WriteRefusalReason::Late),
        };
        Ok(Ready {
            hand: pass.hand.clone(),
            track: pass.track,
            clip: pass.clip,
            target: pass.target,
            is_new,
            full,
            line: Drawn {
                command: Command::EnvelopeSet {
                    track: pass.track.into(),
                    scene: pass.clip.into(),
                    target: pass.target.into(),
                    points,
                },
                since: pass.since,
            },
        })
    }
}
