import { CLIP_LIMIT, LIMITS, MIN_PLACEMENT, SONG_LIMIT, WAVE_CYCLE, WAVE_MOST } from "../../parameters";
import type { FollowOf, Misfit, NoteOf, TimeError, ValueError } from "../../types";
import { MIX_NAMES } from "../laneValues";
import { formatSignature } from "../transport";
import type { Names } from "./names";
import { foundText, longName, midText, refusedValue } from "./values";

/** 見つけた値を持つ理由。 */
type Measured = Extract<ValueError, { of: unknown }>;
type Plain = Exclude<ValueError, Measured>;

const TIMES: Readonly<Record<TimeError["name"], string>> = {
  bpm_out_of_range: `テンポは ${LIMITS.tempo.join(" から ")} BPM です`,
  sample_rate_out_of_range: `レートは ${LIMITS.asset_rate.join(" から ")} Hz です`,
  invalid_time_signature: `拍子は、1 から ${LIMITS.signature[0]} の数と、${LIMITS.signature[1]} までの 2 の累乗 (4、8 など) です`,
  beats_out_of_range: "拍は、0 以上の数で書いてください",
  tempo_changes_out_of_order: "テンポの変わり目の順が違います",
  reversed_range: "範囲の終わりは、始まりより後にしてください",
  empty_loop: "ループの長さが 0 です",
};

/** 値を言わない理由。上限と範囲だけで足りる。 */
const PLAIN: Readonly<Record<Plain["name"], string>> = {
  too_many_tracks: `トラックは ${LIMITS.tracks} 本までです`,
  tempo: TIMES.bpm_out_of_range,
  too_many_notes: `ノートは、クリップ 1 つに ${LIMITS.clip_notes} 個までです`,
  pitch: "音の高さは 0 から 127 です",
  velocity: "ベロシティは 1 から 127 です",
  note_start: "ノートの始まりは、クリップの中にしてください",
  note_length: `ノートの長さは、0 より大きく ${CLIP_LIMIT.notes} 拍までです`,
  quantize_amount: "クオンタイズの強さは 0 から 100 % です",
  asset_name: `音の名前は 1 から ${LIMITS.asset_name_bytes} バイトです`,
  too_many_assets: `プロジェクトの音は ${LIMITS.assets} 個までです`,
  gesture_key: "続けた操作の合言葉の長さが、決まりに合いません",
  follow_chance: `フォローの確率は 0 から ${LIMITS.follow_chance} です`,
  midi_input: "MIDI の入力の名前の長さが、決まりに合いません",
  knob_presses_nothing:
    "14 ビットの CC と、回した量で送るつまみは、値だけを動かせます。操作には、ふつうの CC かノートを割り当ててください",
  note_sets_no_value: "ノートで値は動かせません。値には CC を、ノートには操作を割り当ててください",
  mapping_without_range: "値の割り当てには、範囲が要ります",
  mapping_with_range: "操作の割り当てに、範囲はありません",
  target_without_device: "割り当ての先に、デバイスがありません",
  target_without_macro: "割り当ての先に、マクロがありません",
  too_many_mappings: `MIDI の割り当ては ${LIMITS.mappings} 個までです`,
  placement_range: `曲に置けるのは 0 から ${SONG_LIMIT} 拍までです`,
  short_placement: `配置が短すぎます。${MIN_PLACEMENT} 拍は要ります`,
  placement_offset: `配置の始まりは、クリップの頭から ${LIMITS.offset_beats} 拍までです`,
  mixed_performance: "録った演奏の、トラックの並びが違います",
  no_time_to_insert: "入れる長さは、0 拍より長くしてください",
  no_fade_named: "フェードの長さを、始まりか終わりのどちらかに決めてください",
  empty_scene: "シーンにクリップがありません。休みとして置くなら、長さを決めてください",
  position: `位置は 0 から ${SONG_LIMIT} 拍までです`,
  bars_from_one: "小節と拍は 1 から数えます。曲の頭は 1:1:0 です",
  range: `範囲は 0 から ${SONG_LIMIT} 拍までです`,
  backwards_range: TIMES.reversed_range,
  short_range: `範囲が短すぎます。${LIMITS.loop_beats} 拍は要ります`,
  signature_change_at_start: "曲の頭の拍子は、変化ではなく、上の帯の拍子で決めます",
  too_many_signature_changes: `拍子の変化は ${LIMITS.signature_changes} 個までです`,
  tempo_change_at_start: "曲の頭のテンポは、変化ではなく、上の帯のテンポで決めます",
  too_many_tempo_changes: `テンポの変化は ${LIMITS.tempo_changes} 個までです`,
  metronome_level: `メトロノームの音量は ${LIMITS.metronome_db.join(" から ")} dB です`,
  count_in: `カウントインは ${LIMITS.count_in_bars} 小節までです`,
};
const isPlain = (why: ValueError): why is Plain => Object.hasOwn(PLAIN, why.name);

const NOTES: Readonly<Record<NoteOf, string>> = { clip: "ノート", new: "足すノート", copy: "写すノート" };
const UNITS: Readonly<Record<FollowOf, string>> = {
  clip: "フォローまでの長さは、1 から",
  scene: "次のシーンまでの長さは、1 から",
};

/** 配置 `own` を、まとめて動かせない理由。 */
function misfitText(own: string, why: Misfit): string {
  if (why.name === "no_track") return `${own}を置けるトラックが、そこまで離れたところにありません`;
  const { start, by } = why.of;
  return `${own}は${midText(start, "拍")}から始まるので、${foundText(by, "拍")}ぶん前へは動かせません`;
}

/** 使えない字の番号 (`U+202E`)。 */
const codeOf = (letter: number): string => `U+${letter.toString(16).toUpperCase().padStart(4, "0")}`;

