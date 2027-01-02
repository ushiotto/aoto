//! バウンス: トラックの音を、チェーンを出たところで書き出し、新しいオーディオトラックにする ([`aoto_ipc::Request::Bounce`])。
//!
//! 鳴らすのは、頼まれたときのプロジェクトの写し ([`Project::up_to_chain`])。もとのストリップは音に入らず、確定のときに、新しいトラックへ写す。
//! 確定は、いまあるコマンドを並べた 1 つの編集 ([`Bouncing::commands`])。通らないものは、ファイルを置く前に断る: 同じ並びを、文書の写しに
//! 1 度当ててみる ([`Bouncing::rehearse`])。頼まれたときにも、仮のアセットで当てて、鳴らす前に断る。
//!
//! 曲は、写しに残ったもの (もとのトラックと、その鍵) の配置がすべて終わるまで、止めずに鳴らす: 余韻のあいだも、鍵で下がる。
//! 終わりの、ちょうど 0 のところは、少し ([`extra`]) だけ書く。

use std::sync::Arc;

use aoto_core::{
    tidy_name, AssetSource, Automated, Beats, Clip, ClipId, ClipRef, Command, CommandError,
    EnvelopePoint, FollowAction, FollowDeed, FollowUnit, Host, Identity, Launch, LineHomeRef,
    LineTarget, MixParam, Project, Runtime, SceneId, SceneRef, Session, SongPosition, Track,
    TrackId, TrackRef, MAX_AUDIO_CLIP_BEATS, MAX_ENVELOPE_POINTS, MIN_PLACEMENT,
};
use aoto_engine::{song_end, song_frames, Export, Extent, Levels, Piece, Play, Stats, Tail};
use aoto_file::assets::{prepare_made, AssetFolder, Held, Making, Ready, Task};
use aoto_file::{FileError, Files, Progress};
use aoto_ipc::{BounceKept, BounceOrder, BounceReport, BounceWhat, SampleState, SampleStatus};

use crate::bounce_lines::{along_the_song, sounding, written_out, Rests};
use crate::bounce_marks::{fits_whole, Marks, Pacing};
use crate::exports::{Ending, Sounds, EXPORT_RATES};
use crate::jobs::Stopped;
use crate::recording::sound_name;
use crate::samples::{has_room_for, SAMPLE_BUDGET_BYTES};
use crate::song_pace::SongPace;
use crate::Error;

/// 周の数の上限。
const MAX_TURNS: u16 = BounceOrder::MAX_TURNS;
/// クリップの終わりより先まで書く長さ (秒の逆数)。区間の終わりのフェードも、折り返しで混ぜるところも、書いた音の中に収まる。
const EXTRA_PER_SECOND: u32 = 100;
/// 出力が動いていないときの、サンプルレート。
pub(crate) const DEFAULT_RATE: u32 = 48_000;

/// バウンスを断る理由。どれも、何も変えていない。
#[derive(Debug, thiserror::Error)]
pub enum BounceError {
    #[error(
        "track {track} is a return or a group: it has no clips to bounce. \
         Bounce the tracks that feed it, or write its sound to a file with `aoto render <FOLDER> --song --stems`"
    )]
    NoClips { track: TrackRef },
    #[error(
        "the track has nothing in the song. Put a clip there (arrange-add), or bounce a clip in its slot"
    )]
    EmptySong,
    #[error("the project has no scenes, and a bounce of the song needs one. Add a scene (scene-add) first")]
    NoScene,
    #[error("the number of turns must be 1 to {MAX_TURNS}, found {found}")]
    Turns { found: u16 },
    #[error(
        "{turns} turns are {beats} beats long, and a clip holds at most {MAX_AUDIO_CLIP_BEATS}"
    )]
    TooLong { turns: u16, beats: f64 },
    #[error(
        "written out along the song, what moves the volume, pan or a send of the track is a line of {points} points, \
         and a line holds at most {MAX_ENVELOPE_POINTS}. Make those envelopes simpler, or bounce the clips in their slots"
    )]
    LongLine { points: usize },
    #[error(
        "the track is the key of a compressor on {tracks}. Leave out --replace: \
         the track then stays, muted, and is still heard as the key"
    )]
    IsKey { tracks: String },
    #[error(
        "these sounds cannot be read, so the bounce would lack them: {names}. See `aoto asset-verify`"
    )]
    Unready { names: String },
    #[error("it is silent there, so there is nothing to bounce")]
    Silent,
    #[error(
        "the new sound would not fit into the memory for sounds, so it would not be heard. \
         Bounce less, or choose a lower --sample-rate"
    )]
    NoMemory,
    #[error("sample rate must be between {} and {}", EXPORT_RATES.start(), EXPORT_RATES.end())]
    SampleRate,
}

