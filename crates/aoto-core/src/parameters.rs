//! デバイスのパラメータ: 名前 ([`ParamId`])、値 ([`ParamValue`])、決まり ([`ParamDescriptor`])。
//!
//! # 1 つの表
//!
//! パラメータの範囲・単位・既定値・目盛り・動く時間は、[`ParamId::descriptor`] の表だけが持つ。
//! コマンドの検査 ([`ParamDescriptor::check`])、読み込んだファイルの検査、CLI のヘルプ、`show` が返す一覧
//! ([`Catalog`])、画面のつまみは、どれもこの表を読む。範囲を別の場所に書かない。
//!
//! # 値
//!
//! 値は数か、選択肢 (音源・サンプラーの鳴らし方・歪みの種類・フィルターの種類・スイッチ・サチュレーターの形・ディレイの間隔と行き来・大きさの測り方・スケールの主音と種類・アルペジエーターの順) のどれか。JSON では数か文字列、CLI でも同じ書き方
//! (`-3`、`lowpass`)。選択肢の名前は、種類をまたいで重ならない (重なると、どの種類の値か決まらない。
//! `every_choice_of_the_table_is_read_back_from_its_name` が確かめる)。
//!
//! 通らない値 (範囲の外、数でないもの、そのパラメータの選択肢でないもの、そのデバイスにないパラメータ) は、
//! 型つきのエラー ([`ParamError`]) で断り、何も変えない。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::choices::{
    AnalogFilter, AnalogWave, BandSwitch, Distortion, Filter, FmShape, Instrument, SampleMode,
    SatShape, WaveTable,
};
use crate::devices::{DeviceKind, PadSettings};
use crate::dynamics::{Detector, MAX_LOOKAHEAD_MS};
use crate::echo::{DelayMode, DelaySync};
use crate::note_devices::{ArpStyle, ScaleOutside, ScaleRoot, ScaleType};
use crate::pads::Pad;
use crate::project::SameBits;
use crate::time::SampleRate;

