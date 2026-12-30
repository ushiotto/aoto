//! アプリと CLI が交わす JSON の形と、その版 ([`aoto_ipc::PROTOCOL_VERSION`]) を結びつける。
//!
//! 形の指紋 (`tests/protocol.fingerprint`) は、ソケットを渡るものだけから作る: Rust から生成した TypeScript の型のうち、
//! 依頼 (`Request`) と、応答に入る表示 (`ProjectView`) から届く型すべて ([`wire_bindings`]) と、TypeScript にならない
//! 挨拶・封筒・`Response` / `Failure` の見本の JSON。版を上げずに形を変えると、ここで落ちる。
//!
//! 画面だけが受け取る型 (`View`、`ExternalChange`、`Refusal` など) は、ソケットを渡らないので、指紋に入れない
//! (変えても、CLI とアプリのあいだの版は上がらない)。そちらは `tests/window.rs` が見る。

#![cfg(test)]

mod wire;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aoto_core::{
    Automated, Command, GapReason, Host, MappingId, MidiMessage, MixParam, Session, SongPosition,
    TakeEnd, TakeGap, TakeSummary, TakeTurn,
};
use aoto_ipc::{
    default_socket_name, default_socket_path, Answer, AssetAnswer, AssetDepth, AssetFile,
    AssetReport, AssetState, AssetStatus, AudioChange, AudioDevice, AudioEvent, AudioEventKind,
    AudioFailure, AudioReport, AudioRetry, AudioSettings, AudioState, AudioStatus, AudioStream,
    BounceOrder, BounceReport, BounceWhat, BufferChoice, BufferRange, ChannelPair, DeviceChoice,
    DocumentId, EditCount, Envelope, Expected, ExportClip, ExportFormat, ExportOrder, ExportReport,
    ExportTail, ExportWhat, Failure, FileIdentity, Greeting, HandGrip, HandMove, Hello,
    ImportTarget, Job, JobId, JobKind, JobState, KnobLeftOut, KnobLeftOutReason, LeftAsset,
    LeftBehind, LeftSound, MidiExportOrder, MidiExtra, MidiFit, MidiInputs, MidiListing, MidiOrder,
    MidiPlaced, MidiPort, MidiPortState, MidiStatus, MidiTrack, MidiWhat, MidiWritten, PresetDone,
    PresetEntry, PresetHost, PresetMisfit, PresetReport, PresetSeen, PresetState, Preview,
    PreviewChange, PreviewMeter, PreviewSettings, PreviewSound, PreviewState, Protection,
    PunchedRange, QuarantinedAssets, RateChoice, RecordState, Recording, Recoverable,
    RecoveredPerformance, RecoveredWork, Request, Response, ResultOf, SampleState, SampleStatus,
    SeveralOrder, SliceBy, SliceCut, SliceOrder, SliceReport, SlotRef, SongRecorded, SongRecording,
    SoundCount, SoundCursor, SoundDepth, SoundEntry, SoundFolder, SoundFolderState, SoundIndex,
    SoundLeftOut, SoundOutline, SoundPage, SoundProblem, SoundQuery, SoundReport, SoundSeen,
    SoundShape, SoundSkip, SoundUse, Spread, StemReport, StemSilence, StemsReport, StoredTake,
    StoredTakeState, TakeFate, TakeList, TakeResult, UnreadableTake, PROTOCOL_VERSION,
};

use wire::WIRE_ROOTS;

const FINGERPRINT: &str = "tests/protocol.fingerprint";

/// どの `Failure` も見本に入れる。variant を足すとここがコンパイルできなくなるので、`failures` にも足す。
fn index(failure: &Failure) -> usize {
    match failure {
        Failure::LineTooLong { .. } => 0,
        Failure::BadRequest { .. } => 1,
        Failure::Timeout => 2,
        Failure::Busy => 3,
        Failure::Rejected { .. } => 4,
        Failure::Stale { .. } => 5,
        Failure::ProtocolMismatch { .. } => 6,
        Failure::AlreadyDone { .. } => 7,
        Failure::OutcomeUnknown { .. } => 8,
        Failure::Conflict { .. } => 9,
        Failure::Locked { .. } => 10,
        Failure::NotDurable { .. } => 11,
        Failure::Audio { .. } => 12,
        Failure::Unsaved { .. } => 13,
        Failure::Quitting { .. } => 14,
        Failure::JobRunning { .. } => 15,
        Failure::Cancelled { .. } => 16,
        Failure::NoSuchJob { .. } => 17,
        Failure::NotArmed { .. } => 18,
        Failure::AlreadyRecording { .. } => 19,
        Failure::NotRecording { .. } => 20,
        Failure::TakeInUse { .. } => 21,
        Failure::NoSuchTake { .. } => 22,
        Failure::Replaced { .. } => 23,
        Failure::NotAnswering { .. } => 24,
        Failure::SoundGone { .. } => 25,
        Failure::SoundChanged { .. } => 26,
        Failure::SoundNotDownloaded { .. } => 27,
        Failure::NothingToSlice { .. } => 28,
        Failure::TooManySlices { .. } => 29,
    }
}

fn job_id() -> JobId {
    "0000000000000001.0".parse().expect("a job id")
}

fn job(full: bool) -> Job {
    Job {
        id: job_id(),
        kind: JobKind::Import,
        state: JobState::Running,
        done_bytes: 0,
        total_bytes: full.then_some(0),
        found: full.then_some(0),
    }
}

fn identity() -> FileIdentity {
    FileIdentity {
        bytes: 0,
        sha256: "0".repeat(64),
    }
}

