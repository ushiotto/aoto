//! 画面だけが受け取る型。アプリと画面は同じプロセスの中にいて、ソケットを渡らないので、CLI との版
//! ([`aoto_ipc::PROTOCOL_VERSION`]。`tests/protocol.rs`) には関わらない。ここでは、
//!
//! - 生成された型 (`apps/desktop/src/bindings`) のどれもが、「ソケットを渡る」か「画面だけ」のどちらかに
//!   分けてあること (分けていない型を足すと落ちる。黙って版の指紋から外れない)、
//! - 画面への断り (`Refusal`) が、CLI への応答の断り (`Failure`) と同じ名前の種類を持つこと、
//! - 通し番号が、桁を落とさない形で画面に届くこと
//!
//! を確かめる。型そのものが Rust と合っていることは、`scripts/check.sh types` と `tsc` が見る。

#![cfg(test)]

#[path = "../build/shape.rs"]
mod shape;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aoto_core::{FrameSpan, Session};
use aoto_ipc::{
    DocumentId, Failure, Numbers, Opened, PlayheadChange, Refusal, SampleOutline, View,
};

/// ソケットを渡る型から届かない、生成された型。版の指紋 (`tests/protocol.rs`) には入らない。
const WINDOW_ONLY: &[&str] = &[
    // 画面だけが受け取る型と、その中身。
    "View",
    "ExternalChange",
    "JobChange",
    "JobEnd",
    "PlayheadChange",
    "ProtectionChange",
    "RecordingChange",
    "SamplesChange",
    "SoundsSeen",
    "OnDisk",
    "FilesSeen",
    "OverdubChange",
    "MovingChange",
    "MovingTarget",
    "PerformanceChange",
    "PerformedTrack",
    "PerformedSpan",
    "PerformedNow",
    // 画面だけが、依頼に添えて送る型。
    "SendTurn",
    "AppSetting",
    "Sounding",
    "Project",
    "ProjectSummary",
    "TrackList",
    "TrackSummary",
    "MasterSummary",
    "ClipSummary",
    "PlacementSummary",
    "PlacedClipSummary",
    "AudioSummary",
    "EnvelopeSummary",
    "LineSummary",
    "ReadAnswer",
    "RefusedAdd",
    "RefusedKeys",
    "RefusedRoutes",
    "RefusedTargets",
    // 画面が読む値の表と、型の一覧 (型ではない)。
    "PARAMETERS",
    // Command の表 (型ではなく値。crates/aoto-cli/src/command_tables.rs)。
    "COMMANDS",
    // エンジンの答えの表 (型ではなく値。crates/aoto-harness/tests/engine_tables.rs)。
    "EQ_RESPONSE",
    "BENDS",
    "SONG_PLACES",
    "LATENCY_FRAMES",
    "SAMPLE_REGIONS",
    "CLIP_REGIONS",
    "SAMPLE_JOIN",
    "CHAIN_PARTS",
    "DEVICES",
    "RACK_LIMITS",
    "BOUNCE_LIMITS",
    "TABLE_CUT_LIMITS",
    "PAD_LIMITS",
    "IMPORT_LIMITS",
    "SCALES",
    "WARP_ROOMS",
    "SONG_CUTS",
    "MIN_PLACEMENT",
    "SONG_LIMIT",
    "CLIP_LIMIT",
    "WAVE_SHAPES",
    "OUTLINE_LIMIT",
    "WARP_JOIN",
    "WARP_TEMPOS",
    "QUANTIZE_GRIDS",
    "LFO_SWINGS",
    "MACRO_REACHES",
    "LIMITS",
    // コマンドが断られる理由の見本 (tests/refusals.rs)。
    "REFUSALS",
    "APP_REASONS",
    "index",
    // 形が、ソケットを渡る型の中にそのまま書き込まれている型 (`Request` の前提、`Device` の設定値)。
    // 変えると、書き込まれた先の型が変わるので、指紋も変わる。
    // (`Answer` には、表示と、あとの効き目が、そのまま並ぶ。)
    "ProjectView",
    "Aftermath",
    "Expected",
    "DeviceSettings",
    "SamplerSettings",
    "FmSettings",
    "WavetableSettings",
    "AnalogSettings",
    "PadSettings",
    "CompressorSettings",
    // (`Request` の `audio_set`・`sound_search`・`sound_play_set` の項目、`AudioStatus`・`Monitoring`・`PreviewSound` の状態。)
    "AudioChange",
    "SoundQuery",
    "AudioState",
    "MonitorState",
    "PreviewChange",
    "PreviewState",
    // まだ、どの JSON にも入っていない型 (テンポの地図)。JSON に入れるときは、ここから消える (届くようになる)。
    "TempoMap",
];

