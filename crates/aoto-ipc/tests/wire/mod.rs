//! 版の指紋 (`tests/protocol.rs`) と、型の仕分け (`tests/window.rs`) が、同じ 1 つを使う表。

/// ソケットを渡る型の根。ソケットを渡る JSON のうち、TypeScript の型があるもの: 依頼と、応答に入る表示、
/// 応答に添える再生位置 (`Answer::playhead`)、
/// 応答に並ぶ、前の起動が残した作業 (`Answer::recovery`)、守りの状態 (`Answer::protection`)、取り戻した結果 (`Answer::recovered`)、
/// 音声の依頼への答えと、その断りの種類。
pub const WIRE_ROOTS: [&str; 31] = [
    "SliceReport",
    "BounceReport",
    "ExportReport",
    "Request",
    "ProjectView",
    "Playhead",
    "Recoverable",
    "Protection",
    "RecoveredWork",
    "AudioReport",
    "AudioRefusalReason",
    "AssetState",
    "SampleState",
    "SampleOutline",
    "LineDetail",
    "LeftBehind",
    "AssetReport",
    "Imported",
    "ResultOf",
    "Job",
    "Recording",
    "SongRecording",
    "SongRecorded",
    "TakeResult",
    "TakeList",
    "PresetReport",
    "Aftermath",
    "SoundReport",
    "MidiListing",
    "MidiPlaced",
    "MidiWritten",
];
