//! アプリが依頼を断った理由のうち、コマンドの理由 ([`aoto_core::CommandError`]) ではないもの: ファイル、書き出し、バウンス、プリセットなど。
//!
//! 画面は、このデータから日本語の文を作る (`apps/desktop/src/logic/refusals/app.ts`)。CLI が出す英語の文は、断ったところの
//! エラーが書いたもの ([`crate::Failure::Rejected`] の `message`) で、ここには無い。
//!
//! 載せるのは、画面を使っていて出会うものだけ。どれを載せるかは、`aoto-app/src/reasons.rs` が、すべてのエラーについて選ぶ。

use aoto_core::ClipParam;
use serde::{Deserialize, Serialize};

use crate::{AudioRefusalReason, JobKind, KeyFault, KeyFixed, KeyHolder, SampleStatus};

/// ディスクが断った理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum DiskRefusal {
    /// アクセス権がない。
    Forbidden,
    /// macOS が断った: プライバシーの設定か、ロックされたファイル。
    NotAllowed,
    /// 空きがない。
    Full,
    /// ファイルか、そのボリュームがない。
    Gone,
    /// 書き込めないボリューム。
    ReadOnly,
    /// 頼んでも、返ってこない。
    NotAnswering,
    Other,
}

impl std::fmt::Display for DiskRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Forbidden => "no permission",
            Self::NotAllowed => "macOS refused it",
            Self::Full => "no storage space",
            Self::Gone => "the folder or its drive is not there",
            Self::ReadOnly => "the drive is read-only",
            Self::NotAnswering => "the drive does not answer",
            Self::Other => "the disk failed",
        })
    }
}

impl From<&std::io::Error> for DiskRefusal {
    fn from(error: &std::io::Error) -> Self {
        use std::io::ErrorKind;
        /// `EPERM`。`ErrorKind` は、`EACCES` と分けない。
        const NOT_PERMITTED: i32 = 1;
        if error.raw_os_error() == Some(NOT_PERMITTED) {
            return Self::NotAllowed;
        }
        match error.kind() {
            ErrorKind::PermissionDenied => Self::Forbidden,
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::Full,
            ErrorKind::NotFound => Self::Gone,
            ErrorKind::ReadOnlyFilesystem => Self::ReadOnly,
            _ => Self::Other,
        }
    }
}

/// プリセットを、そこに当てられない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PresetPlace {
    NoInstrumentHere,
    NeedsInstrument,
    InstrumentIsFixed,
    OtherPart,
    WholeRack,
    NotARack,
}

/// 頼まれた仕事が、終わる前に要らなくなった理由。どれも、何も変わっていない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    ProjectReplaced,
    ProjectMoved,
    ProjectEdited,
    AssetChanged,
    SlotLost,
    TrackLost,
    SamplerChanged,
    SourceEdited,
    SceneLost,
    PadLost,
    PadTaken,
    TracksFull,
    ChainChanged,
    Quitting,
}

