//! 起動中のアプリから CLI への応答と、CLI が書き出す形。

use std::path::PathBuf;

use aoto_core::{Aftermath, Clip, ProjectView, Revision};
use serde::{Deserialize, Serialize};

use crate::omitted::is_zero;
use crate::{
    AssetReport, AssetState, AudioReport, BounceReport, ClipTempo, DocumentId, ExportReport,
    Failure, Imported, Job, JobId, JobState, KeyReport, LeftBehind, LineDetail, LongSounds,
    MidiListing, MidiPlaced, MidiWritten, NotReopened, NoteRecorded, NoteRecording, Playhead,
    PresetReport, Protection, Recording, Recoverable, RecoveredWork, Reduction, SampleOutline,
    SampleState, Saving, SliceReport, SongRecorded, SongRecording, SoundReport, TableCutReport,
    TableOutline, TakeList, TakeResult, View,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireResponse"))]
#[serde(rename_all = "snake_case")]
pub enum Response {
    /// (箱に入れてあるのは、断りの応答を大きくしないため。JSON の形には関わらない。)
    Ok(Box<Answer>),
    Error(Failure),
}

impl Response {
    /// 通ったリクエストへの応答。
    #[must_use]
    pub fn ok(answer: Answer) -> Self {
        Self::Ok(Box::new(answer))
    }
}

/// 通ったリクエストへの答え。JSON では、[`ProjectView`] の項目と同じ階層に、ほかの項目が並ぶ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "WireAnswer"))]
pub struct Answer {
    /// プロジェクトと、その revision、再生の状態。
    #[serde(flatten)]
    pub view: ProjectView,
    /// アプリが開いているファイル。まだ保存していなければ null。
    /// CLI は、書き出し先がこのファイルでないことを確かめるのに使う (`aoto --live render`)。
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub path: Option<PathBuf>,
    /// 保存していない変更があるか ([`View::dirty`])。
    pub dirty: bool,
    /// どの文書か ([`View::document`])。
    pub document: DocumentId,
    /// アプリの状態の通し番号 ([`View::sequence`])。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub sequence: u64,
    /// 再生位置 ([`View::playhead`])。
    pub playhead: Playhead,
    /// コンプレッサーとリミッターが、いま下げている量 ([`View::reductions`])。1 つもなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Reduction>>", optional))]
    pub reductions: Vec<Reduction>,
    /// 鳴らしながら少しずつ読む音の、うまくいっていないこと ([`View::long_sounds`])。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "LongSounds::is_calm")]
    #[cfg_attr(feature = "ts", ts(as = "Option<LongSounds>", optional))]
    pub long_sounds: LongSounds,
    /// 文書のいちばん新しい編集が、頼まれたことのほかに起こしたこと (外れたもの、置いてきたもの、もとに残ったもの)。次の編集で消える。
    #[serde(flatten)]
    pub aftermath: Aftermath,
    /// 前の起動が残した、保存していない作業 ([`View::recovery`])。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Recoverable>>", optional))]
    pub recovery: Vec<Recoverable>,
    /// 前の起動が残した作業の、記録の大きさの合計 ([`View::recovery_bytes`])。
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub recovery_bytes: u64,
    /// 保存していない編集が、いま守られているか ([`View::protection`])。
    pub protection: Protection,
    /// いまの文書が、前の起動の作業を取り戻したものなら、その結果 ([`View::recovered`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recovered: Option<RecoveredWork>,
    /// 起動のときに開き直せなかった、前回のプロジェクト ([`View::not_reopened`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub not_reopened: Option<Box<NotReopened>>,
    /// 音声の依頼 (`audio_*`) への答え。ほかの依頼への答えには無い。
    /// (箱に入れてあるのは、ほかの応答を大きくしないため。JSON の形には関わらない。)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub audio: Option<Box<AudioReport>>,
    /// 進んでいる仕事 ([`View::job`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub job: Option<Box<Job>>,
    /// この依頼が始めた仕事 ([`View::started`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub started: Option<JobId>,
    /// 音声ファイルのこと。(箱に入れてあるのは、`audio` と同じ理由。)
    #[serde(flatten)]
    pub files: Box<AssetAnswer>,
}

/// 応答と CLI の出力のうち、音声ファイルのこと。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AssetAnswer {
    /// 使っている音声ファイルの状態。`project` の `assets` と同じ順: `state` が `ok` / `missing` / `changed` / `unreadable`。
    /// いつも、いま見たもの: あるかと長さだけ (`checked` が `length`)。中身まで読んだ結果 (`asset-verify`) は
    /// `asset_report` の `verified`。なければ、項目ごと出ない。
    #[serde(default, rename = "asset_files", skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<AssetState>>", optional))]
    pub assets: Vec<AssetState>,
    /// 音声ファイルを使っているとき: そのフォルダ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset_folder: Option<String>,
    /// サンプラーが鳴らす音の、読み込みの状態 ([`View::samples`])。プロジェクトファイルに対する実行では、出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SampleState>>", optional))]
    pub samples: Vec<SampleState>,
    /// `sample-outline` の答え: 波形の絵 ([`SampleOutline`])。ほかの依頼への答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample_outline: Option<Box<SampleOutline>>,
    /// `table-outline` の答え: 表の、並んだ波形の絵 ([`TableOutline`])。ほかの依頼への答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub table_outline: Option<Box<TableOutline>>,
    /// `clip-tempo` の答え: クリップの音の、推定したテンポ。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub clip_tempo: Option<Box<ClipTempo>>,
    /// `clip-detail` の答え: クリップ 1 つの中身。ほかの依頼への答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub clip_detail: Option<Box<Clip>>,
    /// `line-detail` の答え: 曲の時間の線 1 つ。ほかの依頼への答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub line_detail: Option<Box<LineDetail>>,
    /// 足りないファイルがあるとき: 探したフォルダと、戻し方。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset_help: Option<String>,
    /// この依頼 (保存・取り戻す・集める) が、行き先に写せなかった音声ファイル。もとのフォルダに、そのまま残っている。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub left_behind: Option<LeftBehind>,
    /// `asset-import` の結果 ([`View::imported`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub imported: Option<Imported>,
    /// `assets-import` の結果 ([`View::imported_together`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub imported_together: Option<Vec<Imported>>,
    /// `asset-verify` / `asset-unused` / `asset-purge` / `asset-restore` の結果。ほかの依頼への答えにはない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asset_report: Option<Box<AssetReport>>,
    /// 終わった仕事の結果なら、それがどの文書の、どの状態のものか ([`View::result_of`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub result_of: Option<Box<ResultOf>>,
    /// 進んでいる録音 ([`View::recording`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recording: Option<Recording>,
    /// 曲に録っている演奏 ([`View::song_recording`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub song_recording: Option<SongRecording>,
    /// 最後に曲に録った演奏の結果 ([`View::song_recorded`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub song_recorded: Option<Box<SongRecorded>>,
    /// 弾いた音をノートに録っている。どの答えにも出る。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub note_recording: Option<NoteRecording>,
    /// このアプリで最後に、弾いた音をノートに録った結果。どの答えにも出る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub note_recorded: Option<Box<NoteRecorded>>,
    /// 最後に終わった録音の結果 ([`View::take`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub take: Option<Box<TakeResult>>,
    /// `take-list` の答え ([`View::takes`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub takes: Option<Box<TakeList>>,
    /// プリセットの依頼の答え ([`View::presets`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub presets: Option<Box<PresetReport>>,
    /// 音のフォルダの依頼の答え ([`View::sounds`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sounds: Option<Box<SoundReport>>,
    /// キーの依頼 (`keys_*`) の答え ([`View::keys`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub keys: Option<Box<KeyReport>>,
    /// 進んでいる、音のフォルダの仕事 ([`View::scan`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub scan: Option<Job>,
    /// 進んでいる、見つけた音を読む仕事 ([`View::read`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub read: Option<Job>,
    /// 進んでいる書き出し ([`View::export`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub export: Option<Job>,
    /// いまの文書の、長びいている保存 ([`View::saving`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub saving: Option<Saving>,
    /// 終わった書き出しの結果 ([`View::exported`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub exported: Option<Box<ExportReport>>,
    /// 終わったバウンスの結果 ([`View::bounced`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub bounced: Option<Box<BounceReport>>,
    /// 切ったクリップの結果 ([`View::sliced`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sliced: Option<Box<SliceReport>>,
    /// 切ってできた表 ([`View::table_cut`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub table_cut: Option<Box<TableCutReport>>,
    /// 読んだ MIDI ファイル ([`View::midi_listing`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi_listing: Option<Box<MidiListing>>,
    /// MIDI ファイルから置いたクリップ ([`View::midi_placed`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi_placed: Option<Box<MidiPlaced>>,
    /// 書いた MIDI ファイル ([`View::midi_written`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi_written: Option<Box<MidiWritten>>,
}

