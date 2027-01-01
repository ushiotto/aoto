//! 音声デバイスと MIDI、試し聴き。

use crate::args::keys::KeyAction;
use crate::args::preset::PresetAction;
use crate::args::sound::SoundAction;
use crate::args::take::TakeAction;
use crate::args::values::{hex_byte, midi_inputs, Learn};
use crate::error::CliError;
use aoto_core::{PadRef, SceneRef, TrackRef};
use aoto_ipc::{
    AudioChange, BufferChoice, ChannelPair, DeviceChoice, Expected, InputChange, InputChannels,
    RateChoice, Request,
};
use clap::Subcommand;

/// 音声と MIDI の入出力。録ったテイク、プリセット、見つけた音も、ここに並ぶ。
#[derive(Debug, PartialEq, Subcommand)]
pub(crate) enum AudioAction {
    /// (--live のみ) 音声の状態を JSON で表示する: いまのデバイス・サンプルレート・バッファ・チャンネル数・左右を出している組、
    /// 動いているか ("state": running / stopped / failed と "reason")、間に合わなかった回数 ("xruns")、最近起きたこと ("events")、
    /// 鳴らしながら少しずつ読む音の、鳴らなかったところと読めない理由 (`long_sounds`)
    AudioStatus,
    /// (--live のみ) 出力デバイスの一覧と、それぞれで選べるサンプルレート・バッファの大きさを JSON で表示する
    AudioDevices,
    /// (--live のみ) いま出ている音の大きさを JSON で表示する。"meters" に、トラックごと (音量・パン・ミュートのあと) と
    /// マスター (最後の出力) の、直近 0.4 秒のピークと RMS (dBFS、[左, 右]。無音は null)、0 dB を超えたサンプルの数、
    /// 数でない値になったサンプルの数 (0 でなければ、エンジンの誤り)。
    /// "loudness" は、マスターの聞こえる大きさ (リミッターのあと、メトロノームの前。LUFS、測れなければ null): 直近 0.4 秒の
    /// "`momentary_lufs`"、直近 3 秒の "`short_term_lufs`"、再生を始めてからの全体の "`integrated_lufs`" と、そのあいだの、サンプルの
    /// あいだまで見たピーク "`true_peak_db`" (dBTP)。"`missing_ms`" が 0 でなければ、測れなかったところがあり、全体の値は途中のもの。
    /// 読むだけで、音もメーターも変えない (何度読んでも、ピークは消えない)
    Meters,
    /// (--live のみ) マスターの全体の大きさ (`integrated_lufs`) とピーク (`true_peak_db`) を、ここから測り直す。音は変わらない。
    /// 再生を始めたときは、ひとりでに測り直す (ループの折り返しと頭出しでは、測り直さない)
    MeterReset,
    /// (--live のみ) 音声の設定を変える。書いた項目だけが変わる。デバイスが受け付けない組み合わせは、何も変えずに断る
    /// (動いていた音は、止まらない)。設定はアプリの設定ファイルに残り、プロジェクトにも Undo にも入らない
    AudioSet {
        /// 出力デバイス。`default` (システムの既定の出力についていく) か、audio-devices の "id" (そのデバイスに固定する)
        #[arg(long, value_name = "DEVICE")]
        device: Option<DeviceChoice>,
        /// サンプルレート (Hz)。`default` なら、デバイスのいまのレート
        #[arg(long, value_name = "HZ")]
        sample_rate: Option<RateChoice>,
        /// バッファの大きさ (フレーム数)。`default` なら、デバイスの既定
        #[arg(long, value_name = "FRAMES")]
        buffer: Option<BufferChoice>,
        /// 左右を出す出力チャンネルの組。`1/2`、`3/4`、`5/6` … (audio-devices の "channels" までの、奇数とその次)。
        /// ほかのチャンネルは無音になる。いま使っている組は、audio-status の "stream" の "pair" (モノラルなら null)
        #[arg(long, value_name = "PAIR")]
        channels: Option<ChannelPair>,
        /// 録音に使う入力デバイス。`default` (録音を始めるときの、システムの既定の入力) か、audio-devices の "inputs" の "id"。
        /// 入力の 3 つは、出している音を止めずに変わり、次の録音から効く
        #[arg(long, value_name = "DEVICE")]
        input: Option<DeviceChoice>,
        /// 録音する入力チャンネル。1 つ (`1`、`2` …: モノラル) か、隣り合う 2 つ (`1/2`、`3/4` …: ステレオ)
        #[arg(long, value_name = "INPUTS")]
        input_channels: Option<InputChannels>,
        /// 録った音の位置の、手での直し (入力のフレーム数。±48000 まで)。正なら、録った音をそのぶん前に出す
        #[arg(long, value_name = "FRAMES", allow_hyphen_values = true)]
        record_offset: Option<i32>,
    },
    #[command(flatten)]
    Take(TakeAction),
    #[command(flatten)]
    Preset(PresetAction),
    #[command(flatten)]
    Sound(SoundAction),
    #[command(flatten)]
    Keys(KeyAction),
    /// (--live のみ) 音声の流れを、いまの設定で開き直す
    AudioRestart,
    /// (--live のみ) MIDI の入力の状態を JSON で表示する。"midi" に、つながっている入力 ("ports": "id"、名前、使っているか、
    /// 届いたメッセージの数と最後の 1 つ) と、選んである入力 ("inputs")。
    /// 弾いた音が鳴るのは、録音の対象にしたトラック (track-set-arm)。何も変えない
    MidiStatus,
    /// (--live のみ) 使う MIDI の入力を選ぶ。設定はアプリの設定ファイルに残り、プロジェクトにも Undo にも入らない
    MidiSet {
        /// `all` (すべて。あとからつないだものも)、`none` (使わない)、midi-status の "id" の並び
        #[arg(required = true, value_name = "INPUT")]
        inputs: Vec<String>,
    },
    /// (--live のみ) MIDI のバイト列を、鍵盤から届いたのと同じ道で流す。**起動中のアプリが、スピーカーから音を出す**
    /// (録音の対象にしたトラックで。離すメッセージを送るまで鳴り続ける): `aoto --live midi-send 90 3C 64` で発音、
    /// `aoto --live midi-send 80 3C 00` で消音、`aoto --live midi-send B0 7B 00` ですべて離す。
    /// 使えるのは 8n (消音)、9n (発音)、Bn (コントロールチェンジ)、En (ピッチベンド)。発音と消音を 1 度に送ると、音は出ない
    MidiSend {
        /// 16 進 2 桁のバイト (1〜256 個)
        #[arg(value_name = "HEX", value_parser = hex_byte)]
        bytes: Vec<u8>,
    },
    /// (--live のみ) 入力の音を、起動中のアプリのスピーカーで聞き始める (true)・やめる (false)。**マイクを開き、音を出す**。聞こえるのは、
    /// track-set-monitor で選んであるトラックだけ。アプリを終えるか、別のプロジェクトを開くと終わり、ファイルには残らない。
    /// マイクとスピーカーが近いと、音が回って大きく鳴る (ハウリング): ヘッドホンで聞く。
    /// どうなったかは audio-status の "monitoring" ("state"、`"latency_ms"`、途切れた回数 "underruns"、捨てた回数 "overruns")
    MonitorListen {
        #[arg(action = clap::ArgAction::Set)]
        listening: bool,
        /// 聞き始めるときに要る: audio-status の "monitoring" の "turn"。--expected-document (show の "document") も要る。
        /// どちらかがいまと違えば、断る (遅れて届いた依頼で、マイクの音を出さない)。やめるときは要らない
        #[arg(long, value_name = "N")]
        turn: Option<u32>,
    },
    /// (--live のみ) 次に動かしたつまみ・パッドを、TARGET に割り当てる (mapping-add として足される。Undo できる)。
    /// 待っているあいだは midi-status の "learning" に TARGET が出る。機器がなくても、midi-send で覚えさせられる:
    /// `aoto --live midi-learn master_volume` のあと `aoto --live midi-send B0 07 40` で、どの入力の 1/cc/7 でも動く割り当てになる
    MidiLearn {
        /// 割り当てる先 (書き方は mapping-add --help) か、`off` (待つのをやめる)
        #[arg(value_name = "TARGET")]
        target: Learn,
        /// この番号の待ち (midi-status の "learns") が続いているときだけ。別の誰かが待ち始めていたら、何も変えない
        #[arg(long, value_name = "NUMBER")]
        only: Option<u32>,
    },
    /// (--live のみ) ドラムのパッドを 1 度鳴らす。**起動中のアプリが、スピーカーから音を出す**。何も変えず、クリップにも録っているノートにも入らない。
    /// 名指したパッドが、トラックの加工と音量を通って鳴る: 録音の対象でなくても、曲が止まっていてもよく、ノートのデバイス (コードなど) は通らない。
    /// 同じパッドと、同じグループの鳴っている音は止まる。押さえているあいだだけ鳴るパッドは、250 ms で離す。
    /// ミュートしたパッドと、音がない (読み込めていない) パッドは断る
    PadPlay {
        /// トラック (番号か id:<n>)
        track: TrackRef,
        /// パッド (番号か id:<n>。一覧は show の tracks の pads)
        pad: PadRef,
        /// 強さ (1 から 127)
        #[arg(long, value_name = "N", default_value_t = 100)]
        velocity: u8,
    },
    /// (--live のみ) オーディオクリップの音の一部を聞く (切る前のスライス)。**起動中のアプリが、スピーカーから音を出す**。何も変えない。
    /// 音声ファイルのままの音 (もとの高さと速さ) が、試し聞きの大きさ (sound-play-set) で鳴る: クリップの音量・高さ・ワープも、
    /// トラックの加工も通らない。音を読み込んでいなくても鳴る。止めるのは sound-stop。フレームは clip-slice --dry-run の答えのもの。
    /// 読むのは答えたあとなので、音のファイルやフォルダがない・読めないことは、このコマンドの終わり方には出ない: audio-status の preview の sound の state に出る
    ClipHear {
        /// トラック (番号か id:<n>)
        track: TrackRef,
        /// クリップのシーン (番号か id:<n>)
        scene: SceneRef,
        /// 音声ファイルの、このフレームから
        #[arg(long, value_name = "FRAME")]
        start: u64,
        /// このフレームの手前まで
        #[arg(long, value_name = "FRAME")]
        end: u64,
        /// 0 dBFS を超えるところがあっても、止めずに鳴らす
        #[arg(long)]
        over: bool,
    },
}

