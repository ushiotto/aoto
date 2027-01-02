//! 音を鳴らす側に頼むことの形。鳴らすのは、アプリ本体。

use crate::document::Document;
use crate::plays::Play;
use aoto_core::{Beats, ClipId, LaunchReport, MappedTo, MidiMessage, PadId, TakeEnd, TrackId};
use aoto_engine::jot::Jot;
use aoto_engine::marks::PlayedMark;
use aoto_ipc::{
    AudioChange, AudioRefusal, AudioReport, Heard, LongSounds, MidiInputs, PreviewChange, Reduction,
};
use aoto_recording::{Husk, Reel};

#[cfg(doc)]
use crate::App;
#[cfg(doc)]
use aoto_ipc::Request;

/// 音声の依頼 ([`Request`] の `audio_*`) の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioAsk<'a> {
    /// いまの状態。
    Status,
    /// 出力デバイスの一覧。
    Devices,
    /// いま出ている音の大きさ。
    Meters,
    /// マスターの全体の大きさとピークを、ここから測り直す。いつでも通る。
    MeterReset,
    /// 設定を変える。
    Set(&'a AudioChange),
    /// いまの設定で開き直す。
    Restart,
    /// 入力の音を、いまの文書で聞き始める。`turn` は、頼んだ人が見ていた番号で、いまと違えば断る。
    Listen { turn: u32 },
    /// 聞くのをやめる。いつでも通る。
    Quiet,
    /// MIDI の入力のこと。答えの `midi` に、状態を入れる。
    Midi(MidiAsk<'a>),
    /// 試し聞きを止める。いつでも通る。
    Hush,
    /// ドラムのパッドを 1 度鳴らす (鳴るパッドだと、確かめてある)。
    Pad {
        track: TrackId,
        pad: PadId,
        velocity: u8,
    },
    /// 試し聞きの設定を変える。
    Preview(PreviewChange),
}

/// MIDI の依頼 ([`Request`] の `midi_*`) の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiAsk<'a> {
    /// いまの状態。
    Status,
    /// 使う入力を選ぶ。
    Set(&'a MidiInputs),
    /// 機器から届いたのと同じ道で、流す (検査は済んでいる)。
    Send(&'a [MidiMessage]),
    /// 次に動いたつまみ・パッドを割り当てる先 (`None` なら、待つのをやめる)。`only` があれば、その番号の待ちのときだけ。
    Learn {
        target: Option<MappedTo>,
        only: Option<u32>,
    },
}

/// 音を鳴らす側。[`App`] が、変わったあとの文書と、音声の依頼を渡す先。
///
/// どちらも [`App::execute`] の中から、`App` を `&mut` で借りたまま呼ばれる (アプリ本体では、`App` を入れた `Mutex` を
/// 持ったまま)。だから、この中では **`App` に戻らない** (同じ `App` の `execute` や `document` を呼ぶと、自分を待って止まる)。
///
/// 文書を受け取るだけの関数 (`|document| …`) を渡す [`App::new`] は、音声の依頼を、どれも
/// [`AudioRefusal::needs_app`] で断る (テストと、プロジェクトファイルに対する実行)。
pub trait Sound: Send {
    /// いまの文書を鳴らす。最初の状態と、プロジェクト・再生の状態・世代のどれかが変わりうる依頼が通るたびに、ちょうど 1 度。
    /// **待たない** (ファイル・通信・ほかのロックを待つあいだ、画面と CLI からの依頼がすべて止まる)。
    fn publish(&mut self, document: &Document);

    /// 音声の依頼を実行する。`document` は、いまの文書 (流れを開き直したら、これを鳴らす)。
    /// デバイスを開き直すあいだは待ってよい (そのあいだ、ほかの依頼は待つ)。
    ///
    /// # Errors
    ///
    /// 断るとき。その場合、設定も流れも変えない。
    fn audio(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal>;

    /// 取り込んでいない音 `play` を、いまの文書のあいだ鳴らし始める (試し聞き)。前の音は止める。`over` なら、0 dBFS を超えても止めない。
    /// **待たない**: 読むのは、別のスレッド。どうなったかは、答えの状態と、そのあとの状態に出る。
    ///
    /// # Errors
    ///
    /// 断るとき。前の音は、鳴ったまま。
    fn play(
        &mut self,
        play: Play,
        over: bool,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let _ = (play, over, document);
        Err(AudioRefusal::needs_app())
    }

    /// 試し聞きが鳴っていれば、止める。待たない。
    fn hush(&mut self) {}

    /// 音声スレッドが最後に書いた再生位置。音声の流れを持たなければ `None` (答えには、命じた位置が載る)。
    /// `document` は、いまの文書 (流れがないあいだは、次に流れを開いたらどこから続くかを、これで決める)。
    /// 数を読むだけ (待たない)。
    fn playhead(&self, document: &Document) -> Option<Heard> {
        let _ = document;
        None
    }

    /// `document` のコンプレッサーとリミッターが、いま下げている量。音声の流れを持たないか、読めなければ空 (0 は、下げていないこと)。
    /// 数を読むだけ (待たない)。
    fn reductions(&self, document: &Document) -> Vec<Reduction> {
        let _ = document;
        Vec::new()
    }

    /// 鳴らしながら少しずつ読む音の、うまくいっていないこと。音声の流れを持たなければ、何もない。読むだけ (待たない)。
    fn long_sounds(&self) -> LongSounds {
        LongSounds::default()
    }

    /// 入力を開いて、録音を始める。`document` は、頼まれた文書。入力が届き始めたら、エンジンに、いつ始めるかを頼む。
    /// 返すのは、書く側。開けたかどうかは、まだ分からない ([`aoto_recording::Stage::Opening`])。**待たない**。
    ///
    /// # Errors
    ///
    /// 断るとき (出力の流れがない、入力デバイスがない、など)。何も開いていない。
    fn start_recording(&mut self, document: &Document) -> Result<Reel, AudioRefusal> {
        let _ = document;
        Err(AudioRefusal::needs_app())
    }

    /// 録音を、次の境で終えるよう頼む。録音していなければ、何もしない。待たない。
    fn stop_recording(&mut self) {}

    /// 録音は終わった。入力を閉じ、`husk` を、コールバックの側が壊れるまで持っておく。
    fn end_recording(&mut self, husk: Husk) -> InputEnd {
        drop(husk);
        InputEnd::default()
    }

    /// 演奏の印 ([`aoto_engine::marks`]) を頼む。`document` は、いまの文書。待たない。
    ///
    /// # Errors
    ///
    /// 断るとき (出力の流れがない)。何も頼んでいない。
    fn start_performance(&mut self, document: &Document) -> Result<(), AudioRefusal> {
        let _ = document;
        Err(AudioRefusal::needs_app())
    }

    /// 演奏の印を、いま終える。返すのは、まだ読んでいなかった印。もう終わっていたのでなければ、最後は `why` の終わりの印。待たない。
    fn end_performance(&mut self, why: TakeEnd) -> Vec<PlayedMark> {
        let _ = why;
        Vec::new()
    }

    /// 前に読んでから届いた演奏の印。始めたら、終わりの印が、必ず 1 度、最後に出る (流れがなくなっても)。待たない。
    fn performed(&mut self) -> Vec<PlayedMark> {
        Vec::new()
    }

    /// `track` で弾いた鍵の印 ([`aoto_engine::jot`]) を頼む。`into` は、重ねるクリップ。`document` は、いまの文書。待たない。
    ///
    /// # Errors
    ///
    /// 断るとき (出力の流れがない)。何も頼んでいない。
    fn start_notes(
        &mut self,
        document: &Document,
        track: TrackId,
        into: Option<ClipId>,
    ) -> Result<(), AudioRefusal> {
        let _ = (document, track, into);
        Err(AudioRefusal::needs_app())
    }

    /// 弾いた鍵の印を、終えるところ (新しいクリップなら次の境界、重ねているならすぐ) で終える。終わりの印は、[`noted`](Self::noted) で
    /// 届く。待たない。
    fn stop_notes(&mut self) {}

    /// 弾いた鍵の印を、いま終える。返すのは、まだ読んでいなかった印。もう終わっていたのでなければ、最後は `why` の終わりの印。待たない。
    fn end_notes(&mut self, why: TakeEnd) -> Vec<Jot> {
        let _ = why;
        Vec::new()
    }

    /// 前に読んでから届いた、弾いた鍵の印。始めたら、終わりの印が、必ず 1 度、最後に出る (流れがなくなっても)。待たない。
    fn noted(&mut self) -> Vec<Jot> {
        Vec::new()
    }

    /// 弾いた鍵を書き取っている最中なら、いまの、印の拍。数を読むだけ (待たない)。
    fn noting_at(&self) -> Option<Beats> {
        None
    }

    /// 多すぎて音にならなかった、鍵の動きの数 (アプリが起きてから)。
    fn lost_keys(&self) -> u32 {
        0
    }

    /// 音声スレッドが、`document` の起動の依頼をどこまで当てたか。コマンドを実行する前に読み、当て終わった依頼を消す
    /// ([`aoto_core::Session::with_settled_launches`])。数を読むだけ (待たない)。
    fn launches(&self, document: &Document) -> Acknowledged {
        let _ = document;
        Acknowledged {
            report: LaunchReport::default(),
            idle: true,
        }
    }
}

/// 録音の入力がどう終わったか ([`Sound::end_recording`])。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputEnd {
    /// 入力を使えなかったなら、その理由。`not_playing` は「始まらないまま出力が止まった」で、音が録れていれば当てはまらない。
    pub refusal: Option<AudioRefusal>,
    /// 流れが知らせた、取りこぼしの回数。
    pub xruns: u32,
}

/// 起動の依頼の受け取り状況 ([`Sound::launches`])。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acknowledged {
    /// どこまで当て、何が鳴り、何が待っているか。
    pub report: LaunchReport,
    /// 受け取るものが、いまは無いか (音声の流れが開いていない)。真なら、置き換えられた依頼は、当たるのを待たずに消せる。
    pub idle: bool,
}

/// 文書を受け取るだけの、音声デバイスを持たない「音を鳴らす側」。
pub(crate) struct Publish<F>(pub(crate) F);

impl<F: FnMut(&Document) + Send> Sound for Publish<F> {
    fn publish(&mut self, document: &Document) {
        (self.0)(document);
    }

    fn audio(
        &mut self,
        _ask: AudioAsk<'_>,
        _document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }
}
