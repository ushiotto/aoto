//! 鳴らす音の読み込みと、試し聴きに渡すもの。

use crate::app::{asset_state, Reply};
use crate::later::{Drawing, Drawn, Listening, Picture};
use crate::plays::{Beside, HearError, Play};
use crate::samples::Loaded;
use crate::tempos::{About, Hand, LongListening};
use crate::{App, AudioAsk, Error};
use aoto_core::{
    asset_file_name, BandSwitch, Beats, Bpm, ClipContent, ClipRef, CommandError, FrameSpan,
    Instrument, LaunchQuantize, Need, PadRef, SceneRef, Track, TrackRef,
};
use aoto_ipc::{
    AssetDepth, AudioRefusal, OutlinePart, SampleForm, SampleStatus, SamplesChange, View,
};

use crate::{AssetWork, MidiAsk};
use aoto_core::{AssetRef, MapTargetRef};
use aoto_ipc::{AudioReport, Expected, Request, SoundSeen};
use std::path::Path;

/// 読み込みだけが続けて進んだあいだの、通し番号の始まり (その前に何かが変わった番号) と終わり。
#[derive(Clone, Copy)]
pub(crate) struct LoadRun {
    start: u64,
    end: u64,
}

impl App {
    /// いまの文書に要る音のうち、まだないものの読み込みを進める。どの依頼のあとにも呼ぶ。`asked` は、依頼があったか:
    /// そのときだけ、読めなかった音のファイルが直ったかも、錠の外で見る。
    pub(crate) fn load_samples(&mut self, asked: bool) {
        if self.quitting {
            self.library.stop();
            return;
        }
        let place = self.assets_of();
        let project = self.document.session().project();
        (self.library).load_next(&self.files.lent(), project, &place, asked);
    }

    /// 終わった読み込みを受け取り、鳴らすものが増えたら、鳴らす側へ渡して、次を始める。依頼ではない: プロジェクトは変わらない。
    /// 返すのは、画面に知らせること。見えるものが変わらなければ (やめた読み込み、読めなかった音のファイルを見ただけ) `None`。
    pub fn loaded(&mut self, loaded: Loaded) -> Option<SamplesChange> {
        let known = self.library.take(loaded).map(|(content, check)| {
            // 続けて読み込みだけが進んでいるなら、その前から、プロジェクトは同じ。
            let run = self.loads.filter(|run| run.end == self.sequence);
            let start = run.map_or(self.sequence, |run| run.start);
            self.sequence = self.sequence.saturating_add(1);
            self.loads = Some(LoadRun {
                start,
                end: self.sequence,
            });
            if self.lend_samples() {
                self.sound.publish(&mut self.document, &mut self.notes);
            }
            (start, content, check)
        });
        self.load_samples(false);
        let (since, content, check) = known?;
        let project = self.document.session().project();
        let same = |asset: &&aoto_core::Asset| asset.source.content == content;
        let files = project.assets.iter().filter(same);
        Some(SamplesChange {
            document: self.document.id(),
            sequence: self.sequence,
            since,
            samples: self.library.states(project, self.document.samples()),
            files: files
                .map(|asset| asset_state(asset, check, AssetDepth::Length))
                .collect(),
        })
    }

    /// いまの文書が使う音を、文書に持たせる。返すのは、変わったか。
    pub(crate) fn lend_samples(&mut self) -> bool {
        let samples = (self.library).lend(self.document.session().project());
        let changed = samples != *self.document.samples();
        self.document.lend(samples);
        changed
    }