fn failures() -> Vec<Failure> {
    let message = String::new;
    vec![
        Failure::LineTooLong { limit: 0 },
        Failure::BadRequest { message: message() },
        Failure::Timeout,
        Failure::Busy,
        Failure::Rejected { message: message() },
        Failure::Stale { message: message() },
        Failure::ProtocolMismatch {
            server: 0,
            client: None,
        },
        Failure::AlreadyDone {
            succeeded: false,
            failure: None,
            document: None,
            revision: None,
            sequence: None,
        },
        Failure::AlreadyDone {
            succeeded: true,
            failure: Some(String::new()),
            document: Some(DocumentId::named(b"")),
            revision: Some(0.into()),
            sequence: Some(0),
        },
        Failure::OutcomeUnknown { message: message() },
        Failure::Conflict {
            message: message(),
            found: None,
        },
        Failure::Conflict {
            message: message(),
            found: Some(identity()),
        },
        Failure::Locked { message: message() },
        Failure::NotDurable { message: message() },
        Failure::Audio {
            reason: aoto_ipc::AudioRefusalReason::UnknownDevice,
            message: message(),
        },
        Failure::Unsaved { message: message() },
        Failure::Quitting { message: message() },
        Failure::JobRunning { message: message() },
        Failure::Cancelled { message: message() },
        Failure::NoSuchJob { message: message() },
        Failure::NotArmed { message: message() },
        Failure::AlreadyRecording { message: message() },
        Failure::NotRecording { message: message() },
        Failure::TakeInUse { message: message() },
        Failure::NoSuchTake { message: message() },
        Failure::Replaced { message: message() },
        Failure::NotAnswering { message: message() },
        Failure::SoundGone { message: message() },
        Failure::SoundChanged { message: message() },
        Failure::SoundNotDownloaded { message: message() },
        Failure::NothingToSlice { message: message() },
        Failure::TooManySlices { message: message() },
    ]
}

/// MIDI の入力の状態の見本 (メッセージの種類ごとに 1 つ)。
fn midi_status() -> MidiStatus {
    let (channel, key) = (0, 0);
    let messages = [
        None,
        Some(MidiMessage::NoteOn {
            channel,
            key,
            velocity: 1,
        }),
        Some(MidiMessage::NoteOff { channel, key }),
        Some(MidiMessage::Control {
            channel,
            controller: 0,
            value: 0,
        }),
        Some(MidiMessage::Bend { channel, value: 0 }),
    ];
    let port = |last| MidiPort {
        id: String::new(),
        name: String::new(),
        state: MidiPortState::Open,
        received: 0,
        last,
    };
    // ID は、読み取りでだけ作れる。
    let mapping: MappingId = serde_json::from_str("1").expect("id");
    MidiStatus {
        serial: 1,
        inputs: MidiInputs::All,
        ports: messages.map(port).into(),
        lost: 0,
        learning: Some(aoto_core::MappedTo::MasterVolume),
        waiting: vec![mapping],
        learns: 3,
        missed: 0,
        unavailable: Some(String::new()),
    }
}

/// 音声の依頼への答えの見本。`full` なら、入りうる項目をすべて入れる。
fn audio_report(full: bool) -> AudioReport {
    let status = AudioStatus {
        serial: 0,
        state: if full {
            AudioState::Running
        } else {
            AudioState::Failed {
                reason: AudioFailure::DeviceLost,
            }
        },
        // 入力の設定は、既定と違うときだけ出る。
        settings: AudioSettings {
            input: aoto_ipc::InputSettings {
                offset_frames: i32::from(full),
                ..aoto_ipc::InputSettings::default()
            },
            ..AudioSettings::default()
        },
        stream: full.then(|| AudioStream {
            device: String::new(),
            name: String::new(),
            follows_default: false,
            sample_rate: 0,
            channels: 0,
            pair: Some(ChannelPair::FIRST),
            buffer_frames: Some(0),
        }),
        xruns: 0,
        retry: full.then_some(AudioRetry {
            attempt: 0,
            attempts: 0,
        }),
        events: if full {
            vec![AudioEvent {
                serial: 0,
                kind: AudioEventKind::Started,
            }]
        } else {
            Vec::new()
        },
        warnings: if full {
            vec![aoto_ipc::AudioWarning::PreferencesReset]
        } else {
            Vec::new()
        },
        monitoring: aoto_ipc::Monitoring {
            state: if full {
                aoto_ipc::MonitorState::Failed {
                    refusal: aoto_ipc::AudioRefusal {
                        reason: aoto_ipc::AudioRefusalReason::InputLost,
                        message: String::new(),
                    },
                }
            } else {
                aoto_ipc::MonitorState::On
            },
            turn: 0,
            latency_ms: full.then_some(0),
            underruns: 0,
            overruns: 0,
        },
        preview: Preview {
            settings: PreviewSettings::default(),
            sound: full.then(|| PreviewSound {
                turn: 0,
                path: "a".into(),
                state: PreviewState::Failed {
                    refusal: aoto_ipc::Refusal {
                        kind: aoto_ipc::FailureKind::SoundGone,
                        message: String::new(),
                        found: None,
                    },
                },
                peak_db: Some(0.0),
                samples_over_0db: 0,
                gaps: 0,
            }),
        },
    };
    let device = AudioDevice {
        id: String::new(),
        name: String::new(),
        is_default: false,
        channels: 0,
        sample_rate: 0,
        sample_rates: vec![0],
        buffer_frames: Some(BufferRange { min: 0, max: 0 }),
    };
    AudioReport {
        outcome: full.then_some(aoto_ipc::AudioOutcome::Applied),
        audible: full.then_some(true),
        status,
        devices: full.then(|| vec![device]),
        inputs: full.then(|| {
            vec![aoto_ipc::InputDevice {
                id: String::new(),
                name: String::new(),
                is_default: false,
                channels: 0,
                sample_rate: 0,
            }]
        }),
        meters: full.then(|| {
            let meter = aoto_ipc::Meter::from_amplitude([1.0, 0.0], [1.0, 0.0], 0, 0);
            let track = aoto_core::Session::demo().project().tracks[0].id;
            aoto_ipc::Meters {
                tracks: vec![aoto_ipc::TrackMeter { id: track, meter }],
                master: meter,
                loudness: Some(aoto_ipc::LiveLoudness {
                    momentary_lufs: Some(0.0),
                    short_term_lufs: Some(0.0),
                    integrated_lufs: Some(0.0),
                    true_peak_db: Some(0.0),
                    missing_ms: 0,
                }),
                reductions: Vec::new(),
                input: Some(meter),
                preview: Some(PreviewMeter {
                    turn: 0,
                    seconds: 0.0,
                    peak_db: Some(0.0),
                    samples_over_0db: 0,
                    gaps: 0,
                }),
            }
        }),
        midi: full.then(midi_status),
    }
}