/// 断りの理由。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum AppReason {
    // ---- ファイル ----
    Disk {
        path: String,
        why: DiskRefusal,
    },
    /// 同じ場所への前の保存が、まだ済んでいない。
    SaveRunning {
        path: String,
    },
    /// 仕事は 1 度に 1 つで、`kind` が、`places` を読み書きしている。種類は [`crate::Failure::JobRunning`]。
    JobRunning {
        kind: JobKind,
        places: Vec<String>,
    },
    /// 返ってこない保存が、`count` 個残っている。
    SavesStuck {
        count: usize,
    },
    /// 書く先か、開くファイルのディスクが答えないので、始めていない。
    PlaceNotAnswering {
        path: String,
    },
    /// 別の場所に書けたが、そのあいだに足された音は、そこにない。文書は、前の場所のまま。
    SavedWithoutNewSounds {
        path: String,
    },
    /// 取り戻そうとした作業のプロジェクトファイルを、見られない。見ずに取り戻すなら、`force` を付けて頼み直す。
    ProjectNotRead {
        path: String,
        why: DiskRefusal,
    },
    NotAFile {
        path: String,
    },
    UnsupportedSound {
        path: String,
    },
    BrokenSound {
        path: String,
    },
    /// 長さ・チャンネル数・レートが、範囲の外。
    SoundOutOfRange {
        path: String,
    },
    LargeFile {
        path: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        most: u64,
    },
    /// まとめて取り込むファイルの中に、取り込めないものがある。`first` は、その 1 つめの理由。
    SeveralRefused {
        of: usize,
        refused: usize,
        first: Option<Box<AppReason>>,
    },
    NewerProject {
        path: String,
    },
    NotAProject {
        path: String,
    },
    /// 保存先が、aoto が片付けるフォルダの中。
    ManagedPlace {
        path: String,
    },
    /// 書く先に、aoto が作っていないものがある。
    ForeignFile {
        path: String,
    },

    // ---- 書き出し ----
    OverProject,
    NoRoom {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        needed: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        free: u64,
    },
    ChangedMeanwhile {
        path: String,
    },
    FileBusy {
        path: String,
    },
    FolderExists {
        path: String,
    },
    StemsNeedFolder,
    /// 1 つの WAV に入らない長さ (秒)。
    LongExport {
        seconds: f64,
        most: f64,
    },
    EmptyRange,
    /// 少しずつ読む音のテンポを聞いているあいだに、読めなくなった。
    SoundNotHeard {
        name: String,
        why: SampleStatus,
    },
    /// 上限に入らず、鳴らしながら読んでいた音を、途中で読めなくなった。何も書いていない。
    SoundNotRead {
        name: String,
        why: SampleStatus,
    },

    // ---- MIDI ファイル ----
    UnreadableMidi {
        path: String,
    },
    /// MIDI ファイルに、曲に許さないテンポが `count` 個ある。はじめのものは、ファイルの `beat` 拍めの `bpm`。
    MidiTempoOutside {
        beat: f64,
        bpm: f64,
        count: usize,
    },
    /// MIDI ファイルのテンポの変化 `found` 個と、曲に残るもの `others` 個で、上限を超える。
    TooManyMidiTempos {
        found: usize,
        others: usize,
    },
    /// MIDI ファイルが長すぎて、テンポの変化を置けない。
    LongMidiTempos,
    TooManyMidiNotes {
        found: usize,
    },
    NoNoteToWrite,
    LongMidi,
    LongRest,

    // ---- バウンス ----
    SilentBounce,
    LongBounce {
        turns: u16,
        beats: f64,
    },
    /// 使っている音が読めない。`names` は、その名前。
    UnreadSounds {
        names: String,
    },
    /// 置き換えるトラックを、コンプレッサーが鍵にしている。
    IsKey,
    LongLine {
        points: usize,
    },
    NoMemory,
    NoScene,

    // ---- スライス ----
    NoHits,
    /// 切ったものに、置き場のない設定がある。
    FadesInTheWay {
        param: ClipParam,
    },
    ShortLoop,
    LongSound,
    NotLoaded,
    /// 鳴らしながら少しずつ読む音 (`streamed`) は、パッドにできない。
    StreamedSound,

    // ---- 音から切った表 ----
    SilentCut,
    /// 範囲が、1 周期より短い (フレーム)。
    ShortCut {
        frames: usize,
        needed: usize,
    },

    // ---- プリセット ----
    PresetTaken {
        name: String,
    },
    BadPresetName,
    PresetMisfit {
        name: String,
        why: PresetPlace,
    },
    NewerPreset {
        name: String,
    },
    BrokenPreset {
        name: String,
    },
    PresetNotAsSeen {
        name: String,
    },
    NoSuchPreset {
        name: String,
    },
    /// キットの音が使えない。`pads` は、その音を使うパッド。
    PadSound {
        pads: String,
    },

    // ---- 音のフォルダ ----
    FolderListed {
        path: String,
    },
    FolderNested {
        path: String,
        other: String,
    },
    TooManyFolders {
        most: usize,
    },
    NotAFolder {
        path: String,
    },
    OwnPlace {
        folder: String,
    },

    // ---- キーの割り当て ----
    /// 同じ場所で、ほかの操作が持っている。`fixed` のものがなければ、`take` を付けて頼み直せる。
    KeyTaken {
        key: String,
        holders: Vec<KeyHolder>,
    },
    /// メニュー・macOS・ダイアログ・ボタン・欄のもので、はじめから付いている操作だけが持てる。
    KeyReserved {
        key: String,
    },
    KeyIsFixed {
        operation: String,
        why: KeyFixed,
    },
    BadKey {
        text: String,
        why: KeyFault,
    },
    /// 割り当てのファイルが読めないので、替えられない。すべてを既定に戻すのは通る。
    KeysUnreadable {
        path: String,
    },

    /// 開く・取り戻すファイルを読んでいるあいだに、いまの文書が編集されたか、保存されたか、替わった。
    Overtaken,

    // ---- 録音 ----
    /// 頼んだあとに、画面が音を止めたので、鳴らさなかった。
    Silenced,
    /// あとから頼んだ同じ設定が、もう届いていた。古いほうは、当てていない。
    SettingOvertaken,
    PunchIsOver,
    /// 弾いた音を録るクリップか文書に、もう 1 つもノートが入らない。
    NoRoomForNotes,
    EmptyTake,
    /// テイクに、その番号の周がない。`laps` は、ある周の数。
    NoSuchLap {
        lap: u32,
        laps: u32,
    },
    TakePlaced,

    // ---- 音声 ----
    /// 種類は [`crate::Failure::Audio`]。理由はそちらにあるので、画面へ渡すときに、ここへ移す。
    Audio {
        why: AudioRefusalReason,
    },

    // ---- 仕事 ----
    /// 種類は [`crate::Failure::Cancelled`]。
    Stopped {
        why: StopReason,
    },
}
