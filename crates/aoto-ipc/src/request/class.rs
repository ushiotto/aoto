//! 依頼が何を変えるか。依頼を足したら、ここで選ぶ。

use aoto_core::{Command, CommandClass, MapTargetRef};

use crate::{AudioChange, Expected, MidiInputs, Request};

/// [`Request`] が何を変えるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestClass {
    /// 読むだけ。何も変えない。
    Read,
    /// プロジェクトも再生も変えないが、長くかかる。起動中のアプリでは仕事になる
    /// (1 つしか動かないので、読むだけの依頼と違って `id` が要り、知らないうちに 2 度は始まらない)。
    ///
    /// 繰り返してよいという意味ではない: 音の書き出し ([`Request::Export`]) もここに入り、書き出す先のファイルを置き換える。
    Check,
    /// プロジェクト (編集) か再生の状態を変える [`Command`]。
    Command(CommandClass),
    /// 文書そのものの操作 (新規・開く・保存、前の起動の作業を取り戻す・捨てる) と、アプリを終えること。
    /// プロジェクトファイルに対しては実行できず、起動中のアプリが要る。
    Document,
    /// アプリの設定 (音声デバイス、MIDI の入力) と、弾いた音 (`midi_send`)。プロジェクトにも Undo の履歴にも入らず、プロジェクトの revision を進めない。
    /// プロジェクトファイルに対しては実行できず、起動中のアプリが要る。
    Settings,
    /// 利用者のライブラリかキーの割り当て (プロジェクトの外) だけを変える。プロジェクトの revision を進めず、アプリがなくても実行できる。
    Library,
}

impl Request {
    /// 音声の設定を変える依頼 (前提なし)。
    #[must_use]
    pub const fn audio_set(change: AudioChange) -> Self {
        Self::AudioSet {
            change,
            refused: Expected::NOTHING,
        }
    }

    /// 音声の流れを開き直す依頼 (前提なし)。
    #[must_use]
    pub const fn audio_restart() -> Self {
        Self::AudioRestart {
            refused: Expected::NOTHING,
        }
    }

    /// 使う MIDI の入力を選ぶ依頼 (前提なし)。
    #[must_use]
    pub const fn midi_set(inputs: MidiInputs) -> Self {
        Self::MidiSet {
            inputs,
            refused: Expected::NOTHING,
        }
    }

    /// MIDI のバイト列を流す依頼 (前提なし)。
    #[must_use]
    pub const fn midi_send(bytes: Vec<u8>) -> Self {
        Self::MidiSend {
            bytes,
            refused: Expected::NOTHING,
        }
    }

    /// 次に動いたつまみ・パッドを割り当てる依頼 (前提なし)。
    #[must_use]
    pub const fn midi_learn(target: Option<MapTargetRef>) -> Self {
        Self::MidiLearn {
            target,
            only: None,
            expected: Expected::NOTHING,
        }
    }

    /// 前提のないコマンドの依頼。
    #[must_use]
    pub const fn dispatch(command: Command) -> Self {
        Self::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture: None,
        }
    }

    /// この依頼の分類。
    #[must_use]
    #[deny(
        clippy::wildcard_enum_match_arm,
        clippy::match_wildcard_for_single_variants,
        reason = "variant を足したら、ここで分類を選ぶ (「それ以外」の腕を書かない)"
    )]
    pub fn class(&self) -> RequestClass {
        match self {
            // 音声の状態と一覧も、読むだけ (起動中のアプリが要る)。
            Self::ClipSlice { order, .. } if order.dry_run => RequestClass::Read,
            Self::TableCut { order, .. } if order.dry_run => RequestClass::Check,
            Self::Show
            | Self::JobStatus { .. }
            | Self::SampleOutline { .. }
            | Self::TableOutline { .. }
            | Self::ClipDetail { .. }
            | Self::ClipTempo { .. }
            | Self::LineDetail { .. }
            | Self::AudioStatus
            | Self::AudioDevices
            | Self::Meters
            | Self::TakeStatus { .. }
            | Self::MidiStatus
            | Self::Keys => RequestClass::Read,
            Self::AssetVerify
            | Self::MidiRead { .. }
            | Self::MidiExport { .. }
            | Self::AssetUnused
            | Self::TakeList
            | Self::PresetList
            | Self::SoundFolders
            | Self::SoundSearch { .. }
            | Self::SoundOutline { .. }
            | Self::SoundTempo { .. }
            | Self::Export { .. } => RequestClass::Check,
            Self::PresetSave { .. }
            | Self::PresetRename { .. }
            | Self::PresetDelete { .. }
            | Self::LibrarySet { .. }
            | Self::SoundFolderAdd { .. }
            | Self::SoundFolderRemove { .. }
            | Self::SoundScan { .. }
            | Self::KeysSet { .. }
            | Self::KeysReset { .. } => RequestClass::Library,
            Self::AudioSet { .. }
            | Self::AudioRestart { .. }
            | Self::MidiSet { .. }
            | Self::MidiSend { .. }
            | Self::MidiLearn { .. }
            | Self::PadPlay { .. }
            | Self::ClipHear { .. }
            | Self::MonitorListen { .. }
            | Self::SoundPlay { .. }
            | Self::SoundStop
            | Self::MeterReset
            | Self::SoundPlaySet { .. } => RequestClass::Settings,
            Self::Dispatch { command, .. } => RequestClass::Command(command.class()),
            Self::Touch { commands, .. } if commands.is_empty() => {
                RequestClass::Command(CommandClass::Runtime)
            }
            // バッチに入るのは編集だけ (ほかのコマンドが入っていれば、実行のときに断られる)。
            // 取り込みと、戻す・替えると、プリセットを当てるのは、ファイルを写してから変える編集。
            Self::Batch { .. }
            | Self::Touch { .. }
            | Self::PresetLoad { .. }
            | Self::AssetImport { .. }
            | Self::AssetsImport { .. }
            | Self::MidiImport { .. }
            | Self::Bounce { .. }
            | Self::ClipSlice { .. }
            | Self::TableCut { .. }
            | Self::AssetLocate { .. }
            | Self::AssetCollect { .. } => RequestClass::Command(CommandClass::Edit),
            Self::New { .. }
            | Self::Open { .. }
            | Self::Save { .. }
            | Self::Recover { .. }
            | Self::RecoveryDiscard { .. }
            | Self::AssetPurge { .. }
            | Self::AssetRestore { .. }
            | Self::JobCancel { .. }
            | Self::RecordStart { .. }
            | Self::RecordStop { .. }
            | Self::SongRecordStart { .. }
            | Self::SongRecordStop { .. }
            | Self::SongRecordCancel { .. }
            | Self::TakeRecover { .. }
            | Self::TakeDiscard { .. }
            | Self::Quit { .. } => RequestClass::Document,
        }
    }
}
