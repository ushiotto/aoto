// アプリ自身の断り (Rust の `AppReason`。ファイル、書き出し、バウンス、プリセットなど) の、画面での文。何が悪いかと、直し方。
// Rust に理由が増えると、ここに文を足すまで型が通らない。
import { CLIP_PARAMETERS, LIMITS } from "../../parameters";
import { keyName } from "../keyHelp";
import type { AppReason, AudioRefusalReason, KeyFault, KeyFixed, PresetPlace, StopReason } from "../../types";
import { fileText, isOfFile, quoted } from "./appFile";
import { spaced } from "./values";

type WorkReason = Exclude<AppReason, Parameters<typeof fileText>[0]>;

const PLACES: Readonly<Record<PresetPlace, string>> = {
  no_instrument_here: "音源を含むので、音源のあるトラックにだけ入れられます",
  needs_instrument:
    "音源のないチェーンなので、このトラックには使えません。オーディオトラック・リターン・グループ・マスターに入れてください",
  instrument_is_fixed: "音源のプリセットなので、トラックの音源とだけ替えられます",
  other_part: "入る場所が違うので、そのデバイスとは替えられません (ノートのデバイスは音源の前、エフェクトは後ろです)",
  whole_rack: "ラックなので、ラックの中には入れられず、1 つのデバイスとも替えられません",
  not_a_rack: "ラックではないので、ラックとは替えられません。先にラックを消してから入れてください",
};

const STOPS: Readonly<Record<StopReason, string>> = {
  project_replaced: "別のプロジェクトを開いたので、やめました",
  project_moved: "プロジェクトを別の場所に保存したので、やめました",
  project_edited: "途中でプロジェクトが編集されたので、その編集を守るためにやめました",
  asset_changed: "対象の音が、途中で消されたか替えられたので、やめました",
  slot_lost: "入れる先のスロットが、途中で空でなくなったので、何も入れていません",
  track_lost: "対象のトラックが、途中で消されたので、何も足していません",
  sampler_changed: "途中でトラックの音か音源が替えられたので、何も足していません",
  source_edited: "途中でトラックが編集されたので、置き換えていません。もう 1 度バウンスしてください",
  scene_lost: "対象のシーンが、途中で消されたので、何も足していません",
  pad_lost: "対象のパッドが、途中で消されたので、何も足していません",
  pad_taken: "途中でパッドの空きが無くなったか、同じノートのパッドができたので、何も足していません",
  tracks_full: `途中でトラックが上限 (${LIMITS.tracks} 本) になったので、何も足していません`,
  chain_changed: "対象のデバイスチェーンが、途中で変わったので、プリセットを入れていません",
  quitting: "アプリを終えるので、やめました",
};

const AUDIO: Readonly<Record<AudioRefusalReason, string>> = {
  needs_app: "音声を扱えるのは、起動中のアプリだけです",
  empty_change: "変えるものがありません",
  unknown_device: "選んだ音のデバイスが見つかりません。音声の設定で選び直してください",
  no_device: "音のデバイスがありません。つないで、もう 1 度試してください",
  unsupported_sample_rate: "デバイスが、そのサンプルレートを受け付けません",
  unsupported_buffer: "デバイスが、その大きさのバッファを受け付けません",
  unsupported_pair: "デバイスに、その出力チャンネルの組はありません",
  devices_unavailable: "音のデバイスの一覧を取れません",
  meters_busy: "音の大きさを、いまは読めません。もう 1 度試してください",
  open_failed: "音のデバイスを開けません。ほかのアプリが使っていないかを確かめてください",
  unknown_midi_input: "その MIDI の入力は、いまはありません。抜けていないかを確かめてください",
  midi_unavailable: "MIDI の入力の一覧を取れません",
  bad_midi: "読めない MIDI のメッセージなので、流していません",
  not_playing: "音声の出力が動いていません。音声の設定を確かめてください",
  input_busy: "前の録音の入力が、まだ閉じていません。少し待って、もう 1 度試してください",
  unsupported_input: "選んだ入力チャンネルが、デバイスにありません。音声の設定の Input で選び直してください",
  bad_offset: "録音のずらしが、上限を超えています",
  permission_denied:
    "macOS が、aoto にマイクを使わせていません。システム設定の「プライバシーとセキュリティ」→「マイク」で aoto を許可してください",
  input_lost: "入力デバイスがいなくなったか、設定が変わりました。つなぎ直してください",
  precondition: "音声の設定は、プロジェクトの版を条件にできません",
  stale_listen: "頼んだあとに聞くのをやめたか、入力がなくなったので、音は出していません",
  recording: "録音しているあいだは、試し聞きできません",
  sound_not_answering: "前の音を読んでいるディスクが、まだ答えません。少し待ってください",
  bad_level: "試し聞きの大きさが、選べる範囲の外です",
  pad_silent: "そのパッドは、いまは鳴りません。ミュートと、音が入っているかを確かめてください",
};

