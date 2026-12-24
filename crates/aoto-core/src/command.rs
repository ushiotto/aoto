use serde::{Deserialize, Serialize};

use crate::ids::{ClipRef, NoteRef, Revision, SceneRef, TrackRef};
use crate::project::{Distortion, Filter, Instrument};

// 状態を変える唯一の手段。対象 (track / scene / note) は、1 始まりの番号か ID で指す (`crate::ids`)。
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
    /// トラックの再生を止める
    TrackStop { track: TrackRef },
    /// シーンを末尾に追加する
    SceneAdd { name: String },
    /// シーンを起動する (その行にクリップがないトラックは停止)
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
    /// クリップを再生する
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
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
}
