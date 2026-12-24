use serde::{Deserialize, Serialize};

use crate::ids::{ClipRef, NoteRef, Revision, SceneRef, TrackRef};
use crate::project::{Distortion, Filter, Instrument};

// 状態を変える唯一の手段。プロジェクトを変える「編集」と、再生の状態だけを変える「再生」がある (`Command::class`)。
// 対象 (track / scene / note) は、1 始まりの番号か ID で指す (`crate::ids`)。
// CLI では `3` が番号、`id:17` が ID。クリップを指す scene には `clip:17` (クリップの ID) も書ける。
// ここに variant を足すと CLI のサブコマンドにも自動で現れる
// (`aoto-cli` が `clap::Subcommand` として flatten している)。
// doc コメントにすると CLI の --help 冒頭に出てしまうので通常コメントにしている。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::Subcommand))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    /// トラックを末尾に追加する
    TrackAdd { name: String },
    /// トラックを削除する
    TrackRemove { track: TrackRef },
    /// トラック名を変える
    TrackRename { track: TrackRef, name: String },
    /// トラックのゲインを dB で設定する (0 dB 超えも可)
    TrackSetGain {
        track: TrackRef,
        #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
        db: f32,
    },
    /// トラックの歪みの入力ゲインを dB で設定する。0 で歪みなし
    TrackSetDrive { track: TrackRef, db: f32 },
    /// トラックの音源を選ぶ (saw = ノコギリ波シンセ、kick、hat)
    TrackSetInstrument {
        track: TrackRef,
        instrument: Instrument,
    },
    /// トラックの歪みの種類を選ぶ (fold = 折り返し、clip = ハードクリップ)。強さは track-set-drive
    TrackSetDistortion {
        track: TrackRef,
        distortion: Distortion,
    },
    /// ビットクラッシャーのビット数を設定する (1-16)。0 でオフ
    TrackSetCrushBits { track: TrackRef, bits: u8 },
    /// ビットクラッシャーのサンプルレートを Hz で設定する (50-48000)。0 でオフ
    TrackSetCrushRate { track: TrackRef, hz: f32 },
    /// トラックのフィルターの種類を選ぶ (off、lowpass、highpass、bandpass)
    TrackSetFilter { track: TrackRef, filter: Filter },
    /// フィルターのカットオフ周波数を Hz で設定する (20-20000)
    TrackSetCutoff { track: TrackRef, hz: f32 },
    /// フィルターのレゾナンスを設定する (0-1)。高いと 0 dB を超えることがある
    TrackSetResonance { track: TrackRef, amount: f32 },
    /// トラックの再生を止める (再生のコマンド。Undo の対象外で、プロジェクトファイルには実行できない)
    TrackStop { track: TrackRef },
    /// シーンを末尾に追加する
    SceneAdd { name: String },
    /// シーンを起動する (その行にクリップがないトラックは停止。再生のコマンド)
    SceneLaunch { scene: SceneRef },
    /// スロットにクリップを置く (既存のクリップは置き換え)
    ClipSet {
        track: TrackRef,
        scene: SceneRef,
        name: String,
    },
    /// スロットを空にする
    ClipClear { track: TrackRef, scene: ClipRef },
    /// クリップの長さを拍数で設定する (はみ出すノートは削除)
    ClipSetLength {
        track: TrackRef,
        scene: ClipRef,
        beats: f64,
    },
    /// クリップにノートを足す。pitch は MIDI ノート番号、start / length は拍
    NoteAdd {
        track: TrackRef,
        scene: ClipRef,
        pitch: u8,
        start: f64,
        length: f64,
        #[serde(default = "default_velocity")]
        #[cfg_attr(feature = "cli", arg(default_value_t = 100))]
        velocity: u8,
    },
    /// クリップのノートを 1 つ消す。note はクリップ内の番号 (1 始まり、`show` の並び順) か id:<n>
    NoteRemove {
        track: TrackRef,
        scene: ClipRef,
        note: NoteRef,
    },
    /// ノートを動かす。pitch と start は移動先 (番号は変わらない)
    NoteMove {
        track: TrackRef,
        scene: ClipRef,
        note: NoteRef,
        pitch: u8,
        start: f64,
    },
    /// ノートの長さを拍数で設定する
    NoteSetLength {
        track: TrackRef,
        scene: ClipRef,
        note: NoteRef,
        length: f64,
    },
    /// ノートの強さ (velocity、1-127) を設定する
    NoteSetVelocity {
        track: TrackRef,
        scene: ClipRef,
        note: NoteRef,
        velocity: u8,
    },
    /// クリップのノートをすべて消す
    NotesClear { track: TrackRef, scene: ClipRef },
    /// クリップを再生する (再生のコマンド。Undo の対象外で、プロジェクトファイルには実行できない)
    ClipLaunch { track: TrackRef, scene: ClipRef },
    /// テンポを BPM で設定する
    TempoSet { bpm: f64 },
    /// 直前の変更を取り消す
    Undo,
    /// 取り消した変更をやり直す
    Redo,
}

fn default_velocity() -> u8 {
    100
}