/// パラメータの名前。どれも、1 つの種類のデバイス ([`ParamId::device`]) のもの。
///
/// 足したら、[`ParamId::descriptor`] と [`DeviceKind::params`]、デバイスの値の読み書き
/// ([`crate::DeviceSettings::get`]) に書くまでコンパイルが通らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum ParamId {
    /// 音源の種類 (saw、kick、hat、sampler、drums、fm、wavetable、analog)
    Instrument,
    /// サンプラーの、鳴らす区間の始まり (サンプルの長さに対する割合)
    SmpStart,
    /// サンプラーの、鳴らす区間の終わり (サンプルの長さに対する割合)。始まりより前なら鳴らない
    SmpEnd,
    /// サンプラーの、もとの速さで鳴るノート番号。ドラムのパッドは、どのノートで鳴らしても 60 で弾いたものとして読むので、60 が元の高さ (72 で 1 オクターブ下がる)
    SmpRoot,
    /// サンプラーの音程の微調整 (セント)
    SmpFine,
    /// サンプラーの鳴らし方 (`gated` は鍵を離すまで、`one_shot` は離しても区間の終わりまで。`one_shot` はループしない)
    SmpMode,
    /// サンプラーの逆再生 (disabled、enabled)
    SmpReverse,
    /// サンプラーのループ (disabled、enabled)
    SmpLoop,
    /// サンプラーのループの始まり (サンプルの長さに対する割合。鳴らす区間の中に寄せる)
    SmpLoopStart,
    /// サンプラーのループの終わり (サンプルの長さに対する割合。鳴らす区間の中に寄せる)。始まりより前ならループしない
    SmpLoopEnd,
    /// サンプラーのループのつなぎの長さ (ms)。ループの始まりより前の音で足りるぶんまで。0 なら、つながずにそのまま折り返す (波形 1 周のループ)
    SmpLoopFadeMs,
    /// サンプラーとシンセの音量の立ち上がり (ms)。`amp_attack_ms` とも書ける
    #[cfg_attr(feature = "cli", value(alias = "amp_attack_ms"))]
    SmpAttackMs,
    /// サンプラーとシンセの音量が、サステインまで下がる時間 (ms)。`amp_decay_ms` とも書ける
    #[cfg_attr(feature = "cli", value(alias = "amp_decay_ms"))]
    SmpDecayMs,
    /// サンプラーとシンセの、鍵を押さえているあいだの音量。`amp_sustain` とも書ける
    #[cfg_attr(feature = "cli", value(alias = "amp_sustain"))]
    SmpSustain,
    /// サンプラーとシンセの、鍵を離してから消えるまでの時間 (ms)。`amp_release_ms` とも書ける
    #[cfg_attr(feature = "cli", value(alias = "amp_release_ms"))]
    SmpReleaseMs,
    /// サンプラーとシンセの音量 (dB)。ノートの強さ 127 で、もとの音にこれを掛けた大きさ。`amp_gain_db` とも書ける
    #[cfg_attr(feature = "cli", value(alias = "amp_gain_db"))]
    SmpGainDb,
    /// FM の、変調する波の高さ (ノートの何倍か)。整数なら倍音、端数なら金属のような音
    FmRatio,
    /// FM の、変調する波の高さの微調整 (セント)。音がゆっくりうねる
    FmFine,
    /// FM の変調の深さ (ラジアン)。深いほど明るい。高いノートや大きい比では、出せる高さを超えた倍音が折り返して、雑音に近づく (止めない)
    FmIndex,
    /// FM の、変調する波の形 (smooth、square)
    FmShape,
    /// FM の、変調の深さの立ち上がり (ms)
    FmAttackMs,
    /// FM の、変調の深さがサステインまで下がる時間 (ms)
    FmDecayMs,
    /// FM の、鍵を押さえているあいだの変調の深さ (`fm_index` に対する割合)
    FmSustain,
    /// ウェーブテーブルの表 (shapes、hollow、sync、vowel、steps、comb、clang、static)
    WtTable,
    /// ウェーブテーブルの、表の中の位置。0 が最初の波形、1 が最後の波形
    WtPosition,
    /// ウェーブテーブルの、波形を周期の頭へ寄せる強さ。強いほど鋭い。高いノートでは、出せる高さを超えた倍音が折り返して、雑音に近づく (止めない)
    WtWarp,
    /// ウェーブテーブルの、包絡が位置を動かす幅。負なら、手前の波形へ
    WtAmount,
    /// ウェーブテーブルの、位置の包絡の立ち上がり (ms)
    WtAttackMs,
    /// ウェーブテーブルの、位置の包絡がサステインまで下がる時間 (ms)
    WtDecayMs,
    /// ウェーブテーブルの、鍵を押さえているあいだの位置の包絡 (`wt_amount` に対する割合)
    WtSustain,
    /// アナログシンセの、1 つめの波 (sawtooth、pulse、triangle、`sine_wave`)
    AnWave1,
    /// アナログシンセの、2 つめの波 (sawtooth、pulse、triangle、`sine_wave`)
    AnWave2,
    /// アナログシンセの、2 つめの波の大きさ。0 なら鳴らさない
    AnLevel2,
    /// アナログシンセの、2 つめの波の高さ (半音)
    AnSemi2,
    /// アナログシンセの、2 つめの波の細かいずれ (セント)。少しずらすと、うなる
    AnFine2,
    /// アナログシンセの、矩形波の幅 (1 周期のうち、上にいる割合)。三角波では、頂点の位置
    AnWidth,
    /// アナログシンセの、1 オクターブ下の矩形波の大きさ
    AnSub,
    /// アナログシンセの、雑音の大きさ
    AnNoise,
    /// アナログシンセのフィルターの形 (lp12、bp12、hp12、ladder)
    AnFilter,
    /// アナログシンセのフィルターのカットオフ (Hz)
    AnCutoffHz,
    /// アナログシンセのフィルターのレゾナンス。ladder では、0.89 より上で、フィルターが自分で鳴り出す (止めない)
    AnResonance,
    /// アナログシンセの、ladder に入れる前のゲイン (dB)。上げるほど歪む。ほかの形では効かない
    AnDriveDb,
    /// アナログシンセの、カットオフがノートの高さについていく割合。真ん中の C で、`an_cutoff_hz` のまま
    AnTrack,
    /// アナログシンセの、包絡がカットオフを動かす幅 (半音)。負なら、下へ
    AnAmount,
    /// アナログシンセの、カットオフの包絡の立ち上がり (ms)
    AnAttackMs,
    /// アナログシンセの、カットオフの包絡がサステインまで下がる時間 (ms)
    AnDecayMs,
    /// アナログシンセの、鍵を押さえているあいだのカットオフの包絡 (`an_amount` に対する割合)
    AnSustain,
    /// ドラムのパッドの左右の位置。-1 が左、0 が中央、1 が右
    PadPan,
    /// ドラムのパッドのミュート (disabled、enabled)
    PadMute,
    /// ドラムのパッドのチョークの組 (1 から 8)。同じ組の別のパッドが鳴ると、鳴っていた音を止める。0 なら、どの組にも入らない
    PadChoke,
    /// 歪みの入力ゲイン (dB)。0 で歪みなし
    DriveDb,
    /// 歪みの種類 (fold、clip)
    Distortion,
    /// ビットクラッシャーのビット数。0 でオフ
    CrushBits,
    /// ビットクラッシャーのサンプルレート (Hz)。0 でオフ
    CrushRateHz,
    /// フィルターの種類 (off、lowpass、highpass、bandpass)
    Filter,
    /// フィルターのカットオフ (Hz)
    CutoffHz,
    /// フィルターのレゾナンス
    Resonance,
    /// 音量 (dB)
    GainDb,
    /// EQ のローカット (disabled、enabled)
    EqLowCut,
    /// EQ のローカットの周波数 (Hz)
    EqLowCutHz,
    /// EQ のローカットの Q
    EqLowCutQ,
    /// EQ のローシェルフ (disabled、enabled)
    EqLowShelf,
    /// EQ のローシェルフの周波数 (Hz)
    EqLowShelfHz,
    /// EQ のローシェルフのゲイン (dB)
    EqLowShelfDb,
    /// EQ のローシェルフの Q
    EqLowShelfQ,
    /// EQ のベル 1 (disabled、enabled)
    EqBell1,
    /// EQ のベル 1 の周波数 (Hz)
    EqBell1Hz,
    /// EQ のベル 1 のゲイン (dB)
    EqBell1Db,
    /// EQ のベル 1 の Q
    EqBell1Q,
    /// EQ のベル 2 (disabled、enabled)
    EqBell2,
    /// EQ のベル 2 の周波数 (Hz)
    EqBell2Hz,
    /// EQ のベル 2 のゲイン (dB)
    EqBell2Db,
    /// EQ のベル 2 の Q
    EqBell2Q,
    /// EQ のハイシェルフ (disabled、enabled)
    EqHighShelf,
    /// EQ のハイシェルフの周波数 (Hz)
    EqHighShelfHz,
    /// EQ のハイシェルフのゲイン (dB)
    EqHighShelfDb,
    /// EQ のハイシェルフの Q
    EqHighShelfQ,
    /// EQ のハイカット (disabled、enabled)
    EqHighCut,
    /// EQ のハイカットの周波数 (Hz)
    EqHighCutHz,
    /// EQ のハイカットの Q
    EqHighCutQ,
    /// サチュレーターの歪みの形 (tanh、hard、sine、diode)。sine は、高い音に強いドライブをかけると、4 倍のレートでも折り返し雑音を抑えられない (4990 Hz に +36 dB で、音程のない雑音になる)
    SatShape,
    /// サチュレーターの入力ゲイン (dB)
    SatDriveDb,
    /// サチュレーターの、歪ませたあとの音量 (dB)
    SatOutputDb,
    /// サチュレーターの、歪ませた音の割合 (0 で元の音だけ、1 で歪ませた音だけ)
    SatMix,
    /// ディレイの間隔を、拍で決めるか (free で `delay_time_ms`、1/32 から 1/1 で音符の長さ。d は付点、t は 3 連。2 秒を超える長さは、収まるまで半分にする)
    DelaySync,
    /// ディレイの間隔 (ms)。`delay_sync` が free のときに効く。鳴らしながら変えると、前の間隔の音と新しい間隔の音を 20 ms かけてつなぐ (音の高さは変わらない)
    DelayTimeMs,
    /// ディレイの左右のずれ (ms)。正なら右が、負なら左が、そのぶん遅い
    DelayOffsetMs,
    /// ディレイの行き来 (stereo で左右別々、`ping_pong` で左右交互)
    DelayMode,
    /// ディレイのフィードバック (1 で 100 %)。1 以上では消えずに鳴り続ける。戻す音は 0 dB を超えたところから曲がり、+6 dB より大きくならない
    DelayFeedback,
    /// ディレイの、繰り返すたびに通るローカット (Hz)
    DelayLowCutHz,
    /// ディレイの、繰り返すたびに通るハイカット (Hz)
    DelayHighCutHz,
    /// ディレイの、やまびこの割合 (0 で元の音だけ、1 でやまびこだけ。リターンでは 1)
    DelayMix,
    /// リバーブの部屋の大きさ
    ReverbSize,
    /// リバーブの残響時間 (-60 dB まで減る秒数)
    ReverbDecayS,
    /// リバーブの高い音の減りの早さ (0 で低い音と同じ、1 で 8 kHz が 10 倍早く消える)
    ReverbDamping,
    /// リバーブの、響き始めるまでの間 (ms)
    ReverbPreDelayMs,
    /// リバーブの左右の広がり (0 でモノラル)
    ReverbWidth,
    /// リバーブの、響きの割合 (0 で元の音だけ、1 で響きだけ。リターンでは 1)
    ReverbMix,
    /// コーラスの揺れの速さ (Hz)。曲の位置にもテンポにも合わせない
    ChorusRateHz,
    /// コーラスの揺れの幅 (ms)。12 ms の遅れを中心に、前後へこれだけ揺れる。音の高さの揺れは、速さと幅を掛けたぶん
    ChorusDepthMs,
    /// コーラスの声の数。声どうしは、同じ速さで、揺れの別のところにいる
    ChorusVoices,
    /// コーラスの左右の広がり (右の揺れを、左からどれだけずらすか。0 で左右が同じに揺れる)
    ChorusSpread,
    /// コーラスが揺らさない低音の上の端 (Hz)。これより下は、混ぜる割合によらず、元の音のまま出る。オフ (0) なら、全部を揺らす。
    /// リターンではオフにする (入れておくと、低音が、元のトラックのものと重なって 2 倍になる)。
    /// 割合が 1 で幅が浅いときも、オフにする (端の近くの音が抜ける)
    ChorusDryBelowHz,
    /// コーラスの、揺れた声の割合 (0 で元の音だけ、1 で揺れた声だけ: ビブラート。リターンでは 1)
    ChorusMix,
    /// コンプレッサーのしきい値 (dB)。鍵の大きさがこれを超えたぶんを下げる
    CompThresholdDb,
    /// コンプレッサーのレシオ (4 なら、しきい値を 4 dB 超えた音を 1 dB 超えるところまで下げる。1 で下げない、100 でほぼ頭打ち)
    CompRatio,
    /// コンプレッサーのニー (dB)。しきい値の前後のこの幅で、なめらかに効き始める。0 で角
    CompKneeDb,
    /// コンプレッサーのアタック (ms)。下げる量が、目標の 63 % に着くまでの時間
    CompAttackMs,
    /// コンプレッサーのリリース (ms)。下げた量が、37 % まで戻る時間
    CompReleaseMs,
    /// コンプレッサーの先読み (ms)。鍵を、音よりこれだけ先に見る。変えても、音の遅れは変わらない (いつも 1.5 ms)
    CompLookaheadMs,
    /// コンプレッサーの大きさの測り方 (peak、rms)
    CompDetector,
    /// コンプレッサーの左右のつながり (1 で大きいほうに合わせて左右を同じだけ下げる、0 で別々)
    CompLink,
    /// コンプレッサーの、鍵にだけ掛けるローカット (disabled、enabled)
    CompKeyLowCut,
    /// コンプレッサーの、鍵のローカットの周波数 (Hz)
    CompKeyLowCutHz,
    /// コンプレッサーの、鍵にだけ掛けるハイカット (disabled、enabled)
    CompKeyHighCut,
    /// コンプレッサーの、鍵のハイカットの周波数 (Hz)
    CompKeyHighCutHz,
    /// コンプレッサーの、下げたあとの音量 (dB)
    CompMakeupDb,
    /// コンプレッサーの、下げた音の割合 (0 で元の音だけ、1 で下げた音だけ。あいだは並列コンプレッション)
    CompMix,
    /// リミッターの入力ゲイン (dB)。押し込むほど、頭打ちが深くなる
    LimInputDb,
    /// リミッターの天井 (dB)。どのサンプルも、これを超えない (サンプルのあいだの山は見ない)
    LimCeilingDb,
    /// リミッターのリリース (ms)。下げた量が、37 % まで戻る時間
    LimReleaseMs,
    /// スケールの、押さえた音を先に動かす半音の数。動かしてから、スケールに合わせる (出る音は、いつもスケールの中)
    ScaleTranspose,
    /// スケールの主音 (c、c#、d、d#、e、f、f#、g、g#、a、a#、b)
    ScaleRoot,
    /// スケールの種類 (chromatic は 12 音すべて: 移調だけに使う)
    ScaleType,
    /// スケールの外の音をどうするか (nearest でいちばん近いスケールの音へ、同じ近さなら低いほう。drop で鳴らさない)
    ScaleOutside,
    /// コードの、足す音 1 (押さえた音からの半音の数)。0 なら足さない
    Chord1,
    /// コードの、足す音 1 の強さ (押さえた音の強さに掛ける割合)。0 なら鳴らさない
    Chord1Vel,
    /// コードの、足す音 2 (押さえた音からの半音の数)。0 なら足さない
    Chord2,
    /// コードの、足す音 2 の強さ (押さえた音の強さに掛ける割合)。0 なら鳴らさない
    Chord2Vel,
    /// コードの、足す音 3 (押さえた音からの半音の数)。0 なら足さない
    Chord3,
    /// コードの、足す音 3 の強さ (押さえた音の強さに掛ける割合)。0 なら鳴らさない
    Chord3Vel,
    /// コードの、足す音 4 (押さえた音からの半音の数)。0 なら足さない
    Chord4,
    /// コードの、足す音 4 の強さ (押さえた音の強さに掛ける割合)。0 なら鳴らさない
    Chord4Vel,
    /// コードの、足す音 5 (押さえた音からの半音の数)。0 なら足さない
    Chord5,
    /// コードの、足す音 5 の強さ (押さえた音の強さに掛ける割合)。0 なら鳴らさない
    Chord5Vel,
    /// コードの、足す音 6 (押さえた音からの半音の数)。0 なら足さない
    Chord6,
    /// コードの、足す音 6 の強さ (押さえた音の強さに掛ける割合)。0 なら鳴らさない
    Chord6Vel,
    /// アルペジエーターの 1 ステップの長さ (1/32 から 1/1 の音符。d は付点、t は 3 連)
    ArpRate,
    /// アルペジエーターがたどる順 (up、down、`up_down`、played で弾いた順、chord ですべて同時、random で `arp_seed` のくじ)
    ArpStyle,
    /// アルペジエーターの、1 ステップのうち鳴っている割合
    ArpGate,
    /// アルペジエーターが上へ広げるオクターブの数 (1 なら、押さえた音だけ)
    ArpOctaves,
    /// アルペジエーターの、指を離しても、次に弾き始めるまで続けるか (disabled、enabled)
    ArpHold,
    /// アルペジエーターの、新しく弾くたびに並びを頭から始めるか (disabled、enabled)。disabled なら、並びは曲の位置で決まる
    ArpRetrigger,
    /// アルペジエーターの random のくじの種。同じ種なら、いつも同じ並び
    ArpSeed,
}

/// パラメータの値。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    untagged,
    expecting = "a number, or the name of a choice (an instrument, a sample mode, a distortion, a filter, a switch, a saturator shape, a delay time, a delay mode, a detector, a scale root, a scale, a rule for notes outside it or an arpeggio style)"
)]
pub enum ParamValue {
    Number(f32),
    Instrument(Instrument),
    Distortion(Distortion),
    Filter(Filter),
    BandSwitch(BandSwitch),
    SatShape(SatShape),
    FmShape(FmShape),
    WaveTable(WaveTable),
    AnalogWave(AnalogWave),
    AnalogFilter(AnalogFilter),
    DelaySync(DelaySync),
    DelayMode(DelayMode),
    SampleMode(SampleMode),
    Detector(Detector),
    ScaleRoot(ScaleRoot),
    ScaleType(ScaleType),
    ScaleOutside(ScaleOutside),
    ArpStyle(ArpStyle),
}

impl From<ScaleRoot> for ParamValue {
    fn from(value: ScaleRoot) -> Self {
        Self::ScaleRoot(value)
    }
}