/// 頼まれたことを、いまの文書のもの (ID) に決めたもの。
#[derive(Debug, Clone)]
pub(crate) struct Bouncing {
    /// 頼まれたときの、もとのトラックと、鳴らす曲の進み方。クリップは曲に置かれていないので、曲の頭のテンポで鳴らす。
    source: Track,
    pace: SongPace,
    what: What,
    replace: bool,
    sample_rate: u32,
}

#[derive(Debug, Clone)]
enum What {
    /// もとのトラックの、最後の配置の終わり。
    Song { end: Beats },
    Clip {
        scene: SceneId,
        clip: Box<Clip>,
        turns: u16,
        settled: bool,
    },
}

/// 鳴らして書くのに要るもの。文書には触らない。
pub(crate) struct Performance {
    project: Project,
    runtime: Runtime,
    sounds: Sounds,
    track: TrackId,
    name: String,
    play: Play,
    extent: Extent,
    sample_rate: u32,
}

/// 書き終えた音の要約。
#[derive(Debug, Clone)]
pub(crate) struct Heard {
    pub(crate) rests: Rests,
    stats: Stats,
    cut_off_db: Option<f64>,
    /// 上限に入らず、少しずつ読んで鳴らした音の名前。
    streamed: Vec<String>,
}

impl Bouncing {
    pub(crate) fn of(
        session: &Session,
        order: &BounceOrder,
        sample_rate: u32,
    ) -> Result<Self, Error> {
        if !EXPORT_RATES.contains(&sample_rate) {
            return Err(BounceError::SampleRate.into());
        }
        let project = session.project();
        let source = match project.track_to_bounce(order.track) {
            Err(CommandError::NoClips { track, .. }) => {
                return Err(BounceError::NoClips { track }.into())
            }
            found => found?,
        };
        if order.what == BounceWhat::Song && project.scenes.is_empty() {
            return Err(BounceError::NoScene.into());
        }
        let what = match order.what {
            BounceWhat::Song => What::Song {
                end: whole_song(source)?,
            },
            BounceWhat::Clip {
                scene,
                turns,
                settled,
            } => {
                if !(1..=MAX_TURNS).contains(&turns) {
                    return Err(BounceError::Turns { found: turns }.into());
                }
                let (_, clip) = project.clip(source.id.into(), scene.into())?;
                What::Clip {
                    clip: Box::new(clip.clone()),
                    scene: project.scene_id(scene)?,
                    turns,
                    settled,
                }
            }
        };
        if order.replace {
            is_no_key(project, source.id)?;
        }
        let own = Self {
            source: source.clone(),
            pace: match what {
                What::Song { .. } => SongPace::of(project),
                What::Clip { .. } => SongPace::off_the_song(project),
            },
            what,
            replace: order.replace,
            sample_rate,
        };
        let beats = own.length().to_f64();
        if let What::Clip { turns, .. } = own.what {
            if beats > MAX_AUDIO_CLIP_BEATS {
                return Err(BounceError::TooLong { turns, beats }.into());
            }
        }
        // 余韻は、まだ分からない。確定のときに、書けた長さで確かめ直す。
        let frames = own.pace.frame(own.length(), sample_rate).max(1);
        own.rehearse(session, &own.stand_in(frames), &Rests::default())?;
        Ok(own)
    }

    /// 書く長さ (曲なら、余韻のほか)。
    fn length(&self) -> Beats {
        match &self.what {
            What::Song { end } => *end,
            What::Clip {
                clip,
                turns,
                settled,
                ..
            } => laps(clip, if *settled { 1 } else { *turns }),
        }
    }

    fn stand_in(&self, frames: u64) -> AssetSource {
        AssetSource {
            name: sound_name(&self.source.name),
            content: Identity::from_digest(frames.saturating_mul(8), [0; 32]),
            channels: 2,
            sample_rate: self.sample_rate,
            frames,
        }
    }

    /// 音を `made` として、文書の写しに当ててみる。通らないなら、その理由。
    pub(crate) fn rehearse(
        &self,
        session: &Session,
        made: &AssetSource,
        rests: &Rests,
    ) -> Result<(), Error> {
        let mut own = session.without_history();
        let commands = self.commands(session.project(), made, rests);
        own.transact(&commands, None, None)
            .map_err(|error| match error {
                // 並びは、頼んだ人の書いたものではない。
                CommandError::InBatch { source, .. } => *source,
                other => other,
            })?;
        if !has_room_for(own.project(), &made.content) {
            return Err(BounceError::NoMemory.into());
        }
        Ok(())
    }

