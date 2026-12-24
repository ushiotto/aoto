//! 計画を使わない、もとの書き出し方。テストが、計画を通した出力と 1 ビットずつ比べる相手にする
//! (`tests/plan.rs`、`aoto-harness/tests/plan_equivalence.rs`)。
//!
//! `reference` feature をつけたときだけ入る (テスト用の依存からだけ)。製品のビルドには入らない。
//!
//! ブロックごとに `Project` を歩き、鳴らすクリップの全ノートを [`crate::timeline::EventBuffer`] でなめる。
//! 設定を計算に使う形にするところ (歪みの倍率、フィルターの係数) も、計画を通さずにここで行う。
//! 音源とエフェクトの計算そのもの (`Voicing`、`Svf`) は、計画を使う側と同じものを使う。

use aoto_core::{Bpm, Distortion, FrameRange, Generation, Project, Runtime, MAX_TRACKS};

use crate::timeline::{Event, EventBuffer, Playback, SoundingNote, Timeline};
use crate::{
    clock, db_to_gain, fold, state_of, to_sample, Engine, Source, Svf, Tone, TrackState, Voicing,
    CHUNK_FRAMES,
};

/// 全ノートをなめて引く。
struct Scanned<'a> {
    playback: Playback<'a>,
    buffer: &'a mut EventBuffer,
}

impl Source for Scanned<'_> {
    fn tone(&self, note: usize) -> Option<Tone> {
        self.playback.notes().get(note).map(|note| Tone {
            pitch: note.pitch,
            velocity: note.velocity,
        })
    }

    fn fill(&mut self, timeline: &Timeline, range: FrameRange, with_sounding: bool) -> FrameRange {
        if with_sounding {
            self.buffer.fill_sounding(timeline, &self.playback, range)
        } else {
            self.buffer.fill_audible(timeline, &self.playback, range)
        }
    }

    fn sounding(&self) -> &[SoundingNote] {
        self.buffer.sounding()
    }

    fn events(&self) -> &[Event] {
        self.buffer.events()
    }
}

impl Engine {
    /// [`Engine::render`] に、同じ `project` と `runtime` から作った計画を渡したときと、同じ出力を書く
    /// (計画も索引も使わずに)。エンジンの状態の進み方も同じなので、ブロックごとにどちらで書いてもよい。
    pub fn render_reference(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        out: &mut [f32],
    ) {
        out.fill(0.0);
        let tracks = project.tracks.get(..MAX_TRACKS).unwrap_or(&project.tracks);
        self.settle(generation, |owner| {
            tracks.iter().any(|track| track.id == owner)
        });
        let timeline = clock(
            &mut self.timeline,
            self.rate,
            self.frame,
            Bpm::clamped(project.tempo),
        );

        for track in tracks {
            let Some(state) = state_of(&mut self.slots, track.id) else {
                continue;
            };
            let Some(clip) = runtime.playing_clip(track) else {
                *state = TrackState::CLEAN;
                continue;
            };
            let drive = db_to_gain(track.drive_db);
            let gain = db_to_gain(track.gain_db);
            let crush_step =
                (track.crush_bits > 0).then(|| 2.0 / f64::from(1u32 << track.crush_bits));
            let hold_per_sample = f64::from(track.crush_rate_hz) / self.sample_rate;
            let svf = Svf::new(track, self.sample_rate);
            let playback = Playback::looping(clip);
            let mut start = self.frame;
            for chunk in out.chunks_mut(CHUNK_FRAMES * 2) {
                let block = FrameRange::block(start, chunk.len() / 2);
                start = block.end();
                let Some(dry) = self.dry.get_mut(..chunk.len() / 2) else {
                    continue;
                };
                Voicing {
                    timeline,
                    source: Scanned {
                        playback,
                        buffer: &mut self.scanned,
                    },
                    voices: &mut self.voices,
                    instrument: track.instrument,
                    sample_rate: self.sample_rate,
                }
                .render(block, dry);
                for (frame, x) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(dry.iter()) {
                    let mut x = *x;
                    if track.drive_db > 0.0 {
                        x = match track.distortion {
                            Distortion::Fold => fold(x * drive),
                            Distortion::Clip => (x * drive).clamp(-1.0, 1.0),
                        };
                    }
                    if hold_per_sample > 0.0 {
                        if state.hold_phase >= 1.0 {
                            state.hold_phase -= state.hold_phase.floor();
                            state.held = x;
                        }
                        state.hold_phase += hold_per_sample;
                        x = state.held;
                    }
                    if let Some(step) = crush_step {
                        x = (x / step).round() * step;
                    }
                    if let Some(svf) = &svf {
                        x = svf.tick(x, state);
                    }
                    let s = to_sample(x * gain);
                    frame[0] += s;
                    frame[1] += s;
                }
            }
        }

        self.frame = self
            .frame
            .saturating_add(u64::try_from(out.len() / 2).unwrap_or(u64::MAX));
    }
}
