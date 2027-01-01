//! 画面に渡すプロジェクト: どのクリップも要約 ([`ClipSummary`]) で、中身 (ノート、エンベロープの点、ワープのマーカー) が入るのは、
//! 画面が開いている 1 つ ([`ProjectSummary::open`]) だけ。
//!
//! 表示 ([`crate::View`]) は依頼のたびに作るので、全部の中身を入れると、ノートの多い曲では、つまみを 1 つ動かすたびに何 MB も
//! 書いて読むことになる。中身を同じ表示の中に入れるのは、いつも同じ revision のものだと言い切れるようにするため。
//!
//! CLI の答え ([`crate::ProjectView`]) とプロジェクトファイルは、いつも全部を持つ。

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use aoto_core::{
    line_to, Asset, AssetId, AudioClip, Clip, ClipContent, ClipId, ClipLaunchSettings, Device,
    Envelope, EnvelopePoint, FrameSpan, Host, LaunchSettings, Lfo, LineTarget, Mapping, Master,
    Pad, Placement, Project, ProjectFields, Rack, Revision, Scene, SignatureChange, Strip,
    TempoChange, Track, TrackId, TrackRole, TrackSend, TransportSettings,
};
use serde::{Deserialize, Serialize};

use crate::Changes;

/// 表示が持つ、プロジェクトの全体。画面に渡すときは [`ProjectSummary`] になる ([`crate::Windowed`])。
#[derive(Debug, Clone, PartialEq)]
pub struct OnScreen(Arc<Project>);

impl OnScreen {
    /// プロジェクトの全体を取り出す。
    #[must_use]
    pub fn into_project(self) -> Project {
        Arc::unwrap_or_clone(self.0)
    }

    /// プロジェクトの全体。写さずに分け合う。
    #[must_use]
    pub fn shared(&self) -> Arc<Project> {
        Arc::clone(&self.0)
    }
}

impl From<Project> for OnScreen {
    fn from(project: Project) -> Self {
        Self(Arc::new(project))
    }
}

impl Deref for OnScreen {
    type Target = Project;

    fn deref(&self) -> &Project {
        &self.0
    }
}

impl DerefMut for OnScreen {
    fn deref_mut(&mut self) -> &mut Project {
        Arc::make_mut(&mut self.0)
    }
}

/// [`Project`] の、クリップを要約にしたもの。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProjectSummary {
    pub tempo: f64,
    /// 途中のテンポの変化。始まる順。なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<TempoChange>>", optional))]
    pub tempos: Vec<TempoChange>,
    /// 途中の拍子の変化。始まる順。なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SignatureChange>>", optional))]
    pub signatures: Vec<SignatureChange>,
    pub transport: TransportSettings,
    pub launch: LaunchSettings,
    pub master: MasterSummary,
    pub tracks: Vec<TrackSummary>,
    pub scenes: Vec<Scene>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Asset>>", optional))]
    pub assets: Vec<Asset>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Mapping>>", optional))]
    pub mappings: Vec<Mapping>,
    /// 画面が開いているクリップの、中身の全部。要約と同じ revision のもの。画面にもう渡した中身から変わっていなければ、
    /// 項目ごと出ない。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub open: Option<Clip>,
    /// 画面が開いている、曲の時間の線の、点の全部。`open` と同じ決まりで付く。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub open_line: Option<LineDetail>,
}

/// 曲の時間の線 ([`Track::lines`]、[`Master::lines`]) 1 つの全部と、その持ち主。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LineDetail {
    pub track: Host<TrackId>,
    pub line: Envelope,
}

/// [`Master`] の、線を要約にしたもの。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MasterSummary {
    pub volume_db: f32,
    pub devices: Vec<Device>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Rack>>", optional))]
    pub racks: Vec<Rack>,
    /// [`TrackSummary::lines`] と同じ。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<LineSummary>>", optional))]
    pub lines: Vec<LineSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Lfo>>", optional))]
    pub lfos: Vec<Lfo>,
}

/// [`Track`] の、クリップを要約にしたもの。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TrackSummary {
    pub id: TrackId,
    pub name: String,
    pub role: TrackRole,
    pub output: Option<TrackId>,
    pub sends: Vec<TrackSend>,
    pub devices: Vec<Device>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Rack>>", optional))]
    pub racks: Vec<Rack>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Pad>>", optional))]
    pub pads: Vec<Pad>,
    pub strip: Strip,
    pub clips: Vec<Option<ClipSummary>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Lfo>>", optional))]
    pub lfos: Vec<Lfo>,
    /// 曲に配置があるときだけ。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub song: Option<SongSummary>,
    /// 曲の時間の線 ([`Track::lines`]) の先と、点の数。点そのものは送らない。線がなければ、項目ごと出ない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<LineSummary>>", optional))]
    pub lines: Vec<LineSummary>,
}

/// 曲の時間の線 1 つの要約。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LineSummary {
    /// 最後に変わった revision。同じ文書の同じトラックの同じ先で、これが同じなら、点も同じ。
    pub at: Revision,
    pub target: LineTarget,
    pub points: usize,
}

