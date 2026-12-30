//! 設定の依頼に答える。設定ファイルに書くものも、ここで覚える。

use aoto_app::{AudioAsk, Document};
use aoto_engine::live::LiveDeed;
use aoto_ipc::{
    AudioDevice, AudioEventKind, AudioOutcome, AudioRefusal, AudioRefusalReason, AudioReport,
    AudioSettings, AudioState, InputChange, MidiInputs,
};

use crate::audio_input;
use crate::preferences::{Preferences, Settings};

use super::resolve::{refusal, resolve, Fit};
use super::{Controller, Recovery};

impl Controller {
    /// 音声の依頼を実行する。
    ///
    /// # Errors
    ///
    /// 断るとき ([`AudioRefusal`])。何も変えない: 設定も、設定ファイルも、状態も、状態の番号も、開き直しの予定も。
    pub fn request(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let mut devices = None;
        let mut inputs = None;
        let mut meters = None;
        let mut outcome = None;
        match ask {
            // MIDI の依頼を実行するのは [`Port`]。ここでは、答えに添える音声の状態だけ。
            AudioAsk::Status | AudioAsk::Midi(_) => {}
            AudioAsk::Devices => {
                devices = Some(self.list()?);
                inputs = Some(audio_input::list(&mut *self.backend)?);
            }
            AudioAsk::Meters => meters = Some(self.meters(document)?),
            AudioAsk::Set(change) => {
                if change.is_empty() {
                    return Err(refusal(
                        AudioRefusalReason::EmptyChange,
                        "audio-set needs something to change: --device, --sample-rate, \
                         --buffer, --channels, --input, --input-channels or --record-offset"
                            .to_owned(),
                    ));
                }
                let wanted = change.applied_to(&self.settings);
                self.check_input(&change.input, &wanted)?;
                let only_the_input = wanted
                    == AudioSettings {
                        input: wanted.input.clone(),
                        ..self.settings.clone()
                    };
                outcome = Some(if wanted == self.settings {
                    AudioOutcome::Applied
                } else if only_the_input {
                    // 出力の流れには触らない。録音している最中でも、効くのは次の録音から。
                    self.adopt(wanted);
                    self.note(AudioEventKind::Reconfigured);
                    AudioOutcome::Applied
                } else {
                    self.reconfigure(wanted, document)?
                });
            }
            AudioAsk::Listen { turn } => self.listen(turn, document)?,
            AudioAsk::Quiet => {
                self.consents.withdraw();
                self.tend_input(document);
            }
            AudioAsk::Hush => self.hush(),
            AudioAsk::MeterReset => {
                // 頼まれる前に鳴った音は、数えない。
                self.take_loudness();
                self.loud.restart();
            }
            AudioAsk::Pad {
                track,
                pad,
                velocity,
            } => {
                if self.live.is_none() {
                    return Err(refusal(
                        AudioRefusalReason::NotPlaying,
                        "the audio output is not running, so the pad cannot be heard: see \
                         audio-status, then audio-restart"
                            .to_owned(),
                    ));
                }
                let hit = LiveDeed::Pad {
                    track,
                    pad,
                    velocity,
                };
                self.hub.send(None, hit);
            }
            AudioAsk::Preview(change) => {
                let before = self.previews.settings();
                let (previews, booth) = self.previews();
                let changed = previews.set(booth, change)?;
                if self.previews.settings() != before {
                    self.unsave();
                }
                if changed {
                    self.touch();
                }
            }
            AudioAsk::Restart => {
                self.launched = true;
                self.restart(document, AudioEventKind::Restarted);
            }
        }
        Ok(AudioReport {
            outcome,
            audible: None,
            status: self.status(),
            devices,
            inputs,
            meters,
            midi: None,
        })
    }

    /// 変える入力の設定を、いまのデバイスに照らす。
    fn check_input(
        &mut self,
        change: &InputChange,
        wanted: &AudioSettings,
    ) -> Result<(), AudioRefusal> {
        if change.device.is_some() || change.channels.is_some() {
            let devices = audio_input::list(&mut *self.backend)?;
            audio_input::resolve(&wanted.input, &devices)?;
        }
        audio_input::check_offset(&wanted.input)
    }

    /// いまの出力デバイスの一覧。
    pub(super) fn list(&mut self) -> Result<Vec<AudioDevice>, AudioRefusal> {
        self.backend.devices().map_err(|detail| {
            refusal(
                AudioRefusalReason::DevicesUnavailable,
                format!("cannot list the output devices: {detail}"),
            )
        })
    }

