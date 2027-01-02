// つまみを続けて動かしたときに、Undo 1 回で動かす前に戻れるようにする「ジェスチャー」の合言葉。DOM にも時計にも依存しない。
// アプリは、同じ合言葉で続けた同じものの値の書き換えを、履歴の 1 段にまとめる (crates/aoto-core/src/history.rs)。
import { PLAYBACK, type MERGES } from "../parameters";
import type { DocumentId } from "../types";
import type { SentCommand } from "./action";
import { clipName, fadeOf, lfoName, lineName, noteName, placeName } from "./gestureNames";
import { macroKey, padKey } from "./owner";
import type { Believed } from "./request";

/** これより間が空いたら、同じつまみでも別のジェスチャーにする (ミリ秒)。 */
export const GESTURE_WINDOW_MS = 800;

/** 画面が最後に始めたジェスチャー。 */
export interface Gesture {
  /** アプリに送る合言葉。 */
  key: string;
  /** 動かしているもの ({@link gestureTarget})。 */
  target: string;
  /** 始めたときの文書。文書が替わったら、同じつまみでも続きにしない。 */
  document: DocumentId;
  /** 最後に動かした時刻 (ミリ秒)。 */
  at: number;
  /** 続けられるか。保存を頼んだ・読み直した・文書を替えたあとは、同じつまみでも続きにしない ({@link endGesture})。 */
  open: boolean;
  /** 始めたときの revision と、その revision から始めた何個めか (0 始まり。対象によらない)。合言葉を重ねないためのもの。 */
  revision: number;
  round: number;
  /**
   * ポインターで掴んで動かしているなら、そのドラッグの名前。離すまでは、間が空いても 1 つのジェスチャーで、離したら、
   * すぐに同じつまみを掴み直しても別のジェスチャー。ボタンやキーで動かしたものは null (間の長さで区切る)。
   */
  grip: string | null;
  /** 選んだものを動かしているなら、その選択 (src/logic/action.ts の `Steps`)。替わったら、続きにしない。 */
  within?: object;
}

/**
 * 続けて動かすとアプリがまとめる操作 (`MERGES`: 実際に続けて動かして調べた、生成された表) を、画面でも、まとめるか。
 *
 * - `steps`: 続けて動かすと 1 つにまとまる。− / ＋ で少しずつ動かす値だけ。
 * - `once`: 1 回が 1 段。設定・名前・種類を選ぶ操作は、続けても、1 つずつ戻せるほうがよい。
 *
 * 同じことをする Command を足すと、`MERGES` に載り、ここで選ぶまで型が通らない。`MERGES` にないもの (足す・消す・動かす) は、
 * どれも 1 回が 1 段なので、書かない。
 */
export const STEPPED: Readonly<Record<(typeof MERGES)[number], "steps" | "once">> = {
  // 曲の配置 (arrange_move・arrange_trim・placements_move) も、ノートも、同じもの (いくつもなら、同じ選択) のあいだだけ ({@link gestureTarget})。
  // ドラッグ 1 回は、離したときの 1 つだけ (src/logic/action.ts の `Alone`)。
  arrange_delete_time: "once",
  arrange_fade: "steps",
  arrange_insert_time: "once",
  arrange_move: "steps",
  arrange_offset: "once",
  arrange_trim: "steps",
  clip_scale_warp: "once",
  clip_set_follow: "once",
  clip_set_launch_mode: "once",
  clip_set_launch_quantize: "once",
  clip_set_length: "once",
  clip_set_loop: "steps",
  clip_set_loop_enabled: "once",
  clip_set_region: "steps",
  clip_set_sound: "steps",
  clip_set_start: "steps",
  clip_set_warp: "once",
  clip_set_warp_bars: "once",
  clip_set_warp_tempo: "once",
  count_in_set: "once",
  device_set_bypass: "once",
  // 数のパラメータだけ ({@link gestureTarget})。種類を選ぶパラメータ (音源など) は 1 回が 1 段。
  device_set_param: "steps",
  envelope_move_point: "steps",
  envelope_remove_point: "once",
  envelope_set: "steps",
  // 線を曲げるキーだけが、続けて送る。足す・形を替えるのは、どれも `Alone`。
  envelope_set_point: "steps",
  launch_set_empty_slots: "once",
  launch_set_quantize: "once",
  lfo_set_depth: "steps",
  lfo_set_phase: "steps",
  lfo_set_rate: "once",
  lfo_set_seed: "once",
  lfo_set_shape: "once",
  lfo_set_start: "once",
  loop_set: "once",
  loop_set_enabled: "once",
  macro_set: "steps",
  master_set_volume: "steps",
  metronome_set_enabled: "once",
  metronome_set_level: "steps",
  note_move: "steps",
  note_set_length: "once",
  note_set_velocity: "steps",
  notes_move: "steps",
  notes_quantize: "once",
  notes_stretch: "once",
  notes_transform: "once",
  notes_velocity: "steps",
  pad_rename: "once",
  pad_set_chain: "once",
  pad_set_keys: "once",
  pad_set_sample: "once",
  placements_move: "steps",
  punch_set: "once",
  punch_set_enabled: "once",
  rack_chain_set_gain: "steps",
  scene_rename: "once",
  scene_set_follow: "once",
  send_set: "steps",
  send_set_pre: "once",
  signature_change_set: "once",
  tempo_change_set: "once",
  tempo_set: "steps",
  time_signature_set: "once",
  track_rename: "once",
  track_set_arm: "once",
  track_set_mix: "steps",
  track_set_monitor: "once",
  track_set_mute: "once",
  track_set_off: "once",
  track_set_output: "once",
  track_set_solo: "once",
  warp_marker_add: "once",
  warp_marker_move: "steps",
};

