//! ドラムのパッドの欄の台本: 音の入ったキットを保存して、開き直したところ。

use aoto_core::{BandSwitch, Instrument, ParamHome, ParamId, ParamValue};

use super::{sounding, Command, Fate, Value, SAMPLE_BUDGET_BYTES};

/// パッドを足す。`keys` は、ノートと強さの範囲。
fn pad((note, low, high): (u8, u8, u8), asset: Option<usize>, name: &str) -> Command {
    Command::PadAdd {
        track: 1.into(),
        note,
        asset: asset.map(Into::into),
        low: Some(low),
        high: Some(high),
        name: Some(name.to_owned()),
    }
}

/// `at` 番めのパッドの値を変える。
fn turn(at: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: ParamHome::Pad { pad: at.into() },
        param,
        value: value.into(),
    }
}

/// 1 番めのトラックをドラムにして、名前を付ける。
pub(super) fn drums(name: &str) -> Vec<Command> {
    vec![
        Command::TrackRename {
            track: 1.into(),
            name: name.to_owned(),
        },
        Command::tune(1, ParamId::Instrument, Instrument::Drums),
    ]
}

/// 強さで分けたスネア、止めあうハイハット、ミュートしたもの、音のないもの、ファイルのないもの、見えていない高いもの。
fn kit() -> Value {
    let files = [
        "Crash 909 (long, resampled take).wav",
        "hat open.wav",
        "snare 909.wav",
        "kick 909.wav",
    ];
    let mut commands = drums("Kit");
    commands.extend([
        pad((36, 1, 127), Some(1), "Kick"),
        pad((38, 1, 90), Some(2), "Snare soft"),
        pad((38, 91, 127), Some(2), "Snare hard"),
        pad((39, 1, 127), Some(2), "Clap"),
        pad((40, 1, 127), None, "Rim"),
        pad((42, 1, 127), Some(3), "Hat closed"),
        pad((46, 1, 127), Some(3), "Hat open"),
        pad((49, 1, 127), Some(4), ""),
        pad((60, 1, 127), Some(1), "Tom"),
        turn(4, ParamId::PadMute, BandSwitch::Enabled),
        turn(6, ParamId::PadChoke, 1.0),
        turn(7, ParamId::PadChoke, 1.0),
    ]);
    sounding(&files, &commands, Fate::Missing, SAMPLE_BUDGET_BYTES)
}

/// パッドが 1 枚もないドラム。
fn bare() -> Value {
    sounding(
        &["kick 909.wav"],
        &drums("Kit"),
        Fate::Kept,
        SAMPLE_BUDGET_BYTES,
    )
}

/// 機能地図用: 音のあるパッドと、同じノートに重ねたパッド。
fn mapped() -> Value {
    let mut commands = drums("<track>");
    commands.extend([
        pad((36, 1, 90), Some(1), "<pad>"),
        pad((36, 91, 127), Some(1), "<pad>"),
        pad((60, 1, 127), Some(1), "<pad>"),
    ]);
    let files = ["<asset>.wav", "<asset>.wav"];
    sounding(&files, &commands, Fate::Kept, SAMPLE_BUDGET_BYTES)
}

/// 名前が `map_` で始まるものは、機能地図用。
pub(super) fn scripts() -> [(&'static str, Value); 3] {
    [
        ("pads", kit()),
        ("pads_none", bare()),
        ("map_pads", mapped()),
    ]
}