impl From<ScaleType> for ParamValue {
    fn from(value: ScaleType) -> Self {
        Self::ScaleType(value)
    }
}

impl From<ScaleOutside> for ParamValue {
    fn from(value: ScaleOutside) -> Self {
        Self::ScaleOutside(value)
    }
}

impl From<ArpStyle> for ParamValue {
    fn from(value: ArpStyle) -> Self {
        Self::ArpStyle(value)
    }
}

impl From<Detector> for ParamValue {
    fn from(value: Detector) -> Self {
        Self::Detector(value)
    }
}

impl From<DelaySync> for ParamValue {
    fn from(value: DelaySync) -> Self {
        Self::DelaySync(value)
    }
}

impl From<DelayMode> for ParamValue {
    fn from(value: DelayMode) -> Self {
        Self::DelayMode(value)
    }
}

impl From<SampleMode> for ParamValue {
    fn from(value: SampleMode) -> Self {
        Self::SampleMode(value)
    }
}

impl From<f32> for ParamValue {
    fn from(value: f32) -> Self {
        Self::Number(value)
    }
}

impl From<u8> for ParamValue {
    fn from(value: u8) -> Self {
        Self::Number(f32::from(value))
    }
}

impl From<Instrument> for ParamValue {
    fn from(value: Instrument) -> Self {
        Self::Instrument(value)
    }
}

impl From<Distortion> for ParamValue {
    fn from(value: Distortion) -> Self {
        Self::Distortion(value)
    }
}

impl From<Filter> for ParamValue {
    fn from(value: Filter) -> Self {
        Self::Filter(value)
    }
}

impl From<BandSwitch> for ParamValue {
    fn from(value: BandSwitch) -> Self {
        Self::BandSwitch(value)
    }
}

impl From<FmShape> for ParamValue {
    fn from(value: FmShape) -> Self {
        Self::FmShape(value)
    }
}

impl From<WaveTable> for ParamValue {
    fn from(value: WaveTable) -> Self {
        Self::WaveTable(value)
    }
}

impl From<AnalogWave> for ParamValue {
    fn from(value: AnalogWave) -> Self {
        Self::AnalogWave(value)
    }
}

impl From<AnalogFilter> for ParamValue {
    fn from(value: AnalogFilter) -> Self {
        Self::AnalogFilter(value)
    }
}

impl From<SatShape> for ParamValue {
    fn from(value: SatShape) -> Self {
        Self::SatShape(value)
    }
}

impl SameBits for ParamValue {
    fn same_bits(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.same_bits(b),
            _ => self == other,
        }
    }
}

impl ParamValue {
    /// 選択肢なら、その名前 (JSON と CLI での書き方)。
    #[must_use]
    pub const fn choice_name(self) -> Option<&'static str> {
        match self {
            Self::Number(_) => None,
            Self::Instrument(value) => Some(value.name()),
            Self::Distortion(value) => Some(value.name()),
            Self::Filter(value) => Some(value.name()),
            Self::BandSwitch(value) => Some(value.name()),
            Self::SatShape(value) => Some(value.name()),
            Self::FmShape(value) => Some(value.name()),
            Self::WaveTable(value) => Some(value.name()),
            Self::AnalogWave(value) => Some(value.name()),
            Self::AnalogFilter(value) => Some(value.name()),
            Self::DelaySync(value) => Some(value.name()),
            Self::DelayMode(value) => Some(value.name()),
            Self::SampleMode(value) => Some(value.name()),
            Self::Detector(value) => Some(value.name()),
            Self::ScaleRoot(value) => Some(value.name()),
            Self::ScaleType(value) => Some(value.name()),
            Self::ScaleOutside(value) => Some(value.name()),
            Self::ArpStyle(value) => Some(value.name()),
        }
    }

    /// 選択肢なら、その型の名前 (生成される TypeScript の型も、同じ名前)。
    #[must_use]
    pub const fn choice_type(self) -> Option<&'static str> {
        match self {
            Self::Number(_) => None,
            Self::Instrument(_) => Some("Instrument"),
            Self::Distortion(_) => Some("Distortion"),
            Self::Filter(_) => Some("Filter"),
            Self::BandSwitch(_) => Some("BandSwitch"),
            Self::SatShape(_) => Some("SatShape"),
            Self::FmShape(_) => Some("FmShape"),
            Self::WaveTable(_) => Some("WaveTable"),
            Self::AnalogWave(_) => Some("AnalogWave"),
            Self::AnalogFilter(_) => Some("AnalogFilter"),
            Self::DelaySync(_) => Some("DelaySync"),
            Self::DelayMode(_) => Some("DelayMode"),
            Self::SampleMode(_) => Some("SampleMode"),
            Self::Detector(_) => Some("Detector"),
            Self::ScaleRoot(_) => Some("ScaleRoot"),
            Self::ScaleType(_) => Some("ScaleType"),
            Self::ScaleOutside(_) => Some("ScaleOutside"),
            Self::ArpStyle(_) => Some("ArpStyle"),
        }
    }

    /// 値を途中の値で追いかけられるなら、その目標の値: 数はその数、スイッチは入で 1・切で 0、ディレイの行き来は交互で 1
    /// (エンジンは、あいだの値で音をつなぐ)。ほかの選択肢には、途中がない。
    #[must_use]
    pub const fn level(self) -> Option<f32> {
        match self {
            Self::Number(value) => Some(value),
            Self::BandSwitch(BandSwitch::Disabled) | Self::DelayMode(DelayMode::Stereo) => {
                Some(0.0)
            }
            Self::BandSwitch(BandSwitch::Enabled) | Self::DelayMode(DelayMode::PingPong) => {
                Some(1.0)
            }
            Self::Instrument(_)
            | Self::Distortion(_)
            | Self::Filter(_)
            | Self::SatShape(_)
            | Self::FmShape(_)
            | Self::WaveTable(_)
            | Self::AnalogWave(_)
            | Self::AnalogFilter(_)
            | Self::DelaySync(_)
            | Self::Detector(_)
            | Self::ScaleRoot(_)
            | Self::ScaleType(_)
            | Self::ScaleOutside(_)
            | Self::ArpStyle(_)
            | Self::SampleMode(_) => None,
        }
    }

    /// 数なら、その値。
    #[must_use]
    pub const fn number(self) -> Option<f32> {
        match self {
            Self::Number(value) => Some(value),
            Self::Instrument(_)
            | Self::Distortion(_)
            | Self::Filter(_)
            | Self::BandSwitch(_)
            | Self::SatShape(_)
            | Self::FmShape(_)
            | Self::WaveTable(_)
            | Self::AnalogWave(_)
            | Self::AnalogFilter(_)
            | Self::DelaySync(_)
            | Self::DelayMode(_)
            | Self::Detector(_)
            | Self::ScaleRoot(_)
            | Self::ScaleType(_)
            | Self::ScaleOutside(_)
            | Self::ArpStyle(_)
            | Self::SampleMode(_) => None,
        }
    }

    /// すべての選択肢 (どのパラメータのものも)。
    fn choices() -> impl Iterator<Item = Self> {
        let instruments = Instrument::ALL.iter().copied().map(Self::Instrument);
        let distortions = Distortion::ALL.iter().copied().map(Self::Distortion);
        let filters = Filter::ALL.iter().copied().map(Self::Filter);
        let switches = BandSwitch::ALL.iter().copied().map(Self::BandSwitch);
        let shapes = SatShape::ALL.iter().copied().map(Self::SatShape);
        instruments
            .chain(distortions)
            .chain(filters)
            .chain(switches)
            .chain(shapes)
            .chain(FmShape::ALL.iter().copied().map(Self::FmShape))
            .chain(WaveTable::ALL.iter().copied().map(Self::WaveTable))
            .chain(AnalogWave::ALL.iter().copied().map(Self::AnalogWave))
            .chain(AnalogFilter::ALL.iter().copied().map(Self::AnalogFilter))
            .chain(DelaySync::ALL.iter().copied().map(Self::DelaySync))
            .chain(DelayMode::ALL.iter().copied().map(Self::DelayMode))
            .chain(SampleMode::ALL.iter().copied().map(Self::SampleMode))
            .chain(Detector::ALL.iter().copied().map(Self::Detector))
            .chain(ScaleRoot::VALUES.iter().copied())
            .chain(ScaleType::VALUES.iter().copied())
            .chain(ScaleOutside::VALUES.iter().copied())
            .chain(ArpStyle::VALUES.iter().copied())
    }
}

impl fmt::Display for ParamValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self, self.choice_name()) {
            (Self::Number(value), _) => write!(f, "{value}"),
            (_, Some(name)) => f.write_str(name),
            (_, None) => Ok(()),
        }
    }
}

/// CLI に書かれた値が読めなかった理由。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("expected a number or the name of a choice, found \"{0}\"")]
pub struct InvalidParamValue(String);

impl FromStr for ParamValue {
    type Err = InvalidParamValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if let Some(choice) = Self::choices().find(|choice| choice.choice_name() == Some(text)) {
            return Ok(choice);
        }
        text.parse()
            .map(Self::Number)
            .map_err(|_| InvalidParamValue(text.to_owned()))
    }
}

/// 値の単位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Db,
    Hz,
    Bits,
    Ms,
    Seconds,
    Cents,
    Semitones,
    /// 単位なし (0 から 1 の量、選択肢)。
    None,
}

impl Unit {
    /// 値のあとに付ける書き方 (`" dB"`)。単位なしは空。
    #[must_use]
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Db => " dB",
            Self::Hz => " Hz",
            Self::Bits => " bits",
            Self::Ms => " ms",
            Self::Seconds => " s",
            Self::Cents => " cents",
            Self::Semitones => " st",
            Self::None => "",
        }
    }
}

/// つまみの目盛りの取り方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Scaling {
    /// 等間隔。
    Linear,
    /// 比で等間隔 (周波数)。
    Logarithmic,
    /// とびとびの値 (整数、選択肢)。
    Discrete,
}

/// 値が変わったとき、エンジンがどう追いかけるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Smoothing {
    /// `ms` ミリ秒かけて、まっすぐ目標へ向かう (つまみを動かしても、段にならない)。
    /// 選択肢 (歪みの形) では、前の選択肢の音と新しい選択肢の音を、この時間をかけてつなぐ。
    Ramp { ms: u16 },
    /// 前の値の音と新しい値の音を、`ms` ミリ秒かけてつなぐ (あいだの値は通らない: ディレイの間隔を変えても、音の高さが動かない)。
    Fade { ms: u16 },
    /// 次のブロックの最初のフレームで切り替わる。
    Step,
    /// 次に発音するノートから効く (鳴っている音は、発音したときの値のまま)。
    NextNote,
}