    /// 頼まれたあとの編集で、確定できなくなったなら、その理由。
    pub(crate) fn overtaken(&self, project: &Project) -> Option<Stopped> {
        let Some(now) = project.tracks.iter().find(|it| it.id == self.source.id) else {
            return Some(Stopped::TrackLost);
        };
        // 消すなら、鳴らしたあとの編集も消すことになる。
        if self.replace && *now != self.source {
            return Some(Stopped::SourceEdited);
        }
        match &self.what {
            What::Song { .. } => None,
            What::Clip { scene, .. } => {
                let is_there = project.scenes.iter().any(|it| it.id == *scene);
                (!is_there).then_some(Stopped::SceneLost)
            }
        }
    }

    /// 鳴らし方。`sounds` は、写しを鳴らす音の出どころを決めるもの。
    pub(crate) fn perform(
        &self,
        project: &Project,
        sounds: impl FnOnce(&Project) -> Sounds,
    ) -> Result<Performance, Error> {
        let rate = self.sample_rate;
        let mut own = project.up_to_chain(self.source.id);
        let frame = |beat| usize::try_from(self.pace.frame(beat, rate)).unwrap_or(usize::MAX);
        let (runtime, play, extent) = match &self.what {
            What::Song { .. } => {
                let until = song_frames(&own, rate).ok_or(BounceError::EmptySong)?;
                let extent = Extent {
                    from: 0,
                    until: usize::try_from(until).unwrap_or(usize::MAX),
                    stop: frame(song_end(&own).unwrap_or_default()),
                    tail: Tail::Silent {
                        limit: usize::try_from(BounceOrder::TAIL_SECONDS.saturating_mul(rate))
                            .unwrap_or(usize::MAX),
                    },
                };
                (Runtime::default(), Play::Song, extent)
            }
            What::Clip {
                scene,
                clip,
                turns,
                settled,
            } => {
                // 曲に置かれていないので、曲の頭のテンポで鳴らす。
                own.hold_the_first_tempo();
                // 回るのは、このシーンだけ: フォローアクションで、ほかへ移らない。拍で回る LFO が戻らないように、曲のループも切る。
                own.transport.loop_range.enabled = false;
                for clip in own.tracks.iter_mut().flat_map(|it| &mut it.clips).flatten() {
                    clip.launch.follow = None;
                }
                let first = if *settled { turns.saturating_sub(1) } else { 0 };
                let until = frame(laps(clip, *turns)).saturating_add(extra(rate));
                let extent = Extent {
                    from: frame(laps(clip, first)),
                    until,
                    stop: until,
                    tail: Tail::Frames(0),
                };
                let launch = Launch::Scene(SceneRef::from(*scene));
                (Runtime::launching(&own, &[launch])?, Play::Launched, extent)
            }
        };
        Ok(Performance {
            sounds: sounds(&own),
            project: own,
            runtime,
            track: self.source.id,
            name: sound_name(&self.source.name),
            play,
            extent,
            sample_rate: rate,
        })
    }

