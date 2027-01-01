//! 書き出しが鳴らす音 ([`Gathered`]): まるごと置いたものと、鳴らしながら少しずつ読むもの。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use aoto_core::{AssetSource, Project, Runtime, SampleRate};
use aoto_engine::larder::{Late, Place};
use aoto_engine::{render_fed, Export, Extent, Piece, Stats};
use aoto_file::{AssetFolder, Disk, Progress, Unloaded};
use aoto_ipc::SampleState;
use aoto_pcm::{Piece as SoundPiece, Samples, Shelf, SoundKey};

use super::{share, states, status_of, Fetched, For, Share, Wanted};
use crate::exports::RenderError;

/// アプリなしで (ファイルの書き出しのために) 読み込んだ音。
pub struct Gathered {
    // 捨てる順: 先に借りたものを返し、置き場が最後に解放する。
    samples: Samples,
    states: Vec<SampleState>,
    /// 少しずつ読む音。`samples` には、その記録だけがある。
    long: BTreeMap<SoundKey, AssetSource>,
    folder: Option<AssetFolder>,
    _shelf: Shelf,
}

/// 何も鳴らさないもの。
impl Default for Gathered {
    fn default() -> Self {
        Self::lent(Samples::NONE, Vec::new())
    }
}

/// 鳴らしているあいだに、やめたわけ。
enum Halt<E> {
    Late(Late),
    Told(E),
}

impl<E> From<Late> for Halt<E> {
    fn from(late: Late) -> Self {
        Self::Late(late)
    }
}

impl Gathered {
    /// アプリがもう読んである、まるごとの音。
    pub(crate) fn lent(samples: Samples, states: Vec<SampleState>) -> Self {
        Self {
            samples,
            states,
            long: BTreeMap::new(),
            folder: None,
            _shelf: Shelf::new(0),
        }
    }

    /// 鳴らす側に渡す音。写したものは、これより先に手放す (残っていると、その音のメモリは返らない)。
    #[must_use]
    pub const fn samples(&self) -> &Samples {
        &self.samples
    }

    /// 使っている音の状態。`Ready` でも `Streamed` でもないものは、鳴らない。
    #[must_use]
    pub fn states(&self) -> &[SampleState] {
        &self.states
    }