impl Smoothing {
    /// `rate` で、値が目標に着くまで (`Fade` では、つなぎ終えるまで) のフレーム数 (端数は切り捨て)。0 なら、すぐに切り替わる。
    #[must_use]
    pub fn frames(self, rate: SampleRate) -> u32 {
        match self {
            Self::Ramp { ms } | Self::Fade { ms } => {
                let frames = u64::from(rate.hz()) * u64::from(ms) / 1_000;
                u32::try_from(frames).unwrap_or(u32::MAX)
            }
            Self::Step | Self::NextNote => 0,
        }
    }
}

/// クリップの中のオートメーション ([`crate::Envelope`]) で、値を動かせるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Automation {
    /// 動かせない: 次のノートからしか効かない値 (ノートのデバイスと、音源の値の大半)。
    Never,
    /// 点ごとに切り替わるだけ。あいだの値がない (選択肢、整数) か、前後の音をつなぐので、動かし続けると、つなぎ終わらない
    /// ([`Smoothing::Fade`])。
    Hold,
    /// 点のあいだに線も引ける。
    Linear,
}

impl Automation {
    /// 表のほかの列から決まる。どの値を動かせるかを書くのは、ここだけ。
    const fn of(device: DeviceKind, range: &Range, smoothing: Smoothing) -> Self {
        match (range, smoothing) {
            (_, Smoothing::NextNote) => Self::Never,
            // 音源の種類は、鳴っている音を替えない。
            (Range::Choice { .. }, _) if matches!(device, DeviceKind::Instrument) => Self::Never,
            (Range::Choice { .. } | Range::Number { integer: true, .. }, _)
            | (_, Smoothing::Fade { .. }) => Self::Hold,
            (Range::Number { .. }, Smoothing::Ramp { .. } | Smoothing::Step) => Self::Linear,
        }
    }
}

/// ドラムのパッド ([`crate::Pad`]) が、このパラメータを持つか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PadUse {
    /// デバイスだけ。
    Never,
    /// デバイスも、パッドも、それぞれの値を持つ (サンプラーの値)。
    Both,
    /// パッドだけ。音源のデバイスにはない。
    Only,
}

impl PadUse {
    const fn of(param: ParamId) -> Self {
        match param {
            ParamId::PadPan | ParamId::PadMute | ParamId::PadChoke => Self::Only,
            ParamId::SmpStart
            | ParamId::SmpEnd
            | ParamId::SmpRoot
            | ParamId::SmpFine
            | ParamId::SmpMode
            | ParamId::SmpReverse
            | ParamId::SmpLoop
            | ParamId::SmpLoopStart
            | ParamId::SmpLoopEnd
            | ParamId::SmpLoopFadeMs
            | ParamId::SmpAttackMs
            | ParamId::SmpDecayMs
            | ParamId::SmpSustain
            | ParamId::SmpReleaseMs
            | ParamId::SmpGainDb => Self::Both,
            _ => Self::Never,
        }
    }

    /// パッドにあるか。
    #[must_use]
    pub const fn has(self) -> bool {
        matches!(self, Self::Both | Self::Only)
    }
}

/// 取れる値の範囲。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(untagged)]
pub enum Range {
    /// `min` 以上 `max` 以下の数。`off` があれば、その値 (範囲の外にある「オフ」) も取れる。`integer` なら整数だけ。
    Number {
        min: f32,
        max: f32,
        off: Option<f32>,
        integer: bool,
    },
    /// 選択肢のどれか。
    Choice { choices: &'static [ParamValue] },
}

/// パラメータ 1 つの決まり。[`ParamId::descriptor`] が返す。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ParamDescriptor {
    pub id: ParamId,
    /// このパラメータを持つデバイスの種類。パッドだけのものは、パッドの音源。
    pub device: DeviceKind,
    /// ドラムのパッドが持つか。
    pub pads: PadUse,
    /// 画面やヘルプに出す名前。
    pub label: &'static str,
    pub unit: Unit,
    pub range: Range,
    /// 新しく挿したデバイスでの値。
    pub default: ParamValue,
    pub scaling: Scaling,
    pub smoothing: Smoothing,
    /// 時間で動かせるか ([`Automation::of`])。
    pub automation: Automation,
}

/// 値が通らなかった理由。
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ParamError {
    /// 範囲の外。`allowed` は、取れる値の説明 ([`ParamDescriptor::allowed`])。
    #[error("{param} must be {allowed}, found {found}")]
    OutOfRange {
        param: ParamId,
        allowed: String,
        found: f32,
    },
    /// 数ではない (NaN)。
    #[error("{param} must be {allowed}, found a value that is not a number")]
    NotANumber { param: ParamId, allowed: String },
    /// 整数のパラメータに、端数のある数。
    #[error("{param} must be {allowed}, found {found}")]
    NotAnInteger {
        param: ParamId,
        allowed: String,
        found: f32,
    },
    /// そのパラメータの選択肢ではない (数のパラメータに選択肢、選択肢のパラメータに数や別の種類の選択肢)。
    #[error("{param} must be {allowed}, found {found}")]
    NotAChoice {
        param: ParamId,
        allowed: String,
        found: ParamValue,
    },
    /// そのデバイスにはないパラメータ。
    #[error("a {device} device has no parameter {param}: it has {}", names(device.params()))]
    NoSuchParam { device: DeviceKind, param: ParamId },
    /// ドラムのパッドにはないパラメータ。
    #[error("a pad has no parameter {param}: it has {}", names(&Pad::params().collect::<Vec<_>>()))]
    NotOfAPad { param: ParamId },
}

fn names(params: &[ParamId]) -> String {
    let names: Vec<&str> = params.iter().map(|param| param.name()).collect();
    names.join(", ")
}

impl fmt::Display for ParamId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

const fn number(min: f32, max: f32) -> Range {
    Range::Number {
        min,
        max,
        off: None,
        integer: false,
    }
}

const INSTRUMENTS: &[ParamValue] = &[
    ParamValue::Instrument(Instrument::Saw),
    ParamValue::Instrument(Instrument::Kick),
    ParamValue::Instrument(Instrument::Hat),
    ParamValue::Instrument(Instrument::Sampler),
    ParamValue::Instrument(Instrument::Drums),
    ParamValue::Instrument(Instrument::Fm),
    ParamValue::Instrument(Instrument::Wavetable),
    ParamValue::Instrument(Instrument::Analog),
];
const SAMPLE_MODES: &[ParamValue] = &[
    ParamValue::SampleMode(SampleMode::Gated),
    ParamValue::SampleMode(SampleMode::OneShot),
];
const FM_SHAPES: &[ParamValue] = &[
    ParamValue::FmShape(FmShape::Smooth),
    ParamValue::FmShape(FmShape::Square),
];
const WAVE_TABLES: &[ParamValue] = &[
    ParamValue::WaveTable(WaveTable::Shapes),
    ParamValue::WaveTable(WaveTable::Hollow),
    ParamValue::WaveTable(WaveTable::Sync),
    ParamValue::WaveTable(WaveTable::Vowel),
    ParamValue::WaveTable(WaveTable::Steps),
    ParamValue::WaveTable(WaveTable::Comb),
    ParamValue::WaveTable(WaveTable::Clang),
    ParamValue::WaveTable(WaveTable::Static),
];
const ANALOG_WAVES: &[ParamValue] = &[
    ParamValue::AnalogWave(AnalogWave::Sawtooth),
    ParamValue::AnalogWave(AnalogWave::Pulse),
    ParamValue::AnalogWave(AnalogWave::Triangle),
    ParamValue::AnalogWave(AnalogWave::SineWave),
];
const ANALOG_FILTERS: &[ParamValue] = &[
    ParamValue::AnalogFilter(AnalogFilter::Lp12),
    ParamValue::AnalogFilter(AnalogFilter::Bp12),
    ParamValue::AnalogFilter(AnalogFilter::Hp12),
    ParamValue::AnalogFilter(AnalogFilter::Ladder),
];
const DISTORTIONS: &[ParamValue] = &[
    ParamValue::Distortion(Distortion::Fold),
    ParamValue::Distortion(Distortion::Clip),
];
const FILTERS: &[ParamValue] = &[
    ParamValue::Filter(Filter::Off),
    ParamValue::Filter(Filter::Lowpass),
    ParamValue::Filter(Filter::Highpass),
    ParamValue::Filter(Filter::Bandpass),
];
const SWITCHES: &[ParamValue] = &[
    ParamValue::BandSwitch(BandSwitch::Disabled),
    ParamValue::BandSwitch(BandSwitch::Enabled),
];
const SAT_SHAPES: &[ParamValue] = &[
    ParamValue::SatShape(SatShape::Tanh),
    ParamValue::SatShape(SatShape::Hard),
    ParamValue::SatShape(SatShape::Sine),
    ParamValue::SatShape(SatShape::Diode),
];

const DELAY_SYNCS: &[ParamValue] = DelaySync::VALUES;
const DELAY_MODES: &[ParamValue] = &[
    ParamValue::DelayMode(DelayMode::Stereo),
    ParamValue::DelayMode(DelayMode::PingPong),
];
const DETECTORS: &[ParamValue] = &[
    ParamValue::Detector(Detector::Peak),
    ParamValue::Detector(Detector::Rms),
];

/// ディレイの間隔と、リバーブの大きさ・始まりを変えたときに、前の音と新しい音をつなぐ時間。50 Hz の 1 周期。
const FADE: Smoothing = Smoothing::Fade { ms: 20 };

/// 音量・カットオフ・レゾナンスと、サチュレーターの値が動く時間。
const RAMP: Smoothing = Smoothing::Ramp { ms: 5 };
/// コーラスの、読みどころを動かす値が動く時間。読みどころが動く速さは、そのまま音の高さになる: 5 ms で動かすと、つまみを回すたびに鳴く。
const SWEEP: Smoothing = Smoothing::Ramp { ms: 50 };
/// EQ のバンドの値が動く時間。Q の高いベルの周波数を大きく動かしても、うなりが目立たないよう、ほかより長くする。
const EQ_RAMP: Smoothing = Smoothing::Ramp { ms: 10 };

