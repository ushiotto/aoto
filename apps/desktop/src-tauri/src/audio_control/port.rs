//! `App` が音声に頼む口。

use std::sync::{Arc, Mutex, PoisonError};

use aoto_app::surface::Sight;
use aoto_app::{Acknowledged, AudioAsk, Document, InputEnd, Play, Sound};
use aoto_core::{Beats, ClipId, TakeEnd, TrackId};
use aoto_engine::jot::Jot;
use aoto_engine::marks::PlayedMark;
use aoto_ipc::{AudioRefusal, AudioReport, Heard, LongSounds, Reduction};
use aoto_recording::{Husk, Reel};

use crate::deck::Deck;
use crate::midi;

use super::Controller;

/// [`Controller`] を、`App` につなぐ口 ([`Sound`])。`App` の `Mutex` を持ったまま、`Controller` の `Mutex` を取る
/// (順番は、いつもこの向き)。
///
/// MIDI の依頼は、MIDI の `Controller` に渡す。2 つの錠は、同時には持たない。文書が変わるたびに、割り当ての写し ([`Deck`]) も
/// 新しくする: `App` を持ったままなので、当てるスレッドが見る文書とずれない。
pub struct Port {
    pub audio: Arc<Mutex<Controller>>,
    pub midi: Arc<Mutex<midi::Controller>>,
    pub deck: Arc<Deck>,
}

impl Sound for Port {
    fn publish(&mut self, document: &Document) {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .publish(document);
        let sight = Sight::of(document);
        self.deck.with(|surface| surface.follow(&sight));
    }

    fn audio(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let AudioAsk::Midi(midi) = ask else {
            return self
                .audio
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .request(ask, document);
        };
        let status = self
            .midi
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .request(midi)?;
        let mut audio = self.audio.lock().unwrap_or_else(PoisonError::into_inner);
        audio.remember_midi(&status.inputs);
        let report = audio.request(ask, document)?;
        Ok(AudioReport {
            midi: Some(status),
            ..report
        })
    }

    fn play(
        &mut self,
        play: Play,
        over: bool,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .play(play, over, document)
    }

    fn hush(&mut self) {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .hush();
    }

    fn start_recording(&mut self, document: &Document) -> Result<Reel, AudioRefusal> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .start_recording(document)
    }

    fn stop_recording(&mut self) {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stop_recording();
    }

    fn end_recording(&mut self, husk: Husk) -> InputEnd {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .end_recording(husk)
    }

    fn start_performance(&mut self, document: &Document) -> Result<(), AudioRefusal> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .start_performance(document)
    }

    fn end_performance(&mut self, why: TakeEnd) -> Vec<PlayedMark> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .end_performance(why)
    }

    fn performed(&mut self) -> Vec<PlayedMark> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .performed()
    }

    fn start_notes(
        &mut self,
        document: &Document,
        track: TrackId,
        into: Option<ClipId>,
    ) -> Result<(), AudioRefusal> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .start_notes(document, track, into)
    }

    fn stop_notes(&mut self) {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stop_notes();
    }

    fn end_notes(&mut self, why: TakeEnd) -> Vec<Jot> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .end_notes(why)
    }

    fn noted(&mut self) -> Vec<Jot> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .noted()
    }

    fn noting_at(&self) -> Option<Beats> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .noting_at()
    }

    fn lost_keys(&self) -> u32 {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .hub()
            .lost()
    }

    fn playhead(&self, document: &Document) -> Option<Heard> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .playhead(document)
    }

    fn reductions(&self, document: &Document) -> Vec<Reduction> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .reductions(document)
    }

    fn long_sounds(&self) -> LongSounds {
        let audio = self.audio.lock().unwrap_or_else(PoisonError::into_inner);
        audio.long_trouble().clone()
    }

    fn launches(&self, document: &Document) -> Acknowledged {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .launches(document)
    }
}