fn bindings_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/bindings")
}

#[test]
fn every_generated_type_either_crosses_the_socket_or_is_listed_as_window_only() {
    let all: BTreeSet<String> = std::fs::read_dir(bindings_dir())
        .expect("bindings")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ts"))
        .map(|path| {
            path.file_stem()
                .expect("name")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let read = |name: &str| std::fs::read_to_string(bindings_dir().join(name)).ok();
    let wire: BTreeSet<String> = shape::shape(read)
        .files
        .iter()
        .filter_map(|name| Some(name.strip_suffix(".ts")?.to_owned()))
        .collect();
    let window: BTreeSet<String> = WINDOW_ONLY.iter().map(|name| (*name).to_owned()).collect();
    let unclassified: Vec<&String> = all
        .iter()
        .filter(|name| !wire.contains(*name) && !window.contains(*name))
        .collect();
    assert!(
        unclassified.is_empty(),
        "生成された型 {unclassified:?} が、ソケットを渡るのか、画面だけが受け取るのか、決まっていません。\n\
         - CLI とアプリのあいだの JSON に入るなら、挨拶・封筒・応答 (build/shape.rs の ROOTS) から届くはずです。\
         届かないのは、途中の項目の型が、`ts(type)` で手書きになっているからです。\n\
         - 画面だけが受け取るなら、このファイルの WINDOW_ONLY に名前を足す。"
    );
    let both: Vec<&String> = window.intersection(&wire).collect();
    assert!(
        both.is_empty(),
        "{both:?} は WINDOW_ONLY に載っていますが、挨拶・封筒・応答から届きます (ソケットを渡る)。\
         WINDOW_ONLY から消してください。"
    );
    let gone: Vec<&String> = window.difference(&all).collect();
    assert!(
        gone.is_empty(),
        "{gone:?} は、もう生成されていません。WINDOW_ONLY から消してください。"
    );
}

/// どの `Failure` も見本に入れる。variant を足すとここがコンパイルできなくなるので、`failures` にも足す。
fn index(failure: &Failure) -> usize {
    match failure {
        Failure::LineTooLong { .. } => 0,
        Failure::BadRequest { .. } => 1,
        Failure::Timeout => 2,
        Failure::Busy => 3,
        Failure::Rejected { .. } => 4,
        Failure::Stale { .. } => 5,
        Failure::Conflict { .. } => 6,
        Failure::Locked { .. } => 7,
        Failure::ProtocolMismatch { .. } => 8,
        Failure::AlreadyDone { .. } => 9,
        Failure::OutcomeUnknown { .. } => 10,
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

fn failures() -> Vec<Failure> {
    let message = String::new;
    vec![
        Failure::LineTooLong { limit: 0 },
        Failure::BadRequest { message: message() },
        Failure::Timeout,
        Failure::Busy,
        Failure::Rejected {
            message: message(),
            why: None,
            app: None,
        },
        Failure::Stale { message: message() },
        Failure::Conflict {
            message: message(),
            found: Some(aoto_ipc::FileIdentity {
                bytes: 3,
                sha256: "ab".repeat(32),
            }),
        },
        Failure::Locked { message: message() },
        Failure::ProtocolMismatch {
            server: 0,
            client: None,
            server_made: None,
            client_made: None,
        },
        Failure::AlreadyDone {
            succeeded: false,
            failure: None,
            document: None,
            revision: None,
            sequence: None,
        },
        Failure::OutcomeUnknown { message: message() },
        Failure::NotDurable { message: message() },
        Failure::Audio {
            reason: aoto_ipc::AudioRefusalReason::UnknownDevice,
            message: message(),
        },
        Failure::Unsaved { message: message() },
        Failure::Quitting { message: message() },
        Failure::JobRunning {
            message: message(),
            app: None,
        },
        Failure::Cancelled {
            message: message(),
            app: None,
        },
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

/// 画面への断り (`Refusal`) の `kind` は、CLI への応答の `kind` と同じ名前 (画面と CLI が、同じ断りを同じ名前で見分ける)。
#[test]
fn a_refusal_names_its_kind_like_the_failure_it_came_from() {
    let failures = failures();
    let kinds: Vec<usize> = failures.iter().map(index).collect();
    assert_eq!(kinds, (0..=29).collect::<Vec<_>>());
    for failure in &failures {
        let json = serde_json::to_value(failure).expect("json");
        let refusal = serde_json::to_value(Refusal::from(failure)).expect("json");
        assert_eq!(refusal["kind"], json["kind"], "{failure:?}");
        assert_eq!(refusal["kind"], failure.kind(), "{failure:?}");
        assert_eq!(refusal["message"], failure.to_string(), "{failure:?}");
        // 保存の競合で見つかった版の指紋は、画面にも同じ形で届く (確かめたうえで置き換えるときに、依頼に書く)。
        assert_eq!(refusal.get("found"), json.get("found"), "{failure:?}");
    }
}

/// 画面に渡す通し番号は、JSON では 10 進の文字列。JavaScript の数は 2⁵³ を超えると 1 つずつ数えられないので、
/// 数として渡すと、大きい番号どうしが同じに見える。文字列なら `u64` の端まで 1 つも落とさない。
#[test]
fn the_sequence_number_reaches_the_window_as_exact_decimal_text() {
    let view = |sequence: u64| View {
        playhead: aoto_ipc::Playhead::AT_START,
        document: DocumentId::named(b""),
        sequence,
        project: Session::default().project().clone().into(),
        revision: 0.into(),
        runtime: Session::default().runtime().clone(),
        path: None,
        dirty: false,
        recovery: Vec::new(),
        recovery_bytes: 0,
        protection: aoto_ipc::Protection::Protected,
        recovered: None,
        not_reopened: None,
        audio: None,
        song_recording: None,
        song_recorded: None,
        note_recording: None,
        note_recorded: None,
        recording: None,
        take: None,
        takes: None,
        presets: None,
        sounds: None,
        keys: None,
        scan: None,
        read: None,
        export: None,
        saving: None,
        exported: None,
        bounced: None,
        sliced: None,
        table_cut: None,
        midi_listing: None,
        midi_placed: None,
        midi_written: None,
        assets: Vec::new(),
        asset_folder: None,
        samples: Vec::new(),
        sample_outline: None,
        table_outline: None,
        clip_tempo: None,
        clip_detail: None,
        line_detail: None,
        asset_help: None,
        left_behind: None,
        imported: None,
        imported_together: None,
        asset_report: None,
        refused_routes: Vec::new(),
        refused_keys: Vec::new(),
        reductions: Vec::new(),
        long_sounds: aoto_ipc::LongSounds::default(),
        aftermath: aoto_core::Aftermath::default(),
        refused_adds: Vec::new(),
        job: None,
        started: None,
        result_of: None,
    };
    let windowed = |view| Opened::default().show(Numbers::default().number(view));
    let moved = |sequence: serde_json::Value| {
        let change = PlayheadChange {
            document: DocumentId::named(b""),
            sequence: 7,
            playhead: aoto_ipc::Playhead::AT_START,
        };
        let mut json = serde_json::to_value(change).expect("json");
        json["sequence"] = sequence;
        json
    };
    for sequence in [0, 1, 9_007_199_254_740_992, 9_007_199_254_740_993, u64::MAX] {
        let json = serde_json::to_value(windowed(view(sequence))).expect("json");
        assert_eq!(json["sequence"], sequence.to_string());
        // 読むほうは、同じ書き方の番号を持つ、位置の知らせで確かめる (表示は、画面だけが読む)。
        let back: PlayheadChange =
            serde_json::from_value(moved(json["sequence"].clone())).expect("a change");
        assert_eq!(back.sequence, sequence);
    }
    // 同じ番号は、同じ文字列だけ (画面は文字列を比べる)。数や、別の書き方は読まない。
    for other in [
        serde_json::json!(7),
        serde_json::json!("07"),
        serde_json::json!("+7"),
        serde_json::json!("-1"),
        serde_json::json!("18446744073709551616"),
        serde_json::json!(""),
    ] {
        assert!(
            serde_json::from_value::<PlayheadChange>(moved(other.clone())).is_err(),
            "{other}"
        );
    }
}

/// 絵に入れる打音は、頭のほうから決まった数まで。残りは、数で言う。
#[test]
fn an_outline_says_how_many_onsets_it_leaves_out() {
    let limit = aoto_ipc::MAX_OUTLINE_ONSETS;
    let content = aoto_core::Identity::from_digest(1, [1; 32]);
    let asset = serde_json::from_value(serde_json::json!(1)).expect("an id");
    let onsets: Vec<u32> = (0..5_000).collect();
    for (found, left) in [(0, 0), (limit, 0), (limit + 1, 1), (5_000, 5_000 - limit)] {
        let whole = FrameSpan {
            start: 0,
            end: 5_000,
        };
        let outline = SampleOutline::new((asset, content), whole, Vec::new(), &onsets[..found]);
        assert_eq!(outline.onsets, onsets[..found.min(limit)]);
        assert_eq!(outline.onsets_left_out, left);
    }
    // 範囲を決めれば、数えるのも、その中だけ。
    for (start, end, first, count, left) in [
        (4_500, 5_000, 4_500, 500, 0),
        (100, 4_900, 100, limit, 4_800 - limit),
        (6_000, 7_000, 0, 0, 0),
    ] {
        let part = FrameSpan { start, end };
        let outline = SampleOutline::new((asset, content), part, Vec::new(), &onsets);
        assert_eq!(outline.onsets, onsets[first..first + count]);
        assert_eq!((outline.onsets_left_out, outline.span), (left, part));
    }
}

/// 端のすぐ手前の打音は、入りきらなかったものでも、範囲の外のものでも言う。端ちょうどの打音は、手前ではない。
#[test]
fn an_outline_names_the_last_hit_before_each_of_its_ends() {
    let content = aoto_core::Identity::from_digest(1, [1; 32]);
    let asset = serde_json::from_value(serde_json::json!(1)).expect("an id");
    let onsets: Vec<u32> = (1..=5_000).map(|hit| hit * 10).collect();
    for (start, end, before, last) in [
        (0, 60_000, None, Some(50_000)),
        (0, 10, None, None),
        (10, 11, None, Some(10)),
        (45_000, 49_995, Some(44_990), Some(49_990)),
        (45_001, 45_005, Some(45_000), Some(45_000)),
        (55_000, 60_000, Some(50_000), Some(50_000)),
    ] {
        let part = FrameSpan { start, end };
        let outline = SampleOutline::new((asset, content), part, Vec::new(), &onsets);
        let found = (outline.hit_before, outline.last_hit);
        assert_eq!(found, (before, last), "{part:?}");
    }
}