const FIXED: Readonly<Record<KeyFixed, string>> = {
  direction: "押した矢印の向きで、することが変わるからです",
  menu: "macOS のメニューに、同じキーがあるからです",
  dialog: "ダイアログや文字の欄を、キーボードだけで使えなくなるからです",
};

const KEY_FAULTS: Readonly<Record<KeyFault, string>> = {
  unknown: "英字・数字・記号か、矢印や F1 などのキーを押してください",
  control: "Control は、文字の編集と入力の切り替えに使うので、付けられません",
  option_with_character: "Option と文字の組は、別の文字になります。Option は、矢印や F1 などと組にしてください",
  shift_with_sign: "記号と数字には、Shift を付けずに、その文字だけを書いてください",
};

type Plain = Exclude<WorkReason, { of: unknown }>;
const PLAIN: Readonly<Record<Plain["name"], string>> = {
  no_note_to_write: "書き出すノートがありません",
  long_midi: "ノートが多すぎて、1 つの MIDI ファイルに書けません。クリップを 1 つずつ書き出してください",
  long_rest: "休みが長すぎて、MIDI ファイルに書けません。配置の間を詰めるか、クリップを 1 つずつ書き出してください",
  long_midi_tempos: "MIDI ファイルが長すぎて、テンポの変化を曲に置けません。テンポを入れなければ、ノートは置けます",
  silent_bounce: "そこでは音が鳴らないので、バウンスするものがありません",
  silent_cut: "切る範囲に音がないので、表にするものがありません。範囲を動かしてください",
  is_key:
    "このトラックは、別のトラックのコンプレッサーの鍵になっています。置き換えずにバウンスしてください (元のトラックは、ミュートして残ります)",
  no_memory: "音に使うメモリに収まりません。短くするか、サンプルレートを下げてください",
  no_scene: "シーンがありません。先に、シーンを 1 つ足してください",
  no_hits: "クリップの使っているところに、打音が見つかりません。拍で切ってください",
  short_loop: `ループが短すぎて、ノートがクリップの上限 (${LIMITS.clip_notes} 個) を超えます。ループを長くしてください`,
  long_sound: "音が長すぎて、切るところをぴったり合わせられません。短いファイルにするか、切るところを動かしてください",
  streamed_sound:
    "このクリップの音は長く、鳴らしながら少しずつ読んでいます。パッドには、まるごと読み込める音が要ります。短いファイルに切り出すか、ほかの長い音を外してください",
  not_loaded: "音をまだ読み込んでいないので、打音が分かりません。少し待って、もう 1 度試してください",
  bad_preset_name:
    "その名前は、プリセットに付けられません。空のもの・長すぎるもの・「/」「\\」「:」や見えない文字を含むもの・「.」で始まるもの・前後に空白のあるものは使えません",
  silenced: "頼んだあとに音を止めたので、鳴らしていません",
  setting_overtaken: "あとから選んだ設定が先に届いたので、前のものは当てていません",
  overtaken:
    "ファイルを読んでいるあいだに、いまのプロジェクトが変わったので、替えずに残しました。失われたものはありません。もう 1 度、同じ操作をしてください",
  punch_is_over: "録音する範囲を、もう過ぎています。範囲より前から録音してください",
  no_room_for_notes: `クリップ (${LIMITS.clip_notes} 個まで) かプロジェクトに、もうノートが入りません。ノートを減らすか、別のスロットに録ってください`,
  empty_take: "そのテイクには、音が入っていません",
  take_placed: "そのテイクは、もうプロジェクトに入っています",
};
const isPlain = (why: WorkReason): why is Plain => Object.hasOwn(PLAIN, why.name);

