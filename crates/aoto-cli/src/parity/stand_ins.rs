//! アプリの、音・仕事・書き出しを受け持つ側の代わり。

use super::*;

/// 音声デバイスを持つ側の代わり。設定を覚えるだけで、デバイスは開かない (アプリ本体のものは `apps/desktop/src-tauri`)。
/// 知っているデバイスは `AUDIO_DEVICES` の前の 2 つ、レートは 44.1 / 48 / 96 kHz、バッファは 64〜2048 フレーム、出力は 4 チャンネル。
#[derive(Default)]
pub(crate) struct FakeAudio {
    pub(crate) settings: AudioSettings,
    pub(crate) midi: MidiInputs,
    /// 設定を変えた・開き直した回数。
    pub(crate) serial: u32,
    pub(crate) listening: bool,
    pub(crate) preview: aoto_ipc::PreviewSettings,
}

impl aoto_app::Sound for FakeAudio {
    fn publish(&mut self, _document: &Document) {}

    fn audio(
        &mut self,
        ask: aoto_app::AudioAsk<'_>,
        _document: &Document,
    ) -> Result<aoto_ipc::AudioReport, aoto_ipc::AudioRefusal> {
        use aoto_ipc::AudioRefusalReason as Reason;
        let refuse = |reason: Reason, message: &str| {
            Err(aoto_ipc::AudioRefusal {
                reason,
                message: message.to_owned(),
            })
        };
        match ask {
            aoto_app::AudioAsk::Status
            | aoto_app::AudioAsk::Hush
            | aoto_app::AudioAsk::MeterReset
            | aoto_app::AudioAsk::Pad { .. }
            | aoto_app::AudioAsk::Devices
            | aoto_app::AudioAsk::Meters
            | aoto_app::AudioAsk::Midi(
                aoto_app::MidiAsk::Status
                | aoto_app::MidiAsk::Send(_)
                | aoto_app::MidiAsk::Learn { .. },
            ) => {}
            aoto_app::AudioAsk::Midi(aoto_app::MidiAsk::Set(inputs)) => {
                if let MidiInputs::Only(ids) = inputs {
                    if ids.iter().any(|id| !MIDI_PORTS[..2].contains(&id.as_str())) {
                        return refuse(Reason::UnknownMidiInput, "no such input");
                    }
                }
                self.midi = inputs.clone();
            }
            aoto_app::AudioAsk::Restart => self.serial += 1,
            aoto_app::AudioAsk::Listen { .. } => self.listening = true,
            aoto_app::AudioAsk::Quiet => self.listening = false,
            aoto_app::AudioAsk::Preview(change) => {
                self.preview = change.applied_to(self.preview);
            }
            aoto_app::AudioAsk::Set(change) => {
                let wanted = change.applied_to(&self.settings);
                if change.is_empty() {
                    return refuse(Reason::EmptyChange, "nothing to change");
                }
                match &wanted.device {
                    DeviceChoice::Id(id) if !AUDIO_DEVICES[..2].contains(&id.as_str()) => {
                        return refuse(Reason::UnknownDevice, "no such device");
                    }
                    DeviceChoice::Default | DeviceChoice::Id(_) => {}
                }
                match wanted.sample_rate {
                    RateChoice::Hz(hz) if ![44_100, 48_000, 96_000].contains(&hz) => {
                        return refuse(Reason::UnsupportedSampleRate, "unsupported sample rate");
                    }
                    RateChoice::Default | RateChoice::Hz(_) => {}
                }
                match wanted.buffer {
                    BufferChoice::Frames(frames) if !(64..=2048).contains(&frames) => {
                        return refuse(Reason::UnsupportedBuffer, "unsupported buffer size");
                    }
                    BufferChoice::Default | BufferChoice::Frames(_) => {}
                }
                if !wanted.pair.is_on(4) {
                    return refuse(Reason::UnsupportedPair, "no such pair");
                }
                self.settings = wanted;
                self.serial += 1;
            }
        }
        let device = |id: &str| aoto_ipc::AudioDevice {
            id: id.to_owned(),
            name: id.to_uppercase(),
            is_default: id == AUDIO_DEVICES[0],
            channels: 4,
            sample_rate: 48_000,
            sample_rates: vec![44_100, 48_000, 96_000],
            buffer_frames: Some(aoto_ipc::BufferRange { min: 64, max: 2048 }),
        };
        Ok(aoto_ipc::AudioReport {
            outcome: matches!(ask, aoto_app::AudioAsk::Set(_))
                .then_some(aoto_ipc::AudioOutcome::Applied),
            status: aoto_ipc::AudioStatus {
                serial: self.serial,
                state: aoto_ipc::AudioState::Stopped,
                settings: self.settings.clone(),
                stream: None,
                xruns: 0,
                retry: None,
                events: Vec::new(),
                warnings: Vec::new(),
                monitoring: aoto_ipc::Monitoring {
                    state: if self.listening {
                        aoto_ipc::MonitorState::Idle
                    } else {
                        aoto_ipc::MonitorState::Off
                    },
                    ..aoto_ipc::Monitoring::default()
                },
                preview: aoto_ipc::Preview {
                    settings: self.preview,
                    sound: None,
                },
            },
            audible: None,
            devices: matches!(ask, aoto_app::AudioAsk::Devices)
                .then(|| AUDIO_DEVICES[..2].iter().map(|id| device(id)).collect()),
            inputs: None,
            meters: matches!(ask, aoto_app::AudioAsk::Meters).then(aoto_ipc::Meters::default),
            midi: matches!(ask, aoto_app::AudioAsk::Midi(_)).then(|| aoto_ipc::MidiStatus {
                serial: 1,
                inputs: self.midi.clone(),
                ..aoto_ipc::MidiStatus::default()
            }),
        })
    }