    /// 設定を `wanted` に替える。
    ///
    /// # Errors
    ///
    /// 検査を通らないとき、流れが動いていなくて、開けなかったとき。どちらも、何にも触っていない。
    fn reconfigure(
        &mut self,
        wanted: AudioSettings,
        document: &Document,
    ) -> Result<AudioOutcome, AudioRefusal> {
        let devices = self.list()?;
        let resolved = resolve(&wanted, &devices, Fit::Exact)?;
        if !self.launched {
            // まだ始めていない: 設定を覚えるだけ。始めたときに、この設定で開く。
            self.adopt(wanted);
            self.note(AudioEventKind::Reconfigured);
            return Ok(AudioOutcome::Applied);
        }
        let only_the_pair = wanted
            == AudioSettings {
                pair: wanted.pair,
                input: wanted.input.clone(),
                ..self.settings.clone()
            };
        if let Some(live) = &mut self.live {
            // 替わるのが、左右を出す組だけなら、開き直さない: 流れは動いたままで、開き直しの勘定も変わらない。
            // デバイスやそのレートが、開いたときと違っていれば (まだ刻みが読んでいない)、ふつうに開き直す。
            if only_the_pair && live.resolved.config == resolved.config {
                live.wire.link.route(resolved.pair.unwrap_or_default());
                live.resolved = resolved;
                self.adopt(wanted);
                self.note(AudioEventKind::Reconfigured);
                return Ok(AudioOutcome::Applied);
            }
        }
        let Some(previous) = self.live.as_ref().map(|live| live.resolved.clone()) else {
            // 流れは動いていない (立て直しの最中か、やめたあと)。開けなければ、何も変えずに断る: 止めた流れが無いので、
            // 状態も、開き直しの予定も、そのまま。
            return match self.open(&resolved, document) {
                Ok(()) => Ok(self.applied(wanted)),
                Err(error) => Err(refusal(
                    AudioRefusalReason::OpenFailed,
                    format!(
                        "the device did not open with these settings ({}): nothing was changed",
                        error.detail
                    ),
                )),
            };
        };
        self.close();
        match self.open(&resolved, document) {
            Ok(()) => Ok(self.applied(wanted)),
            Err(error) => {
                // 検査は通ったのに、開けなかった。流れは、もう止めてある: 前の設定で開き直す (設定は変えない)。
                crate::report(format_args!(
                    "the device did not open with the new settings ({}): keeping the previous ones",
                    error.detail
                ));
                if self.open(&previous, document).is_ok() {
                    self.settled();
                    self.note(AudioEventKind::Reverted);
                } else {
                    self.note(AudioEventKind::Reverted);
                    self.failed(error.failure);
                }
                Ok(AudioOutcome::Reverted)
            }
        }
    }

    /// `wanted` の流れが開いた: 設定を替え、開き直しの回数を数え直す (回数は、設定ごと)。
    fn applied(&mut self, wanted: AudioSettings) -> AudioOutcome {
        self.state = AudioState::Running;
        self.follow_device_rate = None;
        self.recovery = Recovery::default();
        self.settled();
        self.adopt(wanted);
        self.note(AudioEventKind::Reconfigured);
        AudioOutcome::Applied
    }

    /// 設定を替える。設定ファイルに書くのは、あとで、`App` の錠の外 ([`take_unsaved`](Self::take_unsaved))。
    fn adopt(&mut self, wanted: AudioSettings) {
        self.settings = wanted;
        self.unsave();
    }

    /// いまの設定を、設定ファイルに書くものにする。
    fn unsave(&mut self) {
        self.unsaved = Some(Settings {
            audio: self.settings.clone(),
            midi: self.midi.clone(),
            preview: self.previews.settings(),
        });
    }

    /// 使う MIDI の入力が替わった。音声の設定と同じように、あとで設定ファイルに書く。
    pub(super) fn remember_midi(&mut self, inputs: &MidiInputs) {
        if self.midi != *inputs {
            self.midi = inputs.clone();
            self.unsave();
        }
    }

    /// まだ設定ファイルに書いていない設定と、書く先。無ければ `None`。受け取った側が書いて、結果を
    /// [`saved`](Self::saved) に渡す (書くあいだ、この錠も `App` の錠も持たない)。
    pub fn take_unsaved(&mut self) -> Option<(Preferences, Settings)> {
        let settings = self.unsaved.take()?;
        Some((self.preferences.clone(), settings))
    }

    /// 設定ファイルに書いた結果。書けたら、設定ファイルについての注意を消す。書けなくても、設定は (アプリを終えるまで)
    /// 効く: 注意に残して、知らせる。
    pub fn saved(&mut self, result: &std::io::Result<()>) {
        match result {
            Ok(()) => {
                if self.preferences_reset || self.preferences_not_saved {
                    self.preferences_reset = false;
                    self.preferences_not_saved = false;
                    self.touch();
                }
            }
            Err(error) => {
                crate::report(format_args!("could not save the preferences: {error}"));
                self.preferences_not_saved = true;
                self.note(AudioEventKind::PreferencesNotSaved);
            }
        }
    }
}