impl Answer {
    /// 終わった仕事の結果を、仕事にならない依頼への答えと同じ形にする。結果といまの文書が違うときだけ、
    /// `result_of` を残す (残りの項目は、結果のころの文書のものではない)。
    #[must_use]
    pub fn of_finished_job(mut self) -> Self {
        // 並んで進んでいるものは、残す。
        self.job.take_if(|job| job.state == JobState::Done);
        for beside in [
            &mut self.files.scan,
            &mut self.files.read,
            &mut self.files.export,
        ] {
            beside.take_if(|job| job.state == JobState::Done);
        }
        let now = ResultOf {
            document: self.document,
            path: self
                .path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            revision: self.view.revision,
        };
        self.files.result_of.take_if(|of| **of == now);
        self
    }
}

impl From<&View> for AssetAnswer {
    fn from(view: &View) -> Self {
        Self {
            assets: view.assets.clone(),
            asset_folder: view.asset_folder.clone(),
            samples: view.samples.clone(),
            sample_outline: view.sample_outline.clone(),
            table_outline: view.table_outline.clone(),
            clip_tempo: view.clip_tempo.clone(),
            clip_detail: view.clip_detail.clone(),
            line_detail: view.line_detail.clone(),
            asset_help: view.asset_help.clone(),
            left_behind: view.left_behind.clone(),
            imported: view.imported,
            imported_together: view.imported_together.clone(),
            asset_report: view.asset_report.clone(),
            result_of: view.result_of.clone(),
            recording: view.recording.clone(),
            song_recording: view.song_recording.clone(),
            song_recorded: view.song_recorded.clone(),
            note_recording: view.note_recording.clone(),
            note_recorded: view.note_recorded.clone(),
            take: view.take.clone(),
            takes: view.takes.clone(),
            presets: view.presets.clone(),
            sounds: view.sounds.clone(),
            keys: view.keys.clone(),
            scan: view.scan.clone(),
            read: view.read.clone(),
            export: view.export.clone(),
            saving: view.saving.clone(),
            exported: view.exported.clone(),
            bounced: view.bounced.clone(),
            sliced: view.sliced.clone(),
            table_cut: view.table_cut.clone(),
            midi_listing: view.midi_listing.clone(),
            midi_placed: view.midi_placed.clone(),
            midi_written: view.midi_written.clone(),
        }
    }
}

