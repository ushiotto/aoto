//! プリセットと、音のフォルダ。

use crate::jobs::{Commit, Line, Plan, Stopped};
use crate::presets::{Act, Misfit, Spot};
use crate::sounds::{Going, Look, Scan, Scanned};
use crate::{presets, App, AssetWork, Begun, Error};
use aoto_file::Progress;
use aoto_ipc::{JobId, JobKind, PresetDone, PresetReport, Request, SoundReport, View};
use std::sync::Arc;

use crate::presets::Part;
use aoto_core::{DeviceRef, HostRef, RackRef};
use aoto_file::library::PresetName;
use aoto_ipc::PresetSeen;
use std::path::Path;

impl App {
    /// 利用者のライブラリを読み書きする仕事を始める。
    pub(crate) fn shelve(
        &mut self,
        request: &Request,
        act: impl FnOnce(&Self) -> Result<Act, Error>,
    ) -> Result<Begun, Error> {
        let home = self.home.clone().map_err(Error::NoLibrary)?;
        let act = act(self)?;
        let begun = self.begin(request, Commit::Library, Plan::Library { home, act });
        begun.map_err(|error| self.applied_but_not_durable(error))
    }

    /// 音のフォルダを見る仕事を、ほかの仕事と並べて始める。進める先がなければ、ここで見る。
    pub(crate) fn look(
        &mut self,
        request: &Request,
        expected: aoto_ipc::Expected,
        look: Look,
    ) -> Result<Begun, Error> {
        self.document.expect(expected)?;
        if let Some(running) = &self.scans.running {
            return Err(Error::ScanRunning { job: running.id });
        }
        let home = self.sounds.clone().map_err(Error::NoSounds)?;
        let id = self.jobs.name();
        let progress = Arc::new(Progress::default());
        let scan = Scan {
            id,
            files: Arc::clone(&self.files),
            progress: Arc::clone(&progress),
            home,
            look,
        };
        let Some(scanner) = &mut self.scans.scanner else {
            self.jobs.named(id);
            return Ok(Begun::Done(Box::new(looked(scan.run().outcome?))));
        };
        scanner.start(scan).map_err(Error::NoWorker)?;
        self.jobs.named(id);
        self.scans.running = Some(Going {
            id,
            request: request.clone(),
            progress,
            stopped: None,
        });
        Ok(Begun::Started(id))
    }

    /// 音のフォルダを見る仕事が終わった。設定と索引はもう書けているので、結果を覚えて答えるだけ。文書は、頼まれたときと違ってよい。
    pub(crate) fn scanned(&mut self, scanned: Scanned) -> Result<View, Error> {
        let Scanned { id, outcome } = scanned;
        let going = self.scans.running.take_if(|going| going.id == id);
        let going = going.ok_or(Error::NoSuchJob)?;
        let name = (id, JobKind::Scan, Arc::clone(&going.progress));
        // やめると言うのが間に合わなかったなら、済んだと答える。
        let outcome = outcome.map_err(|error| match going.stopped {
            Some(why) => Error::Cancelled { why },
            None => error,
        });
        self.sounds_done(Line::Scans, &going.request, name, outcome)
    }

    /// 文書に関わらない、音のフォルダの仕事が終わった。結果を覚えて答える。
    pub(crate) fn sounds_done(
        &mut self,
        line: Line,
        request: &Request,
        name: (JobId, JobKind, Arc<Progress>),
        outcome: Result<Box<SoundReport>, Error>,
    ) -> Result<View, Error> {
        self.beside_done(line, request, name, outcome.map(looked))
    }

    /// プリセットを当てる仕事を始める。
    pub(crate) fn load_preset(
        &mut self,
        request: &Request,
        name: &str,
        spot: Spot,
    ) -> Result<Begun, Error> {
        let home = self.home.clone().map_err(Error::NoLibrary)?;
        let name = name.to_owned();
        let commit = Commit::Preset {
            name: name.clone(),
            spot,
        };
        let folder = self.assets_of();
        self.begin(request, commit, Plan::Preset { home, name, folder })
    }