/// ディレイの間隔の上限 (ms)。エンジンは、これと左右のずれのぶんの履歴を確保する。
pub const MAX_DELAY_MS: f32 = 2_000.0;
/// ディレイの左右のずれの上限 (ms)。
pub const MAX_DELAY_OFFSET_MS: f32 = 50.0;
/// コーラスの揺れの幅の上限 (ms)。
pub const MAX_CHORUS_DEPTH_MS: f32 = 10.0;
/// コーラスの声の数の上限。
pub const MAX_CHORUS_VOICES: usize = 4;
/// リバーブの、響き始めるまでの間の上限 (ms)。
pub const MAX_PRE_DELAY_MS: f32 = 250.0;

/// 表の 1 行のうち、名前のほかのもの。
type Row = (
    DeviceKind,
    &'static str,
    Unit,
    Range,
    ParamValue,
    Scaling,
    Smoothing,
);

/// サンプラーの、数のパラメータ。
const fn sampler(label: &'static str, unit: Unit, range: Range, default: f32) -> Row {
    let default = ParamValue::Number(default);
    (
        DeviceKind::Instrument,
        label,
        unit,
        range,
        default,
        Scaling::Linear,
        Smoothing::NextNote,
    )
}

/// 鳴っている音にも、すぐ効く音源の値 (つまみを回すと、鳴っているノートの音色が動く)。
const fn moving(
    label: &'static str,
    unit: Unit,
    (min, max, off): (f32, f32, Option<f32>),
    default: f32,
    scaling: Scaling,
) -> Row {
    let range = Range::Number {
        min,
        max,
        off,
        integer: false,
    };
    let row = sampler(label, unit, range, default);
    (row.0, row.1, row.2, row.3, row.4, scaling, RAMP)
}

/// サンプラーの時間。`off` なら、0 (すぐ) も取れる。
///
/// ディケイとリリースは指数の形で、はじめがいちばん急なので、5 ms より短いとクリックに聞こえる。アタックは直線なので、1 ms から。
const fn sampler_time(label: &'static str, off: bool, default: f32) -> Row {
    let range = Range::Number {
        min: if off { 1.0 } else { 5.0 },
        max: 20_000.0,
        off: if off { Some(0.0) } else { None },
        integer: false,
    };
    let row = sampler(label, Unit::Ms, range, default);
    (
        row.0,
        row.1,
        row.2,
        row.3,
        row.4,
        Scaling::Logarithmic,
        row.6,
    )
}

/// サンプラーの、0 から `max` までの整数 (もとの速さで鳴るノート番号、パッドのチョークの組)。
const fn sampler_whole(label: &'static str, max: f32, default: f32) -> Row {
    let range = Range::Number {
        min: 0.0,
        max,
        off: None,
        integer: true,
    };
    let row = sampler(label, Unit::None, range, default);
    (row.0, row.1, row.2, row.3, row.4, Scaling::Discrete, row.6)
}

const fn sampler_choice(
    label: &'static str,
    choices: &'static [ParamValue],
    default: ParamValue,
) -> Row {
    let range = Range::Choice { choices };
    (
        DeviceKind::Instrument,
        label,
        Unit::None,
        range,
        default,
        Scaling::Discrete,
        Smoothing::NextNote,
    )
}

/// アルペジエーターの速さ: ディレイの間隔と同じ音符の長さ (拍に合わせない `free` のほか)。いちばん速いのは 1/32 の 3 連。
const ARP_RATES: &[ParamValue] = DelaySync::VALUES.split_at(1).1;

/// アルペジエーターの、1 ステップのうち鳴っている割合の下限。
pub const MIN_ARP_GATE: f32 = 0.05;

/// ノートを加工するデバイスの、整数のパラメータ。どれも、次に鳴るノートから効く。
const fn note_dial(
    kind: DeviceKind,
    label: &'static str,
    unit: Unit,
    min: f32,
    max: f32,
    default: f32,
) -> Row {
    let range = Range::Number {
        min,
        max,
        off: None,
        integer: true,
    };
    (
        kind,
        label,
        unit,
        range,
        ParamValue::Number(default),
        Scaling::Discrete,
        Smoothing::NextNote,
    )
}

/// ノートを加工するデバイスの、割合のパラメータ。
const fn fraction(kind: DeviceKind, label: &'static str, min: f32, max: f32, default: f32) -> Row {
    (
        kind,
        label,
        Unit::None,
        number(min, max),
        ParamValue::Number(default),
        Scaling::Linear,
        Smoothing::NextNote,
    )
}

/// ノートを加工するデバイスの選択肢。
const fn note_choice(
    kind: DeviceKind,
    label: &'static str,
    choices: &'static [ParamValue],
    default: ParamValue,
) -> Row {
    (
        kind,
        label,
        Unit::None,
        Range::Choice { choices },
        default,
        Scaling::Discrete,
        Smoothing::NextNote,
    )
}

const fn chord_note(label: &'static str) -> Row {
    note_dial(DeviceKind::Chord, label, Unit::Semitones, -36.0, 36.0, 0.0)
}

const fn chord_velocity(label: &'static str) -> Row {
    fraction(DeviceKind::Chord, label, 0.0, 2.0, 1.0)
}

/// EQ のバンドの入・切。
const fn eq_switch(label: &'static str, default: BandSwitch) -> Row {
    let range = Range::Choice { choices: SWITCHES };
    let default = ParamValue::BandSwitch(default);
    let (kind, unit) = (DeviceKind::Eq, Unit::None);
    (
        kind,
        label,
        unit,
        range,
        default,
        Scaling::Discrete,
        EQ_RAMP,
    )
}

/// EQ のバンドの周波数。エンジンは、サンプルレートの 0.49 倍で抑える。
const fn eq_hz(label: &'static str, default: f32) -> Row {
    let default = ParamValue::Number(default);
    let (kind, range) = (DeviceKind::Eq, number(20.0, 20_000.0));
    (
        kind,
        label,
        Unit::Hz,
        range,
        default,
        Scaling::Logarithmic,
        EQ_RAMP,
    )
}

/// EQ のバンドのゲイン。
const fn eq_db(label: &'static str) -> Row {
    let default = ParamValue::Number(0.0);
    let (kind, range) = (DeviceKind::Eq, number(-24.0, 24.0));
    (
        kind,
        label,
        Unit::Db,
        range,
        default,
        Scaling::Linear,
        EQ_RAMP,
    )
}

/// EQ のバンドの Q。
const fn eq_q(label: &'static str, default: f32) -> Row {
    let default = ParamValue::Number(default);
    let (kind, range) = (DeviceKind::Eq, number(0.1, 20.0));
    (
        kind,
        label,
        Unit::None,
        range,
        default,
        Scaling::Logarithmic,
        EQ_RAMP,
    )
}

/// ディレイ・リバーブ・コーラス・コンプレッサー・リミッターの、数のパラメータ。
const fn dial(
    kind: DeviceKind,
    label: &'static str,
    unit: Unit,
    range: Range,
    default: f32,
) -> Row {
    let default = ParamValue::Number(default);
    (kind, label, unit, range, default, Scaling::Linear, RAMP)
}

const fn logarithmic(row: Row) -> Row {
    (
        row.0,
        row.1,
        row.2,
        row.3,
        row.4,
        Scaling::Logarithmic,
        row.6,
    )
}

/// すぐに切り替わる値: 音量が動く速さだけを変えるので、途中がなくても段にならない。
const fn stepped(row: Row) -> Row {
    (row.0, row.1, row.2, row.3, row.4, row.5, Smoothing::Step)
}

const fn swept(row: Row) -> Row {
    (row.0, row.1, row.2, row.3, row.4, row.5, SWEEP)
}

/// コーラスの声の数。増える声・減る声は、[`FADE`] と同じ時間をかけて出入りする (あいだの値は、その声の大きさ)。
const fn chorus_voices() -> Row {
    let range = Range::Number {
        min: 1.0,
        max: MAX_CHORUS_VOICES as f32,
        off: None,
        integer: true,
    };
    (
        DeviceKind::Chorus,
        "Voices",
        Unit::None,
        range,
        ParamValue::Number(2.0),
        Scaling::Discrete,
        Smoothing::Ramp { ms: 20 },
    )
}

/// コーラスが揺らさない低音の上の端。既定の 150 Hz は、ベースの基音 (E1 の 41 Hz から) を元の音に残し、2 倍音から上を揺らす。
/// ゆっくり動かす: オフへ動く終わりに、分けた低音が声のほうへ移るので、速いとプツッと鳴る。
const fn chorus_dry_below() -> Row {
    let range = Range::Number {
        min: 20.0,
        max: 500.0,
        off: Some(0.0),
        integer: false,
    };
    (
        DeviceKind::Chorus,
        "Dry below",
        Unit::Hz,
        range,
        ParamValue::Number(150.0),
        Scaling::Logarithmic,
        SWEEP,
    )
}

const fn faded(row: Row) -> Row {
    (row.0, row.1, row.2, row.3, row.4, row.5, FADE)
}

/// ディレイの選択肢。
const fn delay_choice(
    label: &'static str,
    choices: &'static [ParamValue],
    default: ParamValue,
    smoothing: Smoothing,
) -> Row {
    let (kind, range) = (DeviceKind::Delay, Range::Choice { choices });
    (
        kind,
        label,
        Unit::None,
        range,
        default,
        Scaling::Discrete,
        smoothing,
    )
}

/// コンプレッサーの選択肢。効くのは鍵の測り方だけで、音量はアタックとリリースで動くので、つながない。
const fn comp_choice(
    label: &'static str,
    choices: &'static [ParamValue],
    default: ParamValue,
) -> Row {
    let (kind, range) = (DeviceKind::Compressor, Range::Choice { choices });
    (
        kind,
        label,
        Unit::None,
        range,
        default,
        Scaling::Discrete,
        Smoothing::Step,
    )
}

/// 山も谷もない Q (バターワース)。
const FLAT_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

