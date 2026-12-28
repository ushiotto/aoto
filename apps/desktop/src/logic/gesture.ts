// つまみを続けて動かしたときに、Undo 1 回で動かす前に戻れるようにする「ジェスチャー」の合言葉。DOM にも時計にも依存しない。
// アプリは、同じ合言葉で続けた同じものの値の書き換えを、履歴の 1 段にまとめる (crates/aoto-core/src/history.rs)。
import type { DocumentId } from "../types";
import type { SentCommand } from "./action";
import type { Believed } from "./request";
import { WHOLE_STEPS } from "./wholeSteps";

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
 * 操作が、続いているジェスチャーをどうするか。
 *
 * - `steps`: 続けて動かすと 1 つにまとまる。− / ＋ で少しずつ動かす値だけ。
 * - `playback`: 再生の操作。アプリの履歴ではジェスチャーを切らない: つまみを掴んだまま鳴らしても・止めても、
 *   ドラッグ 1 回は Undo 1 回のまま。
 * - `once`: 1 回が 1 段。続いていたジェスチャーを終わらせる。
 *
 * 足す・消す・名前を付ける・種類を選ぶ操作は 1 回が 1 段。Undo / Redo と再生には、合言葉を付けられない (アプリが断る)。
 * Command を足したら、ここで選ぶ (選ぶまで型が通らない)。
 */
export const STEPPED: Readonly<Record<SentCommand["type"], "steps" | "playback" | "once">> = {
  tempo_set: "steps",
  // トランスポート: 設定は 1 回が 1 段 (メトロノームの音量だけは、続けて動かす)。再生・停止・頭出しは、再生のコマンド (合言葉を付けられない)。
  time_signature_set: "once",
  loop_set: "once",
  loop_set_enabled: "once",
  punch_set: "once",
  punch_set_enabled: "once",
  metronome_set_enabled: "once",
  metronome_set_level: "steps",
  count_in_set: "once",
  transport_start: "playback",
  transport_stop: "playback",
  transport_toggle: "playback",
  transport_seek: "playback",
  // 数のパラメータだけ ({@link gestureTarget})。種類を選ぶパラメータ (音源など) は 1 回が 1 段。
  device_set_param: "steps",
  track_set_mix: "steps",
  master_set_volume: "steps",
  send_set: "steps",
  send_set_pre: "once",
  send_remove: "once",
  track_set_output: "once",
  track_set_sample: "once",
  track_clear_sample: "once",
  return_add: "once",
  group_add: "once",
  track_set_mute: "once",
  track_set_solo: "once",
  track_set_arm: "once",
  track_set_monitor: "once",
  device_insert: "once",
  device_remove: "once",
  device_move: "once",
  device_set_bypass: "once",
  device_set_key: "once",
  track_add: "once",
  track_remove: "once",
  track_rename: "once",
  track_stop: "playback",
  track_stop_now: "playback",
  arrange_return: "playback",
  asset_add: "once",
  asset_remove: "once",
  asset_replace: "once",
  // 起動の設定は、選ぶもの: 1 回が 1 段。
  launch_set_quantize: "once",
  launch_set_empty_slots: "once",
  clip_set_launch_mode: "once",
  clip_set_launch_quantize: "once",
  // フォローアクション: 間隔も割合も、1 回が 1 段。種は、再生の状態。
  clip_set_follow: "once",
  clip_clear_follow: "once",
  audio_track_add: "once",
  clip_set_audio: "once",
  clip_set_region: "steps",
  clip_set_start: "steps",
  clip_set_loop: "steps",
  clip_set_loop_enabled: "once",
  clip_set_sound: "steps",
  // ワープ: 1 回が 1 段。マーカーを矢印で続けて動かすのだけは、まとまる。
  clip_set_warp: "once",
  clip_set_warp_tempo: "once",
  clip_set_warp_bars: "once",
  clip_scale_warp: "once",
  warp_marker_add: "once",
  warp_marker_move: "steps",
  warp_marker_remove: "once",
  follow_set_seed: "playback",
  // エンベロープの点: 矢印で続けて動かすと、同じ点のあいだはまとまる ({@link gestureTarget})。ドラッグ 1 回は、離したときの 1 つだけ
  // (src/logic/action.ts の `Alone`)。
  envelope_set: "steps",
  envelope_clear: "once",
  envelope_arm: "playback",
  envelope_resume: "playback",
  envelope_set_point: "once",
  envelope_move_point: "steps",
  envelope_remove_point: "once",
  // LFO: 量と始まりは、矢印で続けて動かせる ({@link gestureTarget})。ほかは、選ぶか打つかなので、1 回が 1 段。
  lfo_add: "once",
  lfo_remove: "once",
  lfo_set_shape: "once",
  lfo_set_rate: "once",
  lfo_set_phase: "steps",
  lfo_set_seed: "once",
  lfo_set_depth: "steps",
  lfo_clear_target: "once",
  scene_add: "once",
  scene_launch: "playback",
  clip_set: "once",
  clip_clear: "once",
  clip_move: "once",
  clip_copy: "once",
  clip_duplicate: "once",
  clip_set_length: "once",
  clip_launch: "playback",
  note_add: "once",
  note_remove: "once",
  // ノートを矢印で続けて動かすと、同じ選択のあいだはまとまる ({@link gestureTarget})。ドラッグは 1 回が 1 段 (`Alone`)。
  note_move: "steps",
  notes_move: "steps",
  note_set_length: "once",
  note_set_velocity: "once",
  notes_clear: "once",
  ...WHOLE_STEPS,
  undo: "once",
  redo: "once",
};