    /// 書いた音 `made` を `project` に足す編集。1 つのまとまりとして実行する。
    ///
    /// ストリップ・行き先・センドと、それを動かす曲の線と LFO は、いまのもの: 鳴らしているあいだに動かしたフェーダーも、新しいトラックに写る。
    pub(crate) fn commands(
        &self,
        project: &Project,
        made: &AssetSource,
        rests: &Rests,
    ) -> Vec<Command> {
        let now = project.tracks.iter().find(|it| it.id == self.source.id);
        let now = now.unwrap_or(&self.source);
        let source = TrackRef::from(now.id);
        // もとを消すなら、先に消す: トラックが上限の数あっても、足すところが空く。要る設定は、どれも `now` から読む。
        let (mut all, others) = if self.replace {
            let gone = Command::TrackRemove { track: source };
            (vec![gone], project.tracks.len().saturating_sub(1))
        } else {
            (Vec::new(), project.tracks.len())
        };
        let track = TrackRef::from(others + 1);
        all.extend([
            Command::AssetAdd {
                source: Box::new(made.clone()),
            },
            Command::AudioTrackAdd {
                name: tidy_name(&now.name, " (bounced)"),
            },
        ]);
        // 曲の配置の線は、鳴らしたときのもの。スロットのクリップの線は、新しいクリップに残る。
        let placed = match &self.what {
            What::Song { .. } => self.source.song.as_slice(),
            What::Clip { .. } => &[],
        };
        let lines = along_the_song(placed, now).into_iter();
        let lines = lines.map(|(target, points)| (target, rests.hurried(points, placed)));
        let lines = lines.collect();
        all.extend(strip(now, track, lines));
        let asset = project.assets.len() + 1;
        match &self.what {
            What::Song { end } => {
                let end = self.whole_beats(*end, made);
                let pacing = self.pacing(project, end, made);
                all.extend(self.placed(end, (track, asset), (made, &pacing)));
            }
            What::Clip {
                scene,
                clip,
                turns,
                settled,
            } => {
                let turns = if *settled { 1 } else { *turns };
                let scene = SceneRef::from(*scene);
                let length = laps(clip, turns).to_f64();
                let pacing = self.pace.steady().map_or(Pacing::Fixed, Pacing::Steady);
                all.extend(self.sounding((track, scene), asset, (length, &pacing)));
                all.push(Command::ClipSetLaunchMode {
                    track,
                    scene: scene.into(),
                    mode: clip.launch.mode,
                });
                all.push(Command::ClipSetLaunchQuantize {
                    track,
                    scene: scene.into(),
                    quantize: clip.launch.quantize,
                });
                let follow = clip.launch.follow;
                let follow = follow.and_then(|own| kept_follow(&own, turns));
                all.extend(follow.map(|own| Command::ClipSetFollow {
                    track,
                    scene: scene.into(),
                    count: own.count,
                    unit: own.unit,
                    a: own.a,
                    chance_a: own.chance_a,
                    b: own.b,
                    chance_b: own.chance_b,
                }));
                let is_here = |target: &LineTarget| match target {
                    LineTarget::DeviceParam { .. } | LineTarget::Macro { .. } => false,
                    LineTarget::TrackMix { .. } => true,
                    LineTarget::SendLevel { to } => now.sends.iter().any(|send| send.to == *to),
                };
                let lines = sounding(clip).filter(|own| is_here(&own.target));
                all.extend(lines.map(|own| Command::EnvelopeSet {
                    track: track.into(),
                    scene: scene.into(),
                    target: own.target.into(),
                    points: written_out(&own.points, clip.period(), turns),
                }));
            }
        }
        if self.replace {
            return all;
        }
        if keyed_by(project, now.id).is_empty() {
            all.push(Command::TrackSetOff {
                track: source,
                off: true,
            });
            return all;
        }
        // 鍵は、オフにすると黙る。ミュートなら、いままでどおり効く。
        all.push(Command::TrackSetMute {
            track: source,
            muted: true,
        });
        // ストリップの前からのセンドは、ミュートしても鳴る。そのままだと、リターンで 2 重になる。
        let early = now.sends.iter().filter(|send| send.pre);
        all.extend(early.map(|send| Command::SendSetPre {
            track: source,
            to: send.to.into(),
            pre: false,
        }));
        all
    }

    /// 空のスロットに、`asset` を頭から `beats` 拍鳴らすクリップを置く編集。
    ///
    /// `pacing` のワープを入れる: 曲と同じあいだは、伸び縮みさせず、書いた音がそのまま鳴り、あとでテンポを変えれば、ついていく。
    fn sounding(
        &self,
        (track, scene): (TrackRef, SceneRef),
        asset: usize,
        (beats, pacing): (f64, &Pacing),
    ) -> Vec<Command> {
        let mut all = vec![Command::ClipSetAudio {
            track,
            scene,
            asset: asset.into(),
            name: Some(tidy_name(&self.source.name, "")),
        }];
        all.extend(pacing.commands(track, scene.into()));
        all.push(Command::ClipSetLength {
            track,
            scene: scene.into(),
            beats,
        });
        all
    }

    /// もとの終わり `end` か、余韻の終わり (を含む拍)。
    fn whole_beats(&self, end: Beats, made: &AssetSource) -> f64 {
        if made.frames > self.pace.frame(end, made.sample_rate) {
            self.pace.beats(made.frames, made.sample_rate).ceil()
        } else {
            end.to_f64()
        }
    }

    /// 曲の頭から拍 `end` までの音 `made` を、`project` でどう曲の拍に合わせるか。
    ///
    /// 途中でテンポの変わる音は、ワープを入れればまるごと置かなければ鳴らせない。入らない長さなら入れない: 少しずつ読めば鳴る。
    fn pacing(&self, project: &Project, end: f64, made: &AssetSource) -> Pacing {
        let steady = Beats::from_f64(end).ok();
        if let Some(bpm) = steady.and_then(|end| self.pace.steady_until(end)) {
            return Pacing::Steady(bpm);
        }
        let gone = self.replace.then_some(self.source.id);
        if !fits_whole(project, gone, (made, SAMPLE_BUDGET_BYTES)) {
            return Pacing::Fixed;
        }
        Marks::along(&self.pace, made).map_or(Pacing::Fixed, Pacing::Changing)
    }

