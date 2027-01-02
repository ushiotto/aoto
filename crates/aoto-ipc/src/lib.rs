//! 起動中のアプリと CLI をつなぐ Unix ドメインソケット。1 行 1 JSON で話す。
//!
//! 1 つの接続は、こう進む。
//!
//! 1. **版を交わす。** クライアントの最初の 1 行は [`Greeting::Hello`] (`{"hello":{"protocol":6}}`)。
//!    サーバーは、自分の版 ([`PROTOCOL_VERSION`]) と同じなら、同じ形の 1 行に、この待ち受けの名前
//!    ([`Hello::instance`]) を添えて答え、違えば
//!    [`Failure::ProtocolMismatch`] を返して閉じる。最初の 1 行が版でなければ (版を交わさない古いクライアント)、
//!    それも同じ断りになる。ここまで、依頼は 1 つも読まれない。
//! 2. **依頼。** 1 行に [`Envelope`] (`{"id":"…","request":{…}}`) を 1 つ。応答は [`Response`] が 1 行。
//!    何かを変える依頼には `id` が要る。サーバーは答え終えた `id` と応答を覚えていて、同じ `id` がもう 1 度来たら、
//!    実行せずに前の応答を返す。
//!
//! # 送り直しは、決して実行されない
//!
//! 実行されるのは、最初に送った 1 通だけ。応答を受け取る前に接続が切れたら、クライアント ([`call`]) は同じ `id` に
//! 送り直しの印 ([`Envelope::retry`]) を付けて、もう 1 度だけ尋ねる。サーバーは、印の付いた依頼を実行しない:
//! 覚えていれば前の応答を返し、覚えていなければ [`Failure::OutcomeUnknown`] と答える。つなぎ直した相手が別の待ち受け
//! (起動し直したアプリ、同じ場所の別のアプリ) なら、クライアントは送り直しを送らずに、同じ「結果は分からない」を返す。
//! 最初の 1 通がどうなったか分からないときは、当てずっぽうで決めずに、分からないと言う。
//!
//! サーバーが使う資源には、すべて上限がある ([`Limits`])。
//!
//! - 1 行の長さ: 上限を超えた分は読まずに [`Failure::LineTooLong`] を返して閉じる。
//! - 同時に開いている接続の数: 超えた接続には [`Failure::Busy`] を返して閉じる。
//! - 受け取りかけの行に使うメモリの合計: 足りなくなった接続には [`Failure::Busy`] を返して閉じる。
//! - 1 つの接続の寿命: リクエストの数と、1 行がそろうまで・応答を書き終えるまでの時間に上限がある。
//! - 覚えておく `id` の数と、応答のバイト数。
//!
//! 接続ごとに読み書きのスレッドを持つので、黙っている接続がほかの接続を待たせることはない。
//! 依頼を読み解いてハンドラーを呼ぶのは 1 本のスレッドだけで、リクエストは届いた順に 1 つずつ渡る。
mod answer;
mod assets;
mod audio;
mod bounce;
mod client;
mod decimal;
mod elsewhere;
mod envelope;
mod expected;
mod export;
mod failure;
mod file_identity;
mod identity;
mod job;
mod keys;
mod limits;
mod long_sounds;
mod meters;
mod midi;
mod midi_file;
mod moving;
mod note_recording;
mod omitted;
mod opened;
mod playhead;
mod presets;
mod preview;
mod reason;
mod recorded;
mod recording;
mod recovery;
mod reopening;
mod request;
mod samples;
mod send_turn;
mod server;
mod several;
mod slice;
mod song_recording;
mod sounds;
#[cfg(feature = "proptest")]
pub mod strategies;
mod summary;
mod table_cut;
mod tempo;
mod touch;
mod version;
mod view;

