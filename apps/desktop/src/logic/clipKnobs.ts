// オーディオクリップの値を、つまみ (src/logic/knobs.ts) として読み書きする。DOM に依存しない。
//
// 場所 (区間・始まり・ループの端) は、アプリではファイルのフレームの番号。つまみでは、ファイルの長さを 1 とする割合で、フレームに丸める
// のはここだけ。範囲を持つ Command は、いつも両端を運ぶので、動かさない側は、渡された中身のものをそのまま書く。
import type { AudioClip, FrameSpan, Project } from "../types";
import type { ScreenCommand } from "./action";
import { CLIP_VALUES, isClipPlace, isClipValue, type ClipKnob, type ClipPlace, type KnobParam } from "./chain";
import { soundClipIn, type SoundClip } from "./clips";

type Commands<T extends ScreenCommand["type"]> = Extract<ScreenCommand, { type: T }>;
type SoundCommand = Commands<"clip_set_region" | "clip_set_start" | "clip_set_loop" | "clip_set_sound">;

const isSoundCommand = (command: ScreenCommand): command is SoundCommand =>
  command.type === "clip_set_region" ||
  command.type === "clip_set_start" ||
  command.type === "clip_set_loop" ||
  command.type === "clip_set_sound";

/** 同じ範囲の、どちらの端か (`:start` / `:end`)。範囲の端でなければ空。両端は同じ Command で動くが、別々に動かすもの。 */
export function placeEdge(param: KnobParam | undefined): string {
  if (param === "clip_region_start" || param === "clip_loop_start") return ":start";
  return param === "clip_region_end" || param === "clip_loop_end" ? ":end" : "";
}
/** `param` を書き換えると、一緒に送られるものの名前。範囲の Command は両端を運ぶので、両端で 1 つ。 */
export const sharedName = (param: KnobParam): string =>
  placeEdge(param) === "" ? param : param.slice(0, param.lastIndexOf("_"));

/** 場所 `place` の、いまのフレーム。 */
function frameOf(audio: AudioClip, place: ClipPlace): number {
  switch (place) {
    case "clip_region_start":
      return audio.region.start;
    case "clip_region_end":
      return audio.region.end;
    case "clip_start":
      return audio.start;
    case "clip_loop_start":
      return audio.loop_span.start;
    case "clip_loop_end":
      return audio.loop_span.end;
    default:
      return place satisfies never;
  }
}

/** 数の値 (場所は、長さ `frames` を 1 とする割合)。 */
export const clipValue = (audio: AudioClip, frames: number, param: ClipKnob): number =>
  isClipPlace(param) ? frameOf(audio, param) / frames : audio[CLIP_VALUES[param]];

/**
 * 端を 1 つ動かした範囲。空にならないところで止まり、ファイルの外へ出ない。動かさない端も、ファイルの中に収める
 * (短いファイルに差し替えたあとの範囲は、はみ出していて、そのままではアプリが断る)。
 */
function withEdge(span: FrameSpan, edge: "start" | "end", frame: number, frames: number): FrameSpan {
  if (edge === "start") {
    const end = Math.min(span.end, frames);
    return { start: Math.max(0, Math.min(frame, end - 1)), end };
  }
  const start = Math.min(span.start, frames - 1);
  return { start, end: Math.min(frames, Math.max(frame, start + 1)) };
}

/** `param` を `value` にした中身。 */
export function withClipValue(audio: AudioClip, frames: number, param: ClipKnob, value: number): AudioClip {
  if (!isClipPlace(param)) return { ...audio, [CLIP_VALUES[param]]: value };
  const frame = Math.round(value * frames);
  switch (param) {
    case "clip_region_start":
      return { ...audio, region: withEdge(audio.region, "start", frame, frames) };
    case "clip_region_end":
      return { ...audio, region: withEdge(audio.region, "end", frame, frames) };
    case "clip_start":
      return { ...audio, start: Math.max(0, Math.min(frame, frames - 1)) };
    case "clip_loop_start":
      return { ...audio, loop_span: withEdge(audio.loop_span, "start", frame, frames) };
    case "clip_loop_end":
      return { ...audio, loop_span: withEdge(audio.loop_span, "end", frame, frames) };
    default:
      return param satisfies never;
  }
}

/** `project` のクリップの `param` を `value` にする Command。 */
export function setClipValue(
  { track, clip, asset }: NonNullable<ReturnType<typeof soundClipIn>>,
  param: ClipKnob,
  value: number,
): SoundCommand {
  const at = { track: { id: track.id }, scene: { clip: clip.id } };
  if (isClipValue(param)) return { type: "clip_set_sound", ...at, param: CLIP_VALUES[param], value };
  const { region, start, loop_span: loop } = withClipValue(clip.audio, asset.source.frames, param, value);
  switch (param) {
    case "clip_region_start":
    case "clip_region_end":
      return { type: "clip_set_region", ...at, ...region };
    case "clip_start":
      return { type: "clip_set_start", ...at, frame: start };
    case "clip_loop_start":
    case "clip_loop_end":
      return { type: "clip_set_loop", ...at, ...loop };
    default:
      return param satisfies never;
  }
}

/** 範囲の、`from` から `to` で動いた端。両方動いていれば null (つまみ 1 つの書き換えではない)。 */
function edgeMoved(from: FrameSpan, to: FrameSpan): "start" | "end" | null {
  if (from.end === to.end) return "start";
  return from.start === to.start ? "end" : null;
}

const VALUE_KNOBS = Object.keys(CLIP_VALUES).filter((name) => isClipValue(name));

/** `command` が動かすつまみ。 */
function knobIn(command: SoundCommand, { audio }: SoundClip): ClipKnob | undefined {
  switch (command.type) {
    case "clip_set_sound":
      return VALUE_KNOBS.find((knob) => CLIP_VALUES[knob] === command.param);
    case "clip_set_start":
      return "clip_start";
    case "clip_set_region": {
      const edge = edgeMoved(audio.region, command);
      return edge === null ? undefined : `clip_region_${edge}`;
    }
    case "clip_set_loop": {
      const edge = edgeMoved(audio.loop_span, command);
      return edge === null ? undefined : `clip_loop_${edge}`;
    }
    default:
      return command satisfies never;
  }
}

/** `command` が、`project` のオーディオクリップの値 1 つの書き換えなら、どのクリップの、どの値を、いくつにするか。 */
export function clipValueIn(
  command: ScreenCommand,
  project: Project,
): { clip: number; param: KnobParam; value: number } | null {
  if (!isSoundCommand(command) || !("clip" in command.scene)) return null;
  const found = soundClipIn(project, command.scene.clip);
  const param = found === null ? undefined : knobIn(command, found.clip);
  if (found === null || param === undefined) return null;
  const { audio, id } = found.clip;
  const { frames } = found.asset.source;
  if (command.type === "clip_set_sound") return { clip: id, param, value: command.value };
  const moved: AudioClip = {
    ...audio,
    ...(command.type === "clip_set_region" ? { region: { start: command.start, end: command.end } } : {}),
    ...(command.type === "clip_set_loop" ? { loop_span: { start: command.start, end: command.end } } : {}),
    ...(command.type === "clip_set_start" ? { start: command.frame } : {}),
  };
  return { clip: id, param, value: clipValue(moved, frames, param) };
}
