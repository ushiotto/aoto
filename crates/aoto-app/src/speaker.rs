//! 音を鳴らす側 ([`Sound`]) の持ち手。文書を渡す道は [`Speaker::publish`] だけ: 録っている途中のノートを、必ず重ねてから渡す。
//!
//! 中身は、このモジュールの外から見えない。だから、重ねずに渡して、鳴っているノートを切る道は書けない。

use aoto_core::{Beats, ClipId, TakeEnd, TrackId};
use aoto_engine::jot::Jot;
use aoto_engine::marks::PlayedMark;
use aoto_ipc::{AudioRefusal, AudioReport, Heard, LongSounds, Reduction};
use aoto_recording::{Husk, Reel};

use crate::note_recording::NoteRecordings;
use crate::{Acknowledged, AudioAsk, Document, InputEnd, Play, Sound};

pub(crate) struct Speaker(Box<dyn Sound>);

impl Speaker {
    pub(crate) fn new(sound: impl Sound + 'static) -> Self {
        Self(Box::new(sound))
    }

    /// `notes` のうち、もう聞かせてよいものを `document` に重ねて、鳴らす ([`Sound::publish`])。
    pub(crate) fn publish(&mut self, document: &mut Document, notes: &mut NoteRecordings) {
        let dub = notes.dub(document, self.0.noting_at());
        document.dub_over(dub);
        self.0.publish(document);
    }
}

/// 文書を鳴らさせない頼みは、そのまま渡す。
macro_rules! pass_on {
    ($(fn $name:ident($($own:ident: $kind:ty),*) $(-> $back:ty)?;)*) => {
        impl Speaker {
            $(pub(crate) fn $name(&mut self $(, $own: $kind)*) $(-> $back)? {
                self.0.$name($($own),*)
            })*
        }
    };
}

pass_on! {
    fn audio(ask: AudioAsk<'_>, document: &Document) -> Result<AudioReport, AudioRefusal>;
    fn play(play: Play, over: bool, document: &Document) -> Result<AudioReport, AudioRefusal>;
    fn hush();
    fn start_recording(document: &Document) -> Result<Reel, AudioRefusal>;
    fn stop_recording();
    fn end_recording(husk: Husk) -> InputEnd;
    fn start_performance(document: &Document) -> Result<(), AudioRefusal>;
    fn end_performance(why: TakeEnd) -> Vec<PlayedMark>;
    fn performed() -> Vec<PlayedMark>;
    fn start_notes(document: &Document, track: TrackId, into: Option<ClipId>) -> Result<(), AudioRefusal>;
    fn stop_notes();
    fn end_notes(why: TakeEnd) -> Vec<Jot>;
    fn noted() -> Vec<Jot>;
}

/// 数を読むだけのもの。
impl Speaker {
    pub(crate) fn playhead(&self, document: &Document) -> Option<Heard> {
        self.0.playhead(document)
    }

    pub(crate) fn reductions(&self, document: &Document) -> Vec<Reduction> {
        self.0.reductions(document)
    }

    pub(crate) fn long_sounds(&self) -> LongSounds {
        self.0.long_sounds()
    }

    pub(crate) fn noting_at(&self) -> Option<Beats> {
        self.0.noting_at()
    }

    pub(crate) fn lost_keys(&self) -> u32 {
        self.0.lost_keys()
    }

    pub(crate) fn launches(&self, document: &Document) -> Acknowledged {
        self.0.launches(document)
    }
}