/// 音声ファイルの見本。`full` なら、入りうる項目をすべて入れる。
#[expect(clippy::too_many_lines, reason = "見本を並べた、データの表")]
fn asset_answer(full: bool) -> AssetAnswer {
    let mut session = Session::default();
    let source = Box::new(aoto_core::AssetSource {
        name: "a".to_owned(),
        content: aoto_core::Identity::from_digest(2, [0; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: 1,
    });
    session
        .dispatch(&Command::AssetAdd { source })
        .expect("asset");
    let asset = session.project().assets[0].id;
    let states = [
        AssetStatus::Ok,
        AssetStatus::Missing,
        AssetStatus::Changed,
        AssetStatus::Unreadable,
    ];
    let sampled = [
        SampleStatus::Loading,
        SampleStatus::Waiting,
        SampleStatus::Ready,
        SampleStatus::Missing,
        SampleStatus::Damaged,
        SampleStatus::Unreadable,
        SampleStatus::OverBudget,
        SampleStatus::NoMemory,
    ];
    let state = |checked| {
        move |state| AssetState {
            asset,
            file: String::new(),
            state,
            checked,
        }
    };
    let files = || {
        vec![AssetFile {
            file: String::new(),
            bytes: 0,
        }]
    };
    let left = || {
        vec![LeftAsset {
            file: String::new(),
            reason: String::new(),
        }]
    };
    let batch = QuarantinedAssets {
        folder: String::new(),
        at: String::new(),
        why: String::new(),
        files: files(),
        problem: Some(String::new()),
    };
    let (recording, take, takes) = recordings();
    AssetAnswer {
        song_recording: full.then_some(SongRecording {
            turn: 0,
            began: Some(0.0),
            clips: 0,
            knobs: 0,
            punch: Some(PunchedRange {
                start: 0.0,
                end: 0.0,
            }),
        }),
        song_recorded: full.then(|| {
            Box::new(SongRecorded {
                turn: 0,
                document: DocumentId::named(b""),
                end: TakeEnd::SongFull,
                from: Some(0.0),
                to: Some(0.0),
                placed: 0,
                from_copies: 0,
                left_out: 0,
                knobs: 0,
                knobs_left_out: vec![KnobLeftOut {
                    track: Host::Master,
                    target: Automated::TrackMix {
                        param: MixParam::Pan,
                    },
                    reason: KnobLeftOutReason::ClipLine,
                    message: String::new(),
                }],
                changed: false,
                revision: aoto_core::Revision::default(),
                problem: Some(String::new()),
            })
        }),
        recording: full.then_some(recording),
        take: full.then(|| Box::new(take)),
        takes: full.then(|| Box::new(takes)),
        presets: full.then(|| Box::new(presets())),
        sounds: full.then(|| Box::new(sounds())),
        scan: full.then(|| job(true)),
        read: full.then(|| job(true)),
        export: full.then(|| job(true)),
        bounced: full.then(|| {
            let demo = aoto_core::Session::demo();
            let (track, scene) = (demo.project().tracks[0].id, demo.project().scenes[0].id);
            Box::new(BounceReport {
                asset,
                track,
                scene: Some(scene),
                sample_rate: 1,
                frames: 1,
                peak_db: Some(0.5),
                samples_over_0db: 1,
                cut_off_db: Some(0.5),
                follow_left: true,
            })
        }),
        midi_listing: full.then(|| Box::new(midi_listing())),
        midi_placed: full.then(|| {
            Box::new(MidiPlaced {
                track: one(),
                scene: serde_json::from_str("1").expect("an id"),
                fit: MidiFit::default(),
                extras: vec![MidiExtra::Program],
            })
        }),
        midi_written: full.then(|| {
            Box::new(MidiWritten {
                tracks: 2,
                notes: 12,
                nested: 1,
                sounds: 1,
                envelopes: 3,
            })
        }),
        sliced: full.then(|| {
            let demo = aoto_core::Session::demo();
            let (track, scene) = (demo.project().tracks[0].id, demo.project().scenes[0].id);
            Box::new(SliceReport {
                track: Some(track),
                scene,
                start: 0,
                end: 2,
                cuts: vec![
                    SliceCut {
                        frame: 1,
                        note: Some(1),
                        fixed: true,
                    },
                    SliceCut {
                        frame: 1,
                        note: None,
                        fixed: false,
                    },
                ],
                doubled: true,
            })
        }),
        exported: full.then(|| {
            Box::new(ExportReport {
                frames: 1,
                seconds: 0.5,
                peak_db: Some(0.5),
                rms_db: None,
                samples_over_0db: 1,
                lufs: Some(0.5),
                loudness_range: None,
                true_peak_db: Some(0.5),
                cut_off_db: Some(0.5),
                samples: Vec::new(),
                gain_db: Some(0.5),
                short_lu: Some(0.5),
                stems: Some(StemsReport {
                    mix: String::new(),
                    files: vec![
                        stem(None),
                        stem(Some(StemSilence::Muted)),
                        stem(Some(StemSilence::Solo)),
                    ],
                    mastered: true,
                }),
            })
        }),
        assets: states
            .into_iter()
            .filter(|_| full)
            .map(state(AssetDepth::Length))
            .collect(),
        asset_folder: full.then(String::new),
        samples: sampled
            .into_iter()
            .filter(|_| full)
            .map(|state| SampleState {
                asset,
                state,
                bytes: 1,
                broken_samples: 1,
            })
            .collect(),
        clip_detail: full.then(|| {
            let project = Session::demo().project().clone();
            Box::new(project.tracks[0].clips[0].clone().expect("a clip"))
        }),
        line_detail: full.then(|| {
            Box::new(aoto_ipc::LineDetail {
                track: aoto_core::Host::Track(Session::demo().project().tracks[0].id),
                line: aoto_core::Envelope {
                    target: aoto_core::EnvelopeTarget::TrackMix {
                        param: aoto_core::MixParam::Pan,
                    },
                    points: std::sync::Arc::new(vec!["0:0.5".parse().expect("a point")]),
                },
            })
        }),
        sample_outline: full.then(|| {
            Box::new(aoto_ipc::SampleOutline {
                asset,
                content: aoto_core::Identity::from_digest(2, [0; 32]),
                span: aoto_core::FrameSpan { start: 0, end: 1 },
                points: vec![[-1, 1]],
                onsets: vec![0],
                onsets_left_out: 1,
            })
        }),
        asset_help: full.then(String::new),
        left_behind: full.then(|| LeftBehind {
            from: String::new(),
            files: left(),
        }),
        imported: full.then_some(aoto_ipc::Imported {
            asset,
            track: serde_json::from_value(serde_json::json!(1)).ok(),
            scene: serde_json::from_value(serde_json::json!(1)).ok(),
            pad: serde_json::from_value(serde_json::json!(1)).ok(),
            slices: Some(1),
        }),
        imported_together: full.then(|| {
            vec![aoto_ipc::Imported {
                asset,
                track: None,
                scene: None,
                pad: None,
                slices: None,
            }]
        }),
        asset_report: full.then(|| {
            Box::new(AssetReport {
                unused: files(),
                moved_to: Some(String::new()),
                restored: files(),
                verified: Some(states.map(state(AssetDepth::Content)).into()),
                removed: files(),
                left: left(),
                quarantine: vec![batch],
            })
        }),
        result_of: full.then(|| {
            Box::new(ResultOf {
                document: DocumentId::named(b""),
                path: Some(String::new()),
                revision: session.revision(),
            })
        }),
    }
}

/// プリセットの依頼の答えの見本。
fn presets() -> PresetReport {
    PresetReport {
        folder: String::new(),
        presets: Some(vec![PresetEntry {
            name: String::new(),
            seen: Some(PresetSeen(String::new())),
            state: PresetState::Newer,
            kind: Some(aoto_ipc::PresetKind::Device),
            devices: vec![aoto_core::DeviceKind::Gain],
            racks: 1,
            pads: 1,
            sound: Some(String::new()),
            sound_checked: Some(SoundDepth::Length),
            problem: Some(String::new()),
            misfits: vec![PresetMisfit {
                hosts: vec![PresetHost::Master],
                parts: vec![aoto_core::ChainPart::Audio],
                rack: true,
                reason: String::new(),
            }],
        }]),
        omitted: 1,
        done: Some(PresetDone::Deleted {
            name: String::new(),
            left_sounds: vec![LeftSound {
                file: String::new(),
                bytes: 0,
                state: SoundUse::Unknown,
            }],
        }),
    }
}

/// 音のフォルダの依頼の答えの見本。種類は、どれも入れる。
fn sounds() -> SoundReport {
    let skips = [
        SoundSkip::OtherAudio,
        SoundSkip::Link,
        SoundSkip::Hidden,
        SoundSkip::Package,
        SoundSkip::NotDownloaded,
        SoundSkip::OtherVolume,
        SoundSkip::Own,
        SoundSkip::BadName,
        SoundSkip::TooDeep,
        SoundSkip::Unreadable,
        SoundSkip::OverLimit,
        SoundSkip::CutShort,
    ];
    let states = [
        SoundFolderState::Unscanned,
        SoundFolderState::Scanned,
        SoundFolderState::Missing,
    ];
    let problems = [
        SoundProblem::Broken,
        SoundProblem::Unsupported,
        SoundProblem::OutOfRange,
        SoundProblem::Unreadable,
        SoundProblem::GaveUp,
    ];
    let folder = |state| SoundFolder {
        path: String::new(),
        state,
        problem: Some(String::new()),
        found: Some(SoundCount {
            sounds: 0,
            unusable: 0,
            gave_up: 0,
            left_out: skips.map(|why| SoundLeftOut { why, count: 1 }).into(),
            unreadable: vec![String::new()],
        }),
    };
    let entry = |problem| SoundEntry {
        path: String::new(),
        folder: String::new(),
        seen: SoundSeen(String::new()),
        bytes: 0,
        shape: Some(SoundShape {
            channels: 0,
            sample_rate: 0,
            frames: 0,
        }),
        problem: Some(problem),
        missing: true,
    };
    SoundReport {
        folders: states.map(folder).into(),
        index: SoundIndex::Ready { sounds: 0 },
        opened: Some(0),
        page: Some(SoundPage {
            sounds: problems.map(entry).into(),
            matched: 0,
            next: Some(SoundCursor(String::new())),
        }),
        outline: Some(SoundOutline {
            path: String::new(),
            seen: SoundSeen(String::new()),
            shape: SoundShape {
                channels: 0,
                sample_rate: 0,
                frames: 0,
            },
            points: vec![[0, 0]],
            not_kept: Some(String::new()),
        }),
    }
}

/// 録音のことの見本: 進んでいるもの、終わったもの、置いてあるもの。
fn recordings() -> (Recording, TakeResult, TakeList) {
    let summary = TakeSummary {
        end: TakeEnd::Asked,
        turns: 1,
        clip: Some(TakeTurn {
            number: 1,
            start: 0,
            frames: 1,
            beats: 1.0,
            complete: true,
        }),
        timed: true,
        slip_frames: Some(0),
        drifted: false,
        silent: false,
    };
    let gap = TakeGap {
        at: 0,
        frames: 1,
        why: GapReason::Overrun,
    };
    let recording = Recording {
        take: String::new(),
        state: RecordState::Opening,
        document: DocumentId::named(b""),
        track: serde_json::from_str("1").expect("id"),
        scene: serde_json::from_str("1").expect("id"),
        sample_rate: 0,
        channels: 1,
        frames: 0,
    };
    let result = TakeResult {
        take: String::new(),
        fate: TakeFate::Placed {
            clip: serde_json::from_str("1").expect("id"),
        },
        frames: 0,
        sample_rate: 0,
        summary: Some(summary),
        gaps: vec![gap],
        xruns: 1,
        trouble: Some(String::new()),
        silence: Some(String::new()),
        refusal: Some(aoto_ipc::AudioRefusal::precondition()),
    };
    let stored = StoredTake {
        take: String::new(),
        state: StoredTakeState::Recording,
        path: Some(String::new()),
        track_name: String::new(),
        scene_name: String::new(),
        started_ms: 0,
        sample_rate: 0,
        channels: 1,
        frames: 0,
        gaps: vec![gap],
        unexplained: false,
        summary: Some(summary),
        bytes: 0,
    };
    let takes = TakeList {
        takes: vec![stored],
        unreadable: vec![UnreadableTake {
            take: String::new(),
            problem: String::new(),
            bytes: 0,
        }],
        bytes: 0,
    };
    (recording, result, takes)
}

/// 応答と依頼の見本。中身は空のプロジェクト (デモの中身を変えても、形は変わらない)。
#[expect(clippy::too_many_lines, reason = "見本を並べた、データの表")]
fn samples() -> Vec<String> {
    let failures = failures();
    // どの variant も、少なくとも 1 つ。
    let mut kinds: Vec<usize> = failures.iter().map(index).collect();
    kinds.dedup();
    assert_eq!(kinds, (0..=29).collect::<Vec<_>>());
    // `Failure::kind` は、JSON の `kind` と同じ名前。
    for failure in &failures {
        let json = serde_json::to_value(failure).expect("json");
        assert_eq!(json["kind"], failure.kind(), "{failure:?}");
    }
    let recoverable = |path: Option<&str>, problem: Option<&str>| Recoverable {
        journal: DocumentId::named(b""),
        path: path.map(str::to_owned),
        current: false,
        bytes: 0,
        modified_ms: problem.is_none().then_some(0),
        edits: problem.is_none().then_some(match path {
            Some(_) => EditCount::AtLeast { count: 1 },
            None => EditCount::Unknown,
        }),
        problem: problem.map(str::to_owned),
    };
    let answer = |path: Option<&str>, audio: Option<AudioReport>| {
        Response::ok(Answer {
            playhead: aoto_ipc::Playhead::AT_START,
            reductions: Vec::new(),
            aftermath: aoto_core::Aftermath::default(),
            view: Session::default().view(),
            path: path.map(PathBuf::from),
            dirty: path.is_some(),
            document: DocumentId::named(b""),
            sequence: 0,
            // 開いているファイルがある答えには、前の起動が残した作業も並べる。
            recovery: path.map_or_else(Vec::new, |path| {
                vec![
                    recoverable(Some(path), None),
                    recoverable(None, None),
                    recoverable(None, Some("")),
                ]
            }),
            recovery_bytes: u64::from(path.is_some()),
            // 守りの状態は、どの答えにも出る。取り戻した文書の答えには、その結果も。
            protection: match path {
                Some(_) => Protection::Degraded {
                    reason: String::new(),
                },
                None => Protection::Protected,
            },
            recovered: path.map(|_| RecoveredWork {
                journal: DocumentId::named(b""),
                entries: 0,
                dropped_last_entry: false,
                performance: Some(RecoveredPerformance {
                    placed: 1,
                    knobs: 2,
                    knobs_left_out: 1,
                    problem: Some(String::new()),
                }),
            }),
            audio: audio.map(Box::new),
            job: path.map(|_| Box::new(job(path == Some("a.aoto")))),
            started: path.map(|_| job_id()),
            files: Box::new(asset_answer(path.is_some())),
        })
    };
    let unprotected = || {
        Response::ok(Answer {
            playhead: aoto_ipc::Playhead::AT_START,
            reductions: Vec::new(),
            aftermath: serde_json::from_value(serde_json::json!({
                "dropped_envelopes": [
                    { "clip": 1, "track": 2, "target": { "type": "track_mix", "param": "pan" } },
                ],
                "dropped_macro_targets": [
                    { "track": "master", "rack": 3, "macro": 4, "device": 5, "param": "gain_db" },
                ],
                "dropped_mappings": [{
                    "source": { "input": null, "channel": 1, "control": { "cc": 74 } },
                    "target": { "type": "macro", "track": "master", "macro": 4 },
                    "track": null,
                    "name": "M1",
                }],
                "stayed_targets": [
                    { "track": "master", "rack": 3, "chain": 6, "envelopes": 1, "lfo_targets": 2, "mappings": 3 },
                ],
            }))
            .expect("an aftermath"),
            view: Session::default().view(),
            path: None,
            dirty: false,
            document: DocumentId::named(b""),
            sequence: 0,
            recovery: Vec::new(),
            recovery_bytes: 0,
            protection: Protection::Off {
                reason: String::new(),
            },
            recovered: None,
            audio: None,
            job: Some(Box::new(job(false))),
            started: None,
            files: Box::default(),
        })
    };
    let expected = Expected::seen(DocumentId::named(b""), 0.into());
    let requests = [
        Request::Show,
        Request::Dispatch {
            command: Command::Undo,
            expected: Expected::NOTHING,
            gesture: None,
        },
        Request::Dispatch {
            command: Command::Undo,
            expected,
            gesture: Some(String::new()),
        },
        Request::Batch {
            commands: vec![Command::Undo],
            expected: Expected::NOTHING,
            gesture: None,
        },
        Request::Batch {
            commands: Vec::new(),
            expected,
            gesture: Some(String::new()),
        },
        Request::Touch {
            gesture: String::new(),
            grip: HandGrip::Held,
            commands: vec![Command::Undo],
            moves: vec![HandMove {
                command: 1,
                at: 0,
                value: 0.0.into(),
            }],
            expected: Expected::NOTHING,
        },
        Request::Touch {
            gesture: String::new(),
            grip: HandGrip::Released { at: 0 },
            commands: Vec::new(),
            moves: Vec::new(),
            expected,
        },
        Request::Touch {
            gesture: String::new(),
            grip: HandGrip::Loose,
            commands: Vec::new(),
            moves: Vec::new(),
            expected,
        },
        Request::New { expected },
        Request::Open {
            path: PathBuf::new(),
            expected,
        },
        Request::Save {
            path: None,
            overwrite: None,
            expected,
        },
        Request::Save {
            path: Some(PathBuf::new()),
            overwrite: Some(identity()),
            expected: Expected::NOTHING,
        },
        Request::Recover {
            journal: DocumentId::named(b""),
            force: false,
            expected,
        },
        Request::Recover {
            journal: DocumentId::named(b""),
            force: true,
            expected: Expected::NOTHING,
        },
        Request::RecoveryDiscard {
            journal: DocumentId::named(b""),
            expected,
        },
        Request::AssetImport {
            path: PathBuf::new(),
            into: None,
            seen: None,
            expected,
        },
        Request::AssetImport {
            path: PathBuf::new(),
            into: Some(ImportTarget::Slot {
                track: 0.into(),
                scene: 0.into(),
            }),
            seen: None,
            expected: Expected::NOTHING,
        },
        Request::AssetImport {
            path: PathBuf::new(),
            into: Some(ImportTarget::Sampler { track: 0.into() }),
            seen: None,
            expected: Expected::NOTHING,
        },
        Request::AssetImport {
            path: PathBuf::new(),
            into: Some(ImportTarget::NewAudioTrack { scene: 0.into() }),
            seen: None,
            expected: Expected::NOTHING,
        },
        Request::AssetImport {
            path: PathBuf::new(),
            into: Some(ImportTarget::Pad {
                track: 0.into(),
                pad: 0.into(),
            }),
            seen: None,
            expected: Expected::NOTHING,
        },
        Request::AssetImport {
            path: PathBuf::new(),
            into: Some(ImportTarget::NewPad {
                track: 0.into(),
                note: 0,
            }),
            seen: None,
            expected: Expected::NOTHING,
        },
        Request::AssetLocate {
            asset: 0.into(),
            path: PathBuf::new(),
            replace: false,
            expected: Expected::NOTHING,
        },
        Request::AssetLocate {
            asset: 0.into(),
            path: PathBuf::new(),
            replace: true,
            expected,
        },
        Request::AssetVerify,
        Request::AssetUnused,
        Request::SampleOutline {
            asset: 1.into(),
            part: Some(aoto_ipc::OutlinePart {
                start: 0,
                end: 1,
                points: 1,
            }),
        },
        Request::ClipDetail {
            track: 1.into(),
            scene: 1.into(),
        },
        Request::LineDetail {
            track: 1.into(),
            target: "track_mix/pan".parse().expect("a target"),
        },
        Request::AssetPurge { expected },
        Request::AssetRestore {
            folder: None,
            expected: Expected::NOTHING,
        },
        Request::AssetRestore {
            folder: Some(String::new()),
            expected,
        },
        Request::AssetCollect {
            folder: PathBuf::new(),
            expected,
        },
        Request::RecordStart {
            slot: SlotRef {
                track: 0.into(),
                scene: 0.into(),
            },
            expected: Expected::NOTHING,
        },
        Request::RecordStop {
            take: Some("0123456789abcdef.1".to_owned()),
            expected,
        },
        Request::SongRecordStart { expected },
        Request::SongRecordStop {
            turn: Some(0),
            expected,
        },
        Request::SongRecordCancel {
            turn: Some(0),
            expected,
        },
        Request::TakeStatus {
            take: String::new(),
        },
        Request::TakeList,
        Request::TakeRecover {
            take: String::new(),
            slot: SlotRef {
                track: 0.into(),
                scene: 0.into(),
            },
            expected,
        },
        Request::TakeDiscard {
            take: String::new(),
            expected: Expected::NOTHING,
        },
        Request::PresetList,
        Request::PresetSave {
            name: String::new(),
            track: 0.into(),
            device: None,
            rack: None,
            overwrite: None,
            expected: Expected::NOTHING,
        },
        Request::PresetSave {
            name: String::new(),
            track: 0.into(),
            device: Some(0.into()),
            rack: Some(0.into()),
            overwrite: Some(PresetSeen(String::new())),
            expected,
        },
        Request::PresetLoad {
            name: String::new(),
            track: 0.into(),
            position: None,
            replaces: None,
            expected: Expected::NOTHING,
            chain: None,
            replaces_rack: None,
        },
        Request::PresetLoad {
            name: String::new(),
            track: 0.into(),
            position: Some(0),
            replaces: Some(0.into()),
            expected,
            chain: None,
            replaces_rack: Some(0.into()),
        },
        Request::PresetRename {
            from: String::new(),
            seen: PresetSeen(String::new()),
            to: String::new(),
            expected,
        },
        Request::PresetDelete {
            name: String::new(),
            seen: PresetSeen(String::new()),
            expected,
        },
        Request::LibrarySet {
            folder: None,
            expected,
        },
        Request::AssetImport {
            path: PathBuf::new(),
            into: None,
            seen: Some(SoundSeen(String::new())),
            expected: Expected::NOTHING,
        },
        Request::SoundFolders,
        Request::SoundFolderAdd {
            path: PathBuf::new(),
            expected,
        },
        Request::SoundFolderRemove {
            path: PathBuf::new(),
            expected,
        },
        Request::SoundScan { expected },
        Request::SoundSearch {
            query: SoundQuery::default(),
            limit: None,
            after: None,
        },
        Request::SoundSearch {
            query: SoundQuery {
                words: "a".to_owned(),
                min_seconds: Some(0.5),
                max_seconds: Some(1.5),
                sample_rate: Some(0),
                channels: Some(0),
            },
            limit: Some(0),
            after: Some(SoundCursor(String::new())),
        },
        Request::SoundOutline {
            path: "a".into(),
            seen: SoundSeen(String::new()),
        },
        export(ExportWhat::Playing { bars: 0.5 }, ExportFormat::F32),
        export(
            ExportWhat::Launched {
                scene: Some(1.into()),
                clips: vec![ExportClip {
                    track: 1.into(),
                    scene: 1.into(),
                }],
                bars: 0.5,
            },
            ExportFormat::I24,
        ),
        export(
            ExportWhat::Song {
                from: Some(SongPosition::Beats(0.5)),
                to: Some(SongPosition::Beats(1.5)),
            },
            ExportFormat::I16,
        ),
        tailed(ExportTail::Seconds { seconds: 0.5 }),
        tailed(ExportTail::Silent { limit: 0.5 }),
        split(export(ExportWhat::SONG, ExportFormat::I16)),
        bounce(BounceWhat::Song, None),
        Request::MidiRead {
            path: PathBuf::from("a.mid"),
        },
        midi_export(MidiWhat::Song),
        midi_export(MidiWhat::Clip {
            track: aoto_core::Ref::Position(0),
            scene: aoto_core::ClipRef::from(1),
        }),
        several(None),
        several(Some(Spread::Slots {
            track: aoto_core::Ref::Position(0),
            scene: aoto_core::Ref::Position(0),
        })),
        several(Some(Spread::Pads {
            track: aoto_core::Ref::Position(0),
            note: 36,
        })),
        midi_import(None),
        midi_import(Some(10)),
        slice(SliceBy::Hits, false),
        slice(SliceBy::Grid { beats: 0.5 }, true),
        slice(SliceBy::At { frames: vec![1] }, false),
        bounce(
            BounceWhat::Clip {
                scene: 0.into(),
                turns: 1,
                settled: true,
            },
            Some(1),
        ),
        Request::SoundPlay {
            path: "a".into(),
            seen: None,
            over: false,
        },
        Request::SoundPlay {
            path: "a".into(),
            seen: Some(SoundSeen(String::new())),
            over: true,
        },
        Request::PadPlay {
            track: 0.into(),
            pad: 0.into(),
            velocity: 1,
            expected,
        },
        Request::ClipHear {
            track: 0.into(),
            scene: 0.into(),
            start: 0,
            end: 1,
            over: true,
            expected,
        },
        Request::SoundStop,
        Request::MeterReset,
        Request::SoundPlaySet {
            change: PreviewChange {
                level_db: Some(0),
                on_choosing: Some(false),
            },
        },
        Request::JobStatus { job: job_id() },
        Request::JobCancel { job: None },
        Request::JobCancel {
            job: Some(job_id()),
        },
        Request::Quit {
            discard: false,
            expected: Expected::NOTHING,
        },
        Request::Quit {
            discard: true,
            expected,
        },
        Request::AudioStatus,
        Request::AudioDevices,
        Request::Meters,
        Request::audio_set(AudioChange::default()),
        Request::audio_set(AudioChange {
            device: Some(DeviceChoice::Id(String::new())),
            sample_rate: Some(RateChoice::Hz(0)),
            buffer: Some(BufferChoice::Frames(0)),
            pair: Some(ChannelPair::FIRST),
            input: aoto_ipc::InputChange {
                device: Some(DeviceChoice::Default),
                channels: Some(aoto_ipc::InputChannels::FIRST),
                offset_frames: Some(0),
            },
        }),
        Request::audio_set(AudioChange {
            device: Some(DeviceChoice::Default),
            sample_rate: Some(RateChoice::Default),
            buffer: Some(BufferChoice::Default),
            pair: None,
            input: aoto_ipc::InputChange::default(),
        }),
        Request::audio_restart(),
        Request::MidiStatus,
        Request::midi_set(MidiInputs::All),
        Request::midi_set(MidiInputs::Only(vec![String::new()])),
        Request::midi_send(vec![0]),
        Request::MonitorListen {
            listening: true,
            turn: Some(0),
            expected: Expected::NOTHING,
        },
        Request::midi_learn(None),
        Request::midi_learn(Some(aoto_core::MapTargetRef::MasterVolume)),
    ];
    // 接続の最初の 1 行と、依頼を包む封筒。
    let frames = [
        serde_json::to_string(&Greeting::Hello(Hello::client(0))).expect("json"),
        r#"{"hello":{"protocol":0,"instance":"0000000000000001"}}"#.to_owned(),
        serde_json::to_string(&Envelope {
            id: None,
            retry: false,
            request: Request::Show,
        })
        .expect("json"),
        serde_json::to_string(&Envelope {
            id: Some("0".parse().expect("id")),
            retry: true,
            request: Request::Show,
        })
        .expect("json"),
    ];
    [
        answer(None, None),
        answer(Some("a.aoto"), None),
        unprotected(),
        answer(None, Some(audio_report(false))),
        answer(None, Some(audio_report(true))),
    ]
    .into_iter()
    .chain(failures.into_iter().map(Response::Error))
    .map(|response| serde_json::to_string(&response).expect("json"))
    .chain(
        requests
            .iter()
            .map(|request| serde_json::to_string(request).expect("json")),
    )
    .chain(frames)
    .collect()
}

/// 生成された型の置き場所。
fn bindings_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/bindings")
}

/// ソケットを渡る型の名前。[`WIRE_ROOTS`] と、そこから `import` をたどって届く型すべて (名前の順)。
fn wire_bindings() -> BTreeSet<String> {
    let dir = bindings_dir();
    let mut found = BTreeSet::new();
    let mut todo: Vec<String> = WIRE_ROOTS.iter().map(|name| (*name).to_owned()).collect();
    while let Some(name) = todo.pop() {
        if !found.insert(name.clone()) {
            continue;
        }
        let file = dir.join(format!("{name}.ts"));
        let text = std::fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        // 生成された型は、`import type { X } from "./X";` の形でだけ、ほかの型を読む。
        todo.extend(text.lines().filter_map(|line| {
            let (_, rest) = line.trim().split_once(" from \"./")?;
            Some(rest.strip_suffix("\";")?.to_owned())
        }));
    }
    found
}

/// ソケットを渡る型の、コメント以外の行 (説明を書き直しても、形は変わらない)。
fn bindings() -> Vec<String> {
    let dir = bindings_dir();
    let mut lines = Vec::new();
    for name in wire_bindings() {
        let file = format!("{name}.ts");
        let text = std::fs::read_to_string(dir.join(&file)).expect("read");
        lines.push(file);
        lines.extend(
            text.lines()
                .map(str::trim)
                .filter(|line| {
                    !(line.is_empty()
                        || line.starts_with("//")
                        || line.starts_with("/*")
                        || line.starts_with('*'))
                })
                .map(str::to_owned),
        );
    }
    lines
}

fn one() -> aoto_core::TrackId {
    serde_json::from_str("1").expect("an id")
}

fn midi_listing() -> MidiListing {
    use MidiExtra::{Controller, PitchBend, Pressure, Program};
    MidiListing {
        tracks: vec![MidiTrack {
            number: 1,
            name: String::new(),
            fit: MidiFit::default(),
            beats: 0.5,
            low: 1,
            high: 1,
            channels: vec![1],
            extras: vec![Controller, PitchBend, Program, Pressure],
        }],
        more: 1,
        tempo: Some(0.5),
        tempos: 1,
        meter: Some((1, 1)),
        meters: 1,
    }
}

fn midi_export(what: MidiWhat) -> Request {
    Request::MidiExport {
        order: MidiExportOrder {
            out: PathBuf::from("a.mid"),
            what,
        },
    }
}

fn several(into: Option<Spread>) -> Request {
    Request::AssetsImport {
        order: SeveralOrder {
            files: vec![PathBuf::from("a.wav")],
            into,
        },
        expected: Expected::NOTHING,
    }
}

fn midi_import(channel: Option<u8>) -> Request {
    Request::MidiImport {
        order: MidiOrder {
            path: PathBuf::from("a.mid"),
            from: 1,
            channel,
            track: aoto_core::Ref::Position(0),
            scene: aoto_core::Ref::Position(0),
        },
        expected: Expected::NOTHING,
    }
}

fn stem(silenced: Option<StemSilence>) -> StemReport {
    StemReport {
        file: String::new(),
        track: one(),
        group: silenced.map(|_| one()),
        silenced,
        peak_db: Some(0.5),
        rms_db: None,
        samples_over_0db: 1,
        lufs: Some(0.5),
        loudness_range: None,
        true_peak_db: Some(0.5),
        cut_off_db: silenced.map(|_| 0.5),
    }
}

fn split(mut request: Request) -> Request {
    if let Request::Export { order } = &mut request {
        order.stems = true;
        order.normalize = Some(0.5);
        order.lufs = Some(0.5);
        order.true_peak = Some(0.5);
        order.dither = true;
    }
    request
}

const fn bounce(what: BounceWhat, sample_rate: Option<u32>) -> Request {
    Request::Bounce {
        order: BounceOrder {
            track: aoto_core::Ref::Position(0),
            what,
            replace: true,
            sample_rate,
        },
        expected: Expected::NOTHING,
    }
}

const fn slice(by: SliceBy, dry_run: bool) -> Request {
    Request::ClipSlice {
        order: SliceOrder {
            track: aoto_core::Ref::Position(0),
            scene: aoto_core::Ref::Position(0),
            by,
            dry_run,
        },
        expected: Expected::NOTHING,
    }
}

fn tailed(tail: ExportTail) -> Request {
    let mut request = export(ExportWhat::SONG, ExportFormat::I16);
    if let Request::Export { order } = &mut request {
        order.tail = tail;
    }
    request
}

fn export(what: ExportWhat, format: ExportFormat) -> Request {
    Request::Export {
        order: ExportOrder {
            out: "a".into(),
            what,
            tail: ExportTail::NONE,
            click: true,
            seed: Some(1),
            sample_rate: 1,
            format,
            stems: false,
            normalize: None,
            lufs: None,
            true_peak: None,
            dither: false,
        },
    }
}

/// FNV-1a (64 ビット)。
fn fingerprint() -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for line in bindings().into_iter().chain(samples()) {
        for byte in line.bytes().chain(*b"\n") {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

fn record(version: u32, fingerprint: &str) -> String {
    format!("version {version}\nfingerprint {fingerprint}\n")
}

/// 記録と、いまの形を比べた結果。
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// 記録のとおり。
    Unchanged,
    /// 版は同じなのに、形が変わった。版を上げる。
    BumpTheVersion,
    /// 版が変わった (記録がまだない場合も)。記録を書き直す。
    RecordTheNewVersion,
}

/// `recorded` は記録のファイルの中身。`version` と `fingerprint` は、いまのもの。
fn compare(recorded: &str, version: u32, fingerprint: &str) -> Verdict {
    if recorded == record(version, fingerprint) {
        return Verdict::Unchanged;
    }
    let same_version = recorded
        .lines()
        .next()
        .is_some_and(|line| line == format!("version {version}"));
    if same_version {
        Verdict::BumpTheVersion
    } else {
        Verdict::RecordTheNewVersion
    }
}

#[test]
fn the_wire_shape_does_not_change_without_a_new_protocol_version() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FINGERPRINT);
    let recorded = std::fs::read_to_string(&path).unwrap_or_default();
    let now = record(PROTOCOL_VERSION, &fingerprint());
    match compare(&recorded, PROTOCOL_VERSION, &fingerprint()) {
        Verdict::Unchanged => {}
        Verdict::BumpTheVersion => panic!(
            "アプリと CLI が交わす JSON の形が変わりました。bump PROTOCOL_VERSION:\n\
             1. crates/aoto-ipc/src/lib.rs の PROTOCOL_VERSION を 1 上げる \
             (古い CLI と新しいアプリが、互いを見つけられなくなります。上げないと、\
             依頼が実行されたあとで応答が読めずに失敗します)\n\
             2. scripts/update-protocol.sh を実行し、{FINGERPRINT} をコミットする\n\
             (apps/desktop/src/bindings が古いだけなら、先に scripts/gen-types.sh)\n\
             指紋に入るのは、ソケットを渡る型だけ (Request と ProjectView から届く型)。\
             画面だけが受け取る型を変えたのなら、版は上げない: tests/window.rs\n\
             記録:\n{recorded}いま:\n{now}"
        ),
        Verdict::RecordTheNewVersion => {
            if std::env::var_os("AOTO_UPDATE_PROTOCOL").is_some() {
                std::fs::write(&path, &now).expect("write");
                return;
            }
            panic!(
                "PROTOCOL_VERSION を変えたら、scripts/update-protocol.sh を実行して \
                 {FINGERPRINT} をコミットしてください。\n記録:\n{recorded}いま:\n{now}"
            );
        }
    }
}