impl ParamId {
    /// すべてのパラメータ。デバイスの種類の順 ([`DeviceKind::ALL`])、その中では [`DeviceKind::params`] の順。
    pub fn all() -> impl Iterator<Item = Self> {
        DeviceKind::ALL
            .iter()
            .flat_map(|kind| kind.params().iter().copied())
            .chain(PadSettings::PARAMS.iter().copied())
    }

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Instrument => "instrument",
            Self::SmpStart => "smp_start",
            Self::SmpEnd => "smp_end",
            Self::SmpRoot => "smp_root",
            Self::SmpFine => "smp_fine",
            Self::SmpMode => "smp_mode",
            Self::SmpReverse => "smp_reverse",
            Self::SmpLoop => "smp_loop",
            Self::SmpLoopStart => "smp_loop_start",
            Self::SmpLoopEnd => "smp_loop_end",
            Self::SmpLoopFadeMs => "smp_loop_fade_ms",
            Self::SmpAttackMs => "smp_attack_ms",
            Self::SmpDecayMs => "smp_decay_ms",
            Self::SmpSustain => "smp_sustain",
            Self::SmpReleaseMs => "smp_release_ms",
            Self::SmpGainDb => "smp_gain_db",
            Self::FmRatio => "fm_ratio",
            Self::FmFine => "fm_fine",
            Self::FmIndex => "fm_index",
            Self::FmShape => "fm_shape",
            Self::FmAttackMs => "fm_attack_ms",
            Self::FmDecayMs => "fm_decay_ms",
            Self::FmSustain => "fm_sustain",
            Self::WtTable => "wt_table",
            Self::WtPosition => "wt_position",
            Self::WtWarp => "wt_warp",
            Self::WtAmount => "wt_amount",
            Self::WtAttackMs => "wt_attack_ms",
            Self::WtDecayMs => "wt_decay_ms",
            Self::WtSustain => "wt_sustain",
            Self::AnWave1 => "an_wave1",
            Self::AnWave2 => "an_wave2",
            Self::AnLevel2 => "an_level2",
            Self::AnSemi2 => "an_semi2",
            Self::AnFine2 => "an_fine2",
            Self::AnWidth => "an_width",
            Self::AnSub => "an_sub",
            Self::AnNoise => "an_noise",
            Self::AnFilter => "an_filter",
            Self::AnCutoffHz => "an_cutoff_hz",
            Self::AnResonance => "an_resonance",
            Self::AnDriveDb => "an_drive_db",
            Self::AnTrack => "an_track",
            Self::AnAmount => "an_amount",
            Self::AnAttackMs => "an_attack_ms",
            Self::AnDecayMs => "an_decay_ms",
            Self::AnSustain => "an_sustain",
            Self::PadPan => "pad_pan",
            Self::PadMute => "pad_mute",
            Self::PadChoke => "pad_choke",
            Self::DriveDb => "drive_db",
            Self::Distortion => "distortion",
            Self::CrushBits => "crush_bits",
            Self::CrushRateHz => "crush_rate_hz",
            Self::Filter => "filter",
            Self::CutoffHz => "cutoff_hz",
            Self::Resonance => "resonance",
            Self::GainDb => "gain_db",
            Self::EqLowCut => "eq_low_cut",
            Self::EqLowCutHz => "eq_low_cut_hz",
            Self::EqLowCutQ => "eq_low_cut_q",
            Self::EqLowShelf => "eq_low_shelf",
            Self::EqLowShelfHz => "eq_low_shelf_hz",
            Self::EqLowShelfDb => "eq_low_shelf_db",
            Self::EqLowShelfQ => "eq_low_shelf_q",
            Self::EqBell1 => "eq_bell1",
            Self::EqBell1Hz => "eq_bell1_hz",
            Self::EqBell1Db => "eq_bell1_db",
            Self::EqBell1Q => "eq_bell1_q",
            Self::EqBell2 => "eq_bell2",
            Self::EqBell2Hz => "eq_bell2_hz",
            Self::EqBell2Db => "eq_bell2_db",
            Self::EqBell2Q => "eq_bell2_q",
            Self::EqHighShelf => "eq_high_shelf",
            Self::EqHighShelfHz => "eq_high_shelf_hz",
            Self::EqHighShelfDb => "eq_high_shelf_db",
            Self::EqHighShelfQ => "eq_high_shelf_q",
            Self::EqHighCut => "eq_high_cut",
            Self::EqHighCutHz => "eq_high_cut_hz",
            Self::EqHighCutQ => "eq_high_cut_q",
            Self::SatShape => "sat_shape",
            Self::SatDriveDb => "sat_drive_db",
            Self::SatOutputDb => "sat_output_db",
            Self::SatMix => "sat_mix",
            Self::DelaySync => "delay_sync",
            Self::DelayTimeMs => "delay_time_ms",
            Self::DelayOffsetMs => "delay_offset_ms",
            Self::DelayMode => "delay_mode",
            Self::DelayFeedback => "delay_feedback",
            Self::DelayLowCutHz => "delay_low_cut_hz",
            Self::DelayHighCutHz => "delay_high_cut_hz",
            Self::DelayMix => "delay_mix",
            Self::ReverbSize => "reverb_size",
            Self::ReverbDecayS => "reverb_decay_s",
            Self::ReverbDamping => "reverb_damping",
            Self::ReverbPreDelayMs => "reverb_pre_delay_ms",
            Self::ReverbWidth => "reverb_width",
            Self::ReverbMix => "reverb_mix",
            Self::ChorusRateHz => "chorus_rate_hz",
            Self::ChorusDepthMs => "chorus_depth_ms",
            Self::ChorusVoices => "chorus_voices",
            Self::ChorusSpread => "chorus_spread",
            Self::ChorusDryBelowHz => "chorus_dry_below_hz",
            Self::ChorusMix => "chorus_mix",
            Self::CompThresholdDb => "comp_threshold_db",
            Self::CompRatio => "comp_ratio",
            Self::CompKneeDb => "comp_knee_db",
            Self::CompAttackMs => "comp_attack_ms",
            Self::CompReleaseMs => "comp_release_ms",
            Self::CompLookaheadMs => "comp_lookahead_ms",
            Self::CompDetector => "comp_detector",
            Self::CompLink => "comp_link",
            Self::CompKeyLowCut => "comp_key_low_cut",
            Self::CompKeyLowCutHz => "comp_key_low_cut_hz",
            Self::CompKeyHighCut => "comp_key_high_cut",
            Self::CompKeyHighCutHz => "comp_key_high_cut_hz",
            Self::CompMakeupDb => "comp_makeup_db",
            Self::CompMix => "comp_mix",
            Self::LimInputDb => "lim_input_db",
            Self::LimCeilingDb => "lim_ceiling_db",
            Self::LimReleaseMs => "lim_release_ms",
            Self::ScaleTranspose => "scale_transpose",
            Self::ScaleRoot => "scale_root",
            Self::ScaleType => "scale_type",
            Self::ScaleOutside => "scale_outside",
            Self::Chord1 => "chord1",
            Self::Chord1Vel => "chord1_vel",
            Self::Chord2 => "chord2",
            Self::Chord2Vel => "chord2_vel",
            Self::Chord3 => "chord3",
            Self::Chord3Vel => "chord3_vel",
            Self::Chord4 => "chord4",
            Self::Chord4Vel => "chord4_vel",
            Self::Chord5 => "chord5",
            Self::Chord5Vel => "chord5_vel",
            Self::Chord6 => "chord6",
            Self::Chord6Vel => "chord6_vel",
            Self::ArpRate => "arp_rate",
            Self::ArpStyle => "arp_style",
            Self::ArpGate => "arp_gate",
            Self::ArpOctaves => "arp_octaves",
            Self::ArpHold => "arp_hold",
            Self::ArpRetrigger => "arp_retrigger",
            Self::ArpSeed => "arp_seed",
        }
    }

    /// このパラメータを持つデバイスの種類。
    #[must_use]
    pub const fn device(self) -> DeviceKind {
        self.descriptor().device
    }

    /// このパラメータの決まり。範囲・単位・既定値・目盛り・動く時間の、ただ 1 つの定義。
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "パラメータ 1 つに 1 項目の、データの表"
    )]
    pub const fn descriptor(self) -> ParamDescriptor {
        const DELAY: DeviceKind = DeviceKind::Delay;
        const REVERB: DeviceKind = DeviceKind::Reverb;
        const CHORUS: DeviceKind = DeviceKind::Chorus;
        const COMP: DeviceKind = DeviceKind::Compressor;
        const LIMIT: DeviceKind = DeviceKind::Limiter;
        const SCALE: DeviceKind = DeviceKind::Scale;
        const ARP: DeviceKind = DeviceKind::Arpeggiator;
        let (device, label, unit, range, default, scaling, smoothing): Row = match self {
            Self::DelaySync => delay_choice(
                "Sync",
                DELAY_SYNCS,
                ParamValue::DelaySync(DelaySync::Eighth),
                FADE,
            ),
            Self::DelayTimeMs => faded(logarithmic(dial(
                DELAY,
                "Time",
                Unit::Ms,
                number(1.0, MAX_DELAY_MS),
                250.0,
            ))),
            Self::DelayOffsetMs => faded(dial(
                DELAY,
                "Offset",
                Unit::Ms,
                number(-MAX_DELAY_OFFSET_MS, MAX_DELAY_OFFSET_MS),
                0.0,
            )),
            Self::DelayMode => delay_choice(
                "Mode",
                DELAY_MODES,
                ParamValue::DelayMode(DelayMode::Stereo),
                RAMP,
            ),
            Self::DelayFeedback => dial(DELAY, "Feedback", Unit::None, number(0.0, 1.2), 0.4),
            Self::DelayLowCutHz => logarithmic(dial(
                DELAY,
                "Low cut",
                Unit::Hz,
                number(20.0, 20_000.0),
                100.0,
            )),
            Self::DelayHighCutHz => logarithmic(dial(
                DELAY,
                "High cut",
                Unit::Hz,
                number(20.0, 20_000.0),
                8_000.0,
            )),
            Self::DelayMix => dial(DELAY, "Mix", Unit::None, number(0.0, 1.0), 0.3),
            Self::ReverbSize => faded(dial(REVERB, "Size", Unit::None, number(0.0, 1.0), 0.5)),
            Self::ReverbDecayS => {
                logarithmic(dial(REVERB, "Decay", Unit::Seconds, number(0.1, 20.0), 2.5))
            }
            Self::ReverbDamping => dial(REVERB, "Damping", Unit::None, number(0.0, 1.0), 0.4),
            Self::ReverbPreDelayMs => faded(dial(
                REVERB,
                "Pre-delay",
                Unit::Ms,
                number(0.0, MAX_PRE_DELAY_MS),
                10.0,
            )),
            Self::ReverbWidth => dial(REVERB, "Width", Unit::None, number(0.0, 1.0), 1.0),
            Self::ReverbMix => dial(REVERB, "Mix", Unit::None, number(0.0, 1.0), 0.3),
            Self::ChorusRateHz => {
                logarithmic(dial(CHORUS, "Rate", Unit::Hz, number(0.01, 10.0), 0.8))
            }
            Self::ChorusDepthMs => swept(dial(
                CHORUS,
                "Depth",
                Unit::Ms,
                number(0.0, MAX_CHORUS_DEPTH_MS),
                2.0,
            )),
            Self::ChorusVoices => chorus_voices(),
            Self::ChorusSpread => swept(dial(CHORUS, "Spread", Unit::None, number(0.0, 1.0), 1.0)),
            Self::ChorusDryBelowHz => chorus_dry_below(),
            Self::ChorusMix => dial(CHORUS, "Mix", Unit::None, number(0.0, 1.0), 0.5),
            Self::CompThresholdDb => dial(COMP, "Threshold", Unit::Db, number(-60.0, 0.0), -18.0),
            Self::CompRatio => {
                logarithmic(dial(COMP, "Ratio", Unit::None, number(1.0, 100.0), 4.0))
            }
            Self::CompKneeDb => dial(COMP, "Knee", Unit::Db, number(0.0, 24.0), 6.0),
            Self::CompAttackMs => stepped(logarithmic(dial(
                COMP,
                "Attack",
                Unit::Ms,
                number(0.05, 250.0),
                10.0,
            ))),
            Self::CompReleaseMs => stepped(logarithmic(dial(
                COMP,
                "Release",
                Unit::Ms,
                number(1.0, 2_500.0),
                120.0,
            ))),
            Self::CompLookaheadMs => stepped(dial(
                COMP,
                "Lookahead",
                Unit::Ms,
                number(0.0, MAX_LOOKAHEAD_MS),
                0.0,
            )),
            Self::CompDetector => {
                comp_choice("Detector", DETECTORS, ParamValue::Detector(Detector::Peak))
            }
            Self::CompLink => dial(COMP, "Link", Unit::None, number(0.0, 1.0), 1.0),
            Self::CompKeyLowCut => comp_choice(
                "Key lo cut",
                SWITCHES,
                ParamValue::BandSwitch(BandSwitch::Disabled),
            ),
            Self::CompKeyLowCutHz => logarithmic(dial(
                COMP,
                "Key lo cut freq",
                Unit::Hz,
                number(20.0, 20_000.0),
                100.0,
            )),
            Self::CompKeyHighCut => comp_choice(
                "Key hi cut",
                SWITCHES,
                ParamValue::BandSwitch(BandSwitch::Disabled),
            ),
            Self::CompKeyHighCutHz => logarithmic(dial(
                COMP,
                "Key hi cut freq",
                Unit::Hz,
                number(20.0, 20_000.0),
                8_000.0,
            )),
            Self::CompMakeupDb => dial(COMP, "Makeup", Unit::Db, number(0.0, 36.0), 0.0),
            Self::CompMix => dial(COMP, "Mix", Unit::None, number(0.0, 1.0), 1.0),
            Self::LimInputDb => dial(LIMIT, "Input", Unit::Db, number(0.0, 36.0), 0.0),
            Self::LimCeilingDb => dial(LIMIT, "Ceiling", Unit::Db, number(-36.0, 0.0), 0.0),
            Self::LimReleaseMs => stepped(logarithmic(dial(
                LIMIT,
                "Release",
                Unit::Ms,
                number(1.0, 1_000.0),
                80.0,
            ))),
            Self::Instrument => (
                DeviceKind::Instrument,
                "Instrument",
                Unit::None,
                Range::Choice {
                    choices: INSTRUMENTS,
                },
                ParamValue::Instrument(Instrument::Saw),
                Scaling::Discrete,
                Smoothing::Step,
            ),
            Self::SmpStart => sampler("Start", Unit::None, number(0.0, 1.0), 0.0),
            Self::SmpEnd => sampler("End", Unit::None, number(0.0, 1.0), 1.0),
            Self::SmpRoot => sampler_whole("Root", 127.0, 60.0),
            Self::SmpFine => sampler("Fine", Unit::Cents, number(-100.0, 100.0), 0.0),
            Self::SmpMode => sampler_choice(
                "Mode",
                SAMPLE_MODES,
                ParamValue::SampleMode(SampleMode::Gated),
            ),
            Self::SmpReverse => sampler_choice(
                "Reverse",
                SWITCHES,
                ParamValue::BandSwitch(BandSwitch::Disabled),
            ),
            Self::SmpLoop => sampler_choice(
                "Loop",
                SWITCHES,
                ParamValue::BandSwitch(BandSwitch::Disabled),
            ),
            Self::SmpLoopStart => sampler("Loop start", Unit::None, number(0.0, 1.0), 0.0),
            Self::SmpLoopEnd => sampler("Loop end", Unit::None, number(0.0, 1.0), 1.0),
            Self::SmpLoopFadeMs => sampler("Loop fade", Unit::Ms, number(0.0, 1_000.0), 10.0),
            Self::SmpAttackMs => sampler_time("Attack", true, 0.0),
            Self::SmpDecayMs => sampler_time("Decay", false, 500.0),
            Self::SmpSustain => sampler("Sustain", Unit::None, number(0.0, 1.0), 1.0),
            Self::SmpReleaseMs => sampler_time("Release", false, 10.0),
            Self::SmpGainDb => sampler("Gain", Unit::Db, number(-70.0, 24.0), 0.0),
            Self::FmRatio => moving(
                "Ratio",
                Unit::None,
                (0.125, 32.0, None),
                1.0,
                Scaling::Logarithmic,
            ),
            Self::FmFine => moving(
                "Mod fine",
                Unit::Cents,
                (-100.0, 100.0, None),
                0.0,
                Scaling::Linear,
            ),
            Self::FmIndex => moving(
                "Index",
                Unit::None,
                (0.1, 100.0, Some(0.0)),
                2.0,
                Scaling::Logarithmic,
            ),
            Self::FmShape => {
                sampler_choice("Mod shape", FM_SHAPES, ParamValue::FmShape(FmShape::Smooth))
            }
            Self::FmAttackMs => sampler_time("Index attack", true, 0.0),
            Self::FmDecayMs => sampler_time("Index decay", false, 500.0),
            Self::FmSustain => sampler("Index sustain", Unit::None, number(0.0, 1.0), 1.0),
            Self::WtTable => sampler_choice(
                "Table",
                WAVE_TABLES,
                ParamValue::WaveTable(WaveTable::Shapes),
            ),
            Self::WtPosition => moving(
                "Position",
                Unit::None,
                (0.0, 1.0, None),
                0.0,
                Scaling::Linear,
            ),
            Self::WtWarp => moving("Warp", Unit::None, (0.0, 1.0, None), 0.0, Scaling::Linear),
            Self::WtAmount => sampler("Position sweep", Unit::None, number(-1.0, 1.0), 0.0),
            Self::WtAttackMs => sampler_time("Position attack", true, 0.0),
            Self::WtDecayMs => sampler_time("Position decay", false, 500.0),
            Self::WtSustain => sampler("Position sustain", Unit::None, number(0.0, 1.0), 0.0),
            Self::AnWave1 => sampler_choice(
                "Wave 1",
                ANALOG_WAVES,
                ParamValue::AnalogWave(AnalogWave::Sawtooth),
            ),
            Self::AnWave2 => sampler_choice(
                "Wave 2",
                ANALOG_WAVES,
                ParamValue::AnalogWave(AnalogWave::Sawtooth),
            ),
            Self::AnLevel2 => sampler("Level 2", Unit::None, number(0.0, 1.0), 1.0),
            Self::AnSemi2 => {
                let range = Range::Number {
                    min: -48.0,
                    max: 48.0,
                    off: None,
                    integer: true,
                };
                let row = sampler("Pitch 2", Unit::Semitones, range, 0.0);
                (row.0, row.1, row.2, row.3, row.4, Scaling::Discrete, row.6)
            }
            Self::AnFine2 => sampler("Fine 2", Unit::Cents, number(-100.0, 100.0), 7.0),
            Self::AnWidth => moving(
                "Pulse width",
                Unit::None,
                (0.02, 0.98, None),
                0.5,
                Scaling::Linear,
            ),
            Self::AnSub => sampler("Sub", Unit::None, number(0.0, 1.0), 0.0),
            Self::AnNoise => sampler("Noise", Unit::None, number(0.0, 1.0), 0.0),
            Self::AnFilter => sampler_choice(
                "Filter",
                ANALOG_FILTERS,
                ParamValue::AnalogFilter(AnalogFilter::Lp12),
            ),
            Self::AnCutoffHz => moving(
                "Cutoff",
                Unit::Hz,
                (20.0, 20_000.0, None),
                2_000.0,
                Scaling::Logarithmic,
            ),
            Self::AnResonance => moving(
                "Resonance",
                Unit::None,
                (0.0, 1.0, None),
                0.0,
                Scaling::Linear,
            ),
            Self::AnDriveDb => sampler("Drive", Unit::Db, number(0.0, 36.0), 0.0),
            Self::AnTrack => sampler("Key track", Unit::None, number(0.0, 1.0), 0.0),
            Self::AnAmount => sampler("Cutoff sweep", Unit::Semitones, number(-96.0, 96.0), 0.0),
            Self::AnAttackMs => sampler_time("Cutoff attack", true, 0.0),
            Self::AnDecayMs => sampler_time("Cutoff decay", false, 500.0),
            Self::AnSustain => sampler("Cutoff sustain", Unit::None, number(0.0, 1.0), 0.0),
            Self::PadPan => sampler("Pan", Unit::None, number(-1.0, 1.0), 0.0),
            Self::PadMute => sampler_choice(
                "Mute",
                SWITCHES,
                ParamValue::BandSwitch(BandSwitch::Disabled),
            ),
            Self::PadChoke => sampler_whole("Choke", 8.0, 0.0),
            Self::DriveDb => (
                DeviceKind::Drive,
                "Drive",
                Unit::Db,
                number(0.0, 48.0),
                ParamValue::Number(0.0),
                Scaling::Linear,
                Smoothing::Step,
            ),
            Self::Distortion => (
                DeviceKind::Drive,
                "Distortion",
                Unit::None,
                Range::Choice {
                    choices: DISTORTIONS,
                },
                ParamValue::Distortion(Distortion::Fold),
                Scaling::Discrete,
                Smoothing::Step,
            ),
            Self::CrushBits => (
                DeviceKind::Crush,
                "Bits",
                Unit::Bits,
                Range::Number {
                    min: 1.0,
                    max: 16.0,
                    off: Some(0.0),
                    integer: true,
                },
                ParamValue::Number(0.0),
                Scaling::Discrete,
                Smoothing::Step,
            ),
            Self::CrushRateHz => (
                DeviceKind::Crush,
                "Rate",
                Unit::Hz,
                Range::Number {
                    min: 50.0,
                    max: 48_000.0,
                    off: Some(0.0),
                    integer: false,
                },
                ParamValue::Number(0.0),
                Scaling::Logarithmic,
                Smoothing::Step,
            ),
            Self::Filter => (
                DeviceKind::Filter,
                "Filter",
                Unit::None,
                Range::Choice { choices: FILTERS },
                ParamValue::Filter(Filter::Off),
                Scaling::Discrete,
                Smoothing::Step,
            ),
            Self::CutoffHz => (
                DeviceKind::Filter,
                "Cutoff",
                Unit::Hz,
                number(20.0, 20_000.0),
                ParamValue::Number(1_000.0),
                Scaling::Logarithmic,
                RAMP,
            ),
            Self::Resonance => (
                DeviceKind::Filter,
                "Resonance",
                Unit::None,
                number(0.0, 1.0),
                ParamValue::Number(0.0),
                Scaling::Linear,
                RAMP,
            ),
            Self::GainDb => (
                DeviceKind::Gain,
                "Gain",
                Unit::Db,
                number(-70.0, 24.0),
                ParamValue::Number(0.0),
                Scaling::Linear,
                RAMP,
            ),
            Self::EqLowCut => eq_switch("Low cut", BandSwitch::Disabled),
            Self::EqLowCutHz => eq_hz("Low cut freq", 80.0),
            Self::EqLowCutQ => eq_q("Low cut Q", FLAT_Q),
            Self::EqLowShelf => eq_switch("Low shelf", BandSwitch::Enabled),
            Self::EqLowShelfHz => eq_hz("Low shelf freq", 120.0),
            Self::EqLowShelfDb => eq_db("Low shelf gain"),
            Self::EqLowShelfQ => eq_q("Low shelf Q", FLAT_Q),
            Self::EqBell1 => eq_switch("Bell 1", BandSwitch::Enabled),
            Self::EqBell1Hz => eq_hz("Bell 1 freq", 500.0),
            Self::EqBell1Db => eq_db("Bell 1 gain"),
            Self::EqBell1Q => eq_q("Bell 1 Q", 1.0),
            Self::EqBell2 => eq_switch("Bell 2", BandSwitch::Enabled),
            Self::EqBell2Hz => eq_hz("Bell 2 freq", 3_000.0),
            Self::EqBell2Db => eq_db("Bell 2 gain"),
            Self::EqBell2Q => eq_q("Bell 2 Q", 1.0),
            Self::EqHighShelf => eq_switch("High shelf", BandSwitch::Enabled),
            Self::EqHighShelfHz => eq_hz("High shelf freq", 8_000.0),
            Self::EqHighShelfDb => eq_db("High shelf gain"),
            Self::EqHighShelfQ => eq_q("High shelf Q", FLAT_Q),
            Self::EqHighCut => eq_switch("High cut", BandSwitch::Disabled),
            Self::EqHighCutHz => eq_hz("High cut freq", 12_000.0),
            Self::EqHighCutQ => eq_q("High cut Q", FLAT_Q),
            Self::SatShape => (
                DeviceKind::Saturator,
                "Shape",
                Unit::None,
                Range::Choice {
                    choices: SAT_SHAPES,
                },
                ParamValue::SatShape(SatShape::Tanh),
                Scaling::Discrete,
                RAMP,
            ),
            Self::SatDriveDb => (
                DeviceKind::Saturator,
                "Drive",
                Unit::Db,
                number(0.0, 48.0),
                ParamValue::Number(0.0),
                Scaling::Linear,
                RAMP,
            ),
            Self::SatOutputDb => (
                DeviceKind::Saturator,
                "Output",
                Unit::Db,
                number(-48.0, 24.0),
                ParamValue::Number(0.0),
                Scaling::Linear,
                RAMP,
            ),
            Self::SatMix => (
                DeviceKind::Saturator,
                "Mix",
                Unit::None,
                number(0.0, 1.0),
                ParamValue::Number(1.0),
                Scaling::Linear,
                RAMP,
            ),
            Self::ScaleTranspose => {
                note_dial(SCALE, "Transpose", Unit::Semitones, -48.0, 48.0, 0.0)
            }
            Self::ScaleRoot => note_choice(
                SCALE,
                "Root",
                ScaleRoot::VALUES,
                ParamValue::ScaleRoot(ScaleRoot::C),
            ),
            Self::ScaleType => note_choice(
                SCALE,
                "Scale",
                ScaleType::VALUES,
                ParamValue::ScaleType(ScaleType::Chromatic),
            ),
            Self::ScaleOutside => note_choice(
                SCALE,
                "Outside",
                ScaleOutside::VALUES,
                ParamValue::ScaleOutside(ScaleOutside::Nearest),
            ),
            Self::Chord1 => chord_note("Note 1"),
            Self::Chord1Vel => chord_velocity("Note 1 velocity"),
            Self::Chord2 => chord_note("Note 2"),
            Self::Chord2Vel => chord_velocity("Note 2 velocity"),
            Self::Chord3 => chord_note("Note 3"),
            Self::Chord3Vel => chord_velocity("Note 3 velocity"),
            Self::Chord4 => chord_note("Note 4"),
            Self::Chord4Vel => chord_velocity("Note 4 velocity"),
            Self::Chord5 => chord_note("Note 5"),
            Self::Chord5Vel => chord_velocity("Note 5 velocity"),
            Self::Chord6 => chord_note("Note 6"),
            Self::Chord6Vel => chord_velocity("Note 6 velocity"),
            Self::ArpRate => note_choice(
                ARP,
                "Rate",
                ARP_RATES,
                ParamValue::DelaySync(DelaySync::Sixteenth),
            ),
            Self::ArpStyle => note_choice(
                ARP,
                "Style",
                ArpStyle::VALUES,
                ParamValue::ArpStyle(ArpStyle::Up),
            ),
            Self::ArpGate => fraction(ARP, "Gate", MIN_ARP_GATE, 1.0, 0.5),
            Self::ArpOctaves => note_dial(ARP, "Octaves", Unit::None, 1.0, 4.0, 1.0),
            Self::ArpHold => note_choice(
                ARP,
                "Hold",
                SWITCHES,
                ParamValue::BandSwitch(BandSwitch::Disabled),
            ),
            Self::ArpRetrigger => note_choice(
                ARP,
                "Retrigger",
                SWITCHES,
                ParamValue::BandSwitch(BandSwitch::Enabled),
            ),
            Self::ArpSeed => note_dial(ARP, "Seed", Unit::None, 0.0, 9_999.0, 0.0),
        };
        ParamDescriptor {
            id: self,
            device,
            pads: PadUse::of(self),
            label,
            unit,
            range,
            default,
            scaling,
            smoothing,
            automation: Automation::of(device, &range, smoothing),
        }
    }

    /// `value` が、範囲の外にある「オフ」([`Range::Number`] の `off`) か。
    #[must_use]
    pub fn is_off(self, value: ParamValue) -> bool {
        match self.descriptor().range {
            Range::Number { off, .. } => off.is_some() && off == value.number(),
            Range::Choice { .. } => false,
        }
    }

    /// `value` が、このパラメータの値として通るか。
    ///
    /// # Errors
    ///
    /// [`ParamDescriptor::check`] と同じ。
    pub fn check(self, value: ParamValue) -> Result<(), ParamError> {
        self.descriptor().check(value)
    }
}