pub use answer::{Answer, AssetAnswer, Open, Response, ResultOf, Shown};
pub use assets::{
    AssetDepth, AssetFile, AssetReport, AssetState, AssetStatus, FilesSeen, Imported, LeftAsset,
    LeftBehind, OnDisk, QuarantinedAssets, SoundsSeen,
};
pub use audio::{
    AudioChange, AudioDevice, AudioEvent, AudioEventKind, AudioFailure, AudioOutcome, AudioRefusal,
    AudioRefusalReason, AudioReport, AudioRetry, AudioSettings, AudioState, AudioStatus,
    AudioStream, AudioWarning, BufferChoice, BufferRange, ChannelPair, DeviceChoice, InputChange,
    InputChannels, InputDevice, InputSettings, MonitorState, Monitoring, NotAPair, NotAnInput,
    RateChoice,
};
pub use bounce::{BounceKept, BounceOrder, BounceReport, BounceWhat};
pub use client::{call, default_socket_name, default_socket_path, send, socket_path, SendError};
pub use elsewhere::{elsewhere, Elsewhere};
pub use envelope::{Envelope, Greeting, Hello};
pub use expected::Expected;
pub use export::{
    ExportClip, ExportFormat, ExportOrder, ExportReport, ExportTail, ExportWhat, StemReport,
    StemSilence, StemsReport,
};
pub use failure::{Failure, FailureKind, Refusal};
pub use file_identity::{FileIdentity, InvalidFileIdentity};
pub use identity::{
    DocumentId, InstanceId, InvalidDocumentId, InvalidInstanceId, InvalidRequestId, RequestId,
};
pub use job::{InvalidJobId, Job, JobChange, JobEnd, JobId, JobKind, JobState, Saving};
pub use keys::{KeyFault, KeyFixed, KeyHolder, KeyLost, KeyReport, KeyRow, KeySkipped};
pub use limits::{Limits, ServeError, ServerPanicked};
pub use long_sounds::{LongDrive, LongSounds, LongTrouble};
pub use meters::{LiveLoudness, Meter, Meters, Reduction, TrackMeter};
pub use midi::{
    midi_messages, MidiInputs, MidiPort, MidiPortState, MidiStatus, MAX_MIDI_SEND_BYTES,
};
pub use midi_file::{
    MidiExportOrder, MidiExtra, MidiFit, MidiListing, MidiOrder, MidiPlaced, MidiTempos,
    MidiTemposPlaced, MidiTrack, MidiWhat, MidiWritten,
};
pub use moving::{MovingChange, MovingTarget};
pub use note_recording::{NoteRecorded, NoteRecording, OverdubChange};
pub use opened::{Changes, Numbered, Numbers, Opened, Windowed};
pub use playhead::{Heard, Playhead, PlayheadChange};
pub use presets::{
    LeftSound, PresetDone, PresetEntry, PresetHost, PresetKind, PresetMisfit, PresetReport,
    PresetSeen, PresetState, SoundDepth, SoundUse,
};
pub use preview::{
    OwnSpeed, Preview, PreviewChange, PreviewMeter, PreviewSettings, PreviewSound, PreviewState,
    PreviewTempo,
};
pub use reason::{AppReason, DiskRefusal, PresetPlace, StopReason};
pub use recording::{
    KeptReason, RecordState, Recording, RecordingChange, StoredTake, StoredTakeState, TakeFate,
    TakeList, TakeResult, UnreadableTake,
};
pub use recovery::{
    EditCount, Protection, ProtectionChange, Recoverable, RecoveredNotes, RecoveredPerformance,
    RecoveredWork,
};
pub use reopening::{NotReopened, WhyNotReopened};
pub use request::{ImportTarget, Request, RequestClass, SlotRef};
pub use samples::{
    OutlinePart, SampleForm, SampleOutline, SampleState, SampleStatus, SamplesChange, TableOutline,
    MAX_OUTLINE_ONSETS, MAX_OUTLINE_POINTS,
};
pub use send_turn::{AppSetting, SendTurn, Sounding};
pub use server::{serve, serve_with, Reply, Server};
pub use several::{SeveralOrder, Spread, MAX_FILES_AT_ONCE};
pub use slice::{SliceBy, SliceCut, SliceOrder, SliceReport};
pub use song_recording::{
    beats as song_beats, KnobLeftOut, KnobLeftOutReason, PerformanceChange, PerformedNow,
    PerformedSpan, PerformedTrack, PunchedRange, SongRecorded, SongRecording,
};
pub use sounds::{
    SoundCount, SoundCursor, SoundEntry, SoundFolder, SoundFolderState, SoundIndex, SoundLeftOut,
    SoundOutline, SoundPage, SoundProblem, SoundQuery, SoundReport, SoundSeen, SoundShape,
    SoundSkip,
};
pub use summary::{
    AudioSummary, ClipSummary, ContentSummary, EnvelopeSummary, LineDetail, LineSummary,
    MasterSummary, OnScreen, PlacedClipSummary, PlacementSummary, ProjectSummary, TrackList,
    TrackSummary,
};
pub use table_cut::{TableCutOrder, TableCutReport, TableCycle, TableSource, TableWave};
pub use tempo::{
    ClipTempo, NoTempo, SoundTempo, TempoEstimate, TempoMatch, TempoOffer, TempoSource,
    MOST_HEARD_SECONDS,
};
pub use touch::{
    HandGrip, HandMove, InvalidHandGrip, MacroWritten, WriteRefusal, WriteRefusalReason, Writing,
    WritingHand,
};
pub use version::{written as protocol_name, PROTOCOL_MADE, PROTOCOL_VERSION};
pub use view::{ExternalChange, Looked, ReadAnswer, View};
