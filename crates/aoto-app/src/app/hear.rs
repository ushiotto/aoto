//! 鳴らす音の読み込みと、試し聴きに渡すもの。

use crate::app::asset_folder;
use crate::plays::{HearError, Play};
use crate::samples::Loaded;
use crate::{App, AudioAsk, Error};
use aoto_core::{
    asset_file_name, BandSwitch, ClipContent, ClipRef, FrameSpan, Instrument, PadRef, SceneRef,
    Track, TrackRef,
};
use aoto_ipc::{AudioRefusal, OutlinePart, SampleOutline, SampleStatus, View};

use crate::{AssetWork, MidiAsk};
use aoto_core::{AssetRef, MapTargetRef};
use aoto_ipc::{AudioReport, Expected, Request, SoundSeen};
use std::path::Path;

impl App {
    /// いまの文書に要る音のうち、まだないものの読み込みを進める。どの依頼のあとにも呼ぶ。
    pub(crate) fn load_samples(&mut self) {
        if self.quitting {
            self.library.stop();
            return;
        }
        let (document, recovery) = (&self.document, &self.recovery);
        let folder = || asset_folder(document, recovery).ok();
        (self.library).load_next(&self.files, document.session().project(), folder);
    }

    /// 読み込みが 1 つ終わった。鳴らすものが増えたら、鳴らす側へ渡す。
    pub(crate) fn loaded(&mut self, loaded: Loaded) -> View {
        if self.library.take(loaded) {
            self.sequence = self.sequence.saturating_add(1);
            if self.lend_samples() {
                self.sound.publish(&self.document);
            }
        }
        self.view()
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
        let state = states.iter().find(|own| own.asset == sample);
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
        let folder = self.asset_folder()?.path();
        let path = folder.join(asset_file_name(&source.content));
        Ok(Play::new(&self.files, &path, None).only(start..end))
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
            .any(|track| track.sounds().any(|id| id == asset.id));
        let sound = self.document.samples().get(&asset.source).filter(|_| used);
        let sound = sound.ok_or(Error::NoOutline(asset.id))?;
        let named = (asset.id, asset.source.content);
        let outline = pictured(named, sound, part)?;
        Ok(View {
            sample_outline: Some(Box::new(outline)),
            ..self.passed(request, None, &AssetWork::default())
        })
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
        let play = Play::new(&self.files, path, seen);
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

/// 読み込んだ音 `sound` の、頼まれたところの絵。
pub(crate) fn pictured(
    named: (aoto_core::AssetId, aoto_core::Identity),
    sound: &aoto_pcm::Sample,
    part: Option<OutlinePart>,
) -> Result<SampleOutline, Error> {
    let frames = sound.frames();
    let whole = FrameSpan {
        start: 0,
        end: frames as u64,
    };
    let Some(OutlinePart { start, end, points }) = part else {
        let points = sound.outline().to_vec();
        return Ok(SampleOutline::new(named, whole, points, sound.onsets()));
    };
    if !(1..=aoto_ipc::MAX_OUTLINE_POINTS).contains(&points) {
        return Err(Error::OutlinePoints { points });
    }
    let span = FrameSpan { start, end }.within(whole);
    let nothing = || Error::NoSuchPart { start, end, frames };
    let span = span.ok_or_else(nothing)?;
    let at = |frame: u64| usize::try_from(frame).unwrap_or(frames);
    let points = sound.outline_of(&(at(span.start)..at(span.end)), points.into());
    Ok(SampleOutline::new(named, span, points, sound.onsets()))
}
