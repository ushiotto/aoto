// 録っている演奏の進みを言う言葉: どこから、どこまで、いくつ。パンチを入れていれば、着く前から、どこが録られるかを言う。
import type { PunchedRange, SongRecording, TimeSignature } from "../types";
import { knobsText } from "./performedKnobs";
import { barOf } from "./songSight";

/** 拍 `beat` のある小節 (1 始まり)。 */
export const barAt = (beat: number, signature: TimeSignature) => Math.floor(beat / barOf(signature)) + 1;

/** 範囲の最後の小節。終わりの拍は、範囲に入らない。 */
const lastBar = ({ end }: PunchedRange, signature: TimeSignature) => Math.ceil(end / barOf(signature));

/** 再生位置 `beats` が、録る範囲の外か。範囲がなければ、いつも中。 */
const isOutside = (punch: PunchedRange | undefined, beats: number) =>
  punch !== undefined && (beats < punch.start || beats >= punch.end);

/** 録っている演奏の進み。`clips` は、いま終えたら並ぶ数。つまみは、手が触った値の数。`beats` は、いまの再生位置。 */
export function progressText(
  { began, knobs, punch }: SongRecording,
  clips: number,
  signature: TimeSignature,
  beats: number,
): string {
  const until = punch === undefined ? "" : ` (小節 ${lastBar(punch, signature)} の終わりまで)`;
  const first = barAt(punch === undefined ? (began ?? 0) : Math.max(punch.start, began ?? 0), signature);
  if (began === undefined)
    return punch === undefined ? "再生すると録りはじめます" : `再生すると、小節 ${first} から録ります${until}`;
  const outside = isOutside(punch, beats);
  if (outside && clips === 0) return `小節 ${first} から録ります${until}`;
  const where =
    outside && punch !== undefined ? `小節 ${barAt(punch.start, signature)} からまた録ります` : `小節 ${first} から`;
  return `${where}${until} · ${clips} 個${knobsText(knobs)}`;
}

/** 鳴り続けているものを、どの拍まで延ばして描くか: 再生位置まで。録る範囲があれば、その終わりまで。 */
export const drawnUntil = (punch: PunchedRange | undefined, beats: number): number =>
  punch === undefined ? beats : Math.min(beats, punch.end);
