// 録っている演奏の進みを言う言葉: どこから、どこまで、いくつ。パンチを入れていれば、着く前から、どこが録られるかを言う。
import type { Project, PunchedRange, SongRecording, Span } from "../types";
import { knobsText } from "./performedKnobs";
import { barOf } from "./songSight";
import { meterOf, signatureAt, type SongMeter } from "./timed";

/** 拍 `beat` のある小節 (1 始まり)。 */
export const barAt = (beat: number, meter: SongMeter) => Math.floor(beat / barOf(signatureAt(meter, beat))) + 1;

/** 範囲の最後の小節。終わりの拍は、範囲に入らない。 */
const lastBar = ({ end }: PunchedRange, meter: SongMeter) => Math.ceil(end / barOf(signatureAt(meter, end)));

/** 再生位置が、録る範囲のどこにいるか: 中、手前 (ループで戻るところも)、過ぎたがループで戻る、過ぎて戻らない。 */
export type Whereabouts = "inside" | "ahead" | "coming_back" | "past";

/** 再生位置 `beats` の、録る範囲での {@link Whereabouts}。範囲がなければ、いつも中。 */
export function whereabouts(punch: PunchedRange | undefined, loop: Span, beats: number): Whereabouts {
  if (punch === undefined) return "inside";
  if (beats < punch.start) return "ahead";
  if (beats < punch.end) return "inside";
  const returns = loop.enabled && beats <= loop.end && punch.start < loop.end && punch.end > loop.start;
  return returns ? "coming_back" : "past";
}

/** 録っている演奏の進み。`clips` は、いま終えたら並ぶ数。つまみは、手が触った値の数。`where` は、再生位置のいるところ ({@link whereabouts})。 */
export function progressText(
  { began, knobs, punch }: SongRecording,
  clips: number,
  project: Pick<Project, "transport">,
  where: Whereabouts,
): string {
  const meter = meterOf(project);
  if (punch === undefined)
    return began === undefined
      ? "再生すると録りはじめます"
      : `小節 ${barAt(began, meter)} から · ${clips} 個${knobsText(knobs)}`;
  const [start, last] = [barAt(punch.start, meter), lastBar(punch, meter)];
  const until = `(小節 ${last} の終わりまで)`;
  if (began === undefined)
    return where === "past"
      ? `再生位置が、パンチの範囲 (小節 ${start} から ${last}) を過ぎています。前に戻してから再生します`
      : `再生すると、${where === "inside" ? "いまの位置" : `小節 ${start} `}から録ります ${until}`;
  const so = `${until} · ${clips} 個${knobsText(knobs)}`;
  if (where === "inside") return `小節 ${barAt(Math.max(punch.start, began), meter)} から ${so}`;
  return clips === 0 ? `小節 ${start} から録ります ${until}` : `小節 ${start} からまた録ります ${so}`;
}

/** 鳴り続けているものを、どの拍まで延ばして描くか: 再生位置まで。録る範囲があれば、その終わりまで。 */
export const drawnUntil = (punch: PunchedRange | undefined, beats: number): number =>
  punch === undefined ? beats : Math.min(beats, punch.end);