    /// [`aoto_engine::render_extent`] と同じものを、少しずつ読む音も読みながら鳴らす。`export` の音は、[`Gathered::samples`]。
    ///
    /// # Errors
    ///
    /// 受け取り側のエラーか、途中で読めなくなった音 ([`RenderError::SoundNotRead`])。欠けた音のまま、終わりまで行くことはない。
    pub fn render<E: From<RenderError>>(
        &self,
        (project, runtime): (&Project, &Runtime),
        (rate, extent): (u32, Extent),
        export: Export<'_>,
        mut emit: impl FnMut(Piece<'_>) -> Result<(), E>,
    ) -> Result<Stats, E> {
        let rate = SampleRate::new(rate).map_err(|_| RenderError::SampleRate)?;
        let read = |place| self.read(place).map_err(|why| Halt::Told(why.into()));
        let emit = |piece: Piece<'_>| emit(piece).map_err(Halt::Told);
        let done = render_fed(project, runtime, (rate, extent), export, read, emit);
        done.map_err(|halt| match halt {
            Halt::Late(Late { sound, frames }) => {
                let name = self.name(&sound);
                RenderError::SoundLate { name, frames }.into()
            }
            Halt::Told(why) => why,
        })
    }

    fn name(&self, sound: &SoundKey) -> String {
        let source = self.long.get(sound);
        source.map_or_else(String::new, |own| own.name.clone())
    }

    fn read(&self, Place { sound, piece }: Place) -> Result<SoundPiece, RenderError> {
        let read = || {
            let source = self.long.get(&sound).ok_or(Unloaded::Missing)?;
            let survey = self.samples.streamed(source).ok_or(Unloaded::Missing)?;
            let folder = self.folder.as_ref().ok_or(Unloaded::Missing)?;
            folder.piece(&Disk, source, (survey, piece), &Progress::default())
        };
        read().map_err(|why| RenderError::SoundNotRead {
            name: self.name(&sound),
            why,
        })
    }
}

/// `project` のサンプラーとオーディオクリップが鳴らす音を、音声ファイルのフォルダ `folder` ([`aoto_ipc::View::asset_folder`]) からすべて読む。
/// 上限 `budget` に入らないクリップの音は、確かめて記録だけを取り、鳴らしながら読む。読み終わるまで返らない。
#[must_use]
pub fn gather(project: &Project, folder: Option<&Path>, budget: u64) -> Gathered {
    gather_until(project, folder, budget, &Arc::default())
}

/// [`gather`] を、`job` がやめられたら、そこでやめる。そのときに返るものは、そろっていない。
pub(crate) fn gather_until(
    project: &Project,
    folder: Option<&Path>,
    budget: u64,
    job: &Arc<Progress>,
) -> Gathered {
    let Share { whole, streamed } = share(project, budget, For::Export);
    let records = streamed.iter().map(|own| SoundKey::streamed(own.source));
    let records: Vec<_> = records.collect();
    // 記録は、1 時間のステレオでも 2 MB に届かないので、上限の外に数える。
    let extra = records.iter().map(SoundKey::bytes);
    let mut shelf = Shelf::new(extra.fold(budget, u64::saturating_add));
    let mut failed = BTreeMap::new();
    let folder = folder.map(|path| AssetFolder::at(&Disk, path));
    let place = match &folder {
        Some(Ok(folder)) => Ok(folder),
        Some(Err(_)) => Err(Unloaded::Unreadable),
        None => Err(Unloaded::Missing),
    };
    for Wanted { source, key, .. } in whole.iter().copied() {
        let loaded = place.and_then(|own| own.load(&Disk, source, &Progress::within(job)));
        let loaded = loaded.and_then(|pcm| Fetched::of(&key, pcm));
        let stored = loaded.and_then(|own| {
            let room = shelf.reserve(key.bytes());
            let stored = room.and_then(|room| own.store(&mut shelf, room, &key));
            stored.map_err(|_| Unloaded::NoMemory)
        });
        if let Err(why) = stored {
            failed.insert(key, why);
        }
    }
    let mut long = BTreeMap::new();
    for Wanted { source, key, .. } in streamed.iter().copied() {
        let heard = place.and_then(|own| own.survey(&Disk, source, &Progress::within(job)));
        let record = SoundKey::streamed(source);
        let stored = heard.and_then(|survey| {
            let room = shelf.reserve(record.bytes());
            let stored = room.and_then(|room| shelf.insert_survey(room, source.content, survey));
            stored.map_err(|_| Unloaded::NoMemory)
        });
        match stored {
            Ok(()) => drop(long.insert(record, source.clone())),
            Err(why) => drop(failed.insert(key, why)),
        }
    }
    let samples = shelf.lend(whole.iter().map(|own| own.key).chain(records));
    let shared = Share { whole, streamed };
    let states = states(project, &shared, &samples, |key| {
        let why = failed.get(key).copied();
        status_of(why.unwrap_or(Unloaded::Unreadable))
    });
    Gathered {
        samples,
        states,
        long,
        folder: folder.and_then(Result::ok),
        _shelf: shelf,
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{asset_file_name, Command, Identity, Session};
    use aoto_file::Identify;
    use aoto_ipc::SampleStatus;

    use super::*;

    /// やめると言われたら、音を読まない。まるごと置くものも、少しずつ読むものも。
    #[test]
    fn a_cancelled_job_reads_no_sound() {
        let folder = aoto_cases::Folder::new("gather-cancelled");
        let mut session = Session::default();
        let mut run = |command| {
            session.dispatch(&command).expect("command");
        };
        run(Command::SceneAdd {
            name: "A".to_owned(),
        });
        for index in 1..=2_u8 {
            let bytes = aoto_cases::wav(aoto_cases::Shape::MONO, &[index; 2_000]);
            let content = Identity::of(&bytes);
            std::fs::write(folder.join(asset_file_name(&content)), bytes).expect("write");
            run(Command::AssetAdd {
                source: Box::new(AssetSource {
                    name: format!("{index}.wav"),
                    content,
                    channels: 1,
                    sample_rate: 48_000,
                    frames: 1_000,
                }),
            });
            run(Command::AudioTrackAdd {
                name: "T".to_owned(),
            });
            run(Command::ClipSetAudio {
                track: usize::from(index).into(),
                scene: 1.into(),
                asset: usize::from(index).into(),
                name: None,
            });
        }
        // 1 つだけ入る上限。
        let budget = aoto_pcm::resident_bytes(1_000, 1);
        let job = Arc::new(Progress::default());
        let found = |job: &Arc<Progress>| {
            let own = gather_until(session.project(), Some(&folder), budget, job);
            let states = own.states().iter().map(|own| own.state);
            states.collect::<Vec<_>>()
        };
        assert_eq!(found(&job), [SampleStatus::Ready, SampleStatus::Streamed]);
        assert_eq!(job.bytes(), (0, None), "書き出しの進み具合には、数えない");
        job.cancel();
        assert_eq!(found(&job), [SampleStatus::Loading; 2]);
    }
}