function measuredText(why: Exclude<WorkReason, Plain>): string {
  switch (why.name) {
    case "too_many_midi_notes":
      return `ノートが ${why.of.found} 個あります。1 つのクリップに入るのは ${LIMITS.clip_notes} 個までなので、取り込んでいません。書き出したソフトで分けるか、チャンネルを 1 つだけ選んでください`;
    case "midi_tempo_outside":
      return `ファイルのテンポが、${why.of.count} か所で、曲に使える範囲の外になります (はじめは ${why.of.beat.toFixed(1)} 拍めの ${why.of.bpm.toFixed(1)} BPM)。取り込んでいません。テンポを入れなければ、ノートは置けます`;
    case "too_many_midi_tempos":
      return `ファイルのテンポの変化 ${why.of.found} 個と、曲に残る ${why.of.others} 個を合わせると、上限の ${LIMITS.tempo_changes} 個を超えるので、取り込んでいません。テンポを入れなければ、ノートは置けます`;
    case "long_bounce":
      return `${why.of.turns} 周すると ${why.of.beats} 拍になり、クリップの長さの上限を超えます。周の数を減らしてください`;
    case "unread_sounds":
      return `読めない音があるので、何も作っていません: ${why.of.names}`;
    case "short_cut":
      return `切る範囲は ${why.of.frames} フレームで、1 周期 (${why.of.needed} フレーム) に足りません。範囲を広げるか、1 周期を短くしてください`;
    case "long_line":
      return `曲に沿って書き直すと、エンベロープの点が ${why.of.points} 個になり、上限の ${LIMITS.points} 個を超えます。エンベロープを簡単にするか、スロットのクリップをバウンスしてください`;
    case "fades_in_the_way":
      return `クリップに「${CLIP_PARAMETERS[why.of.param].label}」があり、切り分けた音には付けられません。0 にしてから、もう 1 度切り分けてください`;
    case "preset_taken":
      return `${quoted(why.of.name)}という名前のプリセットが、もうあります。別の名前にしてください`;
    case "preset_misfit":
      return `${quoted(why.of.name)}は、${PLACES[why.of.why]}`;
    case "newer_preset":
      return `${quoted(why.of.name)}は、新しい版の aoto で作られたプリセットです。aoto を更新してください`;
    case "broken_preset":
      return `${quoted(why.of.name)}は、壊れているか、プリセットではないので、使えません`;
    case "preset_not_as_seen":
      return `${quoted(why.of.name)}は、一覧を読んだあとに変わっています。読み直した一覧で確かめて、もう 1 度実行してください`;
    case "no_such_preset":
      return `${quoted(why.of.name)}というプリセットはありません`;
    case "no_such_lap":
      return why.of.laps === 0
        ? "途中で切れた録音なので、周が分かりません。周を選ばずに入れてください"
        : `そのテイクに、${why.of.lap} 周めはありません (あるのは ${why.of.laps} 周まで)。一覧を読み直してください`;
    case "pad_sound":
      return `${spaced(why.of.pads)}のパッドの音を使えないので、保存していません`;
    case "key_taken": {
      const holders = why.of.holders.map(({ label }) => quoted(label)).join("と");
      return why.of.holders.some(({ fixed }) => fixed !== undefined)
        ? `${keyName(why.of.key)} は、キーを替えられない操作${holders}が使っています。別のキーにしてください`
        : `${keyName(why.of.key)} は、${holders}が使っています。別のキーにするか、そこから外して付けてください`;
    }
    case "key_reserved":
      return `${keyName(why.of.key)} は、メニューか macOS、ボタンやダイアログが使うので、付けられません。別のキーにしてください`;
    case "key_is_fixed":
      return `この操作のキーは替えられません。${FIXED[why.of.why]}`;
    case "bad_key":
      return `${quoted(why.of.text)}は使えません。${KEY_FAULTS[why.of.why]}`;
    case "keys_unreadable":
      return `キーの設定のファイル ${why.of.path} が読めないので、替えていません。すべてを既定に戻すと、いまのファイルを別の名前で残して、作り直します`;
    case "audio":
      return AUDIO[why.of.why];
    case "stopped":
      return STOPS[why.of.why];
    default:
      return why satisfies never;
  }
}

/** アプリ自身の断りの文。 */
export function appText(why: AppReason): string {
  if (isOfFile(why)) return fileText(why);
  return isPlain(why) ? PLAIN[why.name] : measuredText(why);
}
