//! バウンス: トラックの音を、チェーンを出たところで書き出し、新しいオーディオトラックにする ([`aoto_ipc::Request::Bounce`])。
//!
//! 鳴らすのは、頼まれたときのプロジェクトの写し ([`Project::up_to_chain`])。もとのストリップは音に入らず、確定のときに、新しいトラックへ写す。
//! 確定は、いまあるコマンドを並べた 1 つの編集 ([`Bouncing::commands`])。通らないものは、ファイルを置く前に断る: 同じ並びを、文書の写しに
//! 1 度当ててみる ([`Bouncing::rehearse`])。頼まれたときにも、仮のアセットで当てて、鳴らす前に断る。
//!
//! 曲は、写しに残ったもの (もとのトラックと、その鍵) の配置がすべて終わるまで、止めずに鳴らす: 余韻のあいだも、鍵で下がる。
//! 終わりの、ちょうど 0 のところは、少し ([`extra`]) だけ書く。

use aoto_core::{
    AssetSource, Automated, Beats, Clip, ClipId, ClipRef, Command, CommandError, EnvelopePoint,
    FollowAction, FollowDeed, FollowUnit, Identity, Launch, LineHomeRef, MixParam, ParamValue,
    PointShape, Project, Runtime, SceneId, SceneRef, Session, SongPosition, Track, TrackId,
    TrackRef, MAX_CLIP_BEATS, MIN_PLACEMENT,
};
use aoto_engine::{
    frame_of, render_extent, song_end, song_frames, Export, Extent, Levels, Piece, Play, Stats,
    Tail,
};
use aoto_file::assets::{prepare_made, AssetFolder, Held, Making, Ready, Task};
use aoto_file::{FileError, Files};
use aoto_ipc::{BounceOrder, BounceReport, BounceWhat, SampleStatus};

use crate::exports::{Ending, Sounds, EXPORT_RATES};
use crate::jobs::Stopped;
use crate::recording::sound_name;
use crate::samples::has_room_for;
use crate::Error;