/// トラック 1 本の曲。配置は何千にもなるので、並びは、変わったときにだけ渡す ([`crate::Opened`])。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SongSummary {
    /// 最後に変わった revision。同じ文書の同じトラックで、これが同じなら、並びも同じ。
    pub at: Revision,
    /// 始まりの順。この番号の並びを画面にもう渡してあれば、項目ごと出ない。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub placements: Option<Vec<PlacementSummary>>,
}

/// [`Placement`] の、クリップを要約にしたもの。位置は、どれも拍。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PlacementSummary {
    pub start: f64,
    pub end: f64,
    /// 始まりで、クリップの頭からどれだけ進んでいるか。
    pub offset: f64,
    /// 両端のフェードの長さ。なければ 0。
    pub fade_in: f64,
    pub fade_out: f64,
    pub clip: PlacedClipSummary,
}

/// 配置のクリップの要約。曲の画面に描くものと、動かすと失うものを言うのに要るものだけ: 起動の設定は配置では使わず、線の点は、クリップを
/// 開けば中身ごと届く。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PlacedClipSummary {
    pub id: ClipId,
    /// [`ClipSummary::changed_at`] と同じ。
    pub changed_at: Revision,
    pub name: String,
    pub length_beats: f64,
    #[serde(flatten)]
    pub content: ContentSummary,
    /// 線の先。別のトラックへ移すと、そこに無いものは消える。線がなければ、項目ごと出ない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<LineTarget>>", optional))]
    pub lines: Vec<LineTarget>,
    /// `lines` のうち、鳴る範囲に点がなく、何も動かさないもの ([`Envelope::sounds_in`])。なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<LineTarget>>", optional))]
    pub silent: Vec<LineTarget>,
}

/// クリップ 1 つの要約: 一覧に描くのと、行き先を決めるのに要るものだけ。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ClipSummary {
    pub id: ClipId,
    /// 最後に変わった revision。同じ文書の同じクリップで、これが同じなら、中身も同じ。
    pub changed_at: Revision,
    pub name: String,
    pub length_beats: f64,
    pub launch: ClipLaunchSettings,
    #[serde(flatten)]
    pub content: ContentSummary,
    /// なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<EnvelopeSummary>>", optional))]
    pub envelopes: Vec<EnvelopeSummary>,
}

/// 何を鳴らすか。項目の名前は [`ClipContent`] と同じで、中身の代わりに、その要約が入る。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ContentSummary {
    /// ノートの数。
    Notes(usize),
    Audio(AudioSummary),
}

/// オーディオクリップの、どの音のどこか。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AudioSummary {
    pub asset: AssetId,
    /// 鳴らす区間。
    pub region: FrameSpan,
}

/// エンベロープ 1 本の先と、それが何かを動かすか。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EnvelopeSummary {
    pub target: LineTarget,
    /// 鳴る範囲に点があるか ([`Envelope::sounds_in`])。
    pub sounds: bool,
    /// 点の並び。同じトラックの LFO も動かしている先にだけ付く: つまみの帯は、開いていないクリップが鳴っていても、線の上の値の
    /// まわりに描く。[`SWUNG_POINTS`] を超えるなら付かない (`sounds` だけが分かる)。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<EnvelopePoint>>", optional))]
    pub points: Option<Arc<Vec<EnvelopePoint>>>,
}

/// 要約に付ける、線 1 本の点の数の上限。
pub const SWUNG_POINTS: usize = 256;

impl ProjectSummary {
    /// `project` の要約に、クリップ `open` の中身を添えたもの。どのトラックの曲も入れる。
    #[must_use]
    pub fn of(project: &Project, open: Option<ClipId>, changes: &Changes) -> Self {
        Self::with_songs(project, (open, None), changes, |_| true)
    }

    /// [`ProjectSummary::of`] と同じ。ただし、曲の並びは、`sends` が選んだトラックのものだけ。
    pub(crate) fn with_songs(
        project: &Project,
        (open, line): (Option<ClipId>, Option<LineAt>),
        changes: &Changes,
        sends: impl Fn(TrackId) -> bool,
    ) -> Self {
        // 項目を並べて分ける: プロジェクトに項目を足したら、画面に渡すかを、ここで決めるまでコンパイルできない。
        let ProjectFields {
            tempo_at_start: tempo,
            tempos,
            signatures,
            transport,
            launch,
            master,
            tracks,
            scenes,
            assets,
            mappings,
        } = project.fields();
        Self {
            tempo,
            tempos: tempos.to_vec(),
            signatures: signatures.to_vec(),
            transport: *transport,
            launch: *launch,
            master: MasterSummary::of(master, changes),
            tracks: tracks
                .iter()
                .map(|track| TrackSummary::of(track, changes, sends(track.id)))
                .collect(),
            scenes: scenes.to_vec(),
            assets: assets.to_vec(),
            mappings: mappings.to_vec(),
            open: open.and_then(|id| clip_of(project, id).cloned()),
            open_line: line.and_then(|at| line_of(project, at)),
        }
    }
}

/// 曲の時間の線の場所: 持ち主と、先。
pub(crate) type LineAt = (Host<TrackId>, LineTarget);