function measuredText(why: Measured, names: Names): string {
  switch (why.name) {
    case "clip_length":
      return `このクリップの長さは、0 より大きく${midText(why.of.most, "拍")}までです`;
    case "time":
      return TIMES[why.of.name];
    case "note":
      return `${NOTES[why.of.note]} ${why.of.number}: ${valueText(why.of.why, names)}`;
    case "placement":
      return misfitText(names.placement(why.of.placement), why.of.why);
    case "long_name":
      return `${longName("", LIMITS.name_bytes)}。いまは ${why.of.found} バイトです`;
    case "unfit_name":
      return `名前に使えない字 (${codeOf(why.of.letter)}) が入っています。改行、制御文字、文字の向きを変える字は使えません`;
    case "asset_bytes":
      return `音のファイルは ${LIMITS.asset_bytes} バイトまでです (これは ${why.of.found} バイト)`;
    case "asset_channels":
      return `音のチャンネルは 1 から ${LIMITS.asset_channels} です (これは ${why.of.found})`;
    case "asset_rate":
      return `音のレートは ${LIMITS.asset_rate.join(" から ")} Hz です (これは ${why.of.found} Hz)`;
    case "asset_frames":
      return "音のファイルの大きさと、長さが合いません";
    case "table_frames": {
      const near = [why.of.below, why.of.above].filter((frames) => frames !== null).join(" か ");
      return `ウェーブテーブルにできるのは、${WAVE_CYCLE} フレームの倍数 (${WAVE_MOST} 周期まで) か、16 フレームより長い 1 周期のファイルです (これは ${why.of.found} フレーム)。ほかのソフトで ${near} フレームに切るか、無音を足してください`;
    }
    case "frame_range":
      return "使う範囲は、始まりが終わりより前で、音の長さに収まるようにしてください";
    case "start_frame":
      return "始まりは、音の終わりより前にしてください";
    case "mix_not_a_number":
      return `${MIX_NAMES[why.of.param]}は数です。${refusedValue(foundText(why.of.found))}`;
    case "macro_share":
      return `マクロの値は 0 から 1 です。${refusedValue(foundText(why.of.found))}`;
    case "not_a_knob":
      return `${why.of.command} 番目の操作はつまみを動かさないので、手の動きを付けられません`;
    case "same_knob":
      return `${why.of.first} 番目と ${why.of.second} 番目の操作が、同じつまみを動かしています`;
    case "move_of_no_command":
      return `手の動きが ${why.of.command} 番目の操作を指していますが、操作は ${why.of.count} つです`;
    case "follow_count":
      return `${UNITS[why.of.of]} ${LIMITS.follow_count} です`;
    case "no_follow_chance":
      return "2 つのフォローのどちらかは、確率を 0 より大きくしてください";
    case "midi_channel":
      return `MIDI のチャンネルは 1 から 16 です。${refusedValue(foundText(why.of.found))}`;
    case "midi_cc":
      return `割り当てられる CC は 0 から ${LIMITS.mapped_cc} です。${foundText(why.of.found)}は、MIDI の決まった用途に使われます`;
    case "midi_paired_cc":
      return `14 ビットの CC の番号は、上の 7 ビットの 0 から 31 です (下の 7 ビットは、32 を足した番号で届きます)。${refusedValue(foundText(why.of.found))}`;
    case "midi_note":
      return `MIDI のノートは 0 から 127 です。${refusedValue(foundText(why.of.found))}`;
    case "map_range": {
      const { whole, from, to, found } = why.of;
      return `割り当ての範囲は${midText(from, "")}から${midText(to, "")}${whole ? "の整数" : ""}です。${refusedValue(foundText(found))}`;
    }
    case "already_mapped":
      return "もう同じ先に割り当ててあります";
    case "too_many_placements":
      return `曲の配置は ${LIMITS.placements} 個までです (この操作のあとは ${why.of.found} 個)`;
    case "fades_too_long": {
      const { rise, fall, length } = why.of;
      return `始まりと終わりのフェードは、足して配置の長さ (${foundText(length, "拍")}) までです (いまは${midText(rise, "拍")}と${midText(fall, "拍")})`;
    }
    case "past_the_song":
      return `曲にあるものが ${foundText(why.of.end, "拍")}まで動き、曲の終わり (${SONG_LIMIT} 拍) を越えます`;
    case "no_signature_change":
      return `${foundText(why.of.at, "拍")}のところに、拍子の変化はありません`;
    case "signature_change_there":
      return `${foundText(why.of.at, "拍")}のところには、もう拍子の変化があります`;
    case "no_tempo_change":
      return `${foundText(why.of.at, "拍")}のところに、テンポの変化はありません`;
    case "tempo_changes_too_close":
      return `${foundText(why.of.at, "拍")}のテンポの変化が、${midText(why.of.before, "拍")}の変化か曲の頭から近すぎます。${LIMITS.tempo_stretch_beats} 拍は離してください`;
    case "split":
      return `分けるところは、配置の中 (${foundText(why.of.start, "拍")}から${midText(why.of.end, "拍")}) にしてください`;
    case "no_such_beat":
      return `${formatSignature(why.of.signature)} の小節の拍は、1 から ${why.of.signature.numerator} です。${refusedValue(foundText(why.of.found))}`;
    case "no_such_tick":
      return `${formatSignature(why.of.signature)} の、拍の中の細かい位置は、0 から ${why.of.last} です。${refusedValue(foundText(why.of.found))}`;
    default:
      return why satisfies never;
  }
}

/** 値が決まりに合わない理由。 */
export function valueText(why: ValueError, names: Names): string {
  return isPlain(why) ? PLAIN[why.name] : measuredText(why, names);
}
