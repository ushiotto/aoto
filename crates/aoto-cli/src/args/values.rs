//! 引数 1 つの読み方。

use crate::error::CliError;
use aoto_core::{ClipRef, Command, MapTargetRef, PadRef, TrackRef};
use aoto_ipc::{ExportClip, ExportTail, ImportTarget, MidiInputs, SliceBy};

#[derive(Debug, PartialEq, Clone, Copy, clap::ValueEnum)]
pub(crate) enum Encoding {
    F32,
    I24,
    I16,
}

/// `midi-learn` の相手 (`off` なら `None`)。
#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) struct Learn(pub(crate) Option<MapTargetRef>);

impl std::str::FromStr for Learn {
    type Err = <MapTargetRef as std::str::FromStr>::Err;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "off" {
            return Ok(Self(None));
        }
        text.parse().map(|target| Self(Some(target)))
    }
}

/// `render` の --tail。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum TailLength {
    Seconds(f64),
    Silent,
}

impl std::str::FromStr for TailLength {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "silent" {
            return Ok(Self::Silent);
        }
        let seconds = text.parse().map(Self::Seconds);
        seconds.map_err(|_| "give a number of seconds, or silent")
    }
}

impl TailLength {
    /// `limit` は --tail-limit。
    pub(crate) fn within(self, limit: Option<f64>) -> Result<ExportTail, CliError> {
        match (self, limit) {
            (Self::Silent, limit) => Ok(ExportTail::Silent {
                limit: limit.unwrap_or(ExportTail::LIMIT_SECONDS),
            }),
            (Self::Seconds(seconds), None) => Ok(ExportTail::Seconds { seconds }),
            (Self::Seconds(_), Some(_)) => Err(CliError::TailLimit),
        }
    }
}

/// `render` の --clip の組。
pub(crate) fn export_clips(clip: &[String]) -> Result<Vec<ExportClip>, CliError> {
    // clap が 2 つずつ受け取っているので、端数は出ない。
    let pairs = clip.as_chunks::<2>().0.iter();
    let clips = pairs.map(|[track, scene]| {
        let invalid = |source| CliError::ClipSelector {
            track: track.clone(),
            scene: scene.clone(),
            source,
        };
        Ok(ExportClip {
            track: track.parse::<TrackRef>().map_err(invalid)?,
            scene: scene.parse::<ClipRef>().map_err(invalid)?,
        })
    });
    clips.collect()
}

/// `--grid` と `--at` の言う切り方。どちらもなければ、打音の頭。
pub(crate) fn slice_by(grid: Option<f64>, at: &[u64]) -> SliceBy {
    match grid {
        Some(beats) => SliceBy::Grid { beats },
        None if at.is_empty() => SliceBy::Hits,
        None => SliceBy::At {
            frames: at.to_vec(),
        },
    }
}

/// `--drums` の行き先。
pub(crate) fn pad_target(
    track: Option<TrackRef>,
    pad: Option<PadRef>,
    note: Option<u8>,
) -> Option<ImportTarget> {
    let track = track?;
    let own = pad.map(|pad| ImportTarget::Pad { track, pad });
    own.or_else(|| Some(ImportTarget::NewPad { track, note: note? }))
}

/// 秒。`nan` と `inf` は、起動中のアプリへ送ると「条件なし」になってしまう (JSON に書けない) ので、ここで断る。
pub(crate) fn seconds(text: &str) -> Result<f64, String> {
    let seconds = text
        .parse()
        .ok()
        .filter(|seconds: &f64| seconds.is_finite());
    seconds.ok_or_else(|| "expected a number of seconds, like 0.5".to_owned())
}

/// `midi-send` の 1 バイト。
pub(crate) fn hex_byte(text: &str) -> Result<u8, String> {
    let digits = text.len() == 2 && text.bytes().all(|digit| digit.is_ascii_hexdigit());
    match u8::from_str_radix(text, 16) {
        Ok(byte) if digits => Ok(byte),
        _ => Err("expected a byte as two hex digits, like 90 or 3C".to_owned()),
    }
}

/// `midi-set` の言葉。`all` と `none` は、1 つだけ書いたときの言葉 (並べて書けば、そういう `id` の入力を探して断られる)。
pub(crate) fn midi_inputs(words: &[String]) -> MidiInputs {
    match words {
        [word] if word == "all" => MidiInputs::All,
        [word] if word == "none" => MidiInputs::Only(Vec::new()),
        ids => MidiInputs::Only(ids.to_vec()),
    }
}

/// `batch` のコマンドの並び。引数がないか `-` なら、`input` (標準入力) から読む。
pub(crate) fn batch_commands(
    argument: Option<&str>,
    mut input: impl std::io::Read,
) -> Result<Vec<Command>, CliError> {
    let mut read = String::new();
    let text = match argument {
        Some(text) if text != "-" => text,
        _ => {
            input
                .read_to_string(&mut read)
                .map_err(CliError::BatchInput)?;
            &read
        }
    };
    serde_json::from_str(text).map_err(CliError::BatchCommands)
}