/// CLI が `show` とコマンドの結果として書き出すもの。プロジェクトと revision、再生の状態に、文書の名前が並ぶ。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub view: ProjectView,
    /// どの文書か。`--expected-document` に書ける。
    pub document: DocumentId,
    /// (--live) `path` と `dirty`。プロジェクトファイルでは、項目ごと出ない。
    #[serde(flatten)]
    pub open: Option<Open>,
    /// 起動中のアプリの、状態の通し番号 ([`View::sequence`])。プロジェクトファイルにはない。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
    /// 再生位置: 拍、小節:拍:tick、動いているか。起動中のアプリでは、音声スレッドが書いた位置と、読んだ時刻 (`at_ms`)。
    /// プロジェクトファイルでは、いつも曲の頭で、止まっている (ファイルは再生の状態を持たない)。
    pub playhead: Playhead,
    /// (--live) コンプレッサーとリミッターが、いま下げている量 (`meters` の `reductions` と同じ)。なければ、項目ごと出ない
    /// (書き込みと重なって、まだ 1 度も読めていないときも)。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reductions: Vec<Reduction>,
    /// (--live) 鳴らしながら少しずつ読む音の、うまくいっていないこと: ドライブが答えるか (`drive`) と、音ごとの、鳴らなかった長さ (`late_ms`) と
    /// 読めない理由 (`unread`)。なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "LongSounds::is_calm")]
    pub long_sounds: LongSounds,
    /// 文書のいちばん新しい編集が、頼まれたことのほかに起こしたこと (外れたもの、置いてきたもの、もとに残ったもの)。次の編集で消える。
    #[serde(flatten)]
    pub aftermath: Aftermath,
    /// (--live) 前の起動が残した、保存していない作業。`aoto --live recover <journal>` で取り戻し、
    /// `aoto --live recovery-discard <journal>` で捨てる。なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recovery: Vec<Recoverable>,
    /// (--live) 前の起動が残した作業の、記録の大きさの合計 (バイト)。なければ、項目ごと出ない。
    #[serde(skip_serializing_if = "is_zero")]
    pub recovery_bytes: u64,
    /// (--live) 保存していない編集が、いま復旧用の記録に書き留められているか:
    /// `{"state":"protected"}`、`{"state":"degraded","reason":…}` (書き留められていない編集がある)、
    /// `{"state":"off","reason":…}` (このアプリは書き留めていない)。プロジェクトファイルにはない。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protection: Option<Protection>,
    /// (--live) いまの文書が、前の起動の作業を取り戻したものなら、その結果。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovered: Option<RecoveredWork>,
    /// (--live) 起動のときに開き直せなかった、前回のプロジェクトと、その理由。別の文書に替わるか、保存するまで出る。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_reopened: Option<Box<NotReopened>>,
    /// (--live) いま進んでいる仕事 (取り込みなど) と、その進み具合。なければ、項目ごと出ない。
    /// `aoto --live job-cancel` でやめる。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<Job>,
    /// 音声ファイルのこと。
    #[serde(flatten)]
    pub files: AssetAnswer,
}

impl From<Answer> for Shown {
    /// 起動中のアプリの答えを、CLI が書き出す形に。
    fn from(answer: Answer) -> Self {
        Self {
            view: answer.view,
            document: answer.document,
            open: Some(Open {
                path: answer.path,
                dirty: answer.dirty,
            }),
            sequence: Some(answer.sequence),
            playhead: answer.playhead,
            reductions: answer.reductions,
            long_sounds: answer.long_sounds,
            aftermath: answer.aftermath,
            recovery: answer.recovery,
            recovery_bytes: answer.recovery_bytes,
            protection: Some(answer.protection),
            recovered: answer.recovered,
            not_reopened: answer.not_reopened,
            job: answer.job.map(|job| *job),
            files: *answer.files,
        }
    }
}

/// アプリが、文書をどのファイルとして開いているか。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Open {
    /// 開いているファイル。まだ保存していなければ null。
    pub path: Option<PathBuf>,
    /// 保存していない変更があるか。
    pub dirty: bool,
}

/// 仕事が終わったときの、文書と場所と revision。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResultOf {
    pub document: DocumentId,
    /// そのときのファイル。まだ保存していなければ null。
    pub path: Option<String>,
    pub revision: Revision,
}