    /// 読んだプリセットを、編集として当てる。音は、もう置いてある: 当てられなければ、手放して取り下げる。
    pub(crate) fn apply_preset(
        &mut self,
        name: String,
        spot: &Spot,
        ready: presets::PresetReady,
    ) -> Result<PresetReport, Error> {
        let presets::PresetReady {
            preset,
            sounds,
            folder,
        } = ready;
        let (sources, placed) = sounds.unzip();
        if let Some(placed) = &placed {
            placed.is_in(&self.asset_folder()?)?;
        }
        let project = self.document.session().project();
        if spot.overwrites_an_edit(project, &preset) {
            let why = Stopped::ChainChanged;
            return Err(Error::Cancelled { why });
        }
        let refused = |why| Error::PresetMisfit {
            name: name.clone(),
            why,
        };
        let edits = presets::edits(
            project,
            spot,
            &preset,
            sources.as_deref().unwrap_or_default(),
        )
        .map_err(refused)?;
        let envelopes = presets::envelopes(project);
        let mut pulls = presets::pulls(project);
        if !edits.is_empty() {
            let added = preset.lfos().iter().map(|lfo| lfo.targets.len());
            pulls += added.sum::<usize>();
        }
        // もう同じ設定なら、Undo の段を増やさない。
        if !edits.is_empty() {
            self.edit_together(edits).map_err(|error| match error {
                Error::Command(error) => refused(Misfit::Refused(presets::plainly(error))),
                other => other,
            })?;
        }
        if let Some(placed) = placed {
            placed.keep();
        }
        // 当てる編集は、エンベロープを足さない。減った分が、抜いたデバイスのもの。
        let project = self.document.session().project();
        let removed = envelopes.saturating_sub(presets::envelopes(project));
        let pulls = pulls.saturating_sub(presets::pulls(project));
        Ok(PresetReport {
            folder,
            done: Some(PresetDone::Loaded {
                name,
                key_left_out: presets::key_left_out(&preset),
                envelopes_removed: u32::try_from(removed).unwrap_or(u32::MAX),
                lfo_targets_removed: u32::try_from(pulls).unwrap_or(u32::MAX),
            }),
            ..PresetReport::default()
        })
    }

    /// [`Request::PresetSave`]
    pub(crate) fn preset_save(
        &mut self,
        request: &Request,
        name: &str,
        track: HostRef,
        part: (Option<DeviceRef>, Option<RackRef>),
        overwrite: Option<&PresetSeen>,
    ) -> Result<Begun, Error> {
        let part = match part {
            (None, None) => Part::Chain,
            (Some(device), None) => Part::Device(device),
            (None, Some(rack)) => Part::Rack(rack),
            (Some(_), Some(_)) => return Err(Error::OnePart),
        };
        let act = |app: &Self| {
            let project = app.document.session().project();
            let (preset, left_out) = presets::snapshot(project, track, part)?;
            Ok(Act::Save {
                name: PresetName::new(name)?,
                overwrite: overwrite.map(|seen| seen.0.as_str().into()),
                from: (!preset.sounds().is_empty()).then(|| app.assets_of()),
                preset: Box::new(preset),
                left_out,
            })
        };
        self.shelve(request, act)
    }

    /// [`Request::PresetRename`]
    pub(crate) fn preset_rename(
        &mut self,
        request: &Request,
        from: &str,
        seen: &PresetSeen,
        to: &str,
    ) -> Result<Begun, Error> {
        let act = |_: &Self| {
            let (from, to) = (PresetName::new(from)?, PresetName::new(to)?);
            let seen = seen.0.as_str().into();
            Ok(Act::Rename { from, seen, to })
        };
        self.shelve(request, act)
    }

    /// [`Request::PresetDelete`]
    pub(crate) fn preset_delete(
        &mut self,
        request: &Request,
        name: &str,
        seen: &PresetSeen,
    ) -> Result<Begun, Error> {
        let act = |_: &Self| {
            let name = PresetName::new(name)?;
            let seen = seen.0.as_str().into();
            Ok(Act::Delete { name, seen })
        };
        self.shelve(request, act)
    }

    /// [`Request::SoundFolderRemove`]
    pub(crate) fn sound_folder_remove(
        &mut self,
        request: &Request,
        path: &Path,
    ) -> Result<Begun, Error> {
        let home = self.sounds.clone().map_err(Error::NoSounds)?;
        let path = path.to_owned();
        self.begin(request, Commit::Sounds, Plan::Sounds { home, path })
    }
}

/// 音のフォルダを見た結果だけの、仕事の結果。
pub(crate) fn looked(report: Box<SoundReport>) -> AssetWork {
    AssetWork {
        sounds: Some(report),
        ..AssetWork::default()
    }
}