    /// 曲の頭から拍 `end` まで置く編集。クリップの長さの上限ごとに分け、どれも同じ音の続きを鳴らす。
    fn placed(
        &self,
        end: f64,
        (track, asset): (TrackRef, usize),
        (made, pacing): (&AssetSource, &Pacing),
    ) -> Vec<Command> {
        let frame = |beat| self.pace.frame(beat, made.sample_rate);
        // 曲の配置は、スロットのクリップの写し。置いたら、スロットは空ける。
        let scene = SceneRef::from(1);
        let mut all = Vec::new();
        let mut start = 0.0;
        while start < end {
            let from = Beats::from_f64(start).map_or(u64::MAX, frame);
            if from >= made.frames {
                break;
            }
            let length = (end - start).clamp(MIN_PLACEMENT.to_f64(), MAX_AUDIO_CLIP_BEATS);
            all.extend(self.sounding((track, scene), asset, (length, pacing)));
            all.push(Command::ClipSetStart {
                track,
                scene: scene.into(),
                frame: from,
            });
            all.push(Command::ArrangeAdd {
                track,
                scene: scene.into(),
                start: SongPosition::Beats(start),
                length: Some(length),
            });
            all.push(Command::ClipClear {
                track,
                scene: scene.into(),
            });
            start += MAX_AUDIO_CLIP_BEATS;
        }
        all
    }

    /// 確定した `project` での結果。確定したすぐあとの曲で呼ぶ。
    pub(crate) fn report(&self, project: &Project, heard: &Heard) -> Option<BounceReport> {
        let track = project.tracks.last()?;
        let mut made = track.every_clip().filter_map(Clip::audio);
        let warp = made.find_map(|own| own.warp.as_ref());
        Some(BounceReport {
            asset: project.assets.last()?.id,
            track: track.id,
            // 途中のマーカーは、鳴らしたところで変わるテンポのもの ([`Pacing`])。
            tempo: warp
                .filter(|own| own.markers.len() == 2)
                .map(|_| project.tempo_at_start()),
            follows_tempo: warp.is_some(),
            scene: match &self.what {
                What::Song { .. } => None,
                What::Clip { scene, .. } => Some(*scene),
            },
            sample_rate: self.sample_rate,
            frames: heard.stats.frames as u64,
            peak_db: heard.stats.peak_db,
            samples_over_0db: heard.stats.samples_over_0db as u64,
            cut_off_db: heard.cut_off_db,
            streamed: heard.streamed.clone(),
            kept: (!self.replace).then(|| {
                if keyed_by(project, self.source.id).is_empty() {
                    BounceKept::Off
                } else {
                    BounceKept::Muted
                }
            }),
            follow_left: match &self.what {
                What::Song { .. } => false,
                What::Clip {
                    clip,
                    turns,
                    settled,
                    ..
                } => {
                    let turns = if *settled { 1 } else { *turns };
                    let follow = clip.launch.follow;
                    follow.is_some_and(|own| kept_follow(&own, turns).is_none())
                }
            },
        })
    }
}

/// クリップの終わりより先まで書くフレーム数 ([`EXTRA_PER_SECOND`])。
fn extra(rate: u32) -> usize {
    usize::try_from(rate / EXTRA_PER_SECOND).unwrap_or(0)
}

/// `clip` の `turns` 周の長さ。
fn laps(clip: &Clip, turns: u16) -> Beats {
    let lap = clip.period().ticks();
    Beats::from_ticks(lap.saturating_mul(u64::from(turns)))
}

/// 曲での、最後の配置の終わり。
fn whole_song(source: &Track) -> Result<Beats, BounceError> {
    let lines = along_the_song(&source.song, source);
    let points = lines.iter().map(|(_, points)| points.len()).max();
    if let Some(points) = points.filter(|own| *own > MAX_ENVELOPE_POINTS) {
        return Err(BounceError::LongLine { points });
    }
    let ends = source.song.iter().map(|own| own.end);
    ends.max().ok_or(BounceError::EmptySong)
}

/// `source` を鍵にしているトラック (とマスター) の名前。
/// グループは、バウンスできないのでここへ来ない: オフで一緒に黙る中身が鍵かは、見なくてよい。
fn keyed_by(project: &Project, source: TrackId) -> Vec<&str> {
    let tracks = project.tracks.iter();
    let chains = tracks.map(|track| (track.name.as_str(), &track.devices));
    let master = ("the master", &project.master.devices);
    let keyed = chains.chain([master]).filter(|(_, devices)| {
        let mut keys = devices.iter().map(|own| own.settings.key());
        keys.any(|key| key == Some(source))
    });
    keyed.map(|(name, _)| name).collect()
}