/// 曲の終わりから、余韻を待つ長さの上限 (秒)。書き出しの既定と同じ。
const TAIL_SECONDS: usize = 60;
/// 周の数の上限。
const MAX_TURNS: u16 = 64;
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
    #[error("{turns} turns are {beats} beats long, and a clip holds at most {MAX_CLIP_BEATS}")]
    TooLong { turns: u16, beats: f64 },
    #[error(
        "these clips in the song move the volume, pan or a send of the track over time: {clips}. \
         A bounce cannot carry that over yet. Clear those envelopes (envelope-clear) first"
    )]
    StripMoves { clips: String },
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
    /// 頼まれたときの、もとのトラックとテンポ。
    source: Track,
    tempo: f64,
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
    stats: Stats,
    cut_off_db: Option<f64>,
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
                    scene: project.scene_for_new_audio_track(scene)?,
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
            tempo: project.tempo,
            what,
            replace: order.replace,
            sample_rate,
        };
        let beats = own.length().to_f64();
        if let What::Clip { turns, .. } = own.what {
            if beats > MAX_CLIP_BEATS {
                return Err(BounceError::TooLong { turns, beats }.into());
            }
        }
        // 余韻は、まだ分からない。確定のときに、書けた長さで確かめ直す。
        let frames = frame_of(project, own.length(), sample_rate).max(1);
        own.rehearse(session, &own.stand_in(frames))?;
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
    pub(crate) fn rehearse(&self, session: &Session, made: &AssetSource) -> Result<(), Error> {
        let mut own = session.without_history();
        let commands = self.commands(session.project(), made);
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
        let frame = |beat| usize::try_from(frame_of(project, beat, rate)).unwrap_or(usize::MAX);
        let (runtime, play, extent) = match &self.what {
            What::Song { .. } => {
                let until = song_frames(&own, rate).ok_or(BounceError::EmptySong)?;
                let extent = Extent {
                    from: 0,
                    until: usize::try_from(until).unwrap_or(usize::MAX),
                    stop: frame(song_end(&own).unwrap_or_default()),
                    tail: Tail::Silent {
                        limit: TAIL_SECONDS.saturating_mul(usize::try_from(rate).unwrap_or(0)),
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
    pub(crate) fn commands(&self, project: &Project, made: &AssetSource) -> Vec<Command> {
        let now = project.tracks.iter().find(|it| it.id == self.source.id);
        let now = now.unwrap_or(&self.source);
        let track = TrackRef::from(project.tracks.len() + 1);
        let mut all = vec![
            Command::AssetAdd {
                source: Box::new(made.clone()),
            },
            Command::AudioTrackAdd {
                name: format!("{} (bounced)", now.name),
            },
        ];
        all.extend(strip(now, track));
        let asset = project.assets.len() + 1;
        match &self.what {
            What::Song { end } => all.extend(self.placed(*end, (track, asset), made)),
            What::Clip {
                scene,
                clip,
                turns,
                settled,
            } => {
                let turns = if *settled { 1 } else { *turns };
                let scene = SceneRef::from(*scene);
                all.extend(self.sounding((track, scene), asset, laps(clip, turns).to_f64()));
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
                let is_here = |target: &Automated| match target {
                    Automated::DeviceParam { .. } => false,
                    Automated::TrackMix { .. } => true,
                    Automated::SendLevel { to } => now.sends.iter().any(|send| send.to == *to),
                };
                let lines = clip.envelopes.iter().filter(|own| is_here(&own.target));
                all.extend(lines.map(|own| Command::EnvelopeSet {
                    track: track.into(),
                    scene: scene.into(),
                    target: own.target.into(),
                    points: written_out(&own.points, clip.period(), turns),
                }));
            }
        }
        let source = TrackRef::from(now.id);
        if self.replace {
            all.push(Command::TrackRemove { track: source });
            return all;
        }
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
    fn sounding(
        &self,
        (track, scene): (TrackRef, SceneRef),
        asset: usize,
        beats: f64,
    ) -> [Command; 3] {
        [
            Command::ClipSetAudio {
                track,
                scene,
                asset: asset.into(),
                name: Some(self.source.name.clone()),
            },
            // 自分のテンポが曲と同じあいだは、伸び縮みさせず、書いた音がそのまま鳴る。
            Command::ClipSetWarpTempo {
                track,
                scene: scene.into(),
                bpm: self.tempo,
            },
            Command::ClipSetLength {
                track,
                scene: scene.into(),
                beats,
            },
        ]
    }

    /// 曲の頭から、もとの終わり `end` か、余韻の終わり (を含む拍) まで置く編集。クリップの長さの上限ごとに分け、どれも同じ音の続きを鳴らす。
    fn placed(
        &self,
        end: Beats,
        (track, asset): (TrackRef, usize),
        made: &AssetSource,
    ) -> Vec<Command> {
        let at_tempo = Project {
            tempo: self.tempo,
            ..Project::default()
        };
        let frame = |beat| frame_of(&at_tempo, beat, made.sample_rate);
        let whole = made.frames as f64 / f64::from(made.sample_rate) * self.tempo / 60.0;
        let end = if made.frames > frame(end) {
            whole.ceil()
        } else {
            end.to_f64()
        };
        // 曲の配置は、スロットのクリップの写し。置いたら、スロットは空ける。
        let scene = SceneRef::from(1);
        let mut all = Vec::new();
        let mut start = 0.0;
        while start < end {
            let from = Beats::from_f64(start).map_or(u64::MAX, frame);
            if from >= made.frames {
                break;
            }
            let length = (end - start).clamp(MIN_PLACEMENT.to_f64(), MAX_CLIP_BEATS);
            all.extend(self.sounding((track, scene), asset, length));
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
            start += MAX_CLIP_BEATS;
        }
        all
    }

    /// 確定した `project` での結果。確定したすぐあとの曲で呼ぶ。
    pub(crate) fn report(&self, project: &Project, heard: &Heard) -> Option<BounceReport> {
        Some(BounceReport {
            asset: project.assets.last()?.id,
            track: project.tracks.last()?.id,
            scene: match &self.what {
                What::Song { .. } => None,
                What::Clip { scene, .. } => Some(*scene),
            },
            sample_rate: self.sample_rate,
            frames: heard.stats.frames as u64,
            peak_db: heard.stats.peak_db,
            samples_over_0db: heard.stats.samples_over_0db as u64,
            cut_off_db: heard.cut_off_db,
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

/// 曲での、最後の配置の終わり。写せない線があるなら断る。
fn whole_song(source: &Track) -> Result<Beats, BounceError> {
    let ends = source.song.iter().map(|own| own.end);
    let end = ends.max().ok_or(BounceError::EmptySong)?;
    let moving = source.song.iter().map(|own| &own.clip);
    let moving = moving.filter(|clip| clip.moves_the_strip());
    let clips = moving.map(|clip| format!("clip:{} ({})", clip.id, clip.name));
    let clips = clips.collect::<Vec<_>>().join(", ");
    if clips.is_empty() {
        Ok(end)
    } else {
        Err(BounceError::StripMoves { clips })
    }
}

/// `source` を鍵にしているものがあれば、断る。
fn is_no_key(project: &Project, source: TrackId) -> Result<(), BounceError> {
    let tracks = project.tracks.iter();
    let chains = tracks.map(|track| (track.name.as_str(), &track.devices));
    let master = ("the master", &project.master.devices);
    let keyed = chains.chain([master]).filter(|(_, devices)| {
        let mut keys = devices.iter().map(|own| own.settings.key());
        keys.any(|key| key == Some(source))
    });
    let tracks = keyed.map(|(name, _)| name).collect::<Vec<_>>().join(", ");
    if tracks.is_empty() {
        Ok(())
    } else {
        Err(BounceError::IsKey { tracks })
    }
}

/// `own` のストリップ・行き先・センドと、それを動かす曲の線と LFO を、新しいトラック `track` に写す編集。
fn strip(own: &Track, track: TrackRef) -> Vec<Command> {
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
    let lines = own.lines.iter().filter(|own| of_strip(&own.target));
    all.extend(lines.map(|own| Command::EnvelopeSet {
        track: track.into(),
        scene: LineHomeRef::Song,
        target: own.target.into(),
        points: own.points.to_vec(),
    }));
    let moving = own.lfos.iter().map(|lfo| {
        let targets = lfo.targets.iter().filter(|it| of_strip(&it.target));
        (lfo, targets.collect::<Vec<_>>())
    });
    for ((own, targets), number) in moving.filter(|(_, it)| !it.is_empty()).zip(1_usize..) {
        let lfo = number.into();
        all.extend([
            Command::LfoAdd {
                track,
                shape: own.shape,
                rate: own.rate,
            },
            Command::LfoSetPhase {
                track,
                lfo,
                phase: own.phase,
            },
            Command::LfoSetSeed {
                track,
                lfo,
                seed: own.seed,
            },
        ]);
        all.extend(targets.into_iter().map(|it| Command::LfoSetDepth {
            track,
            lfo,
            target: it.target.into(),
            depth: it.depth,
        }));
    }
    all
}

/// 1 周 `period` の線を、`turns` 周ぶん書き並べたもの。1 周なら、そのまま。
fn written_out(points: &[EnvelopePoint], period: Beats, turns: u16) -> Vec<EnvelopePoint> {
    if turns == 1 {
        return points.to_vec();
    }
    let lap = one_lap(points, period);
    let laps = (0..turns).map(|turn| laps_before(period, turn));
    laps.flat_map(|start| {
        lap.iter().map(move |own| EnvelopePoint {
            beat: start + own.beat,
            ..*own
        })
    })
    .collect()
}

fn laps_before(period: Beats, turns: u16) -> f64 {
    Beats::from_ticks(period.ticks().saturating_mul(u64::from(turns))).to_f64()
}

/// 線の 1 周。頭に点があり、終わりは次の周とつながらない (最後の点は、そのまま保つ)。終わりをまたぐ線は、終わりの 1 tick 手前で切る。
/// ストリップの値の目盛りは、どれもまっすぐ。
fn one_lap(points: &[EnvelopePoint], period: Beats) -> Vec<EnvelopePoint> {
    let end = period.to_f64();
    let mut lap = Vec::new();
    if let Some(first) = points.first().filter(|own| own.beat > 0.0) {
        lap.push(EnvelopePoint {
            beat: 0.0,
            shape: PointShape::Hold,
            ..*first
        });
    }
    lap.extend(points.iter().filter(|own| own.beat < end));
    let over = points.iter().find(|own| own.beat >= end);
    let (Some(last), Some(over)) = (lap.last().copied(), over) else {
        hold_last(&mut lap);
        return lap;
    };
    let cut = Beats::from_ticks(period.ticks().saturating_sub(1)).to_f64();
    if let (PointShape::Linear, ParamValue::Number(from), ParamValue::Number(to)) =
        (last.shape, last.value, over.value)
    {
        if cut > last.beat {
            let part = (cut - last.beat) / (over.beat - last.beat);
            lap.push(EnvelopePoint {
                beat: cut,
                value: ParamValue::Number(between(from, to, part)),
                shape: PointShape::Hold,
            });
        }
    }
    hold_last(&mut lap);
    lap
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

fn hold_last(lap: &mut [EnvelopePoint]) {
    if let Some(last) = lap.last_mut() {
        last.shape = PointShape::Hold;
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "f32 の 2 つの値のあいだにあるので、あふれない"
)]
fn between(from: f32, to: f32, part: f64) -> f32 {
    (f64::from(from) + (f64::from(to) - f64::from(from)) * part) as f32
}

impl Performance {
    /// 鳴らして書き、アセットにする準備をする。
    pub(crate) fn write<F: Files>(
        self,
        task: Task<'_, F>,
        folder: &AssetFolder,
    ) -> Result<(AssetSource, Ready<F>, Heard), Error> {
        let (samples, states, _gathered) = self.sounds.ready(&self.project);
        let unready = states.iter().filter(|own| own.state != SampleStatus::Ready);
        let assets = &self.project.assets;
        let names = unready.map(|own| {
            let asset = assets.iter().find(|it| it.id == own.asset);
            asset.map_or_else(|| own.asset.to_string(), |it| it.source.name.clone())
        });
        let names = names.collect::<Vec<_>>().join(", ");
        if !names.is_empty() {
            return Err(BounceError::Unready { names }.into());
        }
        let at = self.project.tracks.iter();
        let at = at.enumerate().find(|(_, it)| it.id == self.track);
        let at = at.map(|(index, _)| index);
        let export = Export {
            click: false,
            samples: &samples,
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
                };
                render_extent(
                    &self.project,
                    &self.runtime,
                    self.sample_rate,
                    self.extent,
                    export,
                    |piece| match piece {
                        Piece::Passed(_) => kept.making.pass(),
                        Piece::Stem { index, samples } if Some(index) == at => kept.keep(samples),
                        Piece::Heard(_) | Piece::Stem { .. } => Ok(()),
                    },
                )?;
                kept.finish(extra)?;
                let done = Heard {
                    cut_off_db: kept.ending.cut_off_db().filter(|_| kept.trims),
                    stats: kept.levels.stats(self.sample_rate),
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
}

impl<F: Files> Kept<'_, '_, F> {
    fn keep(&mut self, samples: &[f32]) -> Result<(), FileError> {
        self.ending.add(samples);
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
    use super::*;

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

    /// 終わりの 1 tick 手前に点があれば、そこが周の最後。次の周の頭へは、つながらない。
    #[test]
    fn a_lap_never_runs_into_the_next() {
        let point = |beat, value| EnvelopePoint {
            beat,
            value: ParamValue::Number(value),
            shape: PointShape::Linear,
        };
        let period = Beats::from_f64(2.0).expect("beats");
        let last = Beats::from_ticks(period.ticks() - 1).to_f64();
        for line in [
            vec![point(0.0, 0.0), point(last, -3.0), point(3.0, -9.0)],
            vec![point(0.0, 0.0), point(1.0, -3.0), point(3.0, -9.0)],
            vec![point(0.5, 0.0), point(1.0, -3.0)],
        ] {
            let lap = one_lap(&line, period);
            let ends = (lap.first(), lap.last());
            let (Some(first), Some(end)) = ends else {
                panic!("an empty lap")
            };
            assert_eq!((first.beat, end.shape), (0.0, PointShape::Hold), "{line:?}");
            assert!(end.beat < 2.0, "{line:?}");
            assert_eq!(written_out(&line, period, 3).len(), lap.len() * 3);
        }
    }
}