    /// 名指したパッドを、強さ `velocity` で鳴らす頼み ([`Request::PadPlay`])。鳴らないと分かっているものは、黙らせずに断る。
    pub(crate) fn pad_to_hear(
        &self,
        track: TrackRef,
        pad: PadRef,
        velocity: u8,
    ) -> Result<AudioAsk<'static>, Error> {
        aoto_core::check_velocity(velocity)?;
        let project = self.document.session().project();
        let (track, pad) = project.find_pad(track, pad)?;
        let own = project.tracks.iter().find(|own| own.id == track);
        if own.map(Track::instrument) != Some(Instrument::Drums) {
            let why = "its track plays another instrument (set instrument to drums to hear it)";
            return Err(AudioRefusal::silent_pad(why).into());
        }
        if pad.settings.pad_mute == BandSwitch::Enabled {
            let why = "it is muted (turn off its pad_mute to hear it)";
            return Err(AudioRefusal::silent_pad(why).into());
        }
        let Some(sample) = pad.sample else {
            let why = "it has no sound (choose one with pad-set-sample)";
            return Err(AudioRefusal::silent_pad(why).into());
        };
        // 読み込まないアプリ (テスト) では、空。
        let states = self.library.states(project, self.document.samples());
        let mut sounds = states.iter().filter(|own| own.form == SampleForm::Sound);
        let state = sounds.find(|own| own.asset == sample);
        if state.is_some_and(|own| own.state != SampleStatus::Ready) {
            let why = "its sound is not loaded (see \"samples\" of show for the reason)";
            return Err(AudioRefusal::silent_pad(why).into());
        }
        Ok(AudioAsk::Pad {
            track,
            pad: pad.id,
            velocity,
        })
    }

    /// クリップの音の、フレーム `start` から `end` の手前までを読む仕事 ([`Request::ClipHear`])。
    pub(crate) fn part_to_hear(
        &self,
        track: TrackRef,
        scene: SceneRef,
        (start, end): (u64, u64),
    ) -> Result<Play, Error> {
        let project = self.document.session().project();
        let (_, clip) = project.clip(track, ClipRef::from(scene))?;
        let ClipContent::Audio(audio) = &clip.content else {
            return Err(HearError::Notes.into());
        };
        let source = &project.asset(audio.asset.into())?.source;
        let frames = source.frames;
        if start >= end || start >= frames {
            return Err(HearError::Nothing { start, end, frames }.into());
        }
        let place = self.asset_place()?;
        let file = asset_file_name(&source.content);
        Ok(Play::stored(&self.files.lent(), place, file, start..end))
    }

    /// 音を鳴らす側に頼む。
    pub(crate) fn ask(&mut self, ask: AudioAsk<'_>) -> Result<AudioReport, Error> {
        Ok(self.sound.audio(ask, &self.document)?)
    }

    /// [`Request::SampleOutline`]
    pub(crate) fn sample_outline(
        &mut self,
        request: &Request,
        asset: AssetRef,
        part: Option<OutlinePart>,
    ) -> Result<View, Error> {
        let project = self.document.session().project();
        let asset = project.asset(asset)?;
        // 読み込んだ音は中身で引く。同じ中身の別のファイルが鳴っていても、使っていないファイルの絵は返さない。
        let used = project
            .tracks
            .iter()
            .any(|track| track.sounds().any(|need| need == Need::Sound(asset.id)));
        let sound = Drawn::of(self.document.samples(), &asset.source).filter(|_| used);
        let sound = sound.ok_or(Error::NoOutline(asset.id))?;
        let named = (asset.id, asset.source.content);
        // 描くのは、錠を放してから。
        self.picture = Some(Picture::Sound(picture(named, sound, part)?));
        Ok(self.passed(request, None, &AssetWork::default()))
    }

    /// [`Request::TableOutline`]
    pub(crate) fn table_outline(
        &mut self,
        request: &Request,
        asset: AssetRef,
    ) -> Result<View, Error> {
        let project = self.document.session().project();
        let asset = project.asset(asset)?;
        let used = project
            .tracks
            .iter()
            .any(|track| track.sounds().any(|need| need == Need::Table(asset.id)));
        let table = self.document.samples().table(&asset.source);
        let table = table.filter(|_| used).ok_or(Error::NoTable(asset.id))?;
        let named = (asset.id, asset.source.content);
        self.picture = Some(Picture::Table(named, table.clone()));
        Ok(self.passed(request, None, &AssetWork::default()))
    }

    /// [`Request::ClipTempo`]。まるごと置いてある音なら、すぐに答える。少しずつ読む音なら、読む仕事になる ([`crate::reads`])。
    pub(crate) fn clip_tempo(
        &mut self,
        request: &Request,
        track: TrackRef,
        scene: ClipRef,
    ) -> Result<Reply, Error> {
        let project = self.document.session().project();
        let (_, clip) = project.clip(track, scene)?;
        let audio = clip.audio();
        let audio = audio.ok_or(CommandError::NotAnAudioClip { track, scene })?;
        let asset = project.asset(audio.asset.into())?;
        let sound = Drawn::of(self.document.samples(), &asset.source);
        let sound = sound.ok_or(Error::NoSoundToHear(asset.id))?;
        let frames = sound.frames();
        let FrameSpan { start, end } = audio.region;
        let spans = audio.spans(frames as u64);
        let span = spans
            .ok_or(Error::NoSuchPart { start, end, frames })?
            .region;
        let about = About {
            named: (asset.id, asset.source.content),
            named_bpm: Bpm::in_file_name(&asset.source.name),
            span,
            rate: asset.source.sample_rate,
            hand: Hand::of(project, clip, audio),
        };
        match sound {
            // 聞くのは、錠を放してから。
            Drawn::Whole(sound) => {
                self.picture = Some(Picture::Tempo(Listening { about, sound }));
                let view = self.passed(request, None, &AssetWork::default());
                Ok(view.into())
            }
            Drawn::Pieces(record) => {
                let long = LongListening {
                    about,
                    from: self.sound_files(),
                    source: asset.source.clone(),
                    record,
                };
                Ok(self.read_clip(request, long)?.into())
            }
        }
    }

    /// [`Request::MidiLearn`]
    pub(crate) fn midi_learn(
        &mut self,
        target: Option<MapTargetRef>,
        only: Option<u32>,
    ) -> Result<AudioReport, Error> {
        let project = self.document.session().project();
        let target = target
            .map(|target| project.map_target(target))
            .transpose()?;
        self.ask(AudioAsk::Midi(MidiAsk::Learn { target, only }))
    }

    /// [`Request::MonitorListen`]
    pub(crate) fn monitor_listen(
        &mut self,
        listening: bool,
        turn: Option<u32>,
        expected: &Expected,
    ) -> Result<AudioReport, Error> {
        self.ask(match (listening, expected.document, turn) {
            (false, _, _) => AudioAsk::Quiet,
            (true, Some(_), Some(turn)) => AudioAsk::Listen { turn },
            (true, _, _) => return Err(AudioRefusal::stale_listen(None).into()),
        })
    }

    /// [`Request::SoundPlay`]
    pub(crate) fn sound_play(
        &mut self,
        path: &Path,
        seen: Option<&SoundSeen>,
        over: bool,
    ) -> Result<AudioReport, Error> {
        if self.is_recording() {
            return Err(AudioRefusal::recording().into());
        }
        let position = Beats::from_f64(self.playhead().playhead.beats).unwrap_or(Beats::ZERO);
        let session = self.document.session();
        let project = session.project();
        let is_playing = session.runtime().transport().playing();
        let beat = is_playing.then_some(project.launch.quantize);
        // 速さは、いまではなく、鳴り始めるところのテンポに合わせる。
        let meter = project.meter();
        let grid = beat.unwrap_or(LaunchQuantize::None).grid();
        let place = meter.at_or_after(grid, position);
        let play = Play::new(&self.files.lent(), path, seen).beside(Beside {
            tempo: project.song_tempo().at(place),
            beat,
            place,
            bar: meter.at(place).bar(),
        });
        Ok(self.sound.play(play, over, &self.document)?)
    }

    /// [`Request::ClipHear`]
    pub(crate) fn clip_hear(
        &mut self,
        track: TrackRef,
        scene: SceneRef,
        span: (u64, u64),
        over: bool,
    ) -> Result<AudioReport, Error> {
        if self.is_recording() {
            return Err(AudioRefusal::recording().into());
        }
        let play = self.part_to_hear(track, scene, span)?;
        Ok(self.sound.play(play, over, &self.document)?)
    }
}

/// 読み込んだ音 `sound` の、頼まれたところの絵。描けないものは、ここで断る。
fn picture(
    named: (aoto_core::AssetId, aoto_core::Identity),
    sound: Drawn,
    part: Option<OutlinePart>,
) -> Result<Drawing, Error> {
    let frames = sound.frames();
    let whole = FrameSpan {
        start: 0,
        end: frames as u64,
    };
    let (span, points) = match part {
        None => (whole, None),
        Some(OutlinePart { points, .. })
            if !(1..=aoto_ipc::MAX_OUTLINE_POINTS).contains(&points) =>
        {
            return Err(Error::OutlinePoints { points });
        }
        Some(OutlinePart { start, end, points }) => {
            let span = FrameSpan { start, end }.within(whole);
            let nothing = || Error::NoSuchPart { start, end, frames };
            (span.ok_or_else(nothing)?, Some(points))
        }
    };
    Ok(Drawing {
        named,
        sound,
        span,
        points,
    })
}