/// `source` を鍵にしているものがあれば、断る。
fn is_no_key(project: &Project, source: TrackId) -> Result<(), BounceError> {
    let tracks = keyed_by(project, source).join(", ");
    if tracks.is_empty() {
        Ok(())
    } else {
        Err(BounceError::IsKey { tracks })
    }
}

/// `own` のストリップ・行き先・センドと、それを動かす曲の線と LFO を、新しいトラック `track` に写す編集。
fn strip(
    own: &Track,
    track: TrackRef,
    lines: Vec<(Automated, Vec<EnvelopePoint>)>,
) -> Vec<Command> {
    let mut all = vec![
        Command::TrackSetMix {
            track,
            param: MixParam::VolumeDb,
            value: own.strip.volume_db,
        },
        Command::TrackSetMix {
            track,
            param: MixParam::Pan,
            value: own.strip.pan,
        },
        Command::TrackSetMute {
            track,
            muted: own.strip.muted,
        },
        Command::TrackSetSolo {
            track,
            soloed: own.strip.soloed,
        },
        Command::TrackSetOutput {
            track,
            group: own.output.map(TrackRef::from),
        },
    ];
    for send in &own.sends {
        let to = TrackRef::from(send.to);
        all.push(Command::SendSet {
            track,
            to,
            level_db: send.level_db,
        });
        all.push(Command::SendSetPre {
            track,
            to,
            pre: send.pre,
        });
    }
    let of_strip = |target: &Automated| !matches!(target, Automated::DeviceParam { .. });
    all.extend(
        lines
            .into_iter()
            .map(|(target, points)| Command::EnvelopeSet {
                track: track.into(),
                scene: LineHomeRef::Song,
                target: target.into(),
                points,
            }),
    );
    let moving = own.lfos.iter().map(|lfo| {
        let targets = lfo.targets.iter().filter(|it| of_strip(&it.target));
        (lfo, targets.collect::<Vec<_>>())
    });
    for ((own, targets), number) in moving.filter(|(_, it)| !it.is_empty()).zip(1_usize..) {
        let lfo = number.into();
        all.extend([
            Command::LfoAdd {
                track: Host::Track(track),
                shape: own.shape,
                rate: own.rate,
            },
            Command::LfoSetPhase {
                track: Host::Track(track),
                lfo,
                phase: own.phase,
            },
            Command::LfoSetSeed {
                track: Host::Track(track),
                lfo,
                seed: own.seed,
            },
        ]);
        all.extend(targets.into_iter().map(|it| Command::LfoSetDepth {
            track: Host::Track(track),
            lfo,
            target: it.target.into(),
            depth: it.depth,
        }));
    }
    all
}

/// 新しいクリップでも意味の変わらないフォローアクション。書いた `turns` 周が、新しいクリップの 1 周になる。
///
/// ほかのクリップへ移るものは、移せない: 新しいトラックに、そのクリップはない。もとの周の途中で動くものも、周では数えられない。
fn kept_follow(own: &FollowAction, turns: u16) -> Option<Followed> {
    let count = match own.unit {
        FollowUnit::Loops if !own.count.is_multiple_of(turns.max(1)) => return None,
        FollowUnit::Loops => own.count / turns.max(1),
        FollowUnit::Beats | FollowUnit::Bars => own.count,
    };
    Some(Followed {
        count,
        unit: own.unit,
        a: kept_deed(own.a, own.chance_a)?,
        chance_a: own.chance_a,
        b: kept_deed(own.b, own.chance_b)?,
        chance_b: own.chance_b,
    })
}

/// [`Command::ClipSetFollow`] の中身。
struct Followed {
    count: u16,
    unit: FollowUnit,
    a: FollowDeed<ClipRef>,
    chance_a: u8,
    b: FollowDeed<ClipRef>,
    chance_b: u8,
}

fn kept_deed(deed: FollowDeed<ClipId>, chance: u8) -> Option<FollowDeed<ClipRef>> {
    match deed {
        FollowDeed::Nothing => Some(FollowDeed::Nothing),
        FollowDeed::Again => Some(FollowDeed::Again),
        FollowDeed::Stop => Some(FollowDeed::Stop),
        // 選ばれない。
        _ if chance == 0 => Some(FollowDeed::Nothing),
        FollowDeed::Next
        | FollowDeed::Previous
        | FollowDeed::First
        | FollowDeed::Last
        | FollowDeed::Any
        | FollowDeed::Other
        | FollowDeed::Clip { .. } => None,
    }
}