/**
 * 操作が、続いているジェスチャーをどうするか。`steps` と `once` は {@link STEPPED}。`once` は、続いていたジェスチャーを終わらせる。
 *
 * `playback` は再生の操作 (`PLAYBACK`)。アプリの履歴ではジェスチャーを切らない: つまみを掴んだまま鳴らしても・止めても、
 * ドラッグ 1 回は Undo 1 回のまま。再生と Undo / Redo には、合言葉を付けられない (アプリが断る)。
 */
export function stepOf(command: SentCommand["type"]): "steps" | "playback" | "once" {
  if (isPlayback(command)) return "playback";
  return isMerging(command) ? STEPPED[command] : "once";
}

const isPlayback = (command: string): boolean => PLAYBACK.some((own) => own === command);
const isMerging = (command: string): command is keyof typeof STEPPED => Object.hasOwn(STEPPED, command);

/**
 * 続けて動かすと 1 つにまとまる操作なら、その対象 (「テンポ」「ID 1005 のデバイスの gain_db」)。まとまらない操作は null。アプリが
 * まとめるのも、同じ対象の書き換えだけ。デバイスの ID は文書の中で 1 つなので、トラックは書かない (合言葉は 64 文字まで)。
 */
export function gestureTarget(command: SentCommand): string | null {
  if (stepOf(command.type) !== "steps") return null;
  if (command.type === "track_set_mix") return `mix:${command.track.id}:${command.param}`;
  if (command.type === "send_set") return `send:${command.track.id}:${command.to.id}`;
  if (command.type === "rack_chain_set_gain") return `chain:${command.chain.id}`;
  if (command.type === "macro_set") return macroKey(command.macro.id);
  if (command.type === "master_set_volume") return "master";
  if (command.type === "metronome_set_level") return "click";
  if (command.type === "clip_set_region" || command.type === "clip_set_start" || command.type === "clip_set_loop")
    return `${command.type}:${clipName(command.scene)}`;
  if (command.type === "clip_set_sound") return `clip:${clipName(command.scene)}:${command.param}`;
  if (
    command.type === "envelope_set" ||
    command.type === "envelope_set_point" ||
    command.type === "envelope_move_point"
  )
    return lineName(command);
  if (command.type === "lfo_set_depth" || command.type === "lfo_set_phase") return lfoName(command);
  if (command.type === "warp_marker_move") return `marker:${clipName(command.scene)}:${command.marker}`;
  if (command.type === "note_move" || command.type === "notes_move") return noteName(command);
  if (command.type === "note_set_velocity" || command.type === "notes_velocity") return noteName(command);
  if (command.type === "arrange_move" || command.type === "arrange_trim") return placeName(command);
  if (command.type === "arrange_fade") return fadeOf(command);
  if (command.type === "placements_move") return "placements";
  if (command.type !== "device_set_param") return "tempo";
  const { device, param, value } = command;
  if (typeof value !== "number") return null;
  return `param:${"pad" in device ? padKey(device.pad.id) : device.id}:${param}`;
}

/** ジェスチャーを、ここで終わりにする。次に同じつまみを動かしても、続きにしない (別の合言葉で始まる)。 */
export function endGesture(gesture: Gesture | null): Gesture | null {
  return gesture === null ? null : { ...gesture, open: false };
}

