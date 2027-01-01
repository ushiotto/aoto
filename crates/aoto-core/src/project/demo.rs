//! デモのプロジェクト。

use crate::choices::Instrument;
use crate::devices::DeviceSettings;
use crate::ids::{Raw, TrackId};
use crate::launch::LaunchSettings;
use crate::mixer::Master;
use crate::project::{Clip, ClipContent, Note, Project, Scene, Track};
use crate::transport::TransportSettings;
use std::sync::Arc;

impl Project {
    /// 画面確認用のデモプロジェクト。
    #[must_use]
    pub fn demo() -> Self {
        let scenes = ["Intro", "Build", "Drop", "Break", "Drop 2", "Outro"];
        let grid: [(&str, [&str; 6]); 6] = [
            (
                "Kick",
                [
                    "Kick 4x4",
                    "Kick 4x4",
                    "Kick Dist",
                    "",
                    "Kick Dist",
                    "Kick Out",
                ],
            ),
            (
                "Bass",
                ["", "Reese A", "Reese Fold", "Sub Only", "Reese Fold", ""],
            ),
            ("Lead", ["", "Arp Rise", "Saw Stab", "", "Saw Stab 2", ""]),
            (
                "Pad",
                [
                    "Glass Pad",
                    "Glass Pad",
                    "",
                    "Glass Wide",
                    "Glass Wide",
                    "Glass Pad",
                ],
            ),
            (
                "Hats",
                ["", "Hat 16th", "Hat Roll", "", "Hat Roll", "Hat 8th"],
            ),
            ("FX", ["Noise In", "Riser", "", "Tape Stop", "Impact", ""]),
        ];
        let mut last_id = 0;
        let scenes = scenes
            .iter()
            .map(|name| Scene::new(demo_id(&mut last_id), (*name).to_owned()))
            .collect();
        let mut rows = Vec::new();
        for (name, clips) in grid {
            let id: TrackId = demo_id(&mut last_id);
            let clips: Vec<Option<Clip>> = clips
                .iter()
                .map(|clip| (!clip.is_empty()).then(|| demo_clip(name, clip, &mut last_id)))
                .collect();
            rows.push((id, name, clips));
        }
        // デバイスの ID は、ほかのすべてのあとに振る (シーン、トラック、クリップ、ノートの ID は、デバイスができる前と同じ)。
        let mut tracks = Vec::new();
        for (id, name, clips) in rows {
            let mut track = Track::new(id, name, 0, [(); 5].map(|()| demo_id(&mut last_id)));
            let instrument = match name {
                "Kick" => Instrument::Kick,
                "Hats" => Instrument::Hat,
                _ => Instrument::Saw,
            };
            if let Some(DeviceSettings::Instrument {
                instrument: chosen, ..
            }) = track.devices.first_mut().map(|device| &mut device.settings)
            {
                *chosen = instrument;
            }
            track.clips = clips;
            tracks.push(track);
        }
        Self {
            tempo: 174.0,
            tempos: Vec::new(),
            signatures: Vec::new(),
            transport: TransportSettings::default(),
            launch: LaunchSettings::default(),
            master: Master::default(),
            tracks,
            scenes,
            assets: Vec::new(),
            mappings: Vec::new(),
        }
    }
}

/// デモの ID。シーン、トラック、クリップ、ノートの順に 1 から振る。
fn demo_id<I: Raw>(last: &mut u64) -> I {
    *last += 1;
    I::from_raw(*last)
}

/// デモ用のパターン。トラック名ごとに決め打ち。
fn demo_clip(track: &str, name: &str, last_id: &mut u64) -> Clip {
    let shapes: Vec<(u8, f64, f64)> = match track {
        "Kick" => (0..4).map(|i| (33, f64::from(i), 0.75)).collect(),
        "Bass" => (0..8).map(|i| (41, f64::from(i) * 0.5, 0.4)).collect(),
        "Lead" => [65, 68, 72, 75]
            .iter()
            .cycle()
            .zip(0..16u8)
            .map(|(pitch, i)| (*pitch, f64::from(i) * 0.25, 0.2))
            .collect(),
        "Pad" => [53, 56, 60].iter().map(|p| (*p, 0.0, 4.0)).collect(),
        "Hats" => (0..4).map(|i| (60, f64::from(i) + 0.5, 0.25)).collect(),
        _ => vec![(84, 0.0, 2.0)],
    };
    let mut clip = Clip::empty(demo_id(last_id), name);
    let notes = shapes.into_iter().map(|(pitch, start, length)| Note {
        stem: None,
        id: demo_id(last_id),
        pitch,
        start,
        length,
        velocity: 100,
    });
    clip.content = ClipContent::Notes(Arc::new(notes.collect()));
    clip
}