impl Performance {
    /// 鳴らして書き、アセットにする準備をする。
    pub(crate) fn write<F: Files>(
        self,
        (task, job): (Task<'_, F>, &Arc<Progress>),
        folder: &AssetFolder,
    ) -> Result<(AssetSource, Ready<F>, Heard), Error> {
        let sounds = self.sounds.ready(&task.files, &self.project, job);
        let plays =
            |own: &&SampleState| matches!(own.state, SampleStatus::Ready | SampleStatus::Streamed);
        let assets = &self.project.assets;
        // 音にも表にも使っていれば、続けて 2 つある。名前は 1 度だけ言う。
        let sources = |wanted: &dyn Fn(&&SampleState) -> bool| {
            let own = sounds.states().iter().filter(wanted);
            let names = own.map(|own| {
                let asset = assets.iter().find(|it| it.id == own.asset);
                asset.map_or_else(|| own.asset.to_string(), |it| it.source.name.clone())
            });
            let mut names: Vec<_> = names.collect();
            names.dedup();
            names
        };
        let names = sources(&|own| !plays(own)).join(", ");
        if !names.is_empty() {
            return Err(BounceError::Unready { names }.into());
        }
        let at = self.project.tracks.iter();
        let at = at.enumerate().find(|(_, it)| it.id == self.track);
        let at = at.map(|(index, _)| index);
        let export = Export {
            click: false,
            samples: sounds.samples(),
            play: self.play,
            stems: true,
        };
        let most = self.extent.most();
        let extra = extra(self.sample_rate);
        let mut heard = None;
        let (source, ready) = prepare_made(
            task,
            folder,
            Held::default(),
            (
                &self.name,
                self.sample_rate,
                most.saturating_add(extra) as u64,
            ),
            |making| {
                let mut kept = Kept {
                    making,
                    trims: self.play == Play::Song,
                    waiting: 0,
                    left: most,
                    levels: Levels::default(),
                    ending: Ending::of(most, self.sample_rate),
                    rests: Rests::new(self.sample_rate, SongPace::of(&self.project)),
                };
                let keep = |piece: Piece<'_>| match piece {
                    Piece::Passed(_) => kept.making.pass().map_err(Error::from),
                    Piece::Stem { index, samples } if Some(index) == at => {
                        kept.keep(samples).map_err(Error::from)
                    }
                    Piece::Heard(_) | Piece::Stem { .. } => Ok(()),
                };
                let what = (self.sample_rate, self.extent);
                sounds.render((&self.project, &self.runtime), what, export, keep)?;
                kept.finish(extra)?;
                kept.rests.close();
                let done = Heard {
                    rests: kept.rests,
                    cut_off_db: kept.ending.cut_off_db().filter(|_| kept.trims),
                    stats: kept.levels.stats(self.sample_rate),
                    streamed: sources(&|own| own.state == SampleStatus::Streamed),
                };
                if done.stats.peak_db.is_none() {
                    return Err(Error::from(BounceError::Silent));
                }
                heard = Some(done);
                Ok(())
            },
        )?;
        let heard = heard.ok_or(Error::JobBroke)?;
        Ok((source, ready, heard))
    }
}

/// 書きながら、終わりの 0 を書かずにおくもの。
struct Kept<'m, 'a, F: Files> {
    making: &'m mut Making<'a, F>,
    trims: bool,
    /// まだ書いていない、ちょうど 0 のフレーム数。
    waiting: usize,
    /// いちばん長くて、あと何フレーム来るか。
    left: usize,
    levels: Levels,
    ending: Ending,
    rests: Rests,
}

impl<F: Files> Kept<'_, '_, F> {
    fn keep(&mut self, samples: &[f32]) -> Result<(), FileError> {
        self.ending.add(samples);
        self.rests.add(samples);
        self.left = self.left.saturating_sub(samples.len() / 2);
        if !self.trims {
            return self.write(samples);
        }
        let sounding = samples.iter().rposition(|x| *x != 0.0);
        let sounding = sounding.map_or(0, |last| (last / 2 + 1) * 2);
        let (sound, silence) = samples.split_at(sounding.min(samples.len()));
        if sound.is_empty() {
            self.making.pass()?;
        } else {
            let silence = std::mem::take(&mut self.waiting);
            self.rest(silence)?;
            self.write(sound)?;
        }
        self.waiting += silence.len() / 2;
        Ok(())
    }