/**
 * `command` を送るときのジェスチャー。まとまらない操作なら、続いていたジェスチャーを終わらせて返す (合言葉は付けない:
 * {@link gestureKey})。
 * `seen` は、操作したときに画面に出ていた文書と revision。
 *
 * 直前と同じ対象を、同じ文書で、{@link GESTURE_WINDOW_MS} 以内に動かしたなら、同じ合言葉を続ける。そうでなければ新しい合言葉にする。
 * 合言葉は「起動の名前:対象:始めたときの revision (36 進)」({@link launchOf})。revision は編集のたびに増えて戻らないので、同じ文書の前のジェスチャー
 * (開いたファイルに残っていたものも含む) と同じ合言葉にはならない。
 *
 * 画面の revision は、答えが届くまで進まない。直前のジェスチャーを終えたあと (保存を頼んだ、間が空いた)、同じ revision を
 * 見たまま同じつまみを動かすと「対象:revision」が重なるので、そのときは何個めかを足す (`571:tempo:c.1`)。あいだに別のつまみや
 * まとまらない操作をはさんでも、数え続ける。終えたジェスチャーと同じ合言葉を、もう 1 度使うことはない。
 *
 * 文書が替わったら (画面からでも、CLI の `aoto --live new / open` でも)、続きにしない: 替わった先の文書の revision が
 * たまたま同じでも、前の文書で始めたジェスチャーの合言葉は使わない。依頼そのものにも文書の名前が前提として付くので
 * (src/logic/request.ts)、前の文書への依頼が、替わった先に当たることもない。
 */
export function nextGesture(
  previous: Gesture | null,
  command: SentCommand,
  seen: Believed,
  now: number,
  within?: object,
): Gesture | null {
  const target = gestureTarget(command);
  if (target === null)
    return stepOf(command.type) === "playback" && previous !== null && previous.grip !== null
      ? previous
      : endGesture(previous);
  const next = continued(previous?.within === within ? previous : endGesture(previous), target, seen, now, null);
  return within === undefined ? next : { ...next, within };
}

/** `command` に付ける合言葉。まとまらない操作には付けない。 */
export const gestureKey = (gesture: Gesture | null, command: SentCommand): string | undefined =>
  gestureTarget(command) === null ? undefined : gesture?.key;

/**
 * つまみの値の書き換え `commands` (1 つか、同じデバイスの 2 つ) を送るときのジェスチャー。
 * `grip` はドラッグの名前 (null なら、ボタンやキーで動かしたもの: 間の長さで区切る)。同じドラッグのあいだは、どれだけ間が空いても同じ合言葉を続ける。
 * 保存・読み直し・Undo・ほかの編集のあとは、同じドラッグでも、別の合言葉で始まる。
 * `edge` は、両端を運ぶ Command (オーディオクリップの区間・ループ) の、動かしている端 (src/logic/clipKnobs.ts の `placeEdge`)。
 */
export function grippedGesture(
  previous: Gesture | null,
  commands: readonly SentCommand[],
  seen: Believed,
  now: number,
  grip: string | null,
  edge = "",
): Gesture | null {
  const [first] = commands.map((command) => gestureTarget(command));
  if (first === undefined || first === null) return null;
  const others = commands.length > 1 ? `+${commands.length - 1}` : "";
  return continued(previous, `${first}${edge}${others}`, seen, now, grip);
}

/**
 * 合言葉の頭に付ける、アプリの起動 1 回ごとに違う名前: 文書の出どころ (乱数) の終わりの 3 桁。CLI で手で付けた合言葉や、前の起動の
 * 画面の合言葉と、たまたま重なって、ほかの人の編集と 1 段にまとまらないようにする (#117)。
 * いちばん長い合言葉でも、アプリの上限 (64 文字) に
 * 収まるように、3 桁にして、revision は 36 進で書く。
 * 前の起動と名前が重なるのは 4,096 回に 1 回で、そのうえ、同じ対象で、revision も同じで、段がまだ続いているときにだけ、まとまる。
 */
function launchOf(document: DocumentId): string {
  const end = document.lastIndexOf(".");
  return document.slice(Math.max(0, end - 3), end);
}

/** `target` を動かす操作の合言葉: `previous` の続きならそのまま、そうでなければ新しいもの。 */
function continued(
  previous: Gesture | null,
  target: string,
  seen: Believed,
  now: number,
  grip: string | null,
): Gesture {
  const here = previous?.document === seen.document;
  const held = here && previous.target === target && previous.open && previous.grip === grip;
  if (held && (grip !== null || now - previous.at <= GESTURE_WINDOW_MS)) return { ...previous, at: now };
  const round = here && previous.revision === seen.revision ? previous.round + 1 : 0;
  const start = `${launchOf(seen.document)}:${target}:${seen.revision.toString(36)}`;
  return {
    key: round === 0 ? start : `${start}.${round}`,
    target,
    document: seen.document,
    at: now,
    open: true,
    revision: seen.revision,
    round,
    grip,
  };
}