impl ParamDescriptor {
    /// 取れる値の説明 (`between -70 and 24 dB`、`one of off, lowpass, highpass, bandpass`)。
    /// エラーの文と CLI のヘルプが、同じこの文を使う。
    #[must_use]
    pub fn allowed(&self) -> String {
        let unit = self.unit.suffix();
        match self.range {
            Range::Number {
                min,
                max,
                off,
                integer,
            } => {
                let kind = if integer { "a whole number " } else { "" };
                let off = off.map_or_else(String::new, |off| format!("{off} (off) or "));
                format!("{off}{kind}between {min} and {max}{unit}")
            }
            Range::Choice { choices } => {
                let names: Vec<&str> = choices.iter().filter_map(|c| c.choice_name()).collect();
                format!("one of {}", names.join(", "))
            }
        }
    }

    /// `value` が、このパラメータの値として通るか。0 の符号は見ない (-0.0 は 0.0 と同じに扱う)。
    ///
    /// # Errors
    ///
    /// 範囲の外、NaN、整数でない、このパラメータの選択肢でない、のどれか。
    pub fn check(&self, value: ParamValue) -> Result<(), ParamError> {
        let param = self.id;
        let allowed = || self.allowed();
        match (self.range, value) {
            (
                Range::Number {
                    min,
                    max,
                    off,
                    integer,
                },
                ParamValue::Number(found),
            ) => {
                if found.is_nan() {
                    return Err(ParamError::NotANumber {
                        param,
                        allowed: allowed(),
                    });
                }
                if off.is_some_and(|off| off == found) {
                    return Ok(());
                }
                if !(min..=max).contains(&found) {
                    return Err(ParamError::OutOfRange {
                        param,
                        allowed: allowed(),
                        found,
                    });
                }
                if integer && found.fract() != 0.0 {
                    return Err(ParamError::NotAnInteger {
                        param,
                        allowed: allowed(),
                        found,
                    });
                }
                Ok(())
            }
            (Range::Choice { choices }, found) if choices.contains(&found) => Ok(()),
            (_, found) => Err(ParamError::NotAChoice {
                param,
                allowed: allowed(),
                found,
            }),
        }
    }

    /// コマンドが保存する形にした `value`: -0.0 は 0.0 にする (JSON を往復すると符号が変わりうるので、保存しない)。
    #[must_use]
    pub fn canonical(&self, value: ParamValue) -> ParamValue {
        if value.number() == Some(0.0) {
            ParamValue::Number(0.0)
        } else {
            value
        }
    }
}

/// すべてのパラメータの決まりの一覧。`show` やコマンドの結果 ([`crate::ProjectView`]) に `parameters` として入る。
///
/// 値を持たない: JSON に書くときは、いつも [`ParamId::descriptor`] の表を書く。読むときは、中身を見ずに読み飛ばす
/// (表は、読む側の aoto が自分で持っている)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Catalog;

impl Catalog {
    /// 一覧の中身。
    pub fn descriptors() -> impl Iterator<Item = ParamDescriptor> {
        ParamId::all().map(ParamId::descriptor)
    }
}

impl Serialize for Catalog {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(Self::descriptors())
    }
}

impl<'de> Deserialize<'de> for Catalog {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(deserializer).map(|_| Self)
    }
}
