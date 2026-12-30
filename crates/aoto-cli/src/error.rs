//! 通らなかった理由。

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub(crate) enum CliError {
    #[error(transparent)]
    Command(#[from] aoto_core::CommandError),
    /// プロジェクトファイルに対する依頼が通らなかった。
    #[error(transparent)]
    OnFile(aoto_app::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(
        "nothing to play: a project file does not store what is playing. \
         Say what to render with --scene <SCENE> and/or --clip <TRACK> <SCENE> (e.g. `aoto render out.wav --scene 1`), \
         render the song with --song, \
         or render what the running app is playing with --live"
    )]
    NothingToPlay,
    #[error("--tail-limit goes with --tail silent: any other tail has the length you give it")]
    TailLimit,
    #[error("--clip {track} {scene}: {source}")]
    ClipSelector {
        track: String,
        scene: String,
        source: aoto_core::InvalidSelector,
    },
    #[error(
        "{name} changes what is playing, and a project file does not store playback (nothing was changed). \
         To run it on the running app, add --live. To hear a project file, use \
         `aoto render <out.wav> --scene <SCENE>` or `--clip <TRACK> <SCENE>`"
    )]
    PlaybackNeedsLive { name: String },
    #[error(
        "new / open / save / recover / recovery-discard / record-start / record-stop / song-record-start / song-record-stop / song-record-cancel / take-list / take-recover / take-discard / asset-unused / asset-purge / asset-restore / sample-outline / quit act on the running app: add --live \
         (without it, every command already reads and writes --project)"
    )]
    NeedsLive,
    #[error(
        "audio-status / audio-devices / audio-set / audio-restart act on the audio device of the running app: add --live"
    )]
    AudioNeedsLive,
    #[error(
        "the device did not open with these settings, so they were NOT changed. The running stream had to be \
         stopped for the attempt: it was reopened with the previous settings, or is being retried (see \"audio\")"
    )]
    AudioReverted(Box<aoto_ipc::AudioReport>),
    /// 演奏は終わったが、曲に並べられなかった。
    #[error(
        "the performance is over, but it was NOT laid in the song, which has not changed: {0}"
    )]
    NotLaid(String),
    #[error(
        "--expected-revision and --expected-document go with a command that changes something \
         (not with show or render, which only read, nor with the audio-* settings, which are not part of a document)"
    )]
    NothingToExpect,
    #[error(
        "--gesture goes with a command that edits the project, or with batch or touch (not with show, render, new, open or save)"
    )]
    NothingToGesture,
    #[error("touch needs its moves as a JSON array, like '[{{\"command\":1,\"at\":1800000000000,\"value\":0.5}}]': {0}")]
    Moves(serde_json::Error),
    #[error(
        "batch needs a JSON array of commands, like '[{{\"type\":\"tempo_set\",\"bpm\":120}}]' \
         (as the argument, or on standard input): {0}"
    )]
    BatchCommands(serde_json::Error),
    #[error("cannot read the batch from standard input: {0}")]
    BatchInput(std::io::Error),
    #[error("cannot reach the running aoto app at {}: {source}{}", path.display(), version_hint(source, elsewhere))]
    AppUnreachable {
        path: PathBuf,
        source: aoto_ipc::SendError,
        /// 同じフォルダで動いていた、別の版のアプリ。
        elsewhere: Vec<aoto_ipc::Elsewhere>,
    },
    /// 起動中のアプリがリクエストを通さなかった。
    #[error(transparent)]
    App(#[from] aoto_ipc::Failure),
}

/// アプリに届かなかった・応答が読めなかったときに、版の違いを疑ってもらう。
pub(crate) fn version_hint(
    source: &aoto_ipc::SendError,
    elsewhere: &[aoto_ipc::Elsewhere],
) -> String {
    use aoto_ipc::SendError;
    match source {
        SendError::Connect(_) if !elsewhere.is_empty() => {
            let each = elsewhere
                .iter()
                .map(|own| format!("at {}, {}", own.path.display(), own.refusal));
            let each: Vec<String> = each.collect();
            format!(
                ". Another version of the app is running: {}",
                each.join("; and ")
            )
        }
        SendError::Connect(_) => format!(
            ". Is the app running? A different version of the app may be running: \
             this aoto speaks IPC protocol {} and only finds an app that speaks the same one",
            aoto_ipc::protocol_name(aoto_ipc::PROTOCOL_VERSION)
        ),
        SendError::BadResponse(_) => {
            ". A different version of the app may be running. \
             The request may already have been carried out: look at the app before sending it again"
                .to_owned()
        }
        // 読むだけの依頼か、依頼を送る前。何かを変える依頼を送ったあとなら、ここではなく「結果は分からない」になる
        // (`aoto_ipc::call`)。
        SendError::Io(_) | SendError::NoResponse => {
            ". Nothing was changed. Is the app still running? Try again".to_owned()
        }
        SendError::NoHandshake => String::new(),
    }
}

impl CliError {
    pub(crate) fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Self + '_ {
        |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}