    /// 鳴り終わっていれば、`extra` フレームの 0 を足す。長さの上限で切れたところには、足さない。
    fn finish(&mut self, extra: usize) -> Result<(), FileError> {
        let silent = if self.left > 0 { extra } else { self.waiting };
        self.rest(if self.trims { silent.min(extra) } else { 0 })
    }

    fn rest(&mut self, mut frames: usize) -> Result<(), FileError> {
        let zeros = [0.0; 512];
        while frames > 0 {
            let n = frames.min(zeros.len() / 2);
            self.write(zeros.split_at(n * 2).0)?;
            frames -= n;
        }
        Ok(())
    }

    fn write(&mut self, samples: &[f32]) -> Result<(), FileError> {
        self.levels.add(samples);
        self.making.write(samples)
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{Bpm, Tempo, TempoChange, TempoMap};

    use super::*;

    /// 曲のバウンスは、鳴らしたところでテンポが変わるなら、変化ごとのマーカーを入れる。続きの配置も同じマーカーで、書いた音の、その拍の
    /// フレームから鳴る。
    #[test]
    fn a_bounce_over_a_change_of_tempo_has_a_marker_there() {
        let source = Session::demo().project().tracks[0].clone();
        let bpm = |own| Bpm::new(own).expect("a tempo");
        let rate = 8_000;
        let bounced = |change: f64, end: f64| {
            let end = Beats::from_f64(end).expect("beats");
            let change = TempoChange {
                at: Beats::from_f64(change).expect("beats"),
                bpm: bpm(60.0),
            };
            let map = TempoMap::new(bpm(120.0), vec![change]).expect("in order");
            let own = Bouncing {
                source: source.clone(),
                pace: SongPace::new(Tempo::changing(map), 120.0),
                what: What::Song { end },
                replace: false,
                sample_rate: rate,
            };
            let made = own.stand_in(own.pace.frame(end, rate));
            let whole = own.whole_beats(end, &made);
            let pacing = own.pacing(&Project::default(), whole, &made);
            let all = own.placed(whole, (1.into(), 1), (&made, &pacing));
            let warps = all.iter().filter_map(|own| match own {
                Command::ClipSetWarpTempo { bpm, .. } if pacing == Pacing::Steady(*bpm) => {
                    Some((0, *bpm))
                }
                Command::WarpMarkerAdd { frame, beat, .. } => Some((*frame, beat.unwrap_or(0.0))),
                _ => None,
            });
            let starts = all.iter().filter_map(|own| match own {
                Command::ClipSetStart { frame, .. } => Some(*frame),
                _ => None,
            });
            (warps.collect::<Vec<_>>(), starts.collect::<Vec<_>>())
        };
        // 1 拍は、変化の前が 4,000 フレーム、あとが 8,000。配置は 16,384 拍ごと。
        let changed = vec![(65_556_000, 16_389.0); 2];
        let starts = vec![0, 65_536_000];
        assert_eq!(bounced(16_389.0, 16_390.0), (changed, starts.clone()));
        let straight = (vec![(0, 120.0); 2], starts);
        assert_eq!(bounced(16_390.0, 16_390.0), straight);
        // メモリにまるごと入らない長さなら、入れない: 少しずつ読めば鳴る。
        let second = 24 * 4_000 + 16_360 * 8_000;
        assert_eq!(bounced(24.0, 16_390.0), (vec![], vec![0, second]));
    }

    /// 「N 周したら」は、書いた周の数で割る。割り切れないものと、ほかのクリップへ移るものは、移さない。
    #[test]
    fn a_follow_action_is_kept_where_it_means_the_same() {
        let own = |count, unit, a, b, chance_b| FollowAction {
            count,
            unit,
            a,
            chance_a: 100,
            b,
            chance_b,
        };
        let count = |own: FollowAction| kept_follow(&own, 4).map(|own| own.count);
        let (stop, again) = (FollowDeed::Stop, FollowDeed::Again);
        for (count_before, unit, expected) in [
            (8, FollowUnit::Loops, Some(2)),
            (6, FollowUnit::Loops, None),
            (6, FollowUnit::Beats, Some(6)),
            (3, FollowUnit::Bars, Some(3)),
        ] {
            assert_eq!(count(own(count_before, unit, stop, again, 50)), expected);
        }
        let next = FollowDeed::Next;
        assert_eq!(count(own(4, FollowUnit::Loops, next, stop, 1)), None);
        assert_eq!(count(own(4, FollowUnit::Loops, stop, next, 1)), None);
        assert_eq!(count(own(4, FollowUnit::Loops, stop, next, 0)), Some(1));
    }
}
