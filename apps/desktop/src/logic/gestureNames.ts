// ジェスチャーの合言葉 (src/logic/gesture.ts) の中での、クリップ・線・LFO の名前。
import type { SentCommand } from "./action";

/** スロットのクリップの、合言葉での名前。画面は、いつもクリップを ID で指す。 */
export const clipName = (scene: Extract<SentCommand, { type: "clip_set_sound" }>["scene"]) =>
  "clip" in scene ? scene.clip : `scene-${scene.id}`;

/** 線か LFO の先の、合言葉での名前。 */
function targetName(target: Extract<SentCommand, { type: "envelope_set" | "lfo_set_depth" }>["target"]): string {
  if (target.type === "device_param") return `${target.device.id}:${target.param}`;
  if (target.type === "macro") return "id" in target.macro ? `m${target.macro.id}` : "macro";
  return target.type === "send_level" ? `s${target.to.id}` : target.param;
}

/** 直す点の、合言葉での名前: 動かすなら番号、書くなら拍。まるごと書くなら、ない。 */
function pointName(command: Parameters<typeof lineName>[0]): string {
  if (command.type === "envelope_move_point") return String(command.point);
  return command.type === "envelope_set_point" ? `@${Number(command.point.beat.toFixed(6))}` : "";
}

/**
 * エンベロープの、合言葉での名前。1 点を直すなら、どの点かも。デバイスの値なら、クリップは書かない (合言葉は 64 文字まで): アプリが
 * まとめるのは、同じクリップの同じ先が続いたときだけ。
 */
export function lineName(
  command: Extract<SentCommand, { type: "envelope_set" | "envelope_set_point" | "envelope_move_point" }>,
): string {
  const point = pointName(command);
  const home = command.scene === "song" ? "song" : clipName(command.scene);
  const clip = command.target.type === "device_param" ? "" : `${home}:`;
  return `line:${clip}${targetName(command.target)}:${point}`;
}

/** LFO の値の、合言葉での名前。LFO の ID は文書の中で 1 つなので、トラックは書かない。 */
export const lfoName = (command: Extract<SentCommand, { type: "lfo_set_depth" | "lfo_set_phase" }>) =>
  `lfo:${command.lfo.id}${command.type === "lfo_set_phase" ? "" : `:${targetName(command.target)}`}`;

/** 曲の配置の、合言葉での名前。動かすのと端を引くのは、別のもの。画面は、いつも配置を ID で指す。 */
export function placeName({ type, track, placement }: Extract<SentCommand, { type: "arrange_move" | "arrange_trim" }>) {
  const own = typeof placement === "object" ? placement.clip : `${track.id}-${placement}`;
  return `${type === "arrange_move" ? "place" : "span"}:${own}`;
}

/** 曲の配置のフェードの、合言葉での名前。始まりと終わりは、別のもの。両方を決めるものは、続きにしない。 */
export function fadeOf(command: Extract<SentCommand, { type: "arrange_fade" }>): string | null {
  const { track, placement, fade_in, fade_out } = command;
  if (fade_in !== null && fade_out !== null) return null;
  const own = typeof placement === "object" ? placement.clip : `${track.id}-${placement}`;
  return `${fade_in === null ? "fall" : "rise"}:${own}`;
}

/** 選んだノートを動かす・強さを変えるときの、合言葉での名前。1 つ用の Command なら、ノートの番号も。 */
export function noteName(
  command: Extract<SentCommand, { type: "note_move" | "notes_move" | "note_set_velocity" | "notes_velocity" }>,
): string {
  const kind = command.type === "note_move" || command.type === "notes_move" ? "note" : "loud";
  const own = "note" in command ? `:${command.note.id}` : "";
  return `${kind}${own === "" ? "s" : ""}:${clipName(command.scene)}${own}`;
}