/// コマンドが何を変えるか。どの variant も、どちらか一方に決まっている ([`Command::class`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandClass {
    /// プロジェクト (文書) を変える。Undo で戻せて、プロジェクトの revision が進み、保存していない変更になる。
    /// `Undo` / `Redo` もここに入る (プロジェクトを前後の状態に替える)。
    Edit,
    /// 再生の状態 ([`crate::Runtime`]) だけを変える。Undo の履歴に残らず、プロジェクトの revision も進まず、
    /// 保存していない変更にもならない。進むのは再生の revision ([`crate::Runtime::revision`])。
    Runtime,
}

/// 再生のコマンド ([`CommandClass::Runtime`]) の中身。[`crate::Runtime`] が適用する。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum RuntimeCommand {
    TrackStop { track: TrackRef },
    SceneLaunch { scene: SceneRef },
    ClipLaunch { track: TrackRef, scene: ClipRef },
}

/// コマンドの行き先。[`crate::Session::dispatch`] は、これで処理を分ける。
pub(crate) enum Route<'a> {
    /// [`crate::Project::plan`] が変更の並びにする編集。
    Edit(&'a Command),
    Undo,
    Redo,
    Runtime(RuntimeCommand),
}

impl Command {
    /// このコマンドの行き先。
    ///
    /// variant を足したら、ここで編集か再生かを選ぶ (選ばないとコンパイルが通らない)。
    /// 「それ以外」の腕 (`_ =>`) は書かない: 新しい variant が、選ばれないままどちらかに入ってしまう。
    #[deny(
        clippy::wildcard_enum_match_arm,
        clippy::match_wildcard_for_single_variants
    )]
    pub(crate) fn route(&self) -> Route<'_> {
        match self {
            Self::TrackAdd { .. }
            | Self::TrackRemove { .. }
            | Self::TrackRename { .. }
            | Self::TrackSetGain { .. }
            | Self::TrackSetDrive { .. }
            | Self::TrackSetInstrument { .. }
            | Self::TrackSetDistortion { .. }
            | Self::TrackSetCrushBits { .. }
            | Self::TrackSetCrushRate { .. }
            | Self::TrackSetFilter { .. }
            | Self::TrackSetCutoff { .. }
            | Self::TrackSetResonance { .. }
            | Self::SceneAdd { .. }
            | Self::ClipSet { .. }
            | Self::ClipClear { .. }
            | Self::ClipSetLength { .. }
            | Self::NoteAdd { .. }
            | Self::NoteRemove { .. }
            | Self::NoteMove { .. }
            | Self::NoteSetLength { .. }
            | Self::NoteSetVelocity { .. }
            | Self::NotesClear { .. }
            | Self::TempoSet { .. } => Route::Edit(self),
            Self::Undo => Route::Undo,
            Self::Redo => Route::Redo,
            Self::TrackStop { track } => {
                Route::Runtime(RuntimeCommand::TrackStop { track: *track })
            }
            Self::SceneLaunch { scene } => {
                Route::Runtime(RuntimeCommand::SceneLaunch { scene: *scene })
            }
            Self::ClipLaunch { track, scene } => Route::Runtime(RuntimeCommand::ClipLaunch {
                track: *track,
                scene: *scene,
            }),
        }
    }

    /// 編集 (プロジェクトを変える) か、再生 (再生の状態だけを変える) か。
    #[must_use]
    pub fn class(&self) -> CommandClass {
        match self.route() {
            Route::Edit(_) | Route::Undo | Route::Redo => CommandClass::Edit,
            Route::Runtime(_) => CommandClass::Runtime,
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CommandError {
    #[error("track {0} does not exist")]
    NoSuchTrack(TrackRef),
    #[error("scene {0} does not exist")]
    NoSuchScene(SceneRef),
    #[error("track {track} has no clip {clip}")]
    NoSuchClip { track: TrackRef, clip: ClipRef },
    #[error("note {0} does not exist")]
    NoSuchNote(NoteRef),
    #[error("slot track {track} / scene {scene} is empty")]
    EmptySlot { track: TrackRef, scene: ClipRef },
    #[error("invalid value: {0}")]
    InvalidValue(String),
    /// コマンドが前提にした revision が、いまの revision と違う。何も変えていない。
    #[error(
        "the project is at revision {actual}, but the command expected revision {expected}: \
         read the project again and retry"
    )]
    StaleRevision {
        expected: Revision,
        actual: Revision,
    },
    #[error("this project has run out of {0}")]
    Exhausted(&'static str),
    /// バッチの中のコマンドが通らなかった。`position` は 1 始まりで、何番めのコマンドか。何も変えていない。
    #[error("command {position} of the batch: {source} (nothing was changed)")]
    InBatch {
        position: usize,
        source: Box<CommandError>,
    },
    /// バッチにまとめられるのは編集だけ。
    #[error("only edits can go into a batch, not undo, redo or playback commands")]
    NotAnEdit,
    #[error("a batch needs at least one command")]
    EmptyBatch,
    /// ジェスチャーの合言葉を、編集ではないコマンドに付けた。
    #[error("a gesture key goes with an edit, not with undo, redo or playback commands")]
    GestureNeedsEdit,
    /// 履歴の中の変更が、いまのプロジェクトに合わない。コマンドが作った履歴では起きない。何も変えていない。
    #[error("the history does not fit the project: {0}")]
    BrokenHistory(String),
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
}
