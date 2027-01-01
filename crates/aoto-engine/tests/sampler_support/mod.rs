//! サンプラーのテストの下ごしらえ: 作った音を置き場に入れ、アセットとして選んだプロジェクトを作る。

use aoto_core::{
    AssetSource, Command, Generation, Identity, ParamId, ParamValue, SampleRate, Session,
};
use aoto_engine::plan::RenderPlan;
use aoto_pcm::{Loader, Pcm, Shelf, SoundKey};

pub const SR: u32 = 48_000;

/// ノート 1 つ (高さ、始まり、長さ、強さ)。
pub type NoteSpec = (u8, f64, f64, u8);

/// チャンネルの並びから、1 つの音。
pub fn sound(rate: u32, channels: &[Vec<f64>]) -> Pcm {
    let frames = channels[0].len();
    let count = u16::try_from(channels.len()).expect("channels");
    let rate = SampleRate::new(rate).expect("rate");
    let mut loader = Loader::new(frames as u64, count, rate).expect("memory");
    let samples: Vec<f64> = (0..frames)
        .flat_map(|frame| channels.iter().map(move |channel| channel[frame]))
        .collect();
    loader.push(&samples);
    loader.finish().expect("sound")
}

/// 音の置き場と、その音を鳴らす 1 トラックのプロジェクト。
pub struct Studio {
    pub session: Session,
    pub shelf: Shelf,
    sounds: u8,
}

impl Studio {
    /// 音は置くが、まだ何も選んでいない。テンポは 120 (1 拍が 0.5 秒)。
    pub fn new(length: f64, notes: &[NoteSpec]) -> Self {
        let mut studio = Self {
            session: Session::default(),
            shelf: Shelf::new(1 << 30),
            sounds: 0,
        };
        studio.run(&[
            Command::TrackAdd {
                name: "Sampler".to_owned(),
            },
            Command::SceneAdd {
                name: "A".to_owned(),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: "Clip".to_owned(),
            },
            Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: length,
            },
            Command::TempoSet { bpm: 120.0 },
        ]);
        for &(pitch, start, length, velocity) in notes {
            studio.run(&[Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch,
                start,
                length,
                velocity,
            }]);
        }
        studio
    }

    /// 音 1 つを選んで、クリップを起動したもの。
    pub fn playing(pcm: Pcm, length: f64, notes: &[NoteSpec]) -> Self {
        let mut studio = Self::new(length, notes);
        let asset = studio.add(pcm);
        studio.run(&[
            Command::TrackSetSample {
                track: 1.into(),
                asset: asset.into(),
            },
            LAUNCH,
        ]);
        studio
    }

    pub fn run(&mut self, commands: &[Command]) {
        for command in commands {
            self.session.dispatch(command).expect("command");
        }
    }

    pub fn set(&mut self, param: ParamId, value: impl Into<ParamValue>) {
        self.run(&[Command::tune(1, param, value)]);
    }

    /// 音の参照を足す (置き場には、まだ入れない)。
    pub fn declare(&mut self, pcm: &Pcm) -> (usize, Identity) {
        self.sounds += 1;
        let content = Identity::from_digest(1 << 24, [self.sounds; 32]);
        self.run(&[Command::AssetAdd {
            source: Box::new(AssetSource {
                name: format!("{}.wav", self.sounds),
                content,
                channels: if pcm.is_stereo() { 2 } else { 1 },
                sample_rate: pcm.rate().hz(),
                frames: pcm.frames() as u64,
            }),
        }]);
        (self.session.project().assets.len(), content)
    }

    /// 音を足して、置き場に入れる。アセットの番号を返す。
    pub fn add(&mut self, pcm: Pcm) -> usize {
        let (asset, content) = self.declare(&pcm);
        self.put(content, pcm);
        asset
    }

    /// 参照だけだった音を、置き場に入れる。
    pub fn put(&mut self, content: Identity, pcm: Pcm) {
        let room = self.shelf.reserve(pcm.bytes()).expect("room");
        self.shelf.insert(room, content, pcm).expect("its room");
    }

    pub fn plan(&self) -> RenderPlan {
        self.plan_at(SR)
    }

    pub fn plan_at(&self, rate: u32) -> RenderPlan {
        let (project, runtime) = (self.session.project(), self.session.runtime());
        RenderPlan::with_samples(Generation::FIRST, project, runtime, &self.samples(), rate)
    }

    /// 計画に渡す音。
    pub fn samples(&self) -> aoto_pcm::Samples {
        let assets = &self.session.project().assets;
        let sources = assets.iter().map(|asset| &asset.source);
        let sounds = sources
            .clone()
            .map(SoundKey::from)
            .chain(sources.filter_map(SoundKey::table));
        self.shelf.lend(sounds)
    }
}

pub const LAUNCH: Command = Command::ClipLaunch {
    track: aoto_core::Ref::Position(1),
    scene: aoto_core::ClipRef::Scene(aoto_core::Ref::Position(1)),
};