/** スロットのクリップの、合言葉での名前。画面は、いつもクリップを ID で指す。 */
const clipName = (scene: Extract<SentCommand, { type: "clip_set_sound" }>["scene"]) =>
  "clip" in scene ? scene.clip : `scene-${scene.id}`;

/** 線か LFO の先の、合言葉での名前。 */
function targetName(target: Extract<SentCommand, { type: "envelope_set" | "lfo_set_depth" }>["target"]): string {
  if (target.type === "device_param") return `${target.device.id}:${target.param}`;
  return target.type === "send_level" ? `s${target.to.id}` : target.param;
}

/**
 * エンベロープの、合言葉での名前。1 点を動かすなら、その点の番号も。デバイスの値なら、クリップは書かない (合言葉は 64 文字まで): アプリが
 * まとめるのは、同じクリップの同じ先が続いたときだけ。
 */
function lineName(command: Extract<SentCommand, { type: "envelope_set" | "envelope_move_point" }>): string {
  const point = command.type === "envelope_move_point" ? command.point : "";
  const clip = command.target.type === "device_param" ? "" : `${clipName(command.scene)}:`;
  return `line:${clip}${targetName(command.target)}:${point}`;
}

/** LFO の値の、合言葉での名前。LFO の ID は文書の中で 1 つなので、トラックは書かない。 */
const lfoName = (command: Extract<SentCommand, { type: "lfo_set_depth" | "lfo_set_phase" }>) =>
  `lfo:${command.lfo.id}${command.type === "lfo_set_phase" ? "" : `:${targetName(command.target)}`}`;

/**
 * 続けて動かすと 1 つにまとまる操作なら、その対象 (「テンポ」「ID 1005 のデバイスの gain_db」)。まとまらない操作は null。アプリが
 * まとめるのも、同じ対象の書き換えだけ。デバイスの ID は文書の中で 1 つなので、トラックは書かない (合言葉は 64 文字まで)。
 */
export function gestureTarget(command: SentCommand): string | null {
  if (STEPPED[command.type] !== "steps") return null;
  if (command.type === "track_set_mix") return `mix:${command.track.id}:${command.param}`;
  if (command.type === "send_set") return `send:${command.track.id}:${command.to.id}`;
  if (command.type === "master_set_volume") return "master";
  if (command.type === "metronome_set_level") return "click";
  if (command.type === "clip_set_region" || command.type === "clip_set_start" || command.type === "clip_set_loop")
    return `${command.type}:${clipName(command.scene)}`;
  if (command.type === "clip_set_sound") return `clip:${clipName(command.scene)}:${command.param}`;
  if (command.type === "envelope_set" || command.type === "envelope_move_point") return lineName(command);
  if (command.type === "lfo_set_depth" || command.type === "lfo_set_phase") return lfoName(command);
  if (command.type === "warp_marker_move") return `marker:${clipName(command.scene)}:${command.marker}`;
  if (command.type === "note_move") return `note:${clipName(command.scene)}:${command.note.id}`;
  if (command.type === "notes_move") return `notes:${clipName(command.scene)}`;
  if (command.type !== "device_set_param") return "tempo";
  return typeof command.value === "number" ? `param:${command.device.id}:${command.param}` : null;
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
 * 合言葉は「対象:始めたときの revision」。revision は編集のたびに増えて戻らないので、同じ文書の前のジェスチャー
 * (開いたファイルに残っていたものも含む) と同じ合言葉にはならない。
 *
 * 画面の revision は、答えが届くまで進まない。直前のジェスチャーを終えたあと (保存を頼んだ、間が空いた)、同じ revision を
 * 見たまま同じつまみを動かすと「対象:revision」が重なるので、そのときは何個めかを足す (`tempo:12.1`)。あいだに別のつまみや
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
    return STEPPED[command.type] === "playback" && previous !== null && previous.grip !== null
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
  const start = `${target}:${seen.revision}`;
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