/// 上の検査の 3 つの分かれ道。レビュー (#84): 「同じ版のまま形が変わった」の道は、どのテストも通っていなかった
/// (版を戻す変異は、記録の書き直しを求める道で落ちる)。
#[test]
fn a_changed_shape_under_the_same_version_asks_for_a_bump_and_a_new_version_asks_for_a_new_record()
{
    let recorded = record(7, "00000000000000aa");
    assert_eq!(
        compare(&recorded, 7, "00000000000000aa"),
        Verdict::Unchanged
    );
    // 形だけが変わった: 記録を書き直させない。版を上げさせる。
    assert_eq!(
        compare(&recorded, 7, "00000000000000bb"),
        Verdict::BumpTheVersion
    );
    // 版を上げた (形が同じでも違っても)・下げた・記録がない・記録が壊れている: 記録を書き直す。
    for (recorded, version) in [
        (recorded.as_str(), 8),
        (recorded.as_str(), 6),
        ("", 7),
        ("fingerprint 00000000000000aa\n", 7),
        ("version 70\nfingerprint 00000000000000aa\n", 7),
    ] {
        for fingerprint in ["00000000000000aa", "00000000000000bb"] {
            assert_eq!(
                compare(recorded, version, fingerprint),
                Verdict::RecordTheNewVersion,
                "{recorded:?} {version}"
            );
        }
    }
    // いまの記録は、いまの版のもの (形を変えたら、上のテストが「版を上げる」で落ちる)。
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FINGERPRINT);
    let recorded = std::fs::read_to_string(path).expect("the fingerprint file");
    assert_ne!(
        compare(&recorded, PROTOCOL_VERSION, "a shape that is not this one"),
        Verdict::RecordTheNewVersion,
        "記録が、いまの版のものではありません: scripts/update-protocol.sh"
    );
}

#[test]
fn the_default_socket_name_changes_with_the_protocol_version() {
    assert_eq!(
        default_socket_path()
            .file_name()
            .and_then(|name| name.to_str()),
        Some(default_socket_name(PROTOCOL_VERSION).as_str())
    );
    // 版 1 (PROTOCOL_VERSION ができる前) のアプリと CLI は `aoto.sock` を使う。
    let mut names = vec!["aoto.sock".to_owned()];
    names.extend(
        (PROTOCOL_VERSION.saturating_sub(2)..=PROTOCOL_VERSION + 2).map(default_socket_name),
    );
    let distinct: std::collections::BTreeSet<&String> = names.iter().collect();
    assert_eq!(distinct.len(), names.len(), "{names:?}");
}