impl AudioAction {
    pub(crate) fn request(&self, expected: Expected) -> Result<Request, CliError> {
        Ok(match self {
            Self::AudioStatus => Request::AudioStatus,
            Self::AudioDevices => Request::AudioDevices,
            Self::Meters => Request::Meters,
            Self::MeterReset => Request::MeterReset,
            Self::AudioSet {
                device,
                sample_rate,
                buffer,
                channels,
                input,
                input_channels,
                record_offset,
            } => Request::audio_set(AudioChange {
                device: device.clone(),
                sample_rate: *sample_rate,
                buffer: *buffer,
                pair: *channels,
                input: InputChange {
                    device: input.clone(),
                    channels: *input_channels,
                    offset_frames: *record_offset,
                },
            }),
            Self::Take(action) => action.request(expected),
            Self::Preset(action) => action.request(expected)?,
            Self::Sound(action) => action.request(expected)?,
            Self::Keys(action) => action.request(expected),
            Self::AudioRestart => Request::audio_restart(),
            Self::MidiStatus => Request::MidiStatus,
            Self::MidiSet { inputs } => Request::midi_set(midi_inputs(inputs)),
            Self::MidiSend { bytes } => Request::midi_send(bytes.clone()),
            Self::MonitorListen { listening, turn } => Request::MonitorListen {
                listening: *listening,
                turn: *turn,
                expected,
            },
            Self::ClipHear {
                track,
                scene,
                start,
                end,
                over,
            } => Request::ClipHear {
                track: *track,
                scene: *scene,
                start: *start,
                end: *end,
                over: *over,
                expected,
            },
            Self::PadPlay {
                track,
                pad,
                velocity,
            } => Request::PadPlay {
                track: *track,
                pad: *pad,
                velocity: *velocity,
                expected,
            },
            Self::MidiLearn { target, only } => Request::MidiLearn {
                target: target.0,
                only: *only,
                expected,
            },
        })
    }
}