/// `track` の、`target` の線。もう無ければ `None`。
fn line_of(project: &Project, (track, target): LineAt) -> Option<LineDetail> {
    let line = line_to(project.lines_of(track)?, target)?.clone();
    Some(LineDetail { track, line })
}

/// `host` の線 `lines` の要約。
fn lines_of(host: Host<TrackId>, lines: &[Envelope], changes: &Changes) -> Vec<LineSummary> {
    let of = |own: &Envelope| LineSummary {
        at: changes.of_line((host, own.target)),
        target: own.target,
        points: own.points.len(),
    };
    lines.iter().map(of).collect()
}

impl MasterSummary {
    fn of(master: &Master, changes: &Changes) -> Self {
        let Master {
            volume_db,
            devices,
            racks,
            lines,
            lfos,
        } = master;
        Self {
            volume_db: *volume_db,
            devices: devices.clone(),
            racks: racks.clone(),
            lines: lines_of(Host::Master, lines, changes),
            lfos: lfos.clone(),
        }
    }
}

/// クリップ `id`。もう無ければ `None`。
fn clip_of(project: &Project, id: ClipId) -> Option<&Clip> {
    let mut clips = project.tracks.iter().flat_map(Track::every_clip);
    clips.find(|clip| clip.id == id)
}

impl TrackSummary {
    fn of(track: &Track, changes: &Changes, sends_song: bool) -> Self {
        let Track {
            id,
            name,
            role,
            output,
            sends,
            devices,
            racks,
            pads,
            strip,
            clips,
            lfos,
            song,
            lines,
        } = track;
        Self {
            id: *id,
            name: name.clone(),
            role: *role,
            output: *output,
            sends: sends.clone(),
            devices: devices.clone(),
            racks: racks.clone(),
            pads: pads.clone(),
            strip: *strip,
            clips: clips
                .iter()
                .map(|clip| {
                    clip.as_ref()
                        .map(|clip| ClipSummary::of(clip, lfos, changes.of(clip.id)))
                })
                .collect(),
            lfos: lfos.clone(),
            song: (!song.is_empty()).then(|| SongSummary {
                at: changes.of_song(*id),
                placements: sends_song.then(|| {
                    let placed = song.iter();
                    placed
                        .map(|own| PlacementSummary::of(own, changes))
                        .collect()
                }),
            }),
            lines: lines_of(Host::Track(*id), lines, changes),
        }
    }
}

impl PlacementSummary {
    fn of(placement: &Placement, changes: &Changes) -> Self {
        // 株は渡さない: 隣とつながって鳴るかは、画面では使わない。
        let Placement {
            start,
            end,
            offset,
            fade_in,
            fade_out,
            stem: _,
            clip,
        } = placement;
        Self {
            start: start.to_f64(),
            end: end.to_f64(),
            offset: offset.to_f64(),
            fade_in: fade_in.to_f64(),
            fade_out: fade_out.to_f64(),
            clip: PlacedClipSummary::of(clip, changes.of(clip.id)),
        }
    }
}

impl PlacedClipSummary {
    fn of(clip: &Clip, changed_at: Revision) -> Self {
        let Clip {
            id,
            name,
            length_beats,
            launch: _,
            content,
            envelopes,
        } = clip;
        Self {
            id: *id,
            changed_at,
            name: name.clone(),
            length_beats: *length_beats,
            content: ContentSummary::of(content),
            lines: envelopes.iter().map(|line| line.target).collect(),
            silent: envelopes
                .iter()
                .filter(|line| !line.sounds_in(*length_beats))
                .map(|line| line.target)
                .collect(),
        }
    }
}

impl ContentSummary {
    fn of(content: &ClipContent) -> Self {
        match content {
            ClipContent::Notes(notes) => Self::Notes(notes.len()),
            ClipContent::Audio(AudioClip { asset, region, .. }) => Self::Audio(AudioSummary {
                asset: *asset,
                region: *region,
            }),
        }
    }
}

impl ClipSummary {
    fn of(clip: &Clip, lfos: &[Lfo], changed_at: Revision) -> Self {
        let Clip {
            id,
            name,
            length_beats,
            launch,
            content,
            envelopes,
        } = clip;
        let swung = |target: LineTarget| {
            let mut pulls = lfos.iter().flat_map(|lfo| &lfo.targets);
            pulls.any(|pull| LineTarget::from(pull.target) == target && pull.depth.abs() > 0.0)
        };
        let of_envelope = |envelope: &Envelope| {
            let sounds = envelope.sounds_in(*length_beats);
            let drawn = sounds && envelope.points.len() <= SWUNG_POINTS && swung(envelope.target);
            EnvelopeSummary {
                target: envelope.target,
                sounds,
                points: drawn.then(|| Arc::clone(&envelope.points)),
            }
        };
        Self {
            id: *id,
            changed_at,
            name: name.clone(),
            length_beats: *length_beats,
            launch: *launch,
            content: ContentSummary::of(content),
            envelopes: envelopes.iter().map(of_envelope).collect(),
        }
    }
}