    fn play(
        &mut self,
        play: aoto_app::Play,
        _over: bool,
        document: &Document,
    ) -> Result<aoto_ipc::AudioReport, aoto_ipc::AudioRefusal> {
        let mut report = self.audio(aoto_app::AudioAsk::Status, document)?;
        report.audible = Some(true);
        report.status.preview.sound = Some(aoto_ipc::PreviewSound {
            turn: 1,
            path: play.path().to_owned(),
            state: aoto_ipc::PreviewState::Reading,
            peak_db: None,
            samples_over_0db: 0,
            gaps: 0,
        });
        Ok(report)
    }
}

/// 起動中のアプリの代わり。アプリ本体 (`apps/desktop/src-tauri` の `serve_cli`) と同じつなぎ方で、
/// 届いた依頼を `App::execute` に渡す。ウィンドウも音声デバイスも持たない。
pub(crate) struct LiveApp {
    pub(crate) socket: PathBuf,
    pub(crate) app: Arc<Mutex<App>>,
    pub(crate) _server: aoto_ipc::Server,
}

/// 音声の依頼も受け、保存していない編集を `recovery` (フォルダ) に書き留めるアプリ。
pub(crate) fn recovering_app(recovery: &Path) -> App {
    let app = App::with_sound_and_recovery(Session::default(), FakeAudio::default(), Ok(recovery));
    assert_eq!(app.protection(), aoto_ipc::Protection::Protected);
    app
}

/// 仕事を、進めるスレッドに渡す。
pub(crate) struct Channel(pub(crate) std::sync::mpsc::Sender<aoto_app::Work>);

impl aoto_app::Worker for Channel {
    fn start(&mut self, work: aoto_app::Work) -> Result<(), String> {
        self.0.send(work).map_err(|error| error.to_string())
    }
}

/// 書き出しを、進めるスレッドに渡す。
pub(crate) struct Exports(pub(crate) std::sync::mpsc::Sender<aoto_app::Exporting>);

impl aoto_app::Exporter for Exports {
    fn start(&mut self, export: aoto_app::Exporting) -> Result<(), String> {
        self.0.send(export).map_err(|error| error.to_string())
    }
}

impl LiveApp {
    pub(crate) fn start(socket: PathBuf) -> Self {
        let app = App::with_sound(Session::default(), FakeAudio::default());
        Self::serving(socket, app)
    }

    pub(crate) fn serving(socket: PathBuf, app: App) -> Self {
        // 仕事を進めるスレッド (アプリ本体と同じ形)。比べる相手 (`direct`) は、依頼の中で続けて行う:
        // 書き出すものもディスクも同じなら、仕事にしたことは、CLI からは見えない。
        let (jobs, works) = std::sync::mpsc::channel();
        let (exports, orders) = std::sync::mpsc::channel();
        let app = app
            .with_worker(Channel(jobs))
            .with_exporter(Exports(exports));
        let live = Self::with_works(socket, app);
        std::thread::spawn({
            let app = Arc::downgrade(&live.app);
            move || {
                for order in orders {
                    let order: aoto_app::Exporting = order;
                    let done = order.run();
                    let Some(app) = app.upgrade() else { return };
                    let _ = app.lock().expect("lock").execute(done);
                }
            }
        });
        std::thread::spawn({
            let app = Arc::downgrade(&live.app);
            move || {
                for work in works {
                    let work: aoto_app::Work = work;
                    let finished = work.run();
                    let Some(app) = app.upgrade() else { return };
                    let _ = app.lock().expect("lock").execute(finished);
                }
            }
        });
        live
    }

    /// 仕事を進めるのは、呼び出し側 (止めておけば、仕事はいつまでも途中)。
    pub(crate) fn with_works(socket: PathBuf, app: App) -> Self {
        let app = Arc::new(Mutex::new(app));
        let server = aoto_ipc::serve(&socket, {
            let app = Arc::clone(&app);
            move |request| {
                let result = app.lock().expect("lock").execute(&request);
                aoto_app::response(&result)
            }
        })
        .expect("serve");
        Self {
            socket,
            app,
            _server: server,
        }
    }

    pub(crate) fn app(&self) -> MutexGuard<'_, App> {
        self.app.lock().expect("lock")
    }

    /// 待ち受けをやめて、同じ場所で始め直す (アプリの状態はそのまま。覚えていた依頼の `id` は、なくなる)。
    pub(crate) fn listening_again(self) -> Self {
        let Self {
            socket,
            app,
            _server: server,
        } = self;
        server.shutdown().expect("shutdown");
        let server = aoto_ipc::serve(&socket, {
            let app = Arc::clone(&app);
            move |request| {
                let result = app.lock().expect("lock").execute(&request);
                aoto_app::response(&result)
            }
        })
        .expect("serve");
        Self {
            socket,
            app,
            _server: server,
        }
    }
}
