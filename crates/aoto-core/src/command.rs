use serde::{Deserialize, Serialize};

use crate::project::{Distortion, Filter, Instrument};

// 状態を変える唯一の手段。トラック番号・シーン番号はすべて 1 始まり。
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
    TrackRemove { track: usize },
    /// トラック名を変える
    TrackRename { track: usize, name: String },
    /// トラックのゲインを dB で設定する (0 dB 超えも可)
    TrackSetGain {
        track: usize,
        #[cfg_attr(feature = "cli", arg(allow_negative_numbers = true))]
        db: f32,
    },
    /// トラックの歪みの入力ゲインを dB で設定する。0 で歪みなし
    TrackSetDrive { track: usize, db: f32 },
    /// トラックの音源を選ぶ (saw = ノコギリ波シンセ、kick、hat)
    TrackSetInstrument {
        track: usize,
        instrument: Instrument,
    },
    /// トラックの歪みの種類を選ぶ (fold = 折り返し、clip = ハードクリップ)。強さは track-set-drive
    TrackSetDistortion {
        track: usize,
        distortion: Distortion,
    },
    /// ビットクラッシャーのビット数を設定する (1-16)。0 でオフ
    TrackSetCrushBits { track: usize, bits: u8 },
    /// ビットクラッシャーのサンプルレートを Hz で設定する (50-48000)。0 でオフ
    TrackSetCrushRate { track: usize, hz: f32 },
    /// トラックのフィルターの種類を選ぶ (off、lowpass、highpass、bandpass)
    TrackSetFilter { track: usize, filter: Filter },
    /// フィルターのカットオフ周波数を Hz で設定する (20-20000)
    TrackSetCutoff { track: usize, hz: f32 },
    /// フィルターのレゾナンスを設定する (0-1)。高いと 0 dB を超えることがある
    TrackSetResonance { track: usize, amount: f32 },
    /// トラックの再生を止める
    TrackStop { track: usize },
    /// シーンを末尾に追加する
    SceneAdd { name: String },
    /// シーンを起動する (その行にクリップがないトラックは停止)
    SceneLaunch { scene: usize },
    /// スロットにクリップを置く (既存のクリップは置き換え)
    ClipSet {
        track: usize,
        scene: usize,
        name: String,
    },
    /// スロットを空にする
    ClipClear { track: usize, scene: usize },
    /// クリップの長さを拍数で設定する (はみ出すノートは削除)
    ClipSetLength {
        track: usize,
        scene: usize,
        beats: f64,
    },
    /// クリップにノートを足す。pitch は MIDI ノート番号、start / length は拍
    NoteAdd {
        track: usize,
        scene: usize,
        pitch: u8,
        start: f64,
        length: f64,
        #[serde(default = "default_velocity")]
        #[cfg_attr(feature = "cli", arg(default_value_t = 100))]
        velocity: u8,
    },
    /// クリップのノートを 1 つ消す。note はクリップ内の番号 (1 始まり、`show` の並び順)
    NoteRemove {
        track: usize,
        scene: usize,
        note: usize,
    },
    /// ノートを動かす。pitch と start は移動先 (番号は変わらない)
    NoteMove {
        track: usize,
        scene: usize,
        note: usize,
        pitch: u8,
        start: f64,
    },
    /// ノートの長さを拍数で設定する
    NoteSetLength {
        track: usize,
        scene: usize,
        note: usize,
        length: f64,
    },
    /// ノートの強さ (velocity、1-127) を設定する
    NoteSetVelocity {
        track: usize,
        scene: usize,
        note: usize,
        velocity: u8,
    },
    /// クリップのノートをすべて消す
    NotesClear { track: usize, scene: usize },
    /// クリップを再生する
    ClipLaunch { track: usize, scene: usize },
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
    NoSuchTrack(usize),
    #[error("scene {0} does not exist")]
    NoSuchScene(usize),
    #[error("slot track {track} / scene {scene} is empty")]
    EmptySlot { track: usize, scene: usize },
    #[error("invalid value: {0}")]
    InvalidValue(String),
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
}
